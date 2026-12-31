//! Only the interactive desktop owns notifications. Keep WinRT and shell
//! calls off the snapshot reader and out of the Feishu service.
use super::{Event, event, running, wording};
use ::windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::{DateTime, IReference, PropertyValue},
    UI::Notifications::{
        NotificationMirroring, NotificationSetting, ToastNotification, ToastNotificationManager,
    },
    Win32::{
        System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
        UI::Shell::SetCurrentProcessExplicitAppUserModelID,
    },
    core::{HSTRING, Interface, PCWSTR, Result as WinResult},
};
use serde_json::Value;
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        mpsc::{Receiver, SyncSender, sync_channel},
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::FILETIME, System::SystemInformation::GetSystemTimeAsFileTime,
    UI::Shell::IsUserAnAdmin,
};

mod installation;
#[cfg(any(test, feature = "windows-acceptance"))]
mod synthetic;
#[cfg(feature = "windows-acceptance")]
pub(crate) use synthetic::acceptance;

const APP_ID: &str = "app.vesivo.client";
const TAG: &str = "focus";
const GROUP: &str = "vesivo";
const TTL: i64 = 120 * 10_000_000; // FILETIME and WinRT DateTime use 100 ns ticks.

fn now() -> i64 {
    let mut ft = FILETIME {
        dwLowDateTime: 0,
        dwHighDateTime: 0,
    };
    // SAFETY: ft is writable for the duration of the call.
    unsafe { GetSystemTimeAsFileTime(&mut ft) };
    ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64
}

fn toast(kind: Event) -> WinResult<ToastNotification> {
    // There are no user-controlled substitutions, launch arguments or links.
    let document = XmlDocument::new()?;
    let (title, body) = wording(kind);
    document.LoadXml(&HSTRING::from(format!(
        r#"<toast duration="short"><visual><binding template="ToastGeneric"><text>{title}</text><text>{body}</text></binding></visual></toast>"#
    )))?;
    let item = ToastNotification::CreateToastNotification(&document)?;
    item.SetGroup(&GROUP.into())?;
    item.SetTag(&TAG.into())?;
    item.SetNotificationMirroring(NotificationMirroring::Disabled)?;
    item.SetExpiresOnReboot(true)?;
    let deadline: IReference<DateTime> = PropertyValue::CreateDateTime(DateTime {
        UniversalTime: now() + TTL,
    })?
    .cast()?;
    item.SetExpirationTime(&deadline)?;
    Ok(item)
}

// A request can inspect the OS setting. It never displays a toast or
// changes the user's choice. The in-app feed is independent of delivery.
fn can_show(kind: Event, installed: bool, setting: Option<NotificationSetting>) -> bool {
    installed
        && matches!(kind, Event::Urgent | Event::Delegation | Event::Feedback)
        && setting == Some(NotificationSetting::Enabled)
}

fn account(s: &Value, delegation: bool) -> Option<u64> {
    if s["connection"]["identityState"] != "verified"
        || !running(s)
        || !delegation
            && !s["agent"]["focus"]["rules"]
                .as_array()?
                .iter()
                .any(|rule| rule["active"] == true && rule["notify"] == true)
    {
        return None;
    }
    // Only an opaque account discriminator stays in memory for cancellation.
    // It never becomes a toast tag, launch parameter, log entry or payload.
    let id = s["connection"]["accountAlias"]
        .as_str()?
        .strip_prefix("account-")?;
    if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u64::from_str_radix(id, 16).ok()
}

#[derive(Default)]
struct Queue {
    delegation: bool,
    account: Option<u64>,
    generation: u64,
    pending: Option<Event>,
    clear: bool,
    stopping: bool,
}

impl Queue {
    fn update(&mut self, snapshot: &Value) -> bool {
        if self.stopping {
            return false;
        }
        let kind = event(snapshot);
        if matches!(
            kind,
            Some(Event::Delegation | Event::Feedback | Event::Urgent)
        ) {
            self.delegation = matches!(kind, Some(Event::Delegation | Event::Feedback));
        }
        let next = account(snapshot, self.delegation);
        if self.account != next {
            self.account = next;
            self.generation = self.generation.wrapping_add(1);
            self.pending = None;
            self.clear = true;
        }
        if let Some(kind) = kind
            && (kind == Event::Request || self.account.is_some())
            && self.pending != Some(Event::Urgent)
        {
            self.pending = Some(kind);
        }
        self.clear || self.pending.is_some()
    }

