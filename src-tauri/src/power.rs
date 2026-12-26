//! Desktop power callbacks only signal cancellation and enqueue work. The
//! worker owns the same sleep/wake transition on both platforms.
use crate::Services;
use serde_json::json;
use std::sync::{
    Arc, Weak,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

enum Signal {
    State(bool),
    #[cfg(all(windows, feature = "windows-acceptance"))]
    Inspect(mpsc::SyncSender<Option<bool>>),
}

#[derive(Clone)]
struct Relay {
    sleeping: Arc<AtomicBool>,
    model: Weak<crate::model::ModelStore>,
    queue: mpsc::Sender<Signal>,
}

impl Relay {
    fn start(services: &Services) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker = Arc::downgrade(&services.worker);
        std::thread::spawn(move || {
            while let Ok(signal) = rx.recv() {
                let Some(worker) = worker.upgrade() else {
                    break;
                };
                match signal {
                    Signal::State(sleep) => {
                        let method = if sleep {
                            "runtime.sleep"
                        } else {
                            "runtime.wake"
                        };
                        let _ = worker.internal(method, json!({}), None);
                    }
                    #[cfg(all(windows, feature = "windows-acceptance"))]
                    Signal::Inspect(send) => {
                        let state = worker
                            .internal("snapshot", json!({}), None)
                            .ok()
                            .filter(|reply| reply["ok"] == true)
                            .and_then(|reply| reply["data"]["runtime"]["sleeping"].as_bool());
                        let _ = send.try_send(state);
                    }
                }
            }
        });
        Self {
            sleeping: services.sleeping.clone(),
            model: Arc::downgrade(&services.model),
            queue: tx,
        }
    }

    fn announce(&self, sleep: bool) {
        // Windows sends an automatic resume and may subsequently announce
        // the interactive resume. Only the first transition can restart work.
        if self.sleeping.swap(sleep, Ordering::SeqCst) == sleep {
            return;
        }
        if sleep && let Some(model) = self.model.upgrade() {
            model.cancel_all();
        }
        let _ = self.queue.send(Signal::State(sleep));
    }
}

#[cfg(target_os = "macos")]
pub(super) fn install(services: &Services) {
    use block2::RcBlock;
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceDidWakeNotification, NSWorkspaceWillSleepNotification,
    };
    use objc2_foundation::NSNotification;
    use std::ptr::NonNull;
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let relay = Relay::start(services);
    for (sleep, name) in [
        (true, unsafe { NSWorkspaceWillSleepNotification }),
        (false, unsafe { NSWorkspaceDidWakeNotification }),
    ] {
        let relay = relay.clone();
        let block = RcBlock::new(move |_notification: NonNull<NSNotification>| {
            relay.announce(sleep);
        });
        // AppKit retains the callback for this process. Neither the worker
        // nor an account is kept alive by an observer.
        let observer = unsafe {
            center.addObserverForName_object_queue_usingBlock(Some(name), None, None, &block)
        };
        std::mem::forget(observer);
    }
}

#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "windows-acceptance"))]
pub(crate) use windows::acceptance;
#[cfg(windows)]
pub(crate) use windows::{install, shutdown};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_power_events_do_not_repeat_worker_transitions() {
        let (queue, read) = mpsc::channel();
        let relay = Relay {
            sleeping: Arc::new(AtomicBool::new(false)),
            model: Weak::new(),
            queue,
        };
        for sleep in [false, true, true, false, false] {
            relay.announce(sleep);
            assert_eq!(relay.sleeping.load(Ordering::SeqCst), sleep);
        }
        assert!(matches!(read.try_recv(), Ok(Signal::State(true))));
        assert!(matches!(read.try_recv(), Ok(Signal::State(false))));
        assert!(read.try_recv().is_err());
    }
}
