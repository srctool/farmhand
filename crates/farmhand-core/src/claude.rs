// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Finding `claude` and checking its version (FR-1, FR-33). Building argv and the environment per
//! chat comes with the chat runner (M1-5).
//!
//! `claude` is a separate program the user installed: it is found, never bundled (FH-1). The check
//! is pure where it can be, so tests run without a real `claude`.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::process::ProcessSpec;

/// The oldest Claude Code Farmhand supports: the only version the M0 spikes could test
/// (`plans/spikes/M0-findings.md`). CI should add an older pin before this is lowered.
pub const MINIMUM: Version = Version {
    major: 2,
    minor: 1,
    patch: 351,
};

/// Environment variable that names the `claude` binary, ahead of `PATH` (Development › The fake `claude`).
pub const ENV_OVERRIDE: &str = "FARMHAND_CLAUDE";

/// A Claude Code version, `major.minor.patch`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

impl Version {
    /// Reads the first `x.y.z` token of `claude --version` output, e.g. `2.1.351 (Claude Code)`.
    pub fn parse(output: &str) -> Option<Version> {
        let token = output.split_whitespace().next()?;
        let mut parts = token.split('.');
        let version = Version {
            major: parts.next()?.parse().ok()?,
            minor: parts.next()?.parse().ok()?,
            patch: parts.next()?.parse().ok()?,
        };
        parts.next().is_none().then_some(version)
    }
}

/// Where a found binary came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// A path set in Farmhand's settings.
    Setting,
    /// `$FARMHAND_CLAUDE`.
    Environment,
    /// A `PATH` entry.
    Path,
}

/// What `farmhand.check` returns (Protocol › Setup): the binary, its version, and whether it is new enough.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub path: PathBuf,
    pub source: Source,
    pub version: Version,
    pub supported: bool,
    pub minimum: Version,
}

/// Why `claude` cannot be used. Codes follow `farmhand-<area>-<what>` (Architecture › Errors).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaudeError {
    /// Not on `PATH`, or the set path does not exist. Lists where it looked.
    NotFound { searched: Vec<PathBuf> },
    /// The binary exists but did not report a version we can read.
    Unreadable { path: PathBuf, detail: String },
    /// Older than [`MINIMUM`].
    TooOld {
        path: PathBuf,
        version: Version,
        minimum: Version,
    },
}

impl ClaudeError {
    /// The stable error code.
    pub fn code(&self) -> &'static str {
        match self {
            ClaudeError::NotFound { .. } => "farmhand-claude-find-notFound",
            ClaudeError::Unreadable { .. } => "farmhand-claude-version-unreadable",
            ClaudeError::TooOld { .. } => "farmhand-claude-version-tooOld",
        }
    }
}

impl fmt::Display for ClaudeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ClaudeError::NotFound { searched } => {
                write!(
                    f,
                    "Claude Code was not found; looked in {} place(s)",
                    searched.len()
                )
            }
            ClaudeError::Unreadable { path, detail } => {
                write!(f, "{} did not report a version: {detail}", path.display())
            }
            ClaudeError::TooOld {
                path,
                version,
                minimum,
            } => {
                write!(
                    f,
                    "{} is version {version}; Farmhand needs {minimum} or newer",
                    path.display()
                )
            }
        }
    }
}

impl std::error::Error for ClaudeError {}

/// Inputs to the search, passed in so tests control them.
#[derive(Debug, Default, Clone)]
pub struct Lookup {
    /// `claude` path from Farmhand's settings, if the user set one.
    pub setting: Option<PathBuf>,
    /// Value of `$FARMHAND_CLAUDE`.
    pub env_override: Option<PathBuf>,
    /// Value of `$PATH`.
    pub path_var: Option<std::ffi::OsString>,
}

impl Lookup {
    /// The real process environment, with an optional path from settings.
    pub fn from_env(setting: Option<PathBuf>) -> Lookup {
        Lookup {
            setting,
            env_override: std::env::var_os(ENV_OVERRIDE)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from),
            path_var: std::env::var_os("PATH"),
        }
    }
}

#[cfg(windows)]
const NAMES: &[&str] = &["claude.exe", "claude.cmd", "claude"];
#[cfg(not(windows))]
const NAMES: &[&str] = &["claude"];

