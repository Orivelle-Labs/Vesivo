//! One-shot events from the owned worker. Never put group names, authors,
//! message text or model output in lock-screen notifications.
use serde_json::Value;

#[cfg(windows)]
mod windows;
#[cfg(all(windows, feature = "windows-acceptance"))]
pub(crate) use windows::acceptance;
#[cfg(windows)]
pub(crate) use windows::{initialize, shutdown};

#[cfg(any(windows, target_os = "macos"))]
const TITLE: &str = "Vesivo · 重点关注";
#[cfg(any(windows, target_os = "macos"))]
const BODY: &str = "关注的群有紧急进展，请打开会话查看。";

pub(crate) fn observe(snapshot: &Value) {
    #[cfg(target_os = "macos")]
    if let Some(kind) = event(snapshot) {
        macos::deliver(kind);
    }
    #[cfg(windows)]
    windows::observe(snapshot);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = snapshot;
}

#[derive(PartialEq, Debug, Clone, Copy)]
enum Event {
    Request,
    Urgent,
    Delegation,
}

#[cfg(any(windows, target_os = "macos"))]
fn wording(kind: Event) -> (&'static str, &'static str) {
    if kind == Event::Delegation {
        ("Vesivo · 任务", "委托有新进展，请打开任务查看。")
    } else {
        (TITLE, BODY)
    }
}

fn running(s: &Value) -> bool {
    s["runtime"]["paused"] == false
        && s["runtime"]["sleeping"] == false
        && s["agent"]["enabled"] == true
}

fn event(s: &Value) -> Option<Event> {
    if s["connection"]["identityState"] != "verified" {
        return None;
    }
    let alert = &s["agent"]["delegationAlert"];
    if running(s)
        && vesivo_core::stable_id(&alert["taskId"])
        && matches!(
            alert["kind"].as_str(),
            Some("attention" | "progress" | "done")
        )
    {
        return Some(Event::Delegation);
    }
    match s["agent"]["focus"]["alert"].as_str()? {
        "request" => Some(Event::Request),
        "urgent" if running(s) => Some(Event::Urgent),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::{Event, wording};
    use block2::RcBlock;
    use objc2::{
        class, msg_send,
        rc::{Retained, autoreleasepool},
        runtime::{AnyObject, Bool},
    };
    use objc2_foundation::NSString;

    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    pub(super) fn deliver(kind: Event) {
        // UNUserNotificationCenter requires a bundled application. Headless
        // workers and unbundled development executables still have the feed.
        if !std::env::current_exe().is_ok_and(|p| {
            p.ancestors()
                .any(|a| a.extension().is_some_and(|e| e == "app"))
        }) {
            return;
        }
        // SAFETY: selectors use the public UserNotifications ABI. Completion
        // blocks capture nothing. The center copies them before returning.
        autoreleasepool(|_| unsafe {
            let center: Retained<AnyObject> =
                msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
            if kind == Event::Request {
                let done = RcBlock::new(|_: Bool, _: *mut AnyObject| {});
                let _: () = msg_send![&*center, requestAuthorizationWithOptions: 6usize, completionHandler: &*done];
                return;
            }
            let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
            let (title, body) = wording(kind);
            let _: () = msg_send![&*content, setTitle: &*NSString::from_str(title)];
            let _: () = msg_send![&*content, setBody: &*NSString::from_str(body)];
            let sound: Retained<AnyObject> = msg_send![class!(UNNotificationSound), defaultSound];
            let _: () = msg_send![&*content, setSound: &*sound];
            let identifier = NSString::from_str(&uuid::Uuid::new_v4().to_string());
            let request: Retained<AnyObject> = msg_send![class!(UNNotificationRequest), requestWithIdentifier: &*identifier, content: &*content, trigger: std::ptr::null::<AnyObject>()];
            let done = RcBlock::new(|_: *mut AnyObject| {});
            let _: () = msg_send![&*center, addNotificationRequest: &*request, withCompletionHandler: &*done];
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn delegation_notices_never_accept_arbitrary_text_or_publish_while_paused() {
        let mut s = json!({"connection":{"identityState":"verified"},"runtime":{"paused":false,"sleeping":false},
            "agent":{"enabled":true,"delegationAlert":{"taskId":"work","kind":"attention","text":"personal"}}});
        assert_eq!(event(&s), Some(Event::Delegation));
        #[cfg(any(windows, target_os = "macos"))]
        assert!(!wording(Event::Delegation).1.contains("personal"));
        s["runtime"]["sleeping"] = json!(true);
        assert_eq!(event(&s), None);
        s["runtime"]["sleeping"] = json!(false);
        s["agent"]["delegationAlert"]["kind"] = json!("personal");
        assert_eq!(event(&s), None);
    }
    #[test]
    fn focus_signals_are_closed_and_pause_aware() {
        let mut s = json!({"connection":{"identityState":"verified"},"runtime":{"paused":false,"sleeping":false},"agent":{"enabled":true,"focus":{"alert":"request"}}});
        assert_eq!(event(&s), Some(Event::Request));
        s["agent"]["focus"]["alert"] = json!("urgent");
        assert_eq!(event(&s), Some(Event::Urgent));
        s["runtime"]["paused"] = json!(true);
        assert_eq!(event(&s), None);
        s["agent"]["focus"]["alert"] = json!("untrusted text");
        assert_eq!(event(&s), None);
    }
}
