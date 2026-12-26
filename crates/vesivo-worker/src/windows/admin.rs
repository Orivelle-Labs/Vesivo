//! Elevated, fixed-purpose installer entry point. The NSIS package extracts
//! its own trusted copy to a fresh, protected Program Files staging directory.
//! No caller-supplied paths, service names, passwords or scripts are accepted.
use super::scm::Service;
use super::{Identity, denied, wide};
use inventory::{Inventory, Mode, User};
use registration::Registry;
use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::File,
    io,
    path::{Path, PathBuf},
};
use vesivo_core::{Result, platform};
use windows_sys::Win32::{
    System::Services::{SERVICE_DEMAND_START, SERVICE_DISABLED},
    UI::Shell::{FOLDERID_ProgramData, FOLDERID_ProgramFiles},
};

mod image;
mod inventory;
mod registration;
mod security;
mod setup;
#[cfg(test)]
mod tests;

fn arguments(mut args: impl Iterator<Item = OsString>) -> io::Result<Option<String>> {
    match (
        args.next().as_deref().and_then(|s| s.to_str()),
        args.next(),
        args.next(),
    ) {
        (Some("install"), Some(sid), None) => Ok(Some(
            Identity::new(sid.into_string().map_err(|_| denied())?)?.owner,
        )),
        (Some("uninstall"), None, None) => Ok(None),
        _ => Err(denied()),
    }
}

pub(crate) fn admin(args: impl Iterator<Item = OsString>) -> Result<()> {
    let owner = arguments(args).unwrap_or_else(|_| std::process::exit(11));
    let mut manager =
        Manager::open(owner.as_deref()).unwrap_or_else(|code| std::process::exit(code));
    if setup::run(&mut manager, owner.as_deref()).is_err() {
        drop(manager);
        std::process::exit(setup::failure_code());
    }
    Ok(())
}

struct Manager {
    stage: PathBuf,
    root: PathBuf,
    base: PathBuf,
    setup: PathBuf,
    registry: Registry,
    state: Inventory,
    _exclusive: File,
}

impl Manager {
    fn open(owner: Option<&str>) -> std::result::Result<Self, i32> {
        security::elevated().map_err(|_| 12)?;
        let programs = platform::known_folder(&FOLDERID_ProgramFiles).map_err(|_| 13)?;
        security::check_machine_root(&programs).map_err(|_| 13)?;
        let stage = image::stage(&programs).map_err(|_| 13)?;
        let root = programs.join("Vesivo");
        if let Some(owner) = owner {
            security::desktop(&Identity::new(owner.into()).map_err(|_| 11)?).map_err(|_| 14)?;
        }
        let data = platform::known_folder(&FOLDERID_ProgramData).map_err(|_| 15)?;
        security::check_machine_root(&data).map_err(|_| 15)?;
        let base = data.join("Vesivo");
        let setup = base.join("Setup");
        let lock = security::machine(&base, &setup).map_err(|_| 15)?;
        let state = Inventory::load(&setup).map_err(|_| 17)?;
        security::check_base(&base, &state.service_sids()).map_err(|_| 16)?;
        let registry = Registry::open(&root).map_err(|_| 18)?;
        let mut manager = Self {
            stage,
            root,
            base,
            setup,
            registry,
            state,
            _exclusive: lock,
        };
        if manager.state.mode == Mode::Uninstall {
            manager.unregister().map_err(|_| 19)?;
        }
        if manager.state.mode == Mode::Disabling {
            manager.disable_for_repair().map_err(|_| 20)?;
        }
        Ok(manager)
    }

    fn stage(&self) -> &Path {
        &self.stage
    }
    fn root(&self) -> &Path {
        &self.root
    }
    fn setup_dir(&self) -> &Path {
        &self.setup
    }
    fn pending(&self) -> bool {
        matches!(self.state.mode, Mode::Install { .. })
    }

    fn publish(&mut self, next: Inventory) -> io::Result<()> {
        next.save(&self.setup)?;
        self.state = next;
        Ok(())
    }

