// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Profiles (FR-19 to FR-22, FR-30; FH-4, FH-10): one Claude account, its Claude Code config
//! folder and its own list of project folders. Farmhand never holds a credential: sign-in stays in
//! Claude Code, and this module only asks `claude auth status` and remembers the answer in memory.
//!
//! Two facts from the M0-4 spike shape it (`plans/spikes/M0-4-6-findings.md`):
//! - the login is keyed by the **exact** `CLAUDE_CONFIG_DIR` text, so a folder string is stored and
//!   passed byte for byte and the default profile leaves the variable **unset**;
//! - `auth status` can say `loggedIn: true` for a login that no longer works, so its answer is
//!   advisory and a failed real chat overrides it ([`StatusCache::mark_signed_out`]).

use std::collections::BTreeMap;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::process::ProcessSpec;

/// How long a sign-in status is trusted before it is asked for again (Architecture › Profiles).
pub const STATUS_TTL_SECS: u64 = 10 * 60;

/// What a chat process gets for `CLAUDE_CONFIG_DIR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigDir {
    /// The default profile: the variable is removed from the environment.
    Unset,
    /// A custom profile: exactly this text.
    Set(String),
}

/// One profile. `folder: None` is the default `~/.claude`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub icon: String,
    /// The config folder as the user typed it. Never normalised: no trailing slash trimming, no
    /// `~` expansion, no symlink resolution, because the keychain entry depends on the exact text.
    pub folder: Option<String>,
    /// This profile's own project folders (FH-10); only these are reachable by its chats.
    pub folders: Vec<String>,
    /// Remote Control for this profile (FH-11): off unless the user turned it on.
    pub remote: bool,
    /// A Mac notification when a chat of this profile waits for the user (FH-18): on unless turned off.
    pub notify: bool,
    /// This profile's chats that wait count in the dock badge (FH-18): on unless turned off.
    pub badge: bool,
}

impl Profile {
    /// The `CLAUDE_CONFIG_DIR` setting for processes of this profile.
    pub fn config_dir(&self) -> ConfigDir {
        match &self.folder {
            Some(f) => ConfigDir::Set(f.clone()),
            None => ConfigDir::Unset,
        }
    }
}

/// Why a profile change was refused. Codes follow `farmhand-profile-<what>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileError {
    NameEmpty,
    NameTaken(String),
    /// The config folder does not exist or is not a folder.
    FolderMissing(String),
    /// Another profile already uses this folder (same text, or the same folder under another spelling).
    FolderShared {
        folder: String,
        profile: String,
    },
    NotFound(String),
    /// A project folder is already in another profile's list.
    ProjectFolderTaken {
        folder: String,
        profile: String,
    },
}

impl ProfileError {
    pub fn code(&self) -> &'static str {
        match self {
            ProfileError::NameEmpty => "farmhand-profile-name-empty",
            ProfileError::NameTaken(_) => "farmhand-profile-name-taken",
            ProfileError::FolderMissing(_) => "farmhand-profile-folder-missing",
            ProfileError::FolderShared { .. } => "farmhand-profile-folder-shared",
            ProfileError::NotFound(_) => "farmhand-profile-find-notFound",
            ProfileError::ProjectFolderTaken { .. } => "farmhand-profile-project-taken",
        }
    }
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::NameEmpty => write!(f, "a profile needs a name"),
            ProfileError::NameTaken(n) => write!(f, "a profile named {n:?} already exists"),
            ProfileError::FolderMissing(p) => write!(f, "{p} is not a folder"),
            ProfileError::FolderShared { folder, profile } => {
                write!(f, "{folder} is already used by {profile}")
            }
            ProfileError::NotFound(id) => write!(f, "no profile {id}"),
            ProfileError::ProjectFolderTaken { folder, profile } => {
                write!(f, "{folder} already belongs to {profile}")
            }
        }
    }
}

impl std::error::Error for ProfileError {}

