//! Bind Feishu navigation callbacks to the current authorization window.
use crate::protocol::{NativeError, NativeResult};
use std::sync::Mutex;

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
    pub(crate) fn is_current(
        &self,
        window: &WindowGeneration,
        attempt: Option<&str>,
        owned: bool,
    ) -> bool {
        let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        owned
            && attempt == Some(window.attempt.as_str())
            && state.attempt.as_deref() == attempt
            && state.window.as_ref() == Some(window)
    }
    pub(crate) fn close(&self, window: Option<&WindowGeneration>) {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if window.is_none() || state.window.as_ref() == window {
            state.window = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_callbacks_cannot_retitle_replaced_closed_or_unowned_windows() {
        let navigation = AuthNavigation::default();
        navigation.observe_context(Some("attempt-a"), true);
        let first = navigation.window(Some("attempt-a"), true, false).unwrap();
        assert!(navigation.is_current(&first, Some("attempt-a"), true));
        let reopened = navigation.window(Some("attempt-a"), true, true).unwrap();
        assert!(
            first == reopened,
            "showing the same window preserves its generation"
        );
        navigation.close(Some(&first));
        assert!(!navigation.is_current(&first, Some("attempt-a"), true));
        assert!(navigation.window(Some("attempt-a"), true, true).is_err());
        let replacement = navigation.window(Some("attempt-a"), true, false).unwrap();
        navigation.close(Some(&first));
        assert!(!navigation.is_current(&first, Some("attempt-a"), true));
        assert!(navigation.is_current(&replacement, Some("attempt-a"), true));
        navigation.observe_context(Some("attempt-b"), true);
        assert!(!navigation.is_current(&replacement, Some("attempt-b"), true));
        assert!(
            navigation.window(Some("attempt-b"), true, true).is_err(),
            "an old label cannot be reused for a new attempt"
        );
        let current = navigation.window(Some("attempt-b"), true, false).unwrap();
        assert!(navigation.is_current(&current, Some("attempt-b"), true));
        navigation.observe_context(None, false);
        assert!(!navigation.is_current(&current, Some("attempt-b"), true));
        assert!(navigation.window(Some("attempt-b"), false, false).is_err());
    }
}
