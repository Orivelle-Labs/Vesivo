//! Preserve pinned 581161ab administrator requirements without reading host values.
//! The child deliberately cannot read host configuration. Absence must therefore be
//! established in its parent before bootstrap/use, never inferred from child ENOENT.
use crate::protocol::{NativeError, NativeResult};
use std::{fs, io, path::Path};

const DOMAIN: &str = "com.openai.codex";
const FORCED_KEYS: [&str; 2] = ["config_toml_base64", "requirements_toml_base64"];
const ROOTS: [&str; 2] = ["/private/etc/codex", "/etc/codex"];
const FILES: [&str; 2] = ["requirements.toml", "managed_config.toml"];
const MESSAGE: &str = "无法确认此设备没有 Codex 强制管理要求，Vesivo 独立接入已停用，请使用 API。";

fn unsupported() -> NativeError {
    NativeError::new("unsupported", MESSAGE)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Entry {
    Missing,
    Directory,
    Symlink,
    Other,
}

/// Only metadata and forced-key booleans cross this boundary. There is no API to
/// open a configuration file, copy preference values, or parse a host plist.
pub(super) trait Probe: Send + Sync {
    fn entry(&self, path: &Path) -> io::Result<Entry>;
    fn etc_alias_is_system(&self) -> io::Result<bool>;
    fn forced(&self, domain: &str, key: &str) -> io::Result<bool>;
}

pub(crate) struct Guard {
    probe: Box<dyn Probe>,
}
impl Guard {
    pub(crate) fn native() -> Self {
        Self {
            probe: Box::new(NativeProbe),
        }
    }
    pub(crate) fn check(&self) -> NativeResult<()> {
        check(self.probe.as_ref()).map_err(|_| unsupported())
    }
    #[cfg(test)]
    pub(super) fn with_probe(probe: impl Probe + 'static) -> Self {
        Self {
            probe: Box::new(probe),
        }
    }
    /// Explicitly selected by protocol fixtures, never by production or by cfg(test)
    /// globally. Native remains the default even in the test executable.
    #[cfg(test)]
    pub(crate) fn unmanaged_fixture() -> Self {
        Self::with_probe(FixtureProbe { forced: false })
    }
    #[cfg(test)]
    pub(crate) fn managed_fixture() -> Self {
        Self::with_probe(FixtureProbe { forced: true })
    }
}

fn check(probe: &dyn Probe) -> io::Result<()> {
    let reject = || io::Error::other("administrator policy absence not established");
    // /etc normally aliases /private/etc on macOS. Accept only that fixed OS
    // spelling; a redirected or broken ancestor must not manufacture absence.
    for path in ["/private", "/private/etc"] {
        if probe.entry(Path::new(path))? != Entry::Directory {
            return Err(reject());
        }
    }
    match probe.entry(Path::new("/etc"))? {
        Entry::Directory => {}
        Entry::Symlink if probe.etc_alias_is_system()? => {}
        _ => return Err(reject()),
    }
    for root in ROOTS {
        match probe.entry(Path::new(root))? {
            Entry::Missing => continue,
            Entry::Directory => {}
            _ => return Err(reject()),
        }
        for name in FILES {
            // Presence of any type is unsupported, including a broken symlink.
            // Only genuine NotFound is missing; all metadata errors propagate.
            if probe.entry(&Path::new(root).join(name))? != Entry::Missing {
                return Err(reject());
            }
        }
    }
    for key in FORCED_KEYS {
        if probe.forced(DOMAIN, key)? {
            return Err(reject());
        }
    }
    Ok(())
}

struct NativeProbe;
impl Probe for NativeProbe {
    fn entry(&self, path: &Path) -> io::Result<Entry> {
        match fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_symlink() => Ok(Entry::Symlink),
            Ok(m) if m.is_dir() => Ok(Entry::Directory),
            Ok(_) => Ok(Entry::Other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Entry::Missing),
            Err(e) => Err(e),
        }
    }
    fn etc_alias_is_system(&self) -> io::Result<bool> {
        // read_link reads only this fixed OS alias spelling, never file content.
        let target = fs::read_link("/etc")?;
        Ok(target == Path::new("private/etc") || target == Path::new("/private/etc"))
    }
    fn forced(&self, domain: &str, key: &str) -> io::Result<bool> {
        forced_metadata(domain, key)
    }
}

