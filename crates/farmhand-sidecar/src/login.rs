// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! "Sign in again" (FR-37, FH-19): runs Claude Code's own `claude auth login` with the profile's
//! config folder, so the normal sign-in opens in the browser. Farmhand starts the command and
//! waits for it; it never sees a password, a code or a token, and the command's output is
//! discarded.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use farmhand_core::process::ProcessSpec;
use farmhand_core::profiles::ConfigDir;

use crate::spawn::{Spawned, Spawner};

#[derive(Default)]
pub struct Logins {
    children: HashMap<String, Spawned>,
}

/// How a login ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Still waiting for the user in the browser.
    Running,
    Success,
    Failed,
}

impl Logins {
    /// Starts the login for a profile. `Ok(false)` when one is already running for it: a second
    /// click must not open a second browser tab.
    pub fn start(
        &mut self,
        spawner: &Spawner,
        profile_id: &str,
        claude: &Path,
        config: &ConfigDir,
        env: &[(String, String)],
    ) -> io::Result<bool> {
        if self.state(profile_id) == Some(Ended::Running) {
            return Ok(false);
        }
        let mut process = ProcessSpec::new(claude, &["auth", "login"]).with_config_dir(config);
        process.env.extend(env.iter().cloned());
        self.children
            .insert(profile_id.to_owned(), spawner.spawn(&process)?);
        Ok(true)
    }

    /// How the profile's login is doing; `None` when none was started.
    pub fn state(&mut self, profile_id: &str) -> Option<Ended> {
        let child = self.children.get(profile_id)?;
        Some(match child.control.try_wait() {
            None => Ended::Running,
            Some(Some(0)) => Ended::Success,
            Some(_) => Ended::Failed,
        })
    }

    /// Stops a login (it timed out, or the profile was removed) and forgets it.
    pub fn stop(&mut self, profile_id: &str) {
        if let Some(child) = self.children.remove(profile_id) {
            child.control.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Logins {
    fn drop(&mut self) {
        for (_, child) in self.children.drain() {
            child.control.kill();
            let _ = child.wait();
        }
    }
}