    // Inspect every existing registration before modifying any of them.
    // A missing original is repairable. A foreign service with the same
    // name, binary parameters, SID mapping or unexpected ACL is a conflict.
    fn preflight(&self) -> io::Result<Vec<(Identity, Service)>> {
        let mut expected = BTreeSet::new();
        for user in &self.state.users {
            if self.state.wanted(user) {
                expected.insert(Identity::new(user.owner.clone())?.name);
            }
        }
        self.registry.reject_untracked(&expected)?;
        let mut items = Vec::new();
        for user in &self.state.users {
            let id = Identity::new(user.owner.clone())?;
            let creating = self.state.creating(&user.owner);
            let parent = self.base.join(&id.name);
            if let Some(sid) = &user.sid {
                if !creating || parent.try_exists()? {
                    security::parent(&parent, sid, false)?;
                }
            } else if parent.try_exists()? {
                return Err(denied());
            }
            if let Some(service) = self.registry.find(&id)? {
                if !self.state.wanted(user)
                    || (user.sid.is_some()
                        && user.sid.as_deref() != Some(security::service_sid(&id)?.as_str()))
                {
                    return Err(denied());
                }
                let start = self.registry.inspect(&service, &id, creating)?;
                if (self.state.mode == Mode::Idle && start != SERVICE_DEMAND_START)
                    || (self.state.mode == Mode::Repair && start != SERVICE_DISABLED)
                {
                    return Err(denied());
                }
                items.push((id, service));
            }
        }
        Ok(items)
    }

    fn freeze(&self, items: Vec<(Identity, Service)>) -> io::Result<()> {
        // Block all new starts before waiting on the first service.
        for (_, service) in &items {
            registration::start_type(service, SERVICE_DISABLED)?;
        }
        for (id, service) in items {
            registration::stop(&service)?;
            if self
                .registry
                .inspect(&service, &id, self.state.creating(&id.owner))?
                != SERVICE_DISABLED
            {
                return Err(denied());
            }
        }
        Ok(())
    }

    fn disable_for_repair(&mut self) -> io::Result<()> {
        if !matches!(self.state.mode, Mode::Idle | Mode::Disabling | Mode::Repair) {
            return Err(denied());
        }
        let items = self.preflight()?;
        if self.state.mode == Mode::Idle {
            let mut next = self.state.clone();
            next.mode = Mode::Disabling;
            self.publish(next)?;
        }
        self.freeze(items)?;
        let mut next = self.state.clone();
        next.mode = Mode::Repair;
        self.publish(next)
    }

    fn quiesce(&mut self) -> io::Result<()> {
        let items = self.preflight()?;
        if !self.pending() {
            if !matches!(self.state.mode, Mode::Idle | Mode::Repair) {
                return Err(denied());
            }
            let mut next = self.state.clone();
            next.mode = Mode::Install {
                requested: None,
                creating: None,
            };
            self.publish(next)?;
        }
        self.freeze(items)
    }

    fn activate(&mut self, owner: &str) -> io::Result<()> {
        let id = Identity::new(owner.into())?;
        if !self.pending() || self.state.requested().is_some_and(|v| v != owner) {
            return Err(denied());
        }
        setup::phase(60);
        image::installed(&self.root, Some(&self.stage))?;
        setup::phase(48);
        if self.state.requested().is_none() {
            let mut next = self.state.clone();
            let assigned = next.users.iter().find(|u| u.owner == owner);
            if !assigned.is_some_and(|u| u.active) && self.registry.find(&id)?.is_some() {
                return Err(denied());
            }
            if assigned.is_none() {
                if self.base.join(&id.name).try_exists()? {
                    return Err(denied());
                }
                next.users.push(User {
                    owner: owner.into(),
                    sid: None,
                    active: false,
                });
            }
            next.mode = Mode::Install {
                requested: Some(owner.into()),
                creating: None,
            };
            self.publish(next)?;
        }
        self.prepare_all()
    }

    fn ensure(&mut self, index: usize) -> io::Result<()> {
        let user = self.state.users[index].clone();
        let id = Identity::new(user.owner.clone())?;
        let existing = self.registry.find(&id)?;
        let partial = self.state.creating(&id.owner);
        if !partial && let Some(service) = &existing {
            if user.sid.as_deref() != Some(security::service_sid(&id)?.as_str())
                || self.registry.inspect(service, &id, false)? != SERVICE_DISABLED
            {
                return Err(denied());
            }
            return security::parent(
                &self.base.join(&id.name),
                user.sid.as_deref().ok_or_else(denied)?,
                false,
            );
        }
        if !partial {
            let mut next = self.state.clone();
            let Mode::Install { creating, .. } = &mut next.mode else {
                return Err(denied());
            };
            if creating.is_some() {
                return Err(denied());
            }
            *creating = Some(id.owner.clone());
            self.publish(next)?;
        }
        setup::phase(61);
        let service = match existing {
            Some(service) => service,
            None => self.registry.create(&id)?,
        };
        setup::phase(62);
        self.registry.inspect(&service, &id, true)?;
        setup::phase(63);
        let sid = security::service_sid(&id)?;
        if let Some(recorded) = &user.sid {
            if recorded != &sid {
                return Err(denied());
            }
        } else {
            let mut next = self.state.clone();
            next.users[index].sid = Some(sid.clone());
            self.publish(next)?;
        }
        setup::phase(64);
        security::parent(&self.base.join(&id.name), &sid, !user.active)?;
        setup::phase(65);
        self.registry.configure(&service, &id)?;
        let mut next = self.state.clone();
        let Mode::Install { creating, .. } = &mut next.mode else {
            return Err(denied());
        };
        *creating = None;
        self.publish(next)
    }

