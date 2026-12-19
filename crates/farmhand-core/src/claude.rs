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

/// Runs `<path> --version` and returns its stdout.
pub fn run_version(path: &Path) -> io::Result<String> {
    let out = Command::new(path).arg("--version").output()?;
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

/// [`check_with`] against the real binary.
pub fn check(lookup: &Lookup) -> Result<Check, ClaudeError> {
    check_with(lookup, run_version)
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
}