/// All profiles, which one is shown, and the default per field.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ProfileSet {
    profiles: Vec<Profile>,
    current: Option<String>,
    /// Field id → profile id (FR-21).
    defaults: BTreeMap<String, String>,
    next_id: u32,
    /// Keep the Mac awake while the background helper runs (FR-32). Off by default; saved with the
    /// other remote settings, never in a profile folder.
    keep_awake: bool,
    tend: TendSettings,
}

/// What Farmhand does about Tend (FR-23). Saved with the other settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TendSettings {
    /// Tell Claude Code to use Tend's tools for builds, runs and logs.
    pub run_in_tend: bool,
    /// Publish the other shell commands, once finished, for Tend to show. Off until the user turns
    /// it on: a command's output can hold secrets, and any sprout may listen.
    pub mirror: bool,
}

impl Default for TendSettings {
    fn default() -> TendSettings {
        TendSettings {
            run_in_tend: true,
            mirror: false,
        }
    }
}

impl ProfileSet {
    pub fn new() -> ProfileSet {
        ProfileSet::default()
    }

    pub fn profiles(&self) -> &[Profile] {
        &self.profiles
    }

    pub fn get(&self, id: &str) -> Option<&Profile> {
        self.profiles.iter().find(|p| p.id == id)
    }

    /// The profile being shown. All profiles stay active; this only chooses what is displayed (FH-10).
    pub fn current(&self) -> Option<&Profile> {
        self.current.as_deref().and_then(|id| self.get(id))
    }

    /// Adds a profile. `folder: None` is the default Claude Code folder, which at most one profile may use.
    pub fn add(
        &mut self,
        name: &str,
        icon: &str,
        folder: Option<&str>,
    ) -> Result<&Profile, ProfileError> {
        let name = self.check_name(name, None)?;
        if let Some(f) = folder
            && !Path::new(f).is_dir()
        {
            return Err(ProfileError::FolderMissing(f.to_owned()));
        }
        if let Some(other) = self.profile_using(folder, None) {
            return Err(ProfileError::FolderShared {
                folder: folder.unwrap_or("the default folder").to_owned(),
                profile: other.name.clone(),
            });
        }
        self.next_id += 1;
        let profile = Profile {
            id: format!("p{}", self.next_id),
            name,
            icon: icon.to_owned(),
            folder: folder.map(str::to_owned),
            folders: Vec::new(),
            remote: false,
            notify: true,
            badge: true,
        };
        self.current.get_or_insert_with(|| profile.id.clone());
        self.profiles.push(profile);
        Ok(&self.profiles[self.profiles.len() - 1])
    }

