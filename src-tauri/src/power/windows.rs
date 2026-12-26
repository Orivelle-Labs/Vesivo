//! Use the system subscription independently of window visibility. It also
//! runs while the application window is hidden behind the notification area.
use super::{Relay, Services};
use crate::protocol::{NativeError, NativeResult};
use std::{ffi::c_void, sync::Mutex};
use windows_sys::Win32::{
    System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, HPOWERNOTIFY, PowerRegisterSuspendResumeNotification,
        PowerUnregisterSuspendResumeNotification,
    },
    UI::WindowsAndMessaging::{
        DEVICE_NOTIFY_CALLBACK, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    },
};

struct Subscription {
    relay: Relay,
    handle: HPOWERNOTIFY,
}

// One window host per desktop process. No Rust pointer is passed to Windows,
// so callbacks racing with unregistration cannot outlive their context.
static CURRENT: Mutex<Option<Subscription>> = Mutex::new(None);

fn state(kind: u32) -> Option<bool> {
    match kind {
        PBT_APMSUSPEND => Some(true),
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => Some(false),
        _ => None,
    }
}

unsafe extern "system" fn callback(_: *const c_void, kind: u32, _: *const c_void) -> u32 {
    let _ = std::panic::catch_unwind(|| {
        if let Some(sleep) = state(kind)
            && let Some(sub) = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        {
            sub.relay.announce(sleep);
        }
    });
    0
}

pub(crate) fn install(services: &Services) -> NativeResult<()> {
    let failed = || NativeError::new("process", "无法接收系统休眠和唤醒通知。请重新打开 Vesivo。");
    {
        let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        if current.is_some() {
            return Err(failed());
        }
        *current = Some(Subscription {
            relay: Relay::start(services),
            handle: 0,
        });
    }
    let mut recipient = DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(callback),
        Context: std::ptr::null_mut(),
    };
    let mut handle = std::ptr::null_mut();
    // SAFETY: PowerRegisterSuspendResumeNotification copies this subscription.
    // The callback has process lifetime and never dereferences its arguments.
    let result = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            (&raw mut recipient).cast(),
            &mut handle,
        )
    };
    let mut current = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    if result != 0 || handle.is_null() {
        current.take();
        return Err(failed());
    }
    // Install and shutdown run serially on the application thread.
    current.as_mut().ok_or_else(failed)?.handle = handle as HPOWERNOTIFY;
    Ok(())
}

pub(crate) fn shutdown() {
    // Unregistration can wait for an outstanding callback. Release the mutex first.
    let sub = CURRENT.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(sub) = sub
        && sub.handle != 0
    {
        // SAFETY: the registration was transferred once and removed above.
        unsafe {
            PowerUnregisterSuspendResumeNotification(sub.handle);
        }
    }
}

#[cfg(feature = "windows-acceptance")]
pub(crate) fn acceptance() -> Result<(), &'static str> {
    use super::{Ordering, Signal, mpsc};
    let relay = CURRENT
        .lock()
        .map_err(|_| "power_lock")?
        .as_ref()
        .filter(|sub| sub.handle != 0)
        .map(|sub| sub.relay.clone())
        .ok_or("power_subscription")?;
    let model = relay.model.upgrade().ok_or("power_model")?;
    let start = model.inference_generation();
    // Only drive our own registered handler. Never suspend or send a
    // system-wide broadcast on a CI machine.
    for (kind, expected) in [
        (PBT_APMSUSPEND, true),
        (PBT_APMRESUMEAUTOMATIC, false),
        (PBT_APMRESUMESUSPEND, false),
    ] {
        // SAFETY: the callback only uses the event code.
        unsafe {
            callback(std::ptr::null(), kind, std::ptr::null());
        }
        let (tx, rx) = mpsc::sync_channel(1);
        relay
            .queue
            .send(Signal::Inspect(tx))
            .map_err(|_| "power_queue")?;
        let snapshot = rx.recv_timeout(std::time::Duration::from_secs(10));
        if relay.sleeping.load(Ordering::SeqCst) != expected || snapshot != Ok(Some(expected)) {
            return Err(if expected {
                "power_sleep"
            } else {
                "power_wake"
            });
        }
    }
    if model.inference_generation() == start {
        return Err("power_cancel");
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn only_suspend_and_resume_change_the_worker() {
    assert_eq!(state(PBT_APMSUSPEND), Some(true));
    assert_eq!(state(PBT_APMRESUMEAUTOMATIC), Some(false));
    assert_eq!(state(PBT_APMRESUMESUSPEND), Some(false));
    assert_eq!(state(0), None);
    assert_eq!(state(0x8013), None);
}
