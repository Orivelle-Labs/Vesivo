//! Shared validation for published release metadata. An engineering build
//! still validates the IPC version field while network updates are disabled.
use crate::protocol::{NativeError, NativeResult};

pub(super) const INVALID: &str = "更新包、签名或版本校验失败，已停止更新。";
pub(super) fn error(message: &'static str) -> NativeError {
    NativeError::new("process", message)
}
pub(super) fn valid(b: bool) -> NativeResult<()> {
    if b { Ok(()) } else { Err(error(INVALID)) }
}

pub(crate) fn version(raw: &str) -> NativeResult<[u64; 3]> {
    let mut it = raw.split('.');
    let mut parts = [0; 3];
    for n in &mut parts {
        let s = it.next().ok_or_else(|| error(INVALID))?;
        valid(
            !s.is_empty()
                && s.len() <= 10
                && (s == "0" || !s.starts_with('0'))
                && s.bytes().all(|b| b.is_ascii_digit()),
        )?;
        *n = s.parse().map_err(|_| error(INVALID))?;
    }
    valid(it.next().is_none())?;
    Ok(parts)
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_three_canonical_numbers_are_versions() {
        assert_eq!(super::version("1.2.10").unwrap(), [1, 2, 10]);
        for raw in [
            "",
            "1.02.3",
            "1.2",
            "1.2.0.0",
            "1.-3.0",
            "v1.2.3",
            "1.2.3-rc.1",
            "1.2.12345678901",
        ] {
            assert!(super::version(raw).is_err());
        }
    }
}