    /// Renames or re-icons a profile. The config folder cannot change: it is the sign-in's identity.
    pub fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        icon: Option<&str>,
    ) -> Result<&Profile, ProfileError> {
        let new_name = name.map(|n| self.check_name(n, Some(id))).transpose()?;
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        if let Some(n) = new_name {
            profile.name = n;
        }
        if let Some(i) = icon {
            profile.icon = i.to_owned();
        }
        Ok(profile)
    }

    /// Removes a profile from Farmhand. Its config folder and sessions are never touched.
    pub fn remove(&mut self, id: &str) -> Result<(), ProfileError> {
        let at = self
            .profiles
            .iter()
            .position(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        self.profiles.remove(at);
        self.defaults.retain(|_, p| p != id);
        if self.current.as_deref() == Some(id) {
            self.current = self.profiles.first().map(|p| p.id.clone());
        }
        Ok(())
    }

    /// Chooses the profile to show. Running chats keep their own profile (FR-20).
    pub fn switch(&mut self, id: &str) -> Result<&Profile, ProfileError> {
        let profile = self
            .get(id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?
            .id
            .clone();
        self.current = Some(profile);
        self.current()
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))
    }

    /// Sets the profile new chats of a field start with (FR-21).
    pub fn set_default(&mut self, field: &str, id: &str) -> Result<(), ProfileError> {
        self.get(id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        self.defaults.insert(field.to_owned(), id.to_owned());
        Ok(())
    }

    /// The default profile of a field; falls back to the first profile.
    pub fn default_for(&self, field: &str) -> Option<&Profile> {
        self.defaults
            .get(field)
            .and_then(|id| self.get(id))
            .or_else(|| self.profiles.first())
    }

    /// Adds a project folder to a profile's list (FH-10); a folder belongs to one profile only.
    pub fn add_folder(&mut self, id: &str, folder: &str) -> Result<(), ProfileError> {
        if let Some(owner) = self.profile_for_folder(folder).filter(|p| p.id != id) {
            return Err(ProfileError::ProjectFolderTaken {
                folder: folder.to_owned(),
                profile: owner.name.clone(),
            });
        }
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        if !profile.folders.iter().any(|f| f == folder) {
            profile.folders.push(folder.to_owned());
        }
        Ok(())
    }

    /// Whether keep-awake is wanted for the background helper (FR-32; optional).
    pub fn keep_awake(&self) -> bool {
        self.keep_awake
    }

    pub fn tend(&self) -> TendSettings {
        self.tend
    }

    pub fn set_tend(&mut self, tend: TendSettings) {
        self.tend = tend;
    }

    pub fn set_keep_awake(&mut self, on: bool) {
        self.keep_awake = on;
    }

    /// Turns Remote Control on or off for one profile (FH-11).
    pub fn set_remote(&mut self, id: &str, on: bool) -> Result<(), ProfileError> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        profile.remote = on;
        Ok(())
    }

    /// Sets the waiting alerts of one profile (FH-18); a `None` keeps what it was.
    pub fn set_alerts(
        &mut self,
        id: &str,
        notify: Option<bool>,
        badge: Option<bool>,
    ) -> Result<(), ProfileError> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        if let Some(n) = notify {
            profile.notify = n;
        }
        if let Some(b) = badge {
            profile.badge = b;
        }
        Ok(())
    }

    pub fn remove_folder(&mut self, id: &str, folder: &str) -> Result<(), ProfileError> {
        let profile = self
            .profiles
            .iter_mut()
            .find(|p| p.id == id)
            .ok_or_else(|| ProfileError::NotFound(id.to_owned()))?;
        profile.folders.retain(|f| f != folder);
        Ok(())
    }

    /// The profile whose list holds `folder` or a parent of it.
    pub fn profile_for_folder(&self, folder: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|p| p.folders.iter().any(|f| Path::new(folder).starts_with(f)))
    }

    fn check_name(&self, name: &str, except: Option<&str>) -> Result<String, ProfileError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(ProfileError::NameEmpty);
        }
        let taken = self
            .profiles
            .iter()
            .any(|p| Some(p.id.as_str()) != except && p.name.to_lowercase() == name.to_lowercase());
        if taken {
            Err(ProfileError::NameTaken(name.to_owned()))
        } else {
            Ok(name.to_owned())
        }
    }

    /// Another profile using the same config folder: the same text, or the same real folder.
    fn profile_using(&self, folder: Option<&str>, except: Option<&str>) -> Option<&Profile> {
        let real = |f: &str| std::fs::canonicalize(f).ok();
        self.profiles
            .iter()
            .filter(|p| Some(p.id.as_str()) != except)
            .find(|p| match (&p.folder, folder) {
                (None, None) => true,
                (Some(a), Some(b)) => {
                    a == b || matches!((real(a), real(b)), (Some(x), Some(y)) if x == y)
                }
                _ => false,
            })
    }

    /// The settings form: profiles, the shown one, defaults. Holds no credential and no account.
    pub fn to_json(&self) -> Value {
        json!({
            "version": 1,
            "next_id": self.next_id,
            "current": self.current,
            "defaults": self.defaults,
            "keepAwake": self.keep_awake,
            "runInTend": self.tend.run_in_tend,
            "mirrorToTend": self.tend.mirror,
            "profiles": self.profiles.iter().map(|p| json!({
                "id": p.id, "name": p.name, "icon": p.icon, "folder": p.folder, "folders": p.folders,
                "remote": p.remote, "notify": p.notify, "badge": p.badge,
            })).collect::<Vec<_>>(),
        })
    }

    /// Reads [`to_json`](Self::to_json) back. Entries that do not parse are dropped, not fatal.
    pub fn from_json(v: &Value) -> ProfileSet {
        let profiles: Vec<Profile> = v["profiles"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        Some(Profile {
                            id: p["id"].as_str()?.to_owned(),
                            name: p["name"].as_str()?.to_owned(),
                            icon: p["icon"].as_str().unwrap_or("").to_owned(),
                            folder: p["folder"].as_str().map(str::to_owned),
                            folders: p["folders"]
                                .as_array()
                                .map(|f| {
                                    f.iter()
                                        .filter_map(|x| x.as_str().map(str::to_owned))
                                        .collect()
                                })
                                .unwrap_or_default(),
                            remote: p["remote"].as_bool().unwrap_or(false),
                            // Old settings files have neither: both alerts default to on.
                            notify: p["notify"].as_bool().unwrap_or(true),
                            badge: p["badge"].as_bool().unwrap_or(true),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let defaults = v["defaults"]
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.to_owned())))
                    .filter(|(_, id)| profiles.iter().any(|p| &p.id == id))
                    .collect()
            })
            .unwrap_or_default();
        let current = v["current"]
            .as_str()
            .filter(|id| profiles.iter().any(|p| p.id == *id))
            .map(str::to_owned)
            .or_else(|| profiles.first().map(|p| p.id.clone()));
        ProfileSet {
            next_id: v["next_id"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(profiles.len() as u32),
            profiles,
            current,
            defaults,
            keep_awake: v["keepAwake"].as_bool().unwrap_or(false),
            tend: TendSettings {
                run_in_tend: v["runInTend"].as_bool().unwrap_or(true),
                mirror: v["mirrorToTend"].as_bool().unwrap_or(false),
            },
        }
    }
}

