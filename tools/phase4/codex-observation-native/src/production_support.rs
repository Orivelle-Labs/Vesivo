//! Direct production modules, compiled as a normal library dependency.
//! The binary-only pure tests never compile or execute production test modules.
#![allow(dead_code)]
pub mod protocol {
    #[derive(Debug)]
    pub struct NativeError {
        pub kind: &'static str,
        pub message: &'static str,
    }
    impl NativeError {
        pub fn new(kind: &'static str, message: &'static str) -> Self {
            Self { kind, message }
        }
    }
    pub type NativeResult<T> = Result<T, NativeError>;
}
#[path = "../../../../src-tauri/src/codex_installation.rs"]
mod codex_installation;
#[path = "../../../../src-tauri/src/external_runtime.rs"]
mod external_runtime;
#[path = "../../../../src-tauri/src/codex_owned.rs"]
mod production_owned;
#[path = "../../../../src-tauri/src/codex_sandbox.rs"]
mod production_sandbox;

pub mod owned {
    use super::{production_owned, protocol::NativeResult};
    use std::{path::Path, process::Command};
    pub fn private_directory(path: &Path) -> NativeResult<()> {
        production_owned::private_directory(path)
    }
    pub fn prepare(home: &Path) -> NativeResult<()> {
        production_owned::prepare(home)
    }
    pub fn environment(cmd: &mut Command, home: &Path, cwd: &Path) -> NativeResult<()> {
        production_owned::environment(cmd, home, cwd)
    }
    pub struct PolicyGuard(production_owned::PolicyGuard);
    impl PolicyGuard {
        pub fn native() -> Self {
            Self(production_owned::PolicyGuard::native())
        }
        pub fn check(&self) -> NativeResult<()> {
            self.0.check()
        }
    }
}
pub mod sandbox {
    use super::{production_sandbox, protocol::NativeResult};
    use std::path::Path;
    pub const PROFILE_VERSION: &str = production_sandbox::PROFILE_VERSION;
    pub fn bootstrap_profile(
        executable: &Path,
        scratch: &Path,
        home: &Path,
    ) -> NativeResult<String> {
        production_sandbox::bootstrap_profile(executable, scratch, home)
    }
}
pub mod installation {
    use super::{codex_installation, protocol::NativeResult};
    use std::path::Path;
    pub const FILE_NAME: &str = codex_installation::FILE_NAME;
    pub fn verify_sdk_created(home: &Path) -> NativeResult<()> {
        codex_installation::InstallationGuard::acquire(home).map(|_| ())
    }
}