/// Finds `claude`: settings, then `$FARMHAND_CLAUDE`, then `PATH`. A set path that does not exist
/// is an error, not a reason to fall through: the user asked for that one.
pub fn find(lookup: &Lookup) -> Result<(PathBuf, Source), ClaudeError> {
    let mut searched = Vec::new();
    for (path, source) in [
        (&lookup.setting, Source::Setting),
        (&lookup.env_override, Source::Environment),
    ] {
        if let Some(path) = path {
            if path.is_file() {
                return Ok((path.clone(), source));
            }
            searched.push(path.clone());
            return Err(ClaudeError::NotFound { searched });
        }
    }
    if let Some(path_var) = &lookup.path_var {
        for dir in std::env::split_paths(path_var) {
            for name in NAMES {
                let candidate = dir.join(name);
                if candidate.is_file() {
                    return Ok((candidate, Source::Path));
                }
            }
            searched.push(dir);
        }
    }
    Err(ClaudeError::NotFound { searched })
}

/// `<path> --version`, as data (#66). Its output is the version.
pub fn version_spec(path: &Path) -> ProcessSpec {
    let mut spec = ProcessSpec::new(path, &["--version"]);
    spec.piped = true;
    spec
}

/// Runs `<path> --version` and returns its stdout.
pub fn run_version(path: &Path) -> io::Result<String> {
    let out = version_spec(path).to_command().output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!("exited with {}", out.status)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Finds `claude` and checks its version, using `run` to ask the binary (inject [`run_version`]).
/// A too-old binary is an error; the `Check` of a usable one has `supported: true`.
pub fn check_with(
    lookup: &Lookup,
    run: impl Fn(&Path) -> io::Result<String>,
) -> Result<Check, ClaudeError> {
    let (path, source) = find(lookup)?;
    let output = run(&path).map_err(|e| ClaudeError::Unreadable {
        path: path.clone(),
        detail: e.to_string(),
    })?;
    let version = Version::parse(&output).ok_or_else(|| ClaudeError::Unreadable {
        path: path.clone(),
        detail: format!("unrecognised output {:?}", output.trim()),
    })?;
    if version < MINIMUM {
        return Err(ClaudeError::TooOld {
            path,
            version,
            minimum: MINIMUM,
        });
    }
    Ok(Check {
        path,
        source,
        version,
        supported: true,
        minimum: MINIMUM,
    })
}

/// The `Check` for a `claude` found by Croft's own `PATH` search: no path to look for, only the
/// version `run` read from `claude --version` (#66, where Croft starts programs by bare name).
pub fn check_named(
    name: &str,
    run: impl Fn(&Path) -> io::Result<String>,
) -> Result<Check, ClaudeError> {
    let path = PathBuf::from(name);
    let output = run(&path).map_err(|e| match e.kind() {
        io::ErrorKind::NotFound => ClaudeError::NotFound {
            searched: vec![path.clone()],
        },
        _ => ClaudeError::Unreadable {
            path: path.clone(),
            detail: e.to_string(),
        },
    })?;
    let version = Version::parse(&output).ok_or_else(|| ClaudeError::Unreadable {
        path: path.clone(),
        detail: format!("unrecognised output {:?}", output.trim()),
    })?;
    if version < MINIMUM {
        return Err(ClaudeError::TooOld {
            path,
            version,
            minimum: MINIMUM,
        });
    }
    Ok(Check {
        path,
        source: Source::Path,
        version,
        supported: true,
        minimum: MINIMUM,
    })
}

/// [`check_with`] against the real binary.
pub fn check(lookup: &Lookup) -> Result<Check, ClaudeError> {
    check_with(lookup, run_version)
}

/// Which Claude Code session a chat process runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Session {
    /// A new session with an id Farmhand chose (`--session-id`, M0-2), so the chat and the session
    /// are linked before the first line arrives.
    New(String),
    /// An existing session (`--resume`).
    Resume(String),
}

impl Session {
    pub fn id(&self) -> &str {
        match self {
            Session::New(id) | Session::Resume(id) => id,
        }
    }
}