#[cfg(target_os = "macos")]
fn forced_metadata(domain: &str, key: &str) -> io::Result<bool> {
    use std::{ffi::c_void, ptr};
    type CFStringRef = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            text: *const std::ffi::c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFPreferencesAppValueIsForced(key: CFStringRef, application: CFStringRef) -> u8;
        fn CFRelease(value: *const c_void);
    }
    struct CFString(CFStringRef);
    impl CFString {
        fn new(value: &str) -> io::Result<Self> {
            let value = std::ffi::CString::new(value).map_err(io::Error::other)?;
            let raw = unsafe { CFStringCreateWithCString(ptr::null(), value.as_ptr(), 0x08000100) };
            if raw.is_null() {
                return Err(io::Error::other("forced preference metadata unavailable"));
            }
            Ok(Self(raw))
        }
    }
    impl Drop for CFString {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0) };
        }
    }
    let domain = CFString::new(domain)?;
    let key = CFString::new(key)?;
    // Boolean only: the public API provides no separate transport/error status.
    // Run only in the Native parent, never under the child's CFPrefs denial.
    // No CopyAppValue, AppSynchronize, preference body, or shared setting is used.
    Ok(unsafe { CFPreferencesAppValueIsForced(key.0, domain.0) } != 0)
}
#[cfg(not(target_os = "macos"))]
fn forced_metadata(_: &str, _: &str) -> io::Result<bool> {
    Err(io::Error::other("unsupported managed-preference platform"))
}

