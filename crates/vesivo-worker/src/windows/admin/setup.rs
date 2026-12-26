//! Elevated, per-machine install transaction. Only an administrator-created
//! NSIS stage can enter here. SCM owns its own reversible registration plan.
//! Keep the previous tree until all services have committed successfully.
use super::{Manager, security};
use crate::windows::denied;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

mod files;
mod registry;
mod shortcut;
use files::exists;
use std::sync::atomic::{AtomicI32, Ordering};

// The elevated helper returns only a fixed phase number. No account, service
// name, filesystem path, command line or OS error is passed to the UI or CI.
static STEP: AtomicI32 = AtomicI32::new(30);
pub(super) fn failure_code() -> i32 {
    STEP.load(Ordering::Relaxed)
}
fn phase(n: i32) {
    STEP.store(n, Ordering::Relaxed);
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Install {
    version: [u16; 3],
    hashes: [String; files::FILES.len()],
}
impl Install {
    fn label(&self) -> String {
        let [a, b, c] = self.version;
        format!("{a}.{b}.{c}")
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    current: Option<Install>,
    change: Option<Change>,
}
#[derive(Serialize, Deserialize)]
enum Change {
    Switching {
        next: Box<Install>,
        had_tree: bool,
        ready: bool,
    },
    Removing,
}

fn rename(from: &Path, to: &Path, replace: bool) -> io::Result<()> {
    let flags = MOVEFILE_WRITE_THROUGH
        | if replace {
            MOVEFILE_REPLACE_EXISTING
        } else {
            0
        };
    // SAFETY: fixed local paths, held as NUL-terminated buffers for the call.
    let from = security::path_wide(from);
    let to = security::path_wide(to);
    for attempt in 0..=20 {
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        // SCM can report STOPPED briefly before Windows releases the image.
        if attempt == 20 || !matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
            return Err(error);
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
    Err(denied())
}
struct Layout {
    root: PathBuf,
    previous: PathBuf,
    state: PathBuf,
}

impl Layout {
    fn new(m: &Manager) -> Self {
        let root = m.root().to_owned();
        Self {
            previous: root.with_file_name("Vesivo.Previous"),
            root,
            state: m.setup_dir().join("installation.json"),
        }
    }
    fn read(&self) -> io::Result<Journal> {
        if !exists(&self.state)? {
            return Ok(Journal::default());
        }
        security::check_admin(&self.state, false)?;
        if self.state.metadata()?.len() > 8192 {
            return Err(denied());
        }
        Ok(serde_json::from_slice(&fs::read(&self.state)?)?)
    }

    fn write(&self, journal: &Journal) -> io::Result<()> {
        let path = self.state.with_extension("writing");
        if exists(&path)? {
            security::check_admin(&path, false)?;
            fs::remove_file(&path)?;
        }
        let mut f = File::create_new(&path)?;
        f.write_all(&serde_json::to_vec(journal)?)?;
        f.sync_all()?;
        drop(f);
        security::check_admin(&path, false)?;
        rename(&path, &self.state, true)
    }

    fn integrate(&self, install: Option<&Install>) -> io::Result<()> {
        phase(46);
        shortcut::update(&self.root, install.is_some())?;
        phase(47);
        registry::update(&self.root, install.map(Install::label).as_deref())
    }

    fn finish(&self, j: &mut Journal, next: Install) -> io::Result<()> {
        phase(51);
        files::remove(&self.previous)?;
        j.current = Some(next);
        j.change = None;
        self.write(j)
    }

    fn remove(&self, m: &mut Manager, j: &mut Journal) -> io::Result<()> {
        if exists(&self.previous)? || j.current.is_none() {
            return Err(denied());
        }
        phase(53);
        let hold = files::hold(&self.root)?;
        j.change = Some(Change::Removing);
        self.write(j)?;
        registry::preflight(&self.root, true)?;
        shortcut::preflight(&self.root, true)?;
        phase(54);
        m.unregister()?;
        self.integrate(None)?;
        phase(55);
        drop(hold);
        files::remove(&self.root)?;
        *j = Journal::default();
        self.write(j)
    }

    fn recover(&self, m: &mut Manager, j: &mut Journal) -> io::Result<()> {
        match j.change.as_mut() {
            None => {
                if m.pending() || exists(&self.previous)? {
                    return Err(denied());
                }
                Ok(())
            }
            Some(Change::Removing) => self.remove(m, j),
            Some(Change::Switching {
                next,
                had_tree,
                ready,
            }) => {
                if *ready && !m.pending() {
                    let next = next.as_ref().clone();
                    // The SCM commit won. Do not revive a superseded user set
                    // even if a file disappeared before journal retirement.
                    if !files::intact(&self.root, &next)? {
                        m.disable_for_repair()?;
                    }
                    return self.finish(j, next);
                }
                let had_tree = *had_tree;
                if m.pending() {
                    // Persist the rollback decision before retiring the
                    // provisional registration. A retry cannot commit it.
                    *ready = false;
                    self.write(j)?;
                    m.quiesce()?;
                    let previous = exists(&self.previous)?;
                    if previous && !had_tree {
                        return Err(denied());
                    }
                    if previous || !had_tree {
                        drop(files::hold(&self.root)?);
                        files::remove(&self.root)?;
                        if previous {
                            rename(&self.previous, &self.root, false)?;
                        }
                    }
                    let original = j.current.as_ref().filter(|_| had_tree);
                    let verified = original
                        .map(|old| files::intact(&self.root, old))
                        .transpose()?
                        .unwrap_or(false);
                    if verified {
                        self.integrate(original)?;
                    } else {
                        // A damaged predecessor must stay offline. Keep its
                        // uninstall registration but do not offer to launch it.
                        phase(46);
                        shortcut::update(&self.root, false)?;
                        phase(47);
                        registry::update(&self.root, original.map(Install::label).as_deref())?;
                    }
                    m.rollback(verified)?;
                }
                if exists(&self.previous)? {
                    return Err(denied());
                }
                j.change = None;
                self.write(j)
            }
        }
    }

    fn apply(&self, m: &mut Manager, j: &mut Journal, owner: &str) -> io::Result<()> {
        phase(32);
        let next = files::staged(m.stage())?;
        let had_tree = exists(&self.root)?;
        phase(33);
        if (j.current.is_none() && had_tree)
            || j.current
                .as_ref()
                .is_some_and(|old| old.version > next.version)
        {
            return Err(denied());
        }
        phase(34);
        registry::preflight(&self.root, j.current.is_some())?;
        phase(35);
        shortcut::preflight(&self.root, j.current.is_some())?;
        phase(36);
        let old = files::hold(&self.root)?;
        let payload = m.stage().join("app");
        phase(37);
        let new = files::hold(&payload)?.ok_or_else(denied)?;
        phase(38);
        j.change = Some(Change::Switching {
            next: Box::new(next.clone()),
            had_tree,
            ready: false,
        });
        self.write(j)?;
        let result = (|| {
            phase(39);
            m.quiesce()?;
            phase(40);
            if had_tree {
                rename(&self.root, &self.previous, false)?;
            }
            phase(41);
            rename(&payload, &self.root, false)?;
            self.integrate(Some(&next))?;
            phase(48);
            m.activate(owner)?;
            phase(49);
            j.change = Some(Change::Switching {
                next: Box::new(next.clone()),
                had_tree,
                ready: true,
            });
            self.write(j)?;
            phase(50);
            m.commit()
        })();
        drop(new);
        drop(old);
        if let Err(error) = result {
            let failed = failure_code();
            phase(52);
            self.recover(m, j)?;
            phase(failed);
            return Err(error);
        }
        self.finish(j, next)
    }
}

pub(super) fn run(m: &mut Manager, owner: Option<&str>) -> io::Result<()> {
    let layout = Layout::new(m);
    let mut journal = layout.read()?;
    phase(31);
    layout.recover(m, &mut journal)?;
    match owner {
        Some(owner) => layout.apply(m, &mut journal, owner),
        None if journal.current.is_some() => layout.remove(m, &mut journal),
        None => Ok(()),
    }
}
