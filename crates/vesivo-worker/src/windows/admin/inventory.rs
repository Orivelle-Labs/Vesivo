//! Nonsecret registration journal. The committed set stays intact until
//! every service has been read back. An interrupted operation can be retried
//! without guessing a user from the installer token or from an account name.
use super::{Identity, denied, security};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{self, Write},
    path::Path,
};
use vesivo_core::platform::WINDOWS_PROFILE;
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

const MAX_USERS: usize = 256;
const MAX_LEN: u64 = 128 * 1024;
const NAME: &str = "services.json";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct User {
    pub owner: String,
    pub sid: Option<String>,
    pub active: bool,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "action", rename_all = "lowercase", deny_unknown_fields)]
pub(super) enum Mode {
    Idle,
    // The last committed registration set is retained but cannot start
    // until a verified replacement has restored the damaged installation.
    Disabling,
    Repair,
    Install {
        requested: Option<String>,
        creating: Option<String>,
    },
    Uninstall,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Inventory {
    schema: u32,
    channel: String,
    pub users: Vec<User>,
    pub mode: Mode,
}

impl Inventory {
    pub(super) fn empty() -> Self {
        Self {
            schema: 1,
            channel: WINDOWS_PROFILE.into(),
            users: vec![],
            mode: Mode::Idle,
        }
    }

    pub(super) fn requested(&self) -> Option<&str> {
        match &self.mode {
            Mode::Install { requested, .. } => requested.as_deref(),
            _ => None,
        }
    }

    pub(super) fn creating(&self, owner: &str) -> bool {
        matches!(&self.mode, Mode::Install { creating: Some(v), .. } if v == owner)
    }

    pub(super) fn wanted(&self, user: &User) -> bool {
        user.active || self.requested() == Some(&user.owner)
    }

    pub(super) fn service_sids(&self) -> BTreeSet<String> {
        self.users.iter().filter_map(|u| u.sid.clone()).collect()
    }

    pub(super) fn validate(&self) -> io::Result<()> {
        if self.schema != 1 || self.channel != WINDOWS_PROFILE || self.users.len() > MAX_USERS {
            return Err(denied());
        }
        let mut names = BTreeSet::new();
        let mut sids = BTreeSet::new();
        for user in &self.users {
            let identity = Identity::new(user.owner.clone())?;
            if !names.insert(identity.name) {
                return Err(denied());
            }
            match &user.sid {
                Some(sid) if security::valid_service_sid(sid) && sids.insert(sid) => {}
                None if !user.active && self.requested() == Some(user.owner.as_str()) => {}
                _ => return Err(denied()),
            }
        }
        if let Mode::Install {
            requested,
            creating,
        } = &self.mode
        {
            if requested
                .as_ref()
                .is_some_and(|v| !self.users.iter().any(|u| u.owner == *v))
                || creating
                    .as_ref()
                    .is_some_and(|v| !self.users.iter().any(|u| u.owner == *v && self.wanted(u)))
            {
                return Err(denied());
            }
        }
        Ok(())
    }

    pub(super) fn load(dir: &Path) -> io::Result<Self> {
        let path = dir.join(NAME);
        if !path.try_exists()? {
            return Ok(Self::empty());
        }
        security::check_admin(&path, false)?;
        if fs::metadata(&path)?.len() > MAX_LEN {
            return Err(denied());
        }
        let value: Self = serde_json::from_slice(&fs::read(path)?).map_err(|_| denied())?;
        value.validate()?;
        Ok(value)
    }

    pub(super) fn save(&self, dir: &Path) -> io::Result<()> {
        self.validate()?;
        let path = dir.join(NAME);
        let tmp = dir.join("services.next");
        if path.try_exists()? {
            security::check_admin(&path, false)?;
        }
        if tmp.try_exists()? {
            // A failed write was never authoritative. No SCM side effects
            // are made until publication has succeeded.
            security::check_admin(&tmp, false)?;
            fs::remove_file(&tmp)?;
        }
        let mut file = File::create_new(&tmp)?;
        security::check_admin(&tmp, false)?;
        let bytes = serde_json::to_vec(self).map_err(|_| denied())?;
        if bytes.len() as u64 > MAX_LEN {
            return Err(denied());
        }
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if unsafe {
            MoveFileExW(
                security::path_wide(&tmp).as_ptr(),
                security::path_wide(&path).as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}
