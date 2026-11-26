//! Feishu-only, process-memory rejection classifications. No URL or connection
//! identifier is serializable, and this module performs no I/O.
use crate::protocol::{NativeError, NativeResult};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum SchemeClass {
    Https,
    Http,
    AboutBlank,
    AboutOther,
    Data,
    Blob,
    File,
    Other,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum HostClass {
    OpenFeishu,
    AccountsFeishu,
    PassportFeishu,
    LoginFeishu,
    AccountsDoubao,
    Other,
    None,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "snake_case")]
enum Reason {
    Scheme,
    Credentials,
    Port,
    Host,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Rejection {
    scheme_class: SchemeClass,
    host_class: HostClass,
    host_sha256: Option<String>,
    reason: Reason,
    frame: &'static str,
}
impl Rejection {
    /// Called only after the unchanged Feishu navigation predicate rejected.
    fn classify(url: &url::Url) -> Self {
        let scheme_class = match url.scheme() {
            "https" => SchemeClass::Https,
            "http" => SchemeClass::Http,
            "about" if url.as_str() == "about:blank" => SchemeClass::AboutBlank,
            "about" => SchemeClass::AboutOther,
            "data" => SchemeClass::Data,
            "blob" => SchemeClass::Blob,
            "file" => SchemeClass::File,
            _ => SchemeClass::Other,
        };
        let (host_class, host_sha256) = match url.host_str() {
            Some("open.feishu.cn") => (HostClass::OpenFeishu, None),
            Some("accounts.feishu.cn") => (HostClass::AccountsFeishu, None),
            Some("passport.feishu.cn") => (HostClass::PassportFeishu, None),
            Some("login.feishu.cn") => (HostClass::LoginFeishu, None),
            Some("accounts.doubao.com") => (HostClass::AccountsDoubao, None),
            // host_str is the URL parser's normalized host, never the URL,
            // authority (userinfo/port), path, query or fragment.
            Some(host) => (
                HostClass::Other,
                Some(format!("{:x}", Sha256::digest(host.as_bytes()))),
            ),
            None => (HostClass::None, None),
        };
        let reason = if url.scheme() != "https" {
            Reason::Scheme
        } else if !url.username().is_empty() || url.password().is_some() {
            Reason::Credentials
        } else if url.port().is_some() {
            Reason::Port
        } else {
            Reason::Host
        };
        Self {
            scheme_class,
            host_class,
            host_sha256,
            reason,
            frame: "not_exposed",
        }
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Diagnostics {
    schema_version: u8,
    purpose: &'static str,
    rejected_count: u16,
    count_saturated: bool,
    first: Option<Rejection>,
    latest: Option<Rejection>,
}
impl Default for Diagnostics {
    fn default() -> Self {
        Self {
            schema_version: 1,
            purpose: "feishu",
            rejected_count: 0,
            count_saturated: false,
            first: None,
            latest: None,
        }
    }
}

// Deliberately not Serialize or Debug: only the fixed public classifications
// can leave Native. A generation is never reused, including the same attempt.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct WindowGeneration {
    attempt: String,
    generation: u64,
}
#[derive(Default)]
struct State {
    attempt: Option<String>,
    generation: u64,
    window: Option<WindowGeneration>,
    diagnostics: Diagnostics,
}
#[derive(Default)]
pub(crate) struct AuthNavigation(Mutex<State>);
impl AuthNavigation {
    /// Worker invokes this while holding its current credential-context lock.
    /// An unowned/cleared binding hides and discards the previous attempt.
    pub(crate) fn observe_context(&self, attempt: Option<&str>, owned: bool) {
        let attempt = attempt.filter(|_| owned);
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if state.attempt.as_deref() != attempt {
            state.attempt = attempt.map(str::to_owned);
            state.window = None;
            state.diagnostics = Diagnostics::default();
        }
    }
    pub(crate) fn window(
        &self,
        attempt: Option<&str>,
        owned: bool,
        existing: bool,
    ) -> NativeResult<WindowGeneration> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(attempt) = attempt.filter(|_| owned) else {
            return Err(NativeError::new(
                "conflict",
                "当前独立授权准备无法确认，请刷新后核对。",
            ));
        };
        if state.attempt.as_deref() != Some(attempt) {
            return Err(NativeError::new(
                "conflict",
                "当前独立授权准备已变化，请刷新后核对。",
            ));
        }
        if existing {
            return state
                .window
                .as_ref()
                .filter(|window| window.attempt == attempt)
                .cloned()
                .ok_or_else(|| {
                    NativeError::new("conflict", "原独立授权窗口尚未关闭，请取消后核对。")
                });
        }
        state.generation = state.generation.checked_add(1).ok_or_else(|| {
            NativeError::new("process", "独立授权窗口状态无法确认，请退出后重试。")
        })?;
        let window = WindowGeneration {
            attempt: attempt.to_owned(),
            generation: state.generation,
        };
        state.window = Some(window.clone());
        Ok(window)
    }
    /// The caller holds the Worker's current binding lock, not a worker RPC.
    /// Returns false for late callbacks so they cannot retitle a newer window.
    pub(crate) fn reject(
        &self,
        window: &WindowGeneration,
        attempt: Option<&str>,
        owned: bool,
        url: &url::Url,
    ) -> bool {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !owned
            || attempt != Some(window.attempt.as_str())
            || state.attempt.as_deref() != attempt
            || state.window.as_ref() != Some(window)
        {
            return false;
        }
        let rejection = Rejection::classify(url);
        let diagnostics = &mut state.diagnostics;
        diagnostics.rejected_count = diagnostics.rejected_count.saturating_add(1);
        diagnostics.count_saturated = diagnostics.rejected_count == u16::MAX;
        diagnostics.first.get_or_insert_with(|| rejection.clone());
        diagnostics.latest = Some(rejection);
        true
    }
    pub(crate) fn close(&self, window: Option<&WindowGeneration>) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if window.is_none() || state.window.as_ref() == window {
            state.window = None;
        }
    }
    pub(crate) fn read(&self, attempt: Option<&str>, owned: bool) -> Diagnostics {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if owned && attempt.is_some() && state.attempt.as_deref() == attempt {
            state.diagnostics.clone()
        } else {
            Diagnostics::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    #[test]
    fn rejection_classification_never_serializes_url_or_identifier_material() {
        for (input, scheme, host, reason) in [
            (
                "http://open.feishu.cn/private?code=SECRET#fragment",
                "http",
                "open_feishu",
                "scheme",
            ),
            (
                "https://USER:PASSWORD@accounts.feishu.cn/private?code=SECRET",
                "https",
                "accounts_feishu",
                "credentials",
            ),
            (
                "https://passport.feishu.cn:444/private",
                "https",
                "passport_feishu",
                "port",
            ),
            (
                "https://USER@login.feishu.cn/private",
                "https",
                "login_feishu",
                "credentials",
            ),
            (
                "https://accounts.doubao.com:444/private",
                "https",
                "accounts_doubao",
                "port",
            ),
            (
                "https://Unknown.Example:444/private?code=SECRET#fragment",
                "https",
                "other",
                "port",
            ),
            (
                "https://unknown.example/OTHER?token=DIFFERENT",
                "https",
                "other",
                "host",
            ),
            ("about:blank", "about_blank", "none", "scheme"),
            ("about:blank?code=SECRET", "about_other", "none", "scheme"),
            ("data:text/plain,SECRET", "data", "none", "scheme"),
            ("blob:https://example.test/SECRET", "blob", "none", "scheme"),
            ("file:///private/SECRET", "file", "none", "scheme"),
            (
                "custom://unknown.example/private?code=SECRET",
                "other",
                "other",
                "scheme",
            ),
        ] {
            let value = serde_json::to_value(Rejection::classify(&url::Url::parse(input).unwrap()))
                .unwrap();
            assert_eq!(value["schemeClass"], scheme);
            assert_eq!(value["hostClass"], host);
            assert_eq!(value["reason"], reason);
            assert_eq!(value["frame"], "not_exposed");
            assert_eq!(value.as_object().unwrap().len(), 5);
            if host == "other" {
                assert_eq!(
                    value["hostSha256"],
                    format!("{:x}", Sha256::digest(b"unknown.example"))
                );
            } else {
                assert!(value["hostSha256"].is_null());
            }
            let text = value.to_string();
            for sensitive in [
                "SECRET",
                "PASSWORD",
                "USER",
                "private",
                "fragment",
                "DIFFERENT",
                "unknown.example",
                "https://",
                "code=",
            ] {
                assert!(!text.contains(sensitive), "serialized {sensitive}");
            }
        }
    }
    #[test]
    fn cancelled_window_keeps_records_but_late_generations_and_changed_attempts_cannot_write() {
        let diagnostics = AuthNavigation::default();
        let url = url::Url::parse("about:blank").unwrap();
        diagnostics.observe_context(Some("attempt-a"), true);
        let first = diagnostics.window(Some("attempt-a"), true, false).unwrap();
        assert!(diagnostics.reject(&first, Some("attempt-a"), true, &url));
        let reopened = diagnostics.window(Some("attempt-a"), true, true).unwrap();
        assert!(
            first == reopened,
            "showing the same window preserves its generation"
        );
        diagnostics.close(Some(&first));
        assert!(!diagnostics.reject(&first, Some("attempt-a"), true, &url));
        assert_eq!(diagnostics.read(Some("attempt-a"), true).rejected_count, 1);
        assert!(diagnostics.window(Some("attempt-a"), true, true).is_err());
        let replacement = diagnostics.window(Some("attempt-a"), true, false).unwrap();
        diagnostics.close(Some(&first));
        assert!(!diagnostics.reject(&first, Some("attempt-a"), true, &url));
        assert!(diagnostics.reject(&replacement, Some("attempt-a"), true, &url));
        assert_eq!(diagnostics.read(Some("attempt-a"), true).rejected_count, 2);
        diagnostics.observe_context(Some("attempt-b"), true);
        assert_eq!(diagnostics.read(Some("attempt-b"), true).rejected_count, 0);
        assert_eq!(diagnostics.read(Some("attempt-a"), true).rejected_count, 0);
        assert!(!diagnostics.reject(&replacement, Some("attempt-b"), true, &url));
        assert!(
            diagnostics.window(Some("attempt-b"), true, true).is_err(),
            "an old label cannot be reused for a new attempt"
        );
        let current = diagnostics.window(Some("attempt-b"), true, false).unwrap();
        assert!(diagnostics.reject(&current, Some("attempt-b"), true, &url));
        diagnostics.observe_context(None, false);
        assert_eq!(
            serde_json::to_value(diagnostics.read(Some("attempt-b"), true)).unwrap(),
            serde_json::to_value(Diagnostics::default()).unwrap()
        );
        assert!(!diagnostics.reject(&current, Some("attempt-b"), true, &url));
        assert!(diagnostics.window(Some("attempt-b"), false, false).is_err());
    }
    #[test]
    fn first_and_latest_are_bounded_and_count_saturates_without_wrapping() {
        let diagnostics = AuthNavigation::default();
        diagnostics.observe_context(Some("attempt"), true);
        let window = diagnostics.window(Some("attempt"), true, false).unwrap();
        assert!(diagnostics.reject(
            &window,
            Some("attempt"),
            true,
            &url::Url::parse("about:blank").unwrap()
        ));
        diagnostics.0.lock().unwrap().diagnostics.rejected_count = u16::MAX - 1;
        let url = url::Url::parse("https://unknown.example/private?code=SECRET").unwrap();
        for _ in 0..2 {
            assert!(diagnostics.reject(&window, Some("attempt"), true, &url));
        }
        let value: Value = serde_json::to_value(diagnostics.read(Some("attempt"), true)).unwrap();
        assert_eq!(value["rejectedCount"], u16::MAX);
        assert_eq!(value["countSaturated"], true);
        assert_eq!(value["first"]["schemeClass"], "about_blank");
        assert_eq!(value["latest"]["hostClass"], "other");
        assert_eq!(value.as_object().unwrap().len(), 6);
        assert_eq!(
            serde_json::to_value(Diagnostics::default()).unwrap(),
            json!({"schemaVersion":1,"purpose":"feishu","rejectedCount":0,"countSaturated":false,"first":null,"latest":null})
        );
    }
}