/// Everything that decides how one `claude` chat process is started (Architecture › Running Claude
/// Code). Building it is pure; [`ChatCommand::command`] turns it into a process to spawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatCommand {
    pub claude: PathBuf,
    /// The chat's working folder: the project root, and nothing else unless `add_dirs` says so.
    pub root: PathBuf,
    pub session: Session,
    /// The profile's `CLAUDE_CONFIG_DIR`: `None` removes the variable (the default profile),
    /// `Some` passes the text exactly (M0-4).
    pub config_dir: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    /// An MCP config file with Farmhand's servers (M1-6, M1-7), added to the profile's own.
    pub mcp_config: Option<PathBuf>,
    /// The MCP tool that answers permission requests, e.g. `mcp__croft__farmhand_permission`.
    pub permission_tool: Option<String>,
    pub append_system_prompt: Option<String>,
    pub add_dirs: Vec<PathBuf>,
    /// Extra environment variables for the process (tests point the fake `claude` with these).
    pub env: Vec<(String, String)>,
}

impl ChatCommand {
    pub fn new(claude: PathBuf, root: PathBuf, session: Session) -> ChatCommand {
        ChatCommand {
            claude,
            root,
            session,
            config_dir: None,
            model: None,
            effort: None,
            permission_mode: None,
            mcp_config: None,
            permission_tool: None,
            append_system_prompt: None,
            add_dirs: Vec::new(),
            env: Vec::new(),
        }
    }

    /// The arguments after the program name.
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = [
            "-p",
            "--input-format",
            "stream-json",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-partial-messages",
        ]
        .map(str::to_owned)
        .to_vec();
        match &self.session {
            Session::New(id) => a.extend(["--session-id".to_owned(), id.clone()]),
            Session::Resume(id) => a.extend(["--resume".to_owned(), id.clone()]),
        }
        let mut opt = |flag: &str, value: &Option<String>| {
            if let Some(v) = value {
                a.extend([flag.to_owned(), v.clone()]);
            }
        };
        opt("--model", &self.model);
        opt("--effort", &self.effort);
        opt("--permission-mode", &self.permission_mode);
        opt("--permission-prompt-tool", &self.permission_tool);
        opt("--append-system-prompt", &self.append_system_prompt);
        if let Some(p) = &self.mcp_config {
            a.extend(["--mcp-config".to_owned(), p.to_string_lossy().into_owned()]);
        }
        for d in &self.add_dirs {
            a.extend(["--add-dir".to_owned(), d.to_string_lossy().into_owned()]);
        }
        a
    }

    /// The process to start, as data: piped input and output, in the project root, with
    /// `CLAUDE_CONFIG_DIR` set or removed as the profile says. A direct start inherits the rest of
    /// the environment; Croft's start has its own cleaned one (`PATH`, `HOME`, `LANG`, …), and
    /// Farmhand adds nothing to it but what is in `env` (#66).
    pub fn spec(&self) -> ProcessSpec {
        let mut spec = ProcessSpec::new(self.claude.clone(), &[]);
        spec.args = self.args();
        spec.cwd = Some(self.root.clone());
        spec.piped = true;
        match &self.config_dir {
            Some(dir) => spec.env.push(("CLAUDE_CONFIG_DIR".to_owned(), dir.clone())),
            None => spec.env_remove.push("CLAUDE_CONFIG_DIR".to_owned()),
        }
        spec.env.extend(self.env.iter().cloned());
        spec
    }

    /// [`ChatCommand::spec`] as a process to spawn directly.
    pub fn command(&self) -> Command {
        self.spec().to_command()
    }
}