    fn current(&self, generation: u64) -> bool {
        !self.stopping && self.account.is_some() && self.generation == generation
    }
}

struct Worker {
    queue: Arc<Mutex<Queue>>,
    wake: SyncSender<()>,
    done: Mutex<Receiver<()>>,
}
static WORKER: OnceLock<Worker> = OnceLock::new();

pub(crate) fn initialize() {
    let id = HSTRING::from(APP_ID);
    // SAFETY: id owns a NUL-terminated buffer through the call. Set the
    // explicit ID before Tauri constructs its first window, including in dev.
    if unsafe { SetCurrentProcessExplicitAppUserModelID(PCWSTR(id.as_ptr())) }.is_err()
        || cfg!(any(test, feature = "windows-acceptance"))
        // SAFETY: this inspects the effective token, without any pointer arguments.
        || unsafe { IsUserAnAdmin() } != 0
    {
        return;
    }
    WORKER.get_or_init(|| {
        let queue = Arc::new(Mutex::new(Queue::default()));
        let shared = queue.clone();
        // Coalesce bursts without ever blocking the worker's event reader.
        let (wake, rx) = sync_channel(1);
        let (tx, done) = sync_channel(1);
        let _ = thread::Builder::new()
            .name("vesivo-focus".into())
            .spawn(move || {
                dispatch(shared, rx);
                let _ = tx.send(());
            });
        Worker {
            queue,
            wake,
            done: Mutex::new(done),
        }
    });
}

pub(super) fn observe(snapshot: &Value) {
    if let Some(worker) = WORKER.get()
        && let Ok(mut queue) = worker.queue.lock()
        && queue.update(snapshot)
    {
        let _ = worker.wake.try_send(());
    }
}

pub(crate) fn shutdown() {
    if let Some(worker) = WORKER.get() {
        if let Ok(mut queue) = worker.queue.lock() {
            queue.stopping = true;
            queue.pending = None;
            // A second launch that exits before desktop admission must not
            // remove a notification belonging to the running instance.
            queue.clear = queue.clear || queue.account.is_some();
        }
        let _ = worker.wake.try_send(());
        if let Ok(done) = worker.done.lock() {
            // An unresponsive shell must not hold up application shutdown.
            let _ = done.recv_timeout(Duration::from_millis(500));
        }
    }
}

struct Apartment;

impl Apartment {
    fn enter() -> WinResult<Self> {
        // SAFETY: each caller runs on a new, dedicated thread.
        unsafe { RoInitialize(RO_INIT_MULTITHREADED) }?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balances successful initialization on the same thread.
        unsafe { RoUninitialize() };
    }
}

fn dispatch(queue: Arc<Mutex<Queue>>, rx: Receiver<()>) {
    let Ok(_apartment) = Apartment::enter() else {
        return;
    };
    let id = HSTRING::from(APP_ID);
    while rx.recv().is_ok() {
        let (clear, stop, generation, kind) = {
            let Ok(mut state) = queue.lock() else { return };
            (
                std::mem::take(&mut state.clear),
                state.stopping,
                state.generation,
                state.pending.take(),
            )
        };
        if !clear && kind.is_none() {
            if stop {
                return;
            }
            continue;
        }
        let installed = installation::matches();
        if clear
            && installed
            && let Ok(history) = ToastNotificationManager::History()
        {
            let _ = history.RemoveGroupedTagWithId(&TAG.into(), &GROUP.into(), &id);
        }
        if stop {
            return;
        }
        let Some(kind) = kind else { continue };
        if installed
            && let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&id)
            && can_show(kind, installed, notifier.Setting().ok())
            && let Ok(item) = toast(kind)
            // Recheck after the potentially slow COM calls. A logout, pause
            // or account switch cancels even an event already in flight.
            && queue.lock().is_ok_and(|state| state.current(generation))
        {
            let _ = notifier.Show(&item);
        }
    }
}
