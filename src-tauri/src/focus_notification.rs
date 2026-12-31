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

pub(crate) fn observe(_app: &tauri::AppHandle, snapshot: &Value) {
    #[cfg(target_os = "macos")]
    if let Some(kind) = event(snapshot) {
        match kind {
            Event::Request => macos::check(_app, macos::Trigger::EnableAlerts),
            _ => macos::deliver(kind),
        }
    }
    #[cfg(windows)]
    windows::observe(snapshot);
    #[cfg(not(any(windows, target_os = "macos")))]
    let _ = snapshot;
}

#[cfg(target_os = "macos")]
pub(crate) fn restore_badge(app: &tauri::AppHandle) {
    macos::check(app, macos::Trigger::Restore);
}

#[derive(PartialEq, Debug, Clone, Copy)]
enum Event {
    Request,
    Urgent,
    Delegation,
    Feedback,
}

#[cfg(any(windows, target_os = "macos"))]
fn wording(kind: Event) -> (&'static str, &'static str) {
    if kind == Event::Feedback {
        ("Vesivo · 任务", "已完成的委托有新反馈，请打开任务查看。")
    } else if kind == Event::Delegation {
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
        return Some(if alert["feedback"] == true && alert["kind"] != "done" {
            Event::Feedback
        } else {
            Event::Delegation
        });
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
    use std::ptr::NonNull;
    use tauri::AppHandle;

    #[link(name = "UserNotifications", kind = "framework")]
    unsafe extern "C" {}

    // UNAuthorizationOptions. Older builds requested only sound and alert.
    const BADGE: usize = 1 << 0;
    const SOUND: usize = 1 << 1;
    const ALERT: usize = 1 << 2;
    // UNAuthorizationStatus and UNNotificationSetting are NSInteger enums.
    const NOT_DETERMINED: isize = 0;
    const AUTHORIZED: isize = 2;
    const NOT_SUPPORTED: isize = 0;
    const ENABLED: isize = 2;

    #[derive(Clone, Copy)]
    pub(super) enum Trigger {
        Restore,
        EnableAlerts,
        Confirm,
    }

    #[derive(Debug, PartialEq)]
    enum Action {
        Request(usize),
        Refresh,
        None,
    }

    fn action(trigger: Trigger, authorization: isize, badge: isize) -> Action {
        match (trigger, authorization, badge) {
            // Only an explicit opt-in may trigger the first system prompt. Older
            // grants lack the badge option. Leave a user-disabled switch alone.
            (Trigger::EnableAlerts, NOT_DETERMINED, _)
            | (Trigger::Restore | Trigger::EnableAlerts, AUTHORIZED, NOT_SUPPORTED) => {
                Action::Request(BADGE | SOUND | ALERT)
            }
            (Trigger::Confirm, AUTHORIZED, ENABLED) => Action::Refresh,
            _ => Action::None,
        }
    }

    fn with_center(f: impl FnOnce(&AnyObject)) {
        // UNUserNotificationCenter requires a bundled application. Headless
        // workers and unbundled development executables still have the feed.
        if !std::env::current_exe().is_ok_and(|p| {
            p.ancestors()
                .any(|a| a.extension().is_some_and(|e| e == "app"))
        }) {
            return;
        }
        // SAFETY: the current app owns this shared UNUserNotificationCenter.
        autoreleasepool(|_| unsafe {
            let center: Retained<AnyObject> =
                msg_send![class!(UNUserNotificationCenter), currentNotificationCenter];
            f(&center);
        });
    }

    pub(super) fn check(app: &AppHandle, trigger: Trigger) {
        // SAFETY: the center copies the completion block and supplies a non-null
        // UNNotificationSettings. The callback can run on a background queue.
        with_center(|center| unsafe {
            let app = app.clone();
            let done = RcBlock::new(move |value: NonNull<AnyObject>| {
                let authorization = msg_send![value.as_ref(), authorizationStatus];
                let badge = msg_send![value.as_ref(), badgeSetting];
                match action(trigger, authorization, badge) {
                    Action::Request(options) => request(&app, options),
                    Action::Refresh => crate::lifecycle::refresh_dock_badge(&app),
                    Action::None => {}
                }
            });
            let _: () = msg_send![center, getNotificationSettingsWithCompletionHandler: &*done];
        });
    }

    fn request(app: &AppHandle, options: usize) {
        // SAFETY: the system copies the block. A grant can cover only a subset
        // of the options, so confirm the badge setting before redrawing.
        with_center(|center| unsafe {
            let app = app.clone();
            let done = RcBlock::new(move |granted: Bool, error: *mut AnyObject| {
                if granted.as_bool() && error.is_null() {
                    check(&app, Trigger::Confirm);
                }
            });
            let _: () = msg_send![center, requestAuthorizationWithOptions: options, completionHandler: &*done];
        });
    }

    pub(super) fn deliver(kind: Event) {
        // SAFETY: selectors use the public UserNotifications ABI. The center
        // copies the completion block before returning.
        with_center(|center| unsafe {
            let content: Retained<AnyObject> = msg_send![class!(UNMutableNotificationContent), new];
            let (title, body) = wording(kind);
            let _: () = msg_send![&*content, setTitle: &*NSString::from_str(title)];
            let _: () = msg_send![&*content, setBody: &*NSString::from_str(body)];
            let sound: Retained<AnyObject> = msg_send![class!(UNNotificationSound), defaultSound];
            let _: () = msg_send![&*content, setSound: &*sound];
            let identifier = NSString::from_str(&uuid::Uuid::new_v4().to_string());
            let request: Retained<AnyObject> = msg_send![class!(UNNotificationRequest), requestWithIdentifier: &*identifier, content: &*content, trigger: std::ptr::null::<AnyObject>()];
            let done = RcBlock::new(|_: *mut AnyObject| {});
            let _: () =
                msg_send![center, addNotificationRequest: &*request, withCompletionHandler: &*done];
        });
    }

    #[cfg(test)]
    mod tests {
        use super::{Action, Trigger::*, action};

        #[test]
        fn first_grant_requires_opt_in_and_old_alert_grants_gain_the_badge_option() {
            // Raw SDK values keep the authorization mask independent of the implementation.
            assert_eq!(action(Restore, 0, 0), Action::None);
            assert_eq!(action(EnableAlerts, 0, 0), Action::Request(7));
            assert_eq!(action(Restore, 2, 0), Action::Request(7));
            assert_eq!(action(EnableAlerts, 2, 0), Action::Request(7));
            assert_eq!(action(Confirm, 2, 2), Action::Refresh);
            for trigger in [Restore, EnableAlerts] {
                assert_eq!(action(trigger, 2, 2), Action::None);
            }
        }

        #[test]
        fn disabled_denied_and_incomplete_grants_never_retry_or_override_preferences() {
            for trigger in [Restore, EnableAlerts, Confirm] {
                assert_eq!(action(trigger, 2, 1), Action::None);
                for status in [1, 3, 99] {
                    for badge in [0, 1, 2] {
                        assert_eq!(action(trigger, status, badge), Action::None);
                    }
                }
            }
            assert_eq!(action(Confirm, 2, 0), Action::None);
            assert_eq!(action(Confirm, 0, 0), Action::None);
        }

        #[test]
        fn native_settings_and_request_signatures_match_user_notifications() {
            use super::{AnyObject, Bool, NonNull};
            use block2::DynBlock;
            use objc2::{class, sel};
            // Verify the runtime ABI without registering a notification center
            // for the test executable or prompting the user.
            let center = class!(UNUserNotificationCenter);
            center
                .verify_sel::<(&DynBlock<dyn Fn(NonNull<AnyObject>)>,), ()>(
                    sel!(getNotificationSettingsWithCompletionHandler:),
                )
                .unwrap();
            center
                .verify_sel::<(usize, &DynBlock<dyn Fn(Bool, *mut AnyObject)>), ()>(
                    sel!(requestAuthorizationWithOptions:completionHandler:),
                )
                .unwrap();
            for selector in [sel!(authorizationStatus), sel!(badgeSetting)] {
                class!(UNNotificationSettings)
                    .verify_sel::<(), isize>(selector)
                    .unwrap();
            }
        }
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
        s["agent"]["delegationAlert"]["feedback"] = json!(true);
        assert_eq!(event(&s), Some(Event::Feedback));
        #[cfg(any(windows, target_os = "macos"))]
        assert_eq!(
            wording(Event::Feedback).1,
            "已完成的委托有新反馈，请打开任务查看。"
        );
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
