// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Remote Control per profile (FR-31, FR-32; FH-11, FH-12).
//!
//! `claude remote-control` serves the folder it is started in, with the sign-in of the profile's
//! `CLAUDE_CONFIG_DIR`. So "opens only in that profile's folders" is built into how it is started:
//! one process per (profile with Remote Control on, folder of that profile), with that folder as its
//! working directory. No process is ever started for a folder that is in no profile's list, nor for a
//! profile that has Remote Control off.

use std::path::Path;
use std::process::Command;

use crate::process::ProcessSpec;
use crate::profiles::{Profile, ProfileSet};

/// One Remote Control process to run: a profile and one of its folders.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Target {
    pub profile_id: String,
    pub folder: String,
}

/// What should be running: every folder of every profile that has Remote Control on and whose
/// folder exists. Empty when no profile has it on, which is when the helper does not run (FH-12).
pub fn targets(profiles: &ProfileSet) -> Vec<Target> {
    let mut all: Vec<Target> = profiles
        .profiles()
        .iter()
        .filter(|p| p.remote)
        .flat_map(|p| {
            p.folders
                .iter()
                .filter(|f| Path::new(f).is_dir())
                .map(|f| Target {
                    profile_id: p.id.clone(),
                    folder: f.clone(),
                })
        })
        .collect();
    all.sort();
    all
}

/// The command for one target. Only `--spawn same-dir` and a name are passed: nothing that lets
/// cloud sessions run unattended (`--allow-unattended-tool-calls`) and no permission mode, so the
/// profile's own Claude Code settings decide what a remote session may do.
pub fn spec(claude: &Path, profile: &Profile, folder: &Path) -> ProcessSpec {
    let name = format!("{} · {}", profile.name, last_part(folder));
    let mut spec = ProcessSpec::new(
        claude,
        &["remote-control", "--spawn", "same-dir", "--name", &name],
    )
    .with_config_dir(&profile.config_dir());
    spec.cwd = Some(folder.to_owned());
    spec
}

/// [`spec`] as a process to start directly.
pub fn command(claude: &Path, profile: &Profile, folder: &Path) -> Command {
    spec(claude, profile, folder).to_command()
}

fn last_part(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn set(on_work: bool, dir_a: &Path, dir_b: &Path) -> ProfileSet {
        let json = serde_json::json!({"version": 1, "next_id": 3, "profiles": [
            {"id": "p1", "name": "Personal", "icon": "", "folder": null,
             "folders": [dir_a.display().to_string()], "remote": false},
            {"id": "p2", "name": "Work", "icon": "", "folder": "/cfg/work",
             "folders": [dir_b.display().to_string(), "/no/such/folder"], "remote": on_work}
        ]});
        ProfileSet::from_json(&json)
    }

    fn dirs() -> (PathBuf, PathBuf) {
        let base = std::env::temp_dir().join(format!("farmhand-remote-{}", std::process::id()));
        let (a, b) = (base.join("personal"), base.join("work"));
        std::fs::create_dir_all(&a).expect("a");
        std::fs::create_dir_all(&b).expect("b");
        (a, b)
    }

    #[test]
    fn fr_31_remote_control_is_off_by_default_so_nothing_is_started() {
        let (a, b) = dirs();
        assert!(targets(&set(false, &a, &b)).is_empty());
        assert!(!ProfileSet::new().profiles().iter().any(|p| p.remote));
    }

    #[test]
    fn fr_31_only_the_folders_of_a_profile_with_remote_control_on_are_opened() {
        let (a, b) = dirs();
        let t = targets(&set(true, &a, &b));
        assert_eq!(
            t,
            vec![Target {
                profile_id: "p2".into(),
                folder: b.display().to_string()
            }],
            "the Work folder only: not the Personal folder, not a folder that is gone"
        );
    }

    #[test]
    fn fr_31_the_command_runs_in_the_folder_with_the_profiles_config_and_no_unattended_flags() {
        let (a, b) = dirs();
        let ps = set(true, &a, &b);
        let work = ps.get("p2").expect("work");
        let cmd = command(Path::new("claude"), work, &b);
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args[..3], ["remote-control", "--spawn", "same-dir"]);
        assert!(args[4].starts_with("Work"), "{args:?}");
        assert!(
            !args
                .iter()
                .any(|a| a.contains("unattended") || a.contains("bypass")),
            "{args:?}"
        );
        assert_eq!(cmd.get_current_dir(), Some(b.as_path()));
        let env: Vec<_> = cmd.get_envs().collect();
        assert!(
            env.iter()
                .any(|(k, v)| *k == "CLAUDE_CONFIG_DIR" && v.is_some_and(|v| v == "/cfg/work"))
        );
    }

    #[test]
    fn fr_31_the_setting_is_saved_and_a_default_profile_reads_back_off() {
        let (a, b) = dirs();
        let mut ps = set(false, &a, &b);
        ps.set_remote("p2", true).expect("set");
        let back = ProfileSet::from_json(&ps.to_json());
        assert!(back.get("p2").expect("p2").remote);
        assert!(!back.get("p1").expect("p1").remote);
        assert!(ps.set_remote("nope", true).is_err());
    }

    #[test]
    fn fr_32_keep_awake_is_off_by_default_and_saved_with_the_remote_settings() {
        let (a, b) = dirs();
        assert!(!ProfileSet::new().keep_awake());
        let mut ps = set(true, &a, &b);
        ps.set_keep_awake(true);
        let back = ProfileSet::from_json(&ps.to_json());
        assert!(back.keep_awake(), "kept across a restart");
        assert!(
            back.get("p2").expect("p2").remote,
            "the Remote Control setting is kept too"
        );
        // A file from before the setting existed reads as off.
        let mut old = ps.to_json();
        old.as_object_mut().expect("object").remove("keepAwake");
        assert!(!ProfileSet::from_json(&old).keep_awake());
    }
}
