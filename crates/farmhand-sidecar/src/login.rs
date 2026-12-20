// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! "Sign in again" (FR-37, FH-19): runs Claude Code's own `claude auth login` with the profile's
//! config folder, so the normal sign-in opens in the browser. Farmhand starts the command and
//! waits for it; it never sees a password, a code or a token, and the command's output is
//! discarded.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use farmhand_core::profiles::{ConfigDir, apply_config_dir};

#[derive(Default)]
pub struct Logins {
    children: HashMap<String, Child>,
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
        profile_id: &str,
        claude: &Path,
        config: &ConfigDir,
        env: &[(String, String)],
    ) -> io::Result<bool> {
        if self.state(profile_id) == Some(Ended::Running) {
            return Ok(false);
        }
        let mut cmd = Command::new(claude);
        cmd.args(["auth", "login"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        apply_config_dir(&mut cmd, config);
        for (k, v) in env {
            cmd.env(k, v);
        }
        self.children.insert(profile_id.to_owned(), cmd.spawn()?);
        Ok(true)
    }

    /// How the profile's login is doing; `None` when none was started.
    pub fn state(&mut self, profile_id: &str) -> Option<Ended> {
        let child = self.children.get_mut(profile_id)?;
        Some(match child.try_wait() {
            Ok(None) => Ended::Running,
            Ok(Some(status)) if status.success() => Ended::Success,
            _ => Ended::Failed,
        })
    }

    /// Stops a login (it timed out, or the profile was removed) and forgets it.
    pub fn stop(&mut self, profile_id: &str) {
        if let Some(mut child) = self.children.remove(profile_id) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Logins {
    fn drop(&mut self) {
        for (_, mut child) in self.children.drain() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
