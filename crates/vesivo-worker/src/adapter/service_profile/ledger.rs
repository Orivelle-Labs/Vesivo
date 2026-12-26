//! Only a single service command may be in flight. A durable intent and a
//! before/after inventory attribute artifacts to the invoking slot without
//! looking at any secret values. Deletion requires both attribution and an
//! exact match to the pinned CLI's names.
use super::*;
use native::Item;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const ALL: &str = "*";

fn name(slot: Option<Uuid>) -> String {
    slot.map_or_else(|| "default".into(), |v| v.to_string())
}

fn selection(name: &str) -> Result<Option<Uuid>> {
    if name == "default" {
        Ok(None)
    } else {
        canonical(name).map(Some)
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Slot {
    disposable: bool,
    app: Option<String>,
    items: BTreeSet<Item>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Ledger {
    slots: BTreeMap<String, Slot>,
    shared_unlock: bool,
    pending: Option<String>,
    cleaning: Option<String>,
    #[serde(default)]
    native_removed: bool,
}

fn file(root: &Path) -> PathBuf {
    owner_dir(root).join("ownership-v1.bin")
}

impl Ledger {
    pub(super) fn load(root: &Path) -> Result<Self> {
        let mut owner: Self = vault::load(&file(root))?.unwrap_or_default();
        if owner.pending.is_some() {
            if owner.cleaning.is_some() {
                return Err(storage());
            }
            owner.complete(root)?;
        }
        Ok(owner)
    }

    fn save(&self, root: &Path) -> Result<()> {
        vault::save(&file(root), self)
    }

    pub(super) fn ready(&self) -> Result<()> {
        if self.cleaning.is_some() || self.pending.is_some() || self.native_removed {
            Err(storage())
        } else {
            Ok(())
        }
    }

    #[cfg(feature = "windows-acceptance")]
    pub(super) fn check_fixture(&self, app: Option<&str>) -> Result<()> {
        self.ready()?;
        let all = self.inventory(ALL)?;
        if self.observed()? != all {
            return Err(storage());
        }
        match app {
            Some(id)
                if self.slots.len() == 1
                    && self.slots.get("default").and_then(|s| s.app.as_deref()) == Some(id)
                    && all.contains(&Item::app(id)) =>
            {
                Ok(())
            }
            None if self.slots.is_empty() && all.is_empty() => Ok(()),
            _ => Err(storage()),
        }
    }

    pub(super) fn create(&mut self, root: &Path, id: Uuid) -> Result<()> {
        self.ready()?;
        let slot = name(Some(id));
        if self.slots.contains_key(&slot) {
            return Err(storage());
        }
        self.slots.insert(
            slot,
            Slot {
                disposable: true,
                ..Slot::default()
            },
        );
        self.save(root)
    }

    pub(super) fn commit(&mut self, root: &Path, id: Uuid) -> Result<()> {
        self.ready()?;
        let slot = self.slots.get_mut(&name(Some(id))).ok_or_else(storage)?;
        if slot.app.is_none() || slot.app != configured_app(root, Some(id))? {
            return Err(storage());
        }
        slot.disposable = false;
        self.save(root)
    }

    fn reserve(&mut self, slot: Option<Uuid>, app: &str) -> Result<()> {
        let key = name(slot);
        if !valid_app(app) {
            return Err(invalid());
        }
        if self.slots.iter().any(|(other, profile)| {
            other != &key
                && profile.app.as_deref().is_some_and(|current| {
                    current.eq_ignore_ascii_case(app) || collides(current, app)
                })
        }) {
            return Err(transport_error("conflict"));
        }
        if slot.is_none() {
            self.slots.entry(key.clone()).or_default();
        }
        let profile = self.slots.get_mut(&key).ok_or_else(storage)?;
        if profile.app.as_deref().is_some_and(|current| current != app) {
            return Err(storage());
        }
        profile.app = Some(app.to_owned());
        Ok(())
    }

    fn inventory(&self, target: &str) -> Result<BTreeSet<Item>> {
        let mut owned = BTreeSet::new();
        for (key, profile) in &self.slots {
            let slot = selection(key)?;
            if (slot.is_none() && profile.disposable)
                || profile.app.as_deref().is_some_and(|id| !valid_app(id))
            {
                return Err(storage());
            }
            for item in &profile.items {
                if !profile.app.as_ref().is_some_and(|app| item.valid_for(app))
                    || !owned.insert(item.clone())
                {
                    return Err(storage());
                }
            }
        }
        if target == ALL && self.shared_unlock {
            owned.insert(Item::unlock());
        }
        if target != ALL {
            owned.retain(|item| {
                self.slots
                    .get(target)
                    .is_some_and(|p| p.items.contains(item))
            });
        }
        Ok(owned)
    }

    fn observed(&self) -> Result<BTreeSet<Item>> {
        let platform = self
            .slots
            .values()
            .any(|slot| slot.items.iter().any(|v| matches!(v, Item::Platform(_))));
        native::inventory(platform)
    }

    fn begin(&mut self, root: &Path, slot: Option<Uuid>, init: Option<&str>) -> Result<()> {
        self.ready()?;
        let configured = configured_app(root, slot)?;
        if let Some(app) = init {
            if configured.is_some() {
                return Err(storage());
            }
            self.reserve(slot, app)?;
        } else {
            let current = self.slots.get(&name(slot)).ok_or_else(storage)?;
            if configured.is_none() || current.app != configured {
                return Err(storage());
            }
        }
        if self.observed()? != self.inventory(ALL)? {
            return Err(storage());
        }
        self.pending = Some(name(slot));
        self.save(root)
    }

    fn record(&mut self, current: BTreeSet<Item>) -> Result<()> {
        let id = self.pending.as_deref().ok_or_else(storage)?;
        let mut others = self.inventory(ALL)?;
        let target = self.slots.get_mut(id).ok_or_else(storage)?;
        let app = target.app.as_deref().ok_or_else(storage)?;
        others.retain(|item| !target.items.contains(item));
        if !others.is_subset(&current) {
            return Err(storage());
        }
        self.shared_unlock = current.contains(&Item::unlock());
        others.insert(Item::unlock());
        let mine: BTreeSet<_> = current.difference(&others).cloned().collect();
        if mine.iter().any(|item| !item.valid_for(app)) {
            return Err(storage());
        }
        target.items = mine;
        self.pending = None;
        Ok(())
    }

    fn complete(&mut self, root: &Path) -> Result<()> {
        self.record(self.observed()?)?;
        self.save(root)
    }

    pub(super) fn invoke(
        &mut self,
        root: &Path,
        slot: Option<Uuid>,
        init: Option<&str>,
        operation: impl FnOnce() -> Result<V>,
    ) -> Result<V> {
        self.begin(root, slot, init)?;
        let result = operation();
        // Finish even on timeout/cancellation. If the process is killed the
        // same reconciliation happens before the next command can run.
        self.complete(root)?;
        result
    }

    pub(super) fn disposable(&self, slot: Option<Uuid>) -> bool {
        slot.is_some()
            && self
                .slots
                .get(&name(slot))
                .is_some_and(|entry| entry.disposable)
    }

    fn target(&self, slot: Option<Uuid>) -> Result<String> {
        if slot.is_none() {
            return Ok(ALL.to_owned());
        }
        let key = name(slot);
        if !self.disposable(slot) {
            return Err(transport_error("permission"));
        }
        Ok(key)
    }

    fn interrupted_slot(&self, target: &str) -> Result<Option<Uuid>> {
        let slot = if target == ALL {
            None
        } else {
            Some(canonical(target)?)
        };
        if self.target(slot)? != target || self.pending.is_some() {
            return Err(storage());
        }
        Ok(slot)
    }

    /// Rollback is published before abandoning a candidate. Its UUID may no
    /// longer be available to the desktop after a crash, so a durable cleanup
    /// intent must be independently resumable by the service.
    pub(super) fn resume(
        &mut self,
        root: &Path,
        cli: &Path,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Option<Uuid>> {
        let Some(target) = self.cleaning.clone() else {
            self.ready()?;
            return Ok(None);
        };
        let slot = self.interrupted_slot(&target)?;
        if !self.native_removed {
            self.cleanup(root, cli, slot, cancelled)?;
        }
        // A recursive removal may have already deleted config/ or the entire
        // directory. Only the previously validated, journaled target is safe.
        let remaining: BTreeSet<_> = self
            .inventory(ALL)?
            .difference(&self.inventory(&target)?)
            .cloned()
            .collect();
        if self.observed()? != remaining {
            return Err(storage());
        }
        check_cancel(cancelled)?;
        let dir = feishu_directory(root, slot);
        match platform::check_private_dir(&dir) {
            Ok(()) => fs::remove_dir_all(&dir)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.into()),
        }
        self.finish_cleanup(root)?;
        if slot.is_none() {
            prepare(root)?;
        }
        Ok(slot)
    }

    pub(super) fn cleanup(
        &mut self,
        root: &Path,
        cli: &Path,
        slot: Option<Uuid>,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<()> {
        let target = self.target(slot)?;
        if self
            .cleaning
            .as_ref()
            .is_some_and(|key| key != &target && target != ALL)
        {
            return Err(storage());
        }
        let all = self.inventory(ALL)?;
        let owned = self.inventory(&target)?;
        let remaining: BTreeSet<_> = all.difference(&owned).cloned().collect();
        let before = self.observed()?;
        if !before.is_subset(&all)
            || !remaining.is_subset(&before)
            || (self.cleaning.is_none() && before != all)
        {
            return Err(storage());
        }
        // Validate all configurations before the first destructive command.
        let mut remove = Vec::new();
        for id in directories(root)? {
            if let Some(app) = configured_app(root, id)? {
                if self.slots.get(&name(id)).and_then(|p| p.app.as_ref()) != Some(&app) {
                    return Err(storage());
                }
                if slot.is_none() || id == slot {
                    remove.push((id, app));
                }
            }
        }
        check_cancel(cancelled)?;
        self.cleaning = Some(target);
        self.save(root)?;
        for (id, app) in remove {
            remove_config(root, cli, id, &app, cancelled)?;
        }
        // The official CLI's credential deletion is best effort. Sweep only
        // recorded leftovers, including an interrupted pre-config write.
        let after = self.observed()?;
        if !after.is_subset(&all) || !remaining.is_subset(&after) {
            return Err(storage());
        }
        for item in owned.intersection(&after) {
            check_cancel(cancelled)?;
            native::delete(item)?;
        }
        if self.observed()? != remaining {
            return Err(storage());
        }
        self.native_removed = true;
        self.save(root)
    }

    pub(super) fn finish_cleanup(&mut self, root: &Path) -> Result<()> {
        if !self.native_removed {
            return Err(storage());
        }
        self.native_removed = false;
        let target = self.cleaning.take().ok_or_else(storage)?;
        if target == ALL {
            *self = Self::default();
        } else {
            self.slots.remove(&target).ok_or_else(storage)?;
        }
        self.save(root)
    }
}

// The HKCU value namespace is case insensitive even though base64url is not.
fn collides(a: &str, b: &str) -> bool {
    match (Item::app(a), Item::app(b)) {
        (Item::Registry(left), Item::Registry(right)) => left.eq_ignore_ascii_case(&right),
        _ => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_recovery_rejects_committed_or_aliased_targets() {
        let mut ledger = Ledger::default();
        let id = Uuid::new_v4();
        ledger.slots.insert(
            id.to_string(),
            Slot {
                disposable: true,
                ..Slot::default()
            },
        );
        assert_eq!(ledger.interrupted_slot(&id.to_string()).unwrap(), Some(id));
        assert_eq!(ledger.interrupted_slot(ALL).unwrap(), None);
        assert!(ledger.interrupted_slot("default").is_err());
        assert!(ledger.interrupted_slot("../").is_err());
        ledger.slots.get_mut(&id.to_string()).unwrap().disposable = false;
        assert!(ledger.interrupted_slot(&id.to_string()).is_err());
        ledger.native_removed = true;
        assert!(ledger.ready().is_err());
    }

    #[test]
    fn a_candidate_cannot_claim_or_remove_an_active_application() {
        let mut ledger = Ledger::default();
        ledger.reserve(None, "cli_Active").unwrap();
        let candidate = Uuid::new_v4();
        ledger.slots.insert(
            candidate.to_string(),
            Slot {
                disposable: true,
                ..Slot::default()
            },
        );
        for app in ["cli_Active", "cli_active"] {
            assert_eq!(
                ledger.reserve(Some(candidate), app).unwrap_err().kind,
                "conflict"
            );
        }
        ledger.reserve(Some(candidate), "cli_New").unwrap();
        ledger.pending = Some(name(None));
        let active = Item::app("cli_Active");
        let new = Item::app("cli_New");
        ledger
            .record(BTreeSet::from([active.clone(), Item::unlock()]))
            .unwrap();
        ledger.pending = Some(name(Some(candidate)));
        for invalid in [
            BTreeSet::from([new.clone()]),
            BTreeSet::from([active.clone(), Item::unlock(), Item::app("cli_Foreign")]),
        ] {
            assert!(ledger.record(invalid).is_err());
            assert!(ledger.ready().is_err());
        }
        let all = BTreeSet::from([active.clone(), new.clone(), Item::unlock()]);
        ledger.record(all.clone()).unwrap();
        assert_eq!(ledger.inventory(ALL).unwrap(), all);
        assert_eq!(
            ledger
                .inventory(&ledger.target(Some(candidate)).unwrap())
                .unwrap(),
            BTreeSet::from([new])
        );
        ledger
            .slots
            .get_mut(&candidate.to_string())
            .unwrap()
            .disposable = false;
        assert!(ledger.target(Some(candidate)).is_err());
        assert!(ledger.target(Some(Uuid::new_v4())).is_err());
        ledger.cleaning = Some(ALL.into());
        assert!(ledger.ready().is_err());
    }
}