    fn prepare_all(&mut self) -> io::Result<()> {
        if let Some(index) = self
            .state
            .users
            .iter()
            .position(|u| self.state.creating(&u.owner))
        {
            self.ensure(index)?;
        }
        let mut sids = BTreeSet::new();
        for i in 0..self.state.users.len() {
            if self.state.wanted(&self.state.users[i]) {
                self.ensure(i)?;
                sids.insert(self.state.users[i].sid.clone().ok_or_else(denied)?);
            }
        }
        setup::phase(66);
        security::set_base(&self.base, &sids)
    }

    fn finish(&mut self) -> io::Result<()> {
        let items = self.preflight()?;
        if items.len()
            != self
                .state
                .users
                .iter()
                .filter(|u| self.state.wanted(u))
                .count()
        {
            return Err(denied());
        }
        for (id, service) in items {
            registration::start_type(&service, SERVICE_DEMAND_START)?;
            if self.registry.inspect(&service, &id, false)? != SERVICE_DEMAND_START {
                return Err(denied());
            }
        }
        let mut next = self.state.clone();
        for user in &mut next.users {
            user.active = self.state.wanted(user);
        }
        next.mode = Mode::Idle;
        self.publish(next)
    }

    fn commit(&mut self) -> io::Result<()> {
        if !matches!(
            self.state.mode,
            Mode::Install {
                requested: Some(_),
                creating: None
            }
        ) {
            return Err(denied());
        }
        self.finish()
    }

    fn rollback(&mut self, restored_verified: bool) -> io::Result<()> {
        if !self.pending() {
            return Ok(());
        }
        self.quiesce()?;

        // Only retire a new registration. Never delete or grant access to
        // files inside the service-created profile, including on failure.
        if let Some(index) = self
            .state
            .users
            .iter()
            .position(|u| !u.active && self.state.wanted(u))
        {
            let id = Identity::new(self.state.users[index].owner.clone())?;
            if let Some(service) = self.registry.find(&id)? {
                self.registry
                    .inspect(&service, &id, self.state.creating(&id.owner))?;
                self.registry.remove(service, &id)?;
            }
            let mut next = self.state.clone();
            if !self.base.join(&id.name).try_exists()? {
                next.users.remove(index);
            }
            let Mode::Install {
                requested,
                creating,
            } = &mut next.mode
            else {
                return Err(denied());
            };
            *requested = None;
            if creating.as_deref() == Some(id.owner.as_str()) {
                *creating = None;
            }
            self.publish(next)?;
        }
        self.prepare_all()?;
        if self.state.users.iter().any(|u| u.active) {
            if !restored_verified {
                // Keep the committed user set and the disabled services.
                // A new transaction may repair or uninstall it normally.
                let mut next = self.state.clone();
                next.mode = Mode::Repair;
                return self.publish(next);
            }
            image::installed(&self.root, None)?;
        }
        self.finish()
    }

    fn unregister(&mut self) -> io::Result<()> {
        if self.pending() {
            return Err(denied());
        }
        let items = self.preflight()?;
        if matches!(self.state.mode, Mode::Idle | Mode::Repair) {
            if !self.state.users.iter().any(|u| u.active) {
                return Ok(());
            }
            let mut next = self.state.clone();
            next.mode = Mode::Uninstall;
            self.publish(next)?;
        }
        self.freeze(items)?;
        for (id, service) in self.preflight()? {
            self.registry.remove(service, &id)?;
        }
        self.registry.reject_untracked(&BTreeSet::new())?;
        security::set_base(&self.base, &BTreeSet::new())?;
        let mut next = self.state.clone();
        for user in &mut next.users {
            user.active = false;
        }
        next.mode = Mode::Idle;
        self.publish(next)
    }
}