/// A profile's sign-in state (FR-22).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    /// `loggedIn` with a known expiry.
    SignedIn {
        account: Option<String>,
    },
    /// `loggedIn` but no expiry given: it may not work (M0-4). The first chat decides.
    Unverified {
        account: Option<String>,
    },
    SignedOut,
}

/// What `farmhand.profiles.status` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    pub sign_in: SignIn,
    /// Seconds since the epoch when it was asked.
    pub checked_at: u64,
}

/// Reads the output of `claude auth status`. Only the sign-in flag, the expiry and the account's
/// email are kept, in memory only; everything else (organisation, plan) is dropped.
pub fn parse_auth_status(output: &str, checked_at: u64) -> Option<Status> {
    let v: Value = serde_json::from_str(output).ok()?;
    let logged_in = v["loggedIn"].as_bool()?;
    let account = v["email"].as_str().map(str::to_owned);
    let sign_in = match (logged_in, v["loginExpiresAt"].as_str()) {
        (false, _) => SignIn::SignedOut,
        (true, Some(_)) => SignIn::SignedIn { account },
        (true, None) => SignIn::Unverified { account },
    };
    Some(Status {
        sign_in,
        checked_at,
    })
}

/// Remembers each profile's status for [`STATUS_TTL_SECS`] and lets a failed chat override it.
#[derive(Debug, Default)]
pub struct StatusCache {
    entries: BTreeMap<String, Status>,
}

impl StatusCache {
    /// The status of `profile`: the cached one while it is fresh, else `ask` (which runs
    /// `claude auth status` with the profile's [`ConfigDir`]). An unreadable answer is not cached.
    pub fn get(
        &mut self,
        profile: &Profile,
        now: u64,
        ask: impl FnOnce(&ConfigDir) -> io::Result<String>,
    ) -> Option<Status> {
        if let Some(s) = self
            .entries
            .get(&profile.id)
            .filter(|s| now.saturating_sub(s.checked_at) < STATUS_TTL_SECS)
        {
            return Some(s.clone());
        }
        let status = ask(&profile.config_dir())
            .ok()
            .and_then(|out| parse_auth_status(&out, now))?;
        self.entries.insert(profile.id.clone(), status.clone());
        Some(status)
    }

