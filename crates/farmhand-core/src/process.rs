// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! What a program to start looks like, as data (#66). The sidecar starts programs through Croft's
//! process API, which takes a name, arguments, a folder and a few variables, never a
//! `std::process::Command`; tests start them directly. Both are built from the same
//! [`ProcessSpec`], so what Farmhand asks for is decided in one place and checked without a process.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::profiles::ConfigDir;

/// One program to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    /// The program: a bare name (`claude`) or, for a direct start, a path.
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The folder it starts in; `None` is the starting process's own.
    pub cwd: Option<PathBuf>,
    /// Variables to set. Farmhand never puts a credential here: `CLAUDE_CONFIG_DIR`, a profile's
    /// own settings, and (tests) what points the fake `claude`.
    pub env: Vec<(String, String)>,
    /// Variables a direct start must not inherit. Croft's own start has a cleaned environment, so
    /// a variable that is not set is already gone there.
    pub env_remove: Vec<String>,
    /// Whether the caller reads and writes the program's input and output. `false`: the program
    /// gets no input and its output is dropped.
    pub piped: bool,
}

impl ProcessSpec {
    pub fn new(program: impl Into<PathBuf>, args: &[&str]) -> ProcessSpec {
        ProcessSpec {
            program: program.into(),
            args: args.iter().map(|a| (*a).to_owned()).collect(),
            cwd: None,
            env: Vec::new(),
            env_remove: Vec::new(),
            piped: false,
        }
    }

    /// Sets or removes `CLAUDE_CONFIG_DIR`, exactly as the profile says.
    #[must_use]
    pub fn with_config_dir(mut self, config: &ConfigDir) -> ProcessSpec {
        match config {
            ConfigDir::Unset => self.env_remove.push("CLAUDE_CONFIG_DIR".to_owned()),
            ConfigDir::Set(dir) => self.env.push(("CLAUDE_CONFIG_DIR".to_owned(), dir.clone())),
        }
        self
    }

    /// The same program as a `Command`, for a direct start.
    pub fn to_command(&self) -> Command {
        let mut cmd = Command::new(&self.program);
        cmd.args(&self.args);
        if let Some(dir) = &self.cwd {
            cmd.current_dir(dir);
        }
        for key in &self.env_remove {
            cmd.env_remove(key);
        }
        cmd.envs(self.env.iter().map(|(k, v)| (k, v)));
        if self.piped {
            cmd.stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        } else {
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        }
        cmd
    }

    /// The name Croft's process API wants: the last part of the program, without a folder.
    pub fn bare_name(&self) -> String {
        Path::new(&self.program)
            .file_stem()
            .unwrap_or(self.program.as_os_str())
            .to_string_lossy()
            .into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m4_66_a_default_profile_removes_the_variable_and_a_custom_one_sets_it() {
        let default = ProcessSpec::new("claude", &[]).with_config_dir(&ConfigDir::Unset);
        assert_eq!(default.env_remove, ["CLAUDE_CONFIG_DIR"]);
        assert!(default.env.is_empty());
        let custom =
            ProcessSpec::new("claude", &[]).with_config_dir(&ConfigDir::Set("/x/y/".into()));
        assert_eq!(
            custom.env,
            [("CLAUDE_CONFIG_DIR".to_owned(), "/x/y/".to_owned())]
        );
        assert!(custom.env_remove.is_empty());
    }

    #[test]
    fn m4_66_a_command_gets_the_folder_the_variables_and_the_pipes() {
        let mut spec =
            ProcessSpec::new("claude", &["--version"]).with_config_dir(&ConfigDir::Unset);
        spec.cwd = Some(PathBuf::from("/work"));
        spec.piped = true;
        let cmd = spec.to_command();
        assert_eq!(cmd.get_current_dir(), Some(Path::new("/work")));
        assert_eq!(
            cmd.get_envs()
                .find(|(k, _)| *k == "CLAUDE_CONFIG_DIR")
                .map(|(_, v)| v),
            Some(None),
            "removed, not inherited"
        );
    }

    #[test]
    fn m4_66_croft_takes_a_bare_name_even_when_farmhand_found_a_path() {
        assert_eq!(
            ProcessSpec::new("/opt/bin/claude", &[]).bare_name(),
            "claude"
        );
        assert_eq!(
            ProcessSpec::new("caffeinate", &[]).bare_name(),
            "caffeinate"
        );
    }
}