#[cfg(test)]
struct FixtureProbe {
    forced: bool,
}
#[cfg(test)]
impl Probe for FixtureProbe {
    fn entry(&self, path: &Path) -> io::Result<Entry> {
        Ok(match path.to_str().unwrap() {
            "/private" | "/private/etc" | "/etc" => Entry::Directory,
            "/private/etc/codex" | "/etc/codex" => Entry::Missing,
            _ => panic!("unexpected policy metadata request"),
        })
    }
    fn etc_alias_is_system(&self) -> io::Result<bool> {
        panic!("fixture has no OS alias")
    }
    fn forced(&self, domain: &str, key: &str) -> io::Result<bool> {
        assert_eq!(domain, DOMAIN);
        assert!(FORCED_KEYS.contains(&key));
        Ok(self.forced)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

    #[derive(Default)]
    struct Fake {
        entries: BTreeMap<PathBuf, Result<Entry, io::ErrorKind>>,
        alias: Option<Result<bool, io::ErrorKind>>,
        forced: BTreeMap<String, Result<bool, io::ErrorKind>>,
        calls: Mutex<Vec<String>>,
    }
    impl Probe for Fake {
        fn entry(&self, path: &Path) -> io::Result<Entry> {
            self.calls.lock().unwrap().push(path.display().to_string());
            let default = match path.to_str().unwrap() {
                "/private" | "/private/etc" | "/etc" | "/private/etc/codex" | "/etc/codex" => {
                    Entry::Directory
                }
                "/private/etc/codex/requirements.toml"
                | "/private/etc/codex/managed_config.toml"
                | "/etc/codex/requirements.toml"
                | "/etc/codex/managed_config.toml" => Entry::Missing,
                _ => panic!("guard requested unrelated host metadata"),
            };
            self.entries
                .get(path)
                .copied()
                .unwrap_or(Ok(default))
                .map_err(io::Error::from)
        }
        fn etc_alias_is_system(&self) -> io::Result<bool> {
            self.alias.unwrap_or(Ok(true)).map_err(io::Error::from)
        }
        fn forced(&self, domain: &str, key: &str) -> io::Result<bool> {
            assert_eq!(domain, DOMAIN);
            assert!(FORCED_KEYS.contains(&key));
            self.calls.lock().unwrap().push(format!("{domain}:{key}"));
            self.forced
                .get(key)
                .copied()
                .unwrap_or(Ok(false))
                .map_err(io::Error::from)
        }
    }
    fn rejected(fake: Fake) {
        let error = Guard::with_probe(fake).check().unwrap_err();
        assert_eq!(error.kind, "unsupported");
        assert_eq!(error.message, MESSAGE);
        assert!(!error.message.contains("/etc"));
        assert!(!error.message.contains(DOMAIN));
    }

    #[test]
    fn missing_files_and_unforced_preferences_use_only_the_exact_metadata_allowlist() {
        let fake = Fake::default();
        check(&fake).unwrap();
        let calls = fake.calls.lock().unwrap();
        assert_eq!(calls.len(), 11);
        assert!(calls.contains(&format!("{DOMAIN}:requirements_toml_base64")));
        assert!(calls.contains(&format!("{DOMAIN}:config_toml_base64")));
        assert!(calls.iter().all(|p| !p.ends_with("/config.toml")));
        // Missing policy directories are also a legitimate absence result.
        let mut missing_roots = Fake::default();
        for root in ROOTS {
            missing_roots
                .entries
                .insert(root.into(), Ok(Entry::Missing));
        }
        check(&missing_roots).unwrap();
    }

    #[test]
    fn every_mandatory_file_presence_including_broken_links_and_special_files_is_refused() {
        for root in ROOTS {
            for name in FILES {
                for entry in [Entry::Other, Entry::Symlink, Entry::Directory] {
                    let mut fake = Fake::default();
                    fake.entries.insert(Path::new(root).join(name), Ok(entry));
                    rejected(fake);
                }
            }
        }
    }

    #[test]
    fn aliased_or_unknown_policy_ancestors_cannot_manufacture_missing_files() {
        for root in [
            "/private",
            "/private/etc",
            "/private/etc/codex",
            "/etc/codex",
        ] {
            for entry in [Entry::Other, Entry::Symlink] {
                let mut fake = Fake::default();
                fake.entries.insert(root.into(), Ok(entry));
                rejected(fake);
            }
        }
        for entry in [Entry::Other, Entry::Missing] {
            let mut fake = Fake::default();
            fake.entries.insert("/etc".into(), Ok(entry));
            rejected(fake);
        }
        for alias in [Ok(false), Err(io::ErrorKind::PermissionDenied)] {
            let mut fake = Fake::default();
            fake.entries.insert("/etc".into(), Ok(Entry::Symlink));
            fake.alias = Some(alias);
            rejected(fake);
        }
        let mut system_alias = Fake::default();
        system_alias
            .entries
            .insert("/etc".into(), Ok(Entry::Symlink));
        check(&system_alias).unwrap();
    }

    #[test]
    fn metadata_errors_are_never_downgraded_to_missing() {
        for path in [
            "/private",
            "/private/etc",
            "/etc",
            "/private/etc/codex",
            "/etc/codex",
            "/private/etc/codex/requirements.toml",
            "/private/etc/codex/managed_config.toml",
            "/etc/codex/requirements.toml",
            "/etc/codex/managed_config.toml",
        ] {
            for kind in [io::ErrorKind::PermissionDenied, io::ErrorKind::Other] {
                let mut fake = Fake::default();
                fake.entries.insert(path.into(), Err(kind));
                rejected(fake);
            }
        }
    }

    #[test]
    fn either_forced_key_or_unknown_forced_metadata_is_refused_without_values() {
        for key in FORCED_KEYS {
            for result in [Ok(true), Err(io::ErrorKind::PermissionDenied)] {
                let mut fake = Fake::default();
                fake.forced.insert(key.into(), result);
                rejected(fake);
            }
        }
        Guard::unmanaged_fixture().check().unwrap();
        assert!(Guard::managed_fixture().check().is_err());
    }
}