/// A new random session id in UUID v4 form, from the operating system's randomness.
pub fn new_session_id() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let mut bytes = [0u8; 16];
    for chunk in bytes.chunks_mut(8) {
        // `RandomState` is seeded by the operating system; each hasher gets fresh keys.
        let mut h = RandomState::new().build_hasher();
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        );
        chunk.copy_from_slice(&h.finish().to_le_bytes());
    }
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh empty folder under the system temp dir, removed on drop.
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "farmhand-claude-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).expect("create temp dir");
            Dir(p)
        }
        fn file(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::write(&p, "").expect("write file");
            p
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ok(v: &'static str) -> impl Fn(&Path) -> io::Result<String> {
        move |_| Ok(v.to_owned())
    }

    #[test]
    fn fr_1_version_parses_the_first_token() {
        assert_eq!(
            Version::parse("2.1.351 (Claude Code)\n"),
            Some(Version {
                major: 2,
                minor: 1,
                patch: 351
            })
        );
        assert_eq!(
            Version::parse("10.0.2"),
            Some(Version {
                major: 10,
                minor: 0,
                patch: 2
            })
        );
    }

    #[test]
    fn fr_1_version_rejects_anything_else() {
        for bad in ["", "claude", "2.1", "2.1.x", "2.1.3.4", "v2.1.3"] {
            assert_eq!(Version::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn fr_1_versions_compare_numerically_not_textually() {
        assert!(Version::parse("2.1.1000").unwrap() > Version::parse("2.1.351").unwrap());
        assert!(Version::parse("2.10.0").unwrap() > Version::parse("2.9.9").unwrap());
    }

    #[test]
    fn fr_1_path_search_finds_the_first_directory_with_claude() {
        let (a, b) = (Dir::new(), Dir::new());
        let target = b.file(NAMES[0]);
        let path_var = std::env::join_paths([&a.0, &b.0]).unwrap();
        let (found, source) = find(&Lookup {
            path_var: Some(path_var),
            ..Lookup::default()
        })
        .unwrap();
        assert_eq!((found, source), (target, Source::Path));
    }

    #[test]
    fn fr_1_setting_beats_environment_beats_path() {
        let d = Dir::new();
        let (set, env, on_path) = (d.file("set"), d.file("env"), d.file(NAMES[0]));
        let path_var = std::env::join_paths([&d.0]).ok();
        let all = Lookup {
            setting: Some(set.clone()),
            env_override: Some(env.clone()),
            path_var: path_var.clone(),
        };
        assert_eq!(find(&all).unwrap(), (set, Source::Setting));
        let no_setting = Lookup {
            setting: None,
            ..all.clone()
        };
        assert_eq!(find(&no_setting).unwrap(), (env, Source::Environment));
        let only_path = Lookup {
            setting: None,
            env_override: None,
            path_var,
        };
        assert_eq!(find(&only_path).unwrap(), (on_path, Source::Path));
    }

    #[test]
    fn fr_1_a_set_path_that_is_missing_is_an_error_not_a_fallback() {
        let d = Dir::new();
        d.file(NAMES[0]);
        let lookup = Lookup {
            setting: Some(d.0.join("nope")),
            path_var: std::env::join_paths([&d.0]).ok(),
            ..Lookup::default()
        };
        let err = find(&lookup).unwrap_err();
        assert_eq!(err.code(), "farmhand-claude-find-notFound");
    }

    #[test]
    fn fr_1_missing_claude_reports_where_it_looked() {
        let d = Dir::new();
        let err = find(&Lookup {
            path_var: std::env::join_paths([&d.0]).ok(),
            ..Lookup::default()
        })
        .unwrap_err();
        assert_eq!(
            err,
            ClaudeError::NotFound {
                searched: vec![d.0.clone()]
            }
        );
        assert_eq!(err.code(), "farmhand-claude-find-notFound");
    }

    #[test]
    fn fr_1_a_current_version_is_supported() {
        let d = Dir::new();
        let p = d.file("claude");
        let c = check_with(
            &Lookup {
                setting: Some(p.clone()),
                ..Lookup::default()
            },
            ok("2.1.351 (Claude Code)"),
        )
        .unwrap();
        assert_eq!(
            (c.path, c.supported, c.version, c.minimum),
            (p, true, MINIMUM, MINIMUM)
        );
    }

    #[test]
    fn fr_1_an_old_version_is_too_old_and_says_what_is_needed() {
        let d = Dir::new();
        let p = d.file("claude");
        let err = check_with(
            &Lookup {
                setting: Some(p),
                ..Lookup::default()
            },
            ok("1.0.30 (Claude Code)"),
        )
        .unwrap_err();
        assert_eq!(err.code(), "farmhand-claude-version-tooOld");
        assert!(err.to_string().contains("needs 2.1.351"), "{err}");
    }

    #[test]
    fn fr_1_garbage_or_failing_version_output_is_unreadable() {
        let d = Dir::new();
        let p = d.file("claude");
        let lookup = Lookup {
            setting: Some(p),
            ..Lookup::default()
        };
        let garbage = check_with(&lookup, ok("hello")).unwrap_err();
        assert_eq!(garbage.code(), "farmhand-claude-version-unreadable");
        let failing = check_with(&lookup, |_| Err(io::Error::other("boom"))).unwrap_err();
        assert!(failing.to_string().contains("boom"));
    }

    #[cfg(unix)]
    #[test]
    fn fr_1_check_runs_a_real_executable() {
        use std::os::unix::fs::PermissionsExt;
        let d = Dir::new();
        let p = d.0.join("claude");
        fs::write(&p, "#!/bin/sh\necho '2.5.0 (Claude Code)'\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        let c = check(&Lookup {
            setting: Some(p),
            ..Lookup::default()
        })
        .unwrap();
        assert_eq!(
            c.version,
            Version {
                major: 2,
                minor: 5,
                patch: 0
            }
        );
    }

    fn cmd() -> ChatCommand {
        ChatCommand::new(
            "/bin/claude".into(),
            "/work/demo".into(),
            Session::New("sid".into()),
        )
    }

    #[test]
    fn fr_2_a_new_chat_starts_headless_with_stream_json_and_a_chosen_session_id() {
        let args = cmd().args();
        assert_eq!(
            args,
            [
                "-p",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--include-partial-messages",
                "--session-id",
                "sid"
            ]
        );
    }

    #[test]
    fn fr_8_resume_uses_resume_with_the_session_id_and_never_session_id() {
        let c = ChatCommand {
            session: Session::Resume("abc".into()),
            ..cmd()
        };
        let args = c.args();
        let at = args.iter().position(|a| a == "--resume").unwrap();
        assert_eq!(args[at + 1], "abc");
        assert!(!args.contains(&"--session-id".to_owned()));
    }

    #[test]
    fn fr_13_options_map_to_flags_and_unset_ones_add_nothing() {
        let c = ChatCommand {
            model: Some("haiku".into()),
            effort: Some("high".into()),
            permission_mode: Some("plan".into()),
            permission_tool: Some("mcp__croft__farmhand_permission".into()),
            append_system_prompt: Some("Use tend.".into()),
            mcp_config: Some("/tmp/mcp.json".into()),
            add_dirs: vec!["/extra".into()],
            ..cmd()
        };
        let joined = c.args().join(" ");
        for want in [
            "--model haiku",
            "--effort high",
            "--permission-mode plan",
            "--permission-prompt-tool mcp__croft__farmhand_permission",
            "--append-system-prompt Use tend.",
            "--mcp-config /tmp/mcp.json",
            "--add-dir /extra",
        ] {
            assert!(joined.contains(want), "{want} missing from {joined}");
        }
        let plain = cmd().args().join(" ");
        for absent in [
            "--model",
            "--effort",
            "--permission",
            "--mcp-config",
            "--add-dir",
            "--append",
        ] {
            assert!(!plain.contains(absent), "{absent} present in {plain}");
        }
    }

    #[test]
    fn fr_2_the_process_runs_in_the_project_root_with_the_profiles_config_dir() {
        let env = |c: &ChatCommand| {
            c.command()
                .get_envs()
                .find(|(k, _)| *k == "CLAUDE_CONFIG_DIR")
                .map(|(_, v)| v.map(|s| s.to_string_lossy().into_owned()))
        };
        assert_eq!(
            env(&cmd()),
            Some(None),
            "default profile: removed, not inherited"
        );
        let work = ChatCommand {
            config_dir: Some("/home/me/.claude-work/".into()),
            ..cmd()
        };
        assert_eq!(
            env(&work),
            Some(Some("/home/me/.claude-work/".into())),
            "custom profile: exact text"
        );
        assert_eq!(
            cmd().command().get_current_dir(),
            Some(Path::new("/work/demo"))
        );
    }

    #[test]
    fn new_session_ids_are_distinct_uuid_v4s() {
        let (a, b) = (new_session_id(), new_session_id());
        assert_ne!(a, b);
        for id in [&a, &b] {
            let parts: Vec<&str> = id.split('-').collect();
            assert_eq!(
                parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
                [8, 4, 4, 4, 12],
                "{id}"
            );
            assert!(
                parts[2].starts_with('4') && "89ab".contains(&parts[3][..1]),
                "{id}"
            );
            assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        }
    }
}
