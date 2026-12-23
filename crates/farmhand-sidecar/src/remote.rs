// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The Remote Control helper (FR-31, FR-32; FH-11, FH-12): one `claude remote-control` process per
//! (profile with it on, folder of that profile). The set of processes is always the one
//! [`farmhand_core::remote::targets`] names, so nothing runs while no profile has it on and no
//! folder outside a profile's list is ever opened.

use std::collections::BTreeMap;
use std::path::Path;

use farmhand_core::helper::keep_awake;
use farmhand_core::process::ProcessSpec;
use farmhand_core::profiles::ProfileSet;
use farmhand_core::remote::{Target, spec, targets};

use crate::spawn::{Spawned, Spawner};

/// How one target's process is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Running,
    /// It ended on its own (or could not start); the next change of settings tries again.
    Exited,
}

/// Whether a slot holds a process that is still running.
fn alive(slot: &Option<Spawned>) -> bool {
    slot.as_ref().is_some_and(Spawned::alive)
}

/// Ends a process and waits for it.
fn end(process: &Spawned) {
    process.control.kill();
    let _ = process.wait();
}

#[derive(Default)]
pub struct Remote {
    children: BTreeMap<Target, Option<Spawned>>,
}

impl Remote {
    /// Brings the running processes in line with the profiles: stops what is no longer wanted,
    /// starts what is missing or has ended. Returns how many are running.
    pub fn reconcile(
        &mut self,
        spawner: &Spawner,
        claude: &Path,
        profiles: &ProfileSet,
        env: &[(String, String)],
    ) -> usize {
        let wanted = targets(profiles);
        let stale: Vec<Target> = self
            .children
            .keys()
            .filter(|t| !wanted.contains(t))
            .cloned()
            .collect();
        for t in stale {
            if let Some(Some(process)) = self.children.remove(&t) {
                end(&process);
            }
        }
        for t in wanted {
            if self.children.get(&t).is_some_and(alive) {
                continue;
            }
            let Some(profile) = profiles.get(&t.profile_id) else {
                continue;
            };
            let mut process = spec(claude, profile, Path::new(&t.folder));
            process.env.extend(env.iter().cloned());
            self.children.insert(t, spawner.spawn(&process).ok());
        }
        self.children.values().filter(|c| c.is_some()).count()
    }

    /// Every target that should run, with its state.
    pub fn status(&mut self) -> Vec<(Target, State)> {
        self.children
            .iter()
            .map(|(t, c)| {
                (
                    t.clone(),
                    if alive(c) {
                        State::Running
                    } else {
                        State::Exited
                    },
                )
            })
            .collect()
    }

    /// Whether the helper has anything running: it is on only while a profile has Remote Control on.
    pub fn running(&mut self) -> bool {
        self.status().iter().any(|(_, s)| *s == State::Running)
    }

    pub fn shutdown(&mut self) {
        for (_, process) in std::mem::take(&mut self.children) {
            if let Some(process) = process {
                end(&process);
            }
        }
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The keep-awake process (FR-32, FH-12): `caffeinate`, bound to this sidecar, while the helper runs
/// and keep-awake is on. It is never left behind: it stops when either one stops, and when the
/// sidecar goes (`caffeinate -w` ends with the sidecar's pid, and `Drop` kills it first).
#[derive(Default)]
pub struct KeepAwake {
    child: Option<Spawned>,
}

impl KeepAwake {
    /// Brings the process in line with `wanted`. `program` replaces `caffeinate` (tests pass a stub).
    /// Returns whether it is running afterwards. Where [`keep_awake`] builds nothing (not macOS),
    /// nothing is started.
    pub fn reconcile(&mut self, spawner: &Spawner, wanted: bool, program: Option<&Path>) -> bool {
        if !wanted {
            self.stop();
            return false;
        }
        if self.running() {
            return true;
        }
        let Some((tool, args)) = keep_awake(std::process::id()) else {
            return false;
        };
        let program = program.map_or_else(|| Path::new(tool).to_owned(), Path::to_owned);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        self.child = spawner.spawn(&ProcessSpec::new(program, &args)).ok();
        self.running()
    }

    /// Whether the process is still running. A process that ended on its own is not restarted by
    /// a loop; the next reconcile starts it again.
    pub fn running(&mut self) -> bool {
        alive(&self.child)
    }

    fn stop(&mut self) {
        if let Some(process) = self.child.take() {
            end(&process);
        }
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        self.stop();
    }
}