    /// The remembered status, fresh or not, without asking anyone.
    pub fn peek(&self, profile_id: &str) -> Option<&Status> {
        self.entries.get(profile_id)
    }

    /// A real chat failed to authenticate: that outranks `auth status` (M0-4).
    pub fn mark_signed_out(&mut self, profile_id: &str, now: u64) {
        self.entries.insert(
            profile_id.to_owned(),
            Status {
                sign_in: SignIn::SignedOut,
                checked_at: now,
            },
        );
    }

    /// Forgets a profile's status (after the user signed in again, or removed it).
    pub fn forget(&mut self, profile_id: &str) {
        self.entries.remove(profile_id);
    }
}

/// Runs `<claude> auth status --json` for a profile with the right `CLAUDE_CONFIG_DIR`.
pub fn run_auth_status(claude: &Path, config: &ConfigDir) -> io::Result<String> {
    let out = auth_status_spec(claude, config).to_command().output()?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// `<claude> auth status --json` for a profile, as data (#66).
pub fn auth_status_spec(claude: &Path, config: &ConfigDir) -> ProcessSpec {
    let mut spec = ProcessSpec::new(claude, &["auth", "status", "--json"]).with_config_dir(config);
    spec.piped = true;
    spec
}

/// Sets or removes `CLAUDE_CONFIG_DIR` on a command, exactly as the profile says.
pub fn apply_config_dir(cmd: &mut std::process::Command, config: &ConfigDir) {
    match config {
        ConfigDir::Unset => cmd.env_remove("CLAUDE_CONFIG_DIR"),
        ConfigDir::Set(s) => cmd.env("CLAUDE_CONFIG_DIR", s),
    };
}

/// The profile's session store folder: `<config>/projects`, with `~/.claude` for the default.
pub fn store_folder(profile: &Profile, home: &Path) -> PathBuf {
    match &profile.folder {
        Some(f) => PathBuf::from(f),
        None => home.join(".claude"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh empty folder under the system temp dir, removed on drop.
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "farmhand-profiles-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&p).expect("create temp dir");
            Dir(p)
        }
        fn s(&self) -> &str {
            self.0.to_str().expect("utf-8 temp path")
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn set_with_two(work: &Dir) -> ProfileSet {
        let mut s = ProfileSet::new();
        s.add("Personal", "home", None).unwrap();
        s.add("Work", "briefcase", Some(work.s())).unwrap();
        s
    }

    #[test]
    fn fr_35_alerts_are_on_by_default_per_profile_and_survive_a_save() {
        let mut set = ProfileSet::default();
        let a = set.add("Personal", "", None).expect("add").id.clone();
        let folder = std::env::temp_dir().display().to_string();
        let b = set
            .add("Work", "", Some(folder.as_str()))
            .expect("add")
            .id
            .clone();
        assert!(set.get(&a).is_some_and(|p| p.notify && p.badge));
        set.set_alerts(&b, Some(false), None).expect("alerts");
        let again = ProfileSet::from_json(&set.to_json());
        assert!(again.get(&a).is_some_and(|p| p.notify && p.badge));
        assert!(again.get(&b).is_some_and(|p| !p.notify && p.badge));
        // A file from before the setting existed reads as on.
        let old = serde_json::json!({"profiles": [{"id": "p1", "name": "Old"}]});
        assert!(
            ProfileSet::from_json(&old)
                .get("p1")
                .is_some_and(|p| p.notify && p.badge)
        );
        assert!(set.set_alerts("nope", None, None).is_err());
    }

    #[test]
    fn fr_19_add_list_rename_and_remove_never_touch_the_folder() {
        let work = Dir::new();
        std::fs::write(work.0.join("keep.txt"), "x").unwrap();
        let mut s = set_with_two(&work);
        assert_eq!(
            s.profiles()
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["Personal", "Work"]
        );
        let id = s.profiles()[1].id.clone();
        assert_eq!(s.update(&id, Some("Job"), Some("tie")).unwrap().name, "Job");
        s.remove(&id).unwrap();
        assert_eq!(s.profiles().len(), 1);
        assert!(work.0.join("keep.txt").exists());
    }

    #[test]
    fn fr_19_names_are_required_and_unique_ignoring_case() {
        let mut s = ProfileSet::new();
        assert_eq!(s.add("  ", "x", None).unwrap_err(), ProfileError::NameEmpty);
        s.add("Personal", "x", None).unwrap();
        let work = Dir::new();
        assert_eq!(
            s.add("personal", "x", Some(work.s())).unwrap_err().code(),
            "farmhand-profile-name-taken"
        );
    }

    #[test]
    fn fr_30_a_missing_folder_is_refused() {
        let mut s = ProfileSet::new();
        let err = s
            .add("Work", "x", Some("/definitely/not/here"))
            .unwrap_err();
        assert_eq!(err.code(), "farmhand-profile-folder-missing");
        assert!(s.profiles().is_empty());
    }

    #[test]
    fn fr_30_a_folder_is_used_by_one_profile_even_under_another_spelling() {
        let work = Dir::new();
        let mut s = set_with_two(&work);
        let slash = format!("{}/", work.s());
        let dotted = format!("{}/.", work.s());
        for spelling in [work.s(), slash.as_str(), dotted.as_str()] {
            assert_eq!(
                s.add("Other", "x", Some(spelling)).unwrap_err().code(),
                "farmhand-profile-folder-shared",
                "{spelling}"
            );
        }
        assert_eq!(
            s.add("Another default", "x", None).unwrap_err().code(),
            "farmhand-profile-folder-shared"
        );
    }

    #[test]
    fn m0_4_the_folder_string_is_kept_byte_for_byte() {
        let work = Dir::new();
        let spelled = format!("{}/", work.s()); // a trailing slash changes the keychain entry (M0-4)
        let mut s = ProfileSet::new();
        let p = s.add("Work", "x", Some(&spelled)).unwrap();
        assert_eq!(p.config_dir(), ConfigDir::Set(spelled.clone()));
        let reloaded = ProfileSet::from_json(&s.to_json());
        assert_eq!(
            reloaded.profiles()[0].folder.as_deref(),
            Some(spelled.as_str())
        );
    }

    #[test]
    fn m0_4_the_default_profile_leaves_the_variable_unset() {
        let mut s = ProfileSet::new();
        assert_eq!(
            s.add("Personal", "x", None).unwrap().config_dir(),
            ConfigDir::Unset
        );
        let mut cmd = std::process::Command::new("claude");
        cmd.env("CLAUDE_CONFIG_DIR", "/leaked/from/parent");
        apply_config_dir(&mut cmd, &ConfigDir::Unset);
        let value = cmd
            .get_envs()
            .find(|(k, _)| *k == "CLAUDE_CONFIG_DIR")
            .map(|(_, v)| v);
        assert_eq!(
            value,
            Some(None),
            "must be explicitly removed, not inherited"
        );
        apply_config_dir(&mut cmd, &ConfigDir::Set("/x/y/".into()));
        assert_eq!(
            cmd.get_envs()
                .find(|(k, _)| *k == "CLAUDE_CONFIG_DIR")
                .and_then(|(_, v)| v),
            Some(std::ffi::OsStr::new("/x/y/"))
        );
    }

    #[test]
    fn fr_20_switching_changes_only_what_is_shown() {
        let work = Dir::new();
        let mut s = set_with_two(&work);
        let (personal, job) = (s.profiles()[0].id.clone(), s.profiles()[1].id.clone());
        assert_eq!(s.current().unwrap().id, personal);
        assert_eq!(s.switch(&job).unwrap().name, "Work");
        assert_eq!(s.profiles().len(), 2, "both stay active");
        assert_eq!(
            s.switch("nope").unwrap_err().code(),
            "farmhand-profile-find-notFound"
        );
        s.remove(&job).unwrap();
        assert_eq!(
            s.current().unwrap().id,
            personal,
            "removing the shown profile falls back"
        );
    }

    #[test]
    fn fr_21_a_default_per_field_with_a_fallback() {
        let work = Dir::new();
        let mut s = set_with_two(&work);
        let job = s.profiles()[1].id.clone();
        assert_eq!(s.default_for("design").unwrap().name, "Personal");
        s.set_default("work-field", &job).unwrap();
        assert_eq!(s.default_for("work-field").unwrap().name, "Work");
        assert_eq!(s.default_for("design").unwrap().name, "Personal");
        s.remove(&job).unwrap();
        assert_eq!(
            s.default_for("work-field").unwrap().name,
            "Personal",
            "a removed default falls back"
        );
        assert!(s.set_default("f", "nope").is_err());
    }

    #[test]
    fn fh_10_a_project_folder_belongs_to_one_profile() {
        let work = Dir::new();
        let mut s = set_with_two(&work);
        let (personal, job) = (s.profiles()[0].id.clone(), s.profiles()[1].id.clone());
        s.add_folder(&job, "/repos/acme").unwrap();
        assert_eq!(
            s.add_folder(&personal, "/repos/acme/app")
                .unwrap_err()
                .code(),
            "farmhand-profile-project-taken"
        );
        assert_eq!(
            s.profile_for_folder("/repos/acme/app/src").unwrap().name,
            "Work"
        );
        assert!(
            s.profile_for_folder("/repos/acmeother").is_none(),
            "a sibling with the same prefix is not inside"
        );
        s.remove_folder(&job, "/repos/acme").unwrap();
        s.add_folder(&personal, "/repos/acme").unwrap();
    }

    #[test]
    fn fr_22_status_parses_signed_in_unverified_and_signed_out() {
        let signed_in = r#"{"loggedIn":true,"loginExpiresAt":"2027-01-13T07:03:26.991Z","email":"me@example.test","orgName":"Org"}"#;
        assert_eq!(
            parse_auth_status(signed_in, 5).unwrap().sign_in,
            SignIn::SignedIn {
                account: Some("me@example.test".into())
            }
        );
        let unverified = r#"{"loggedIn":true,"authMethod":"claude.ai"}"#;
        assert_eq!(
            parse_auth_status(unverified, 5).unwrap().sign_in,
            SignIn::Unverified { account: None }
        );
        assert_eq!(
            parse_auth_status(r#"{"loggedIn":false,"authMethod":"none"}"#, 5)
                .unwrap()
                .sign_in,
            SignIn::SignedOut
        );
        assert_eq!(parse_auth_status("not json", 5), None);
        assert_eq!(parse_auth_status("{}", 5), None);
    }

    #[test]
    fn fr_22_status_is_cached_for_ten_minutes_and_a_failed_chat_overrides_it() {
        let mut s = ProfileSet::new();
        let p = s.add("Personal", "x", None).unwrap().clone();
        let mut cache = StatusCache::default();
        let asked = std::cell::Cell::new(0);
        let ask = |_: &ConfigDir| {
            asked.set(asked.get() + 1);
            Ok(r#"{"loggedIn":true,"loginExpiresAt":"2027-01-01T00:00:00Z"}"#.to_owned())
        };
        assert!(matches!(
            cache.get(&p, 100, ask).unwrap().sign_in,
            SignIn::SignedIn { .. }
        ));
        cache.get(&p, 100 + STATUS_TTL_SECS - 1, ask).unwrap();
        assert_eq!(asked.get(), 1, "still fresh");
        cache.get(&p, 100 + STATUS_TTL_SECS, ask).unwrap();
        assert_eq!(asked.get(), 2, "expired, asked again");
        cache.mark_signed_out(&p.id, 100 + STATUS_TTL_SECS + 1);
        assert_eq!(
            cache
                .get(&p, 100 + STATUS_TTL_SECS + 2, ask)
                .unwrap()
                .sign_in,
            SignIn::SignedOut
        );
        assert_eq!(asked.get(), 2, "the failed chat is trusted over the status");
        cache.forget(&p.id);
        cache.get(&p, 100 + STATUS_TTL_SECS + 3, ask).unwrap();
        assert_eq!(asked.get(), 3);
    }

    #[test]
    fn fr_22_an_unreadable_status_is_not_cached() {
        let mut s = ProfileSet::new();
        let p = s.add("Personal", "x", None).unwrap().clone();
        let mut cache = StatusCache::default();
        assert!(
            cache
                .get(&p, 1, |_| Err(io::Error::other("no claude")))
                .is_none()
        );
        assert!(cache.get(&p, 2, |_| Ok("garbage".into())).is_none());
        assert!(
            cache
                .get(&p, 3, |_| Ok(r#"{"loggedIn":false}"#.into()))
                .is_some()
        );
    }

    #[test]
    fn nfr_5_saved_settings_hold_no_account_or_credential() {
        let work = Dir::new();
        let mut s = set_with_two(&work);
        let mut cache = StatusCache::default();
        let p = s.profiles()[0].clone();
        cache
            .get(&p, 1, |_| {
                Ok(r#"{"loggedIn":true,"loginExpiresAt":"x","email":"me@example.test"}"#.into())
            })
            .unwrap();
        s.add_folder(&p.id, "/repos/a").unwrap();
        let saved = s.to_json().to_string();
        for forbidden in [
            "me@example.test",
            "loggedIn",
            "token",
            "credential",
            "loginExpiresAt",
        ] {
            assert!(!saved.contains(forbidden), "settings hold {forbidden}");
        }
        assert_eq!(ProfileSet::from_json(&s.to_json()), s);
    }

    #[test]
    fn saved_settings_survive_bad_entries_and_dangling_references() {
        let v = json!({
            "version": 1, "next_id": 7, "current": "gone",
            "defaults": {"f": "p1", "g": "gone"},
            "profiles": [{"id": "p1", "name": "A", "icon": "x", "folder": null, "folders": ["/a"]}, {"name": "no id"}, 3],
        });
        let s = ProfileSet::from_json(&v);
        assert_eq!(s.profiles().len(), 1);
        assert_eq!(s.current().unwrap().id, "p1");
        assert_eq!(s.default_for("g").unwrap().id, "p1");
        let mut s = s;
        assert_eq!(
            s.add("B", "x", None).unwrap_err().code(),
            "farmhand-profile-folder-shared"
        );
    }

    #[test]
    fn the_default_profile_stores_sessions_under_home_and_a_custom_one_under_its_folder() {
        let work = Dir::new();
        let s = set_with_two(&work);
        assert_eq!(
            store_folder(&s.profiles()[0], Path::new("/home/me")),
            Path::new("/home/me/.claude")
        );
        assert_eq!(
            store_folder(&s.profiles()[1], Path::new("/home/me")),
            Path::new(work.s())
        );
    }

    #[cfg(unix)]
    #[test]
    fn fr_22_status_runs_the_binary_with_the_profiles_folder() {
        use std::os::unix::fs::PermissionsExt;
        let dir = Dir::new();
        let bin = dir.0.join("claude");
        std::fs::write(&bin, "#!/bin/sh\nprintf '{\"loggedIn\":true,\"loginExpiresAt\":\"x\",\"configDirectory\":\"%s\"}' \"${CLAUDE_CONFIG_DIR-UNSET}\"\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let custom = run_auth_status(&bin, &ConfigDir::Set("/x/y/".into())).unwrap();
        assert!(custom.contains("\"/x/y/\""), "{custom}");
        let default = run_auth_status(&bin, &ConfigDir::Unset).unwrap();
        assert!(default.contains("UNSET"), "{default}");
    }
}
