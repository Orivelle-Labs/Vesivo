//! Offline only. Create and inspect a local WinRT object. Do not instantiate
//! a notifier, access the account, read notification history or call Show.
use super::*;

fn inspect() -> WinResult<bool> {
    let _apartment = Apartment::enter()?;
    let before = now();
    let item = toast(Event::Urgent)?;
    let xml = item.Content()?.GetXml()?.to_string_lossy();
    let deadline = item.ExpirationTime()?.Value()?.UniversalTime;
    Ok(xml.trim_end().ends_with(
        r#"<toast duration="short"><visual><binding template="ToastGeneric"><text>Vesivo · 重点关注</text><text>关注的群有紧急进展，请打开会话查看。</text></binding></visual></toast>"#,
    ) && item.Tag()? == HSTRING::from(TAG)
        && item.Group()? == HSTRING::from(GROUP)
        && item.NotificationMirroring()? == NotificationMirroring::Disabled
        && item.ExpiresOnReboot()?
        && (before + TTL..=now() + TTL).contains(&deadline))
}

pub(crate) fn acceptance() -> bool {
    let enabled = Some(NotificationSetting::Enabled);
    can_show(Event::Urgent, true, enabled)
        && can_show(Event::Delegation, true, enabled)
        && can_show(Event::Feedback, true, enabled)
        && !can_show(Event::Feedback, false, enabled)
        && !can_show(Event::Delegation, false, enabled)
        && !can_show(Event::Request, true, enabled)
        && !can_show(Event::Urgent, false, enabled)
        && !can_show(Event::Urgent, true, None)
        && [
            NotificationSetting::DisabledForApplication,
            NotificationSetting::DisabledForUser,
            NotificationSetting::DisabledByGroupPolicy,
            NotificationSetting::DisabledByManifest,
        ]
        .into_iter()
        .all(|setting| !can_show(Event::Urgent, true, Some(setting)))
        && thread::Builder::new()
            .spawn(|| inspect().unwrap_or(false))
            .is_ok_and(|worker| worker.join().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_toast_is_fixed_short_lived_and_never_mirrored() {
        assert!(acceptance());
    }

    fn snapshot() -> Value {
        json!({
            "connection": {"identityState": "verified", "accountAlias": "account-123456789abc"},
            "runtime": {"paused": false, "sleeping": false},
            "agent": {"enabled": true, "focus": {
                "alert": "urgent",
                "rules": [{"active": true, "notify": true, "chatId": "private-chat"}]
            }}
        })
    }

    #[test]
    fn changing_account_or_revoking_access_cancels_even_an_inflight_event() {
        for (path, replacement) in [
            ("/connection/identityState", json!("unverified")),
            ("/connection/accountAlias", json!(null)),
            ("/connection/accountAlias", json!("account-untrusted")),
            ("/connection/accountAlias", json!("account-f123456789ab")),
            ("/runtime/paused", json!(true)),
            ("/runtime/sleeping", json!(true)),
            ("/agent/enabled", json!(false)),
            ("/agent/focus/rules/0/active", json!(false)),
            ("/agent/focus/rules/0/notify", json!(false)),
            ("/agent/focus/rules", json!([])),
        ] {
            let mut s = snapshot();
            let mut queue = Queue::default();
            assert!(queue.update(&s));
            let generation = queue.generation;
            assert!(queue.current(generation));
            queue.clear = false;
            s["agent"]["focus"]["alert"] = Value::Null;
            *s.pointer_mut(path).unwrap() = replacement;
            assert!(queue.update(&s), "{path}");
            assert!(queue.clear);
            assert!(queue.pending.is_none());
            assert!(!queue.current(generation));
            queue.update(&snapshot());
            assert!(!queue.current(generation));
        }
    }

    #[test]
    fn bursts_coalesce_and_shutdown_is_final() {
        let mut s = snapshot();
        let mut queue = Queue::default();
        assert!(queue.update(&s));
        assert!(queue.update(&s));
        s["agent"]["focus"]["alert"] = json!("request");
        assert!(queue.update(&s));
        assert_eq!(queue.pending.take(), Some(Event::Urgent));
        queue.clear = false;
        s["agent"]["focus"]["alert"] = Value::Null;
        assert!(!queue.update(&s));
        queue.stopping = true;
        assert!(!queue.update(&snapshot()));
        assert!(!queue.current(queue.generation));
    }
}
