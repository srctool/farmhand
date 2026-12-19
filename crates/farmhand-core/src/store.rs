// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! A read-only index of a profile's Claude Code session store (FR-9, FH-3, NFR-5).
//!
//! Layout, from the M0-2 spike: `<profile folder>/projects/<project key>/<session id>.jsonl`.
//! The store is Claude Code's, not ours: this module never writes inside it. Its own cache lives
//! in a separate folder the caller supplies, and that folder is refused if it is inside the store.
//!
//! The store holds far more than chat (account ids, API request blobs, file snapshots). Only the
//! few fields the list needs are read, and nothing else is copied into the index or the cache.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{Value, json};

/// Claude Code cuts a project key at this many characters and appends `-<hash>`.
pub const KEY_LIMIT: usize = 200;
/// Longest title kept for a session.
pub const TITLE_LIMIT: usize = 80;
const CACHE_VERSION: u64 = 1;

/// The project key Claude Code uses for a working folder: every character that is not an ASCII
/// letter or digit becomes `-`, one per character (`é` → `-`). Longer keys are cut at
/// [`KEY_LIMIT`] by Claude Code and get a hash suffix; see [`project_dirs`].
pub fn encode_project_key(path: &str) -> String {
    path.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// The folders under `projects` that belong to the working folder `root`: the exact key, or for a
/// long path every folder that starts with the first [`KEY_LIMIT`] characters and `-` (the hash
/// that follows cannot be reproduced, so the caller checks `cwd` inside the sessions).
pub fn project_dirs(projects: &Path, root: &str) -> io::Result<Vec<PathBuf>> {
    let key = encode_project_key(root);
    if key.len() <= KEY_LIMIT {
        let dir = projects.join(&key);
        return Ok(if dir.is_dir() { vec![dir] } else { Vec::new() });
    }
    let prefix = format!("{}-", &key[..KEY_LIMIT]);
    let mut dirs = Vec::new();
    for entry in fs::read_dir(projects)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&prefix) && entry.path().is_dir() {
            dirs.push(entry.path());
        }
    }
    dirs.sort();
    Ok(dirs)
}

/// What the session list shows about one session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionInfo {
    pub id: String,
    /// The folder name under `projects`.
    pub project_key: String,
    /// The working folder recorded in the session, if any line carries one.
    pub cwd: Option<String>,
    /// A rename (`custom-title`), else the first thing the user said, else `(untitled)`.
    pub title: String,
    pub renamed: bool,
    /// ISO timestamps, as written by Claude Code (they sort as text).
    pub first_time: Option<String>,
    pub last_time: Option<String>,
    pub message_count: u32,
    /// File size and modification time, for change detection.
    pub size: u64,
    pub modified_ms: u64,
}

/// Why a store cannot be read.
#[derive(Debug)]
pub enum StoreError {
    /// The profile folder has no `projects` folder (not used yet, or not a profile folder).
    NoProjects(PathBuf),
    /// The cache folder is inside the store, where Farmhand must never write (NFR-5).
    CacheInsideStore(PathBuf),
    Io(io::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::NoProjects(p) => write!(f, "{} has no projects folder", p.display()),
            StoreError::CacheInsideStore(p) => write!(
                f,
                "cache path {} is inside Claude Code's store",
                p.display()
            ),
            StoreError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<io::Error> for StoreError {
    fn from(e: io::Error) -> Self {
        StoreError::Io(e)
    }
}

/// One profile's session store.
#[derive(Debug, Clone)]
pub struct Store {
    projects: PathBuf,
    cache: Option<PathBuf>,
}

impl Store {
    /// Opens `<profile folder>/projects`. `cache` is a file outside the profile folder where the
    /// index is kept between runs (`None` keeps nothing).
    pub fn open(profile_folder: &Path, cache: Option<PathBuf>) -> Result<Store, StoreError> {
        let projects = profile_folder.join("projects");
        if !projects.is_dir() {
            return Err(StoreError::NoProjects(profile_folder.to_owned()));
        }
        if let Some(c) = &cache
            && c.starts_with(profile_folder)
        {
            return Err(StoreError::CacheInsideStore(c.clone()));
        }
        Ok(Store { projects, cache })
    }

    /// Lists sessions, newest activity first. `root` limits it to one working folder.
    /// Sessions whose file has not changed since the cache was written are not re-read.
    pub fn list(&self, root: Option<&str>) -> Result<Vec<SessionInfo>, StoreError> {
        let dirs = match root {
            Some(r) => project_dirs(&self.projects, r)?,
            None => {
                let mut all: Vec<PathBuf> = fs::read_dir(&self.projects)?
                    .filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect();
                all.sort();
                all
            }
        };
        let mut cache = self.load_cache();
        let mut fresh = BTreeMap::new();
        let mut sessions = Vec::new();
        for dir in dirs {
            let key = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.extension().is_none_or(|e| e != "jsonl") {
                    continue;
                }
                let Ok(meta) = entry.metadata() else { continue };
                let (size, modified_ms) = (meta.len(), modified_ms(&meta));
                let cache_key = format!("{key}/{}", entry.file_name().to_string_lossy());
                let info = match cache.remove(&cache_key) {
                    Some(c) if c.size == size && c.modified_ms == modified_ms => c,
                    _ => match scan_session(&path, &key, size, modified_ms) {
                        Ok(i) => i,
                        Err(_) => continue,
                    },
                };
                fresh.insert(cache_key, info.clone());
                sessions.push(info);
            }
        }
        // Only sessions seen now are kept: deleted ones leave the cache.
        self.save_cache(&fresh);
        if let Some(r) = root {
            // A long path's folder match is by prefix; confirm by the folder recorded in the session.
            if encode_project_key(r).len() > KEY_LIMIT {
                sessions.retain(|s| s.cwd.as_deref().is_none_or(|c| c == r));
            }
        }
        sessions.sort_by(|a, b| b.last_time.cmp(&a.last_time).then_with(|| a.id.cmp(&b.id)));
        Ok(sessions)
    }

    /// The file of session `id`, looked up in the project folders of `root` (or all of them).
    /// `id` must be a plain session id: letters, digits and dashes, so it cannot leave the store.
    pub fn session_file(&self, id: &str, root: Option<&str>) -> Option<PathBuf> {
        let plain = !id.is_empty()
            && id.len() <= 100
            && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        if !plain {
            return None;
        }
        let dirs = match root {
            Some(r) => project_dirs(&self.projects, r).ok()?,
            None => fs::read_dir(&self.projects)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect(),
        };
        dirs.into_iter()
            .map(|d| d.join(format!("{id}.jsonl")))
            .find(|p| p.is_file())
    }

    /// The `id → (size, modified)` signature of every session file now, to compare with an earlier
    /// one when the host reports `fs.changed` ([`changed`]).
    pub fn snapshot(&self) -> Result<Snapshot, StoreError> {
        let mut map = BTreeMap::new();
        for dir in fs::read_dir(&self.projects)?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
        {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.filter_map(Result::ok) {
                let path = entry.path();
                if path.extension().is_some_and(|e| e == "jsonl")
                    && let (Some(id), Ok(meta)) = (path.file_stem(), entry.metadata())
                {
                    map.insert(
                        id.to_string_lossy().into_owned(),
                        (meta.len(), modified_ms(&meta)),
                    );
                }
            }
        }
        Ok(Snapshot(map))
    }

    fn load_cache(&self) -> BTreeMap<String, SessionInfo> {
        let Some(path) = &self.cache else {
            return BTreeMap::new();
        };
        let Ok(text) = fs::read_to_string(path) else {
            return BTreeMap::new();
        };
        let Ok(v) = serde_json::from_str::<Value>(&text) else {
            return BTreeMap::new();
        };
        if v["version"].as_u64() != Some(CACHE_VERSION) {
            return BTreeMap::new();
        }
        v["sessions"]
            .as_object()
            .map(|o| {
                o.iter()
                    .filter_map(|(k, e)| info_from_json(e).map(|i| (k.clone(), i)))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn save_cache(&self, sessions: &BTreeMap<String, SessionInfo>) {
        let Some(path) = &self.cache else { return };
        let body = json!({
            "version": CACHE_VERSION,
            "sessions": sessions.iter().map(|(k, i)| (k.clone(), info_to_json(i))).collect::<serde_json::Map<_, _>>(),
        });
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        // A lost cache only costs a rescan.
        let _ = fs::write(path, body.to_string());
    }
}

/// Which session files exist and how big and how old they are.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Snapshot(BTreeMap<String, (u64, u64)>);

/// Session ids added, modified or removed between two snapshots, sorted.
pub fn changed(before: &Snapshot, after: &Snapshot) -> Vec<String> {
    let mut ids: Vec<String> = after
        .0
        .iter()
        .filter(|(k, v)| before.0.get(*k) != Some(v))
        .map(|(k, _)| k.clone())
        .collect();
    ids.extend(
        before
            .0
            .keys()
            .filter(|k| !after.0.contains_key(*k))
            .cloned(),
    );
    ids.sort();
    ids.dedup();
    ids
}

fn modified_ms(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn info_to_json(i: &SessionInfo) -> Value {
    json!({
        "id": i.id, "project_key": i.project_key, "cwd": i.cwd, "title": i.title, "renamed": i.renamed,
        "first_time": i.first_time, "last_time": i.last_time, "message_count": i.message_count,
        "size": i.size, "modified_ms": i.modified_ms,
    })
}

fn info_from_json(v: &Value) -> Option<SessionInfo> {
    let opt = |k: &str| v[k].as_str().map(str::to_owned);
    Some(SessionInfo {
        id: opt("id")?,
        project_key: opt("project_key")?,
        cwd: opt("cwd"),
        title: opt("title")?,
        renamed: v["renamed"].as_bool()?,
        first_time: opt("first_time"),
        last_time: opt("last_time"),
        message_count: u32::try_from(v["message_count"].as_u64()?).ok()?,
        size: v["size"].as_u64()?,
        modified_ms: v["modified_ms"].as_u64()?,
    })
}

/// Reads one session file. Lines that are not JSON (the one being written right now, a cut line)
/// and line kinds we do not know are skipped, never fatal (`farmhand-store-read-unknownFormat`).
fn scan_session(
    path: &Path,
    project_key: &str,
    size: u64,
    modified_ms: u64,
) -> io::Result<SessionInfo> {
    let id = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut info = SessionInfo {
        id,
        project_key: project_key.to_owned(),
        cwd: None,
        title: String::new(),
        renamed: false,
        first_time: None,
        last_time: None,
        message_count: 0,
        size,
        modified_ms,
    };
    let mut first_prompt = None;
    let mut reader = BufReader::new(fs::File::open(path)?);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf);
        // Cheap filter first: most lines are huge API blobs we never need to parse.
        let wanted = [
            "\"type\":\"user\"",
            "\"type\":\"assistant\"",
            "\"type\":\"custom-title\"",
        ];
        if !wanted.iter().any(|w| line.contains(w)) {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        match v["type"].as_str() {
            Some("custom-title") => {
                if let Some(t) = v["customTitle"]
                    .as_str()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                {
                    info.title = truncate(t);
                    info.renamed = true;
                }
            }
            Some(kind @ ("user" | "assistant")) if v["isSidechain"].as_bool() != Some(true) => {
                if let Some(ts) = v["timestamp"].as_str() {
                    info.first_time.get_or_insert_with(|| ts.to_owned());
                    info.last_time = Some(ts.to_owned());
                }
                if info.cwd.is_none() {
                    info.cwd = v["cwd"].as_str().map(str::to_owned);
                }
                let text = visible_text(&v["message"]["content"]);
                if v["isMeta"].as_bool() == Some(true) {
                    continue;
                }
                if !text.is_empty() {
                    info.message_count += 1;
                    if kind == "user" && first_prompt.is_none() {
                        first_prompt = Some(truncate(&text));
                    }
                }
            }
            _ => {}
        }
    }
    if !info.renamed {
        info.title = first_prompt.unwrap_or_else(|| "(untitled)".to_owned());
    }
    Ok(info)
}

/// The text a person would see in a message: a string, or the text blocks of a block list.
fn visible_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.trim().to_owned(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"].as_str() == Some("text"))
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_owned(),
        _ => String::new(),
    }
}

fn truncate(s: &str) -> String {
    let line = s
        .lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim();
    match line.char_indices().nth(TITLE_LIMIT) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Instant;

    const FIXTURE: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tests/fixtures/stores/two-profiles"
    );
    const A: &str = "aaaaaaaa-0000-4000-8000-000000000001";
    const B: &str = "aaaaaaaa-0000-4000-8000-000000000002";

    /// A fresh empty folder under the system temp dir, removed on drop.
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "farmhand-store-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).expect("create temp dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(profile: &str) -> PathBuf {
        PathBuf::from(FIXTURE).join(profile)
    }

    fn ids(sessions: &[SessionInfo]) -> Vec<&str> {
        sessions.iter().map(|s| s.id.as_str()).collect()
    }

    #[test]
    fn fr_9_project_key_replaces_every_non_alphanumeric_character() {
        assert_eq!(encode_project_key("/private/tmp/x"), "-private-tmp-x");
        assert_eq!(encode_project_key("/a/.claude/w"), "-a--claude-w");
        assert_eq!(
            encode_project_key("/Users/me/Mobile Documents/iCloud~md~obsidian"),
            "-Users-me-Mobile-Documents-iCloud-md-obsidian"
        );
        // Observed with Claude Code 2.1.351: one dash per character, not per byte.
        assert_eq!(encode_project_key("/t/fh-é test.x"), "-t-fh---test-x");
        assert_eq!(encode_project_key("/日本語/ü"), "------");
    }

    #[test]
    fn fr_9_a_profile_lists_only_its_own_sessions_newest_first() {
        let personal = Store::open(&fixture("personal"), None)
            .unwrap()
            .list(None)
            .unwrap();
        assert_eq!(ids(&personal), [B, A]);
        let work = Store::open(&fixture("work"), None)
            .unwrap()
            .list(None)
            .unwrap();
        assert_eq!(work.len(), 2);
        assert!(work.iter().all(|s| s.id.starts_with("bbbbbbbb")));
    }

    #[test]
    fn fr_9_a_folder_limits_the_list_to_its_project() {
        let work = Store::open(&fixture("work"), None).unwrap();
        let demo = work.list(Some("/work/demo")).unwrap();
        assert_eq!(ids(&demo), ["bbbbbbbb-0000-4000-8000-000000000003"]);
        assert!(work.list(Some("/work/missing")).unwrap().is_empty());
    }

    #[test]
    fn fr_9_title_count_and_times_come_from_the_visible_conversation() {
        let list = Store::open(&fixture("personal"), None)
            .unwrap()
            .list(None)
            .unwrap();
        let a = list.iter().find(|s| s.id == A).unwrap();
        assert_eq!(
            (a.title.as_str(), a.renamed, a.message_count),
            ("Add a README to the demo project", false, 2)
        );
        assert_eq!(a.cwd.as_deref(), Some("/work/demo"));
        assert_eq!(a.first_time.as_deref(), Some("2026-12-18T09:00:00.000Z"));
        assert_eq!(a.last_time.as_deref(), Some("2026-12-18T09:00:05.000Z"));
        // Session B: a rename wins; meta lines, sidechain lines, tool results, tool-only turns and the
        // half-written last line do not count.
        let b = list.iter().find(|s| s.id == B).unwrap();
        assert_eq!(
            (b.title.as_str(), b.renamed, b.message_count),
            ("Build failure", true, 2)
        );
    }

    #[test]
    fn fr_9_without_a_rename_the_title_is_the_first_line_of_the_first_prompt() {
        let dir = Dir::new();
        let proj = dir.0.join("projects/-p");
        fs::create_dir_all(&proj).unwrap();
        let long = "x".repeat(200);
        fs::write(
            proj.join("s1.jsonl"),
            format!("{{\"type\":\"user\",\"message\":{{\"content\":\"{long}\\nmore\"}}}}\n"),
        )
        .unwrap();
        fs::write(proj.join("s2.jsonl"), "{\"type\":\"summary\"}\n").unwrap();
        let list = Store::open(&dir.0, None).unwrap().list(None).unwrap();
        let s1 = list.iter().find(|s| s.id == "s1").unwrap();
        assert_eq!(s1.title.chars().count(), TITLE_LIMIT + 1);
        assert!(s1.title.ends_with('…'));
        assert_eq!(
            list.iter().find(|s| s.id == "s2").unwrap().title,
            "(untitled)"
        );
    }

    #[test]
    fn fr_9_unknown_and_broken_lines_never_fail_the_list() {
        let dir = Dir::new();
        let proj = dir.0.join("projects/-p");
        fs::create_dir_all(&proj).unwrap();
        fs::write(
            proj.join("s.jsonl"),
            b"\xff\xfe not json\n{\"type\":\"user\"\n{\"type\":\"mystery\"}\n[1]\n",
        )
        .unwrap();
        let list = Store::open(&dir.0, None).unwrap().list(None).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].message_count, 0);
    }

    #[test]
    fn fr_9_long_project_paths_match_by_prefix_and_confirm_by_cwd() {
        let dir = Dir::new();
        let root = format!("/very/long/{}", "d".repeat(260));
        let key = encode_project_key(&root);
        let folder = dir
            .0
            .join("projects")
            .join(format!("{}-i3t8aw", &key[..KEY_LIMIT]));
        let other = dir
            .0
            .join("projects")
            .join(format!("{}-zzzzzz", &key[..KEY_LIMIT]));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&other).unwrap();
        let line = |cwd: &str| {
            format!("{{\"type\":\"user\",\"cwd\":\"{cwd}\",\"message\":{{\"content\":\"hi\"}}}}\n")
        };
        fs::write(folder.join("mine.jsonl"), line(&root)).unwrap();
        fs::write(other.join("theirs.jsonl"), line(&format!("{root}x"))).unwrap();
        let store = Store::open(&dir.0, None).unwrap();
        assert_eq!(
            project_dirs(&dir.0.join("projects"), &root).unwrap().len(),
            2
        );
        assert_eq!(ids(&store.list(Some(&root)).unwrap()), ["mine"]);
    }

    #[test]
    fn fr_9_unchanged_files_come_from_the_cache_and_changed_ones_are_rescanned() {
        let dir = Dir::new();
        let proj = dir.0.join("projects/-work-demo");
        fs::create_dir_all(&proj).unwrap();
        let file = proj.join(format!("{A}.jsonl"));
        fs::copy(
            fixture("personal").join(format!("projects/-work-demo/{A}.jsonl")),
            &file,
        )
        .unwrap();
        let cache = Dir::new().0.join("index.json");
        let store = Store::open(&dir.0, Some(cache.clone())).unwrap();
        assert_eq!(
            store.list(None).unwrap()[0].title,
            "Add a README to the demo project"
        );
        // Tamper with the cached title: a cache hit returns it, so the file was not read again.
        fs::write(
            &cache,
            fs::read_to_string(&cache)
                .unwrap()
                .replace("Add a README", "FROM CACHE"),
        )
        .unwrap();
        assert_eq!(
            store.list(None).unwrap()[0].title,
            "FROM CACHE to the demo project"
        );
        // The file grows (its size changes): the cache entry is stale and the file is read again.
        let mut grown = fs::read_to_string(&file).unwrap();
        grown.push_str("{\"type\":\"custom-title\",\"customTitle\":\"Renamed\"}\n");
        fs::write(&file, grown).unwrap();
        assert_eq!(store.list(None).unwrap()[0].title, "Renamed");
    }

    #[test]
    fn nfr_5_the_cache_never_holds_account_details_and_cannot_live_in_the_store() {
        let cache = Dir::new().0.join("index.json");
        Store::open(&fixture("personal"), Some(cache.clone()))
            .unwrap()
            .list(None)
            .unwrap();
        let text = fs::read_to_string(cache).unwrap();
        for forbidden in [
            "accountUuid",
            "organizationUuid",
            "REDACTED",
            "session-owner",
        ] {
            assert!(!text.contains(forbidden), "cache holds {forbidden}");
        }
        let inside = fixture("personal").join("cache.json");
        assert!(matches!(
            Store::open(&fixture("personal"), Some(inside)),
            Err(StoreError::CacheInsideStore(_))
        ));
    }

    #[test]
    fn nfr_5_listing_changes_nothing_inside_the_store() {
        fn tree(p: &Path, out: &mut Vec<(PathBuf, u64, u64)>) {
            for e in fs::read_dir(p).unwrap().flatten() {
                let meta = e.metadata().unwrap();
                if meta.is_dir() {
                    tree(&e.path(), out);
                } else {
                    out.push((e.path(), meta.len(), modified_ms(&meta)));
                }
            }
        }
        let (mut before, mut after) = (Vec::new(), Vec::new());
        let folder = fixture("personal");
        tree(&folder, &mut before);
        let store = Store::open(&folder, Some(Dir::new().0.join("i.json"))).unwrap();
        store.list(None).unwrap();
        store.snapshot().unwrap();
        tree(&folder, &mut after);
        before.sort();
        after.sort();
        assert_eq!(before, after);
    }

    #[test]
    fn a_folder_without_projects_is_reported_not_created() {
        let dir = Dir::new();
        assert!(matches!(
            Store::open(&dir.0, None),
            Err(StoreError::NoProjects(_))
        ));
        assert!(!dir.0.join("projects").exists());
    }

    #[test]
    fn fr_9_snapshots_report_added_modified_and_removed_sessions() {
        let dir = Dir::new();
        let proj = dir.0.join("projects/-p");
        fs::create_dir_all(&proj).unwrap();
        fs::write(proj.join("keep.jsonl"), "{}\n").unwrap();
        fs::write(proj.join("edit.jsonl"), "{}\n").unwrap();
        fs::write(proj.join("gone.jsonl"), "{}\n").unwrap();
        let store = Store::open(&dir.0, None).unwrap();
        let before = store.snapshot().unwrap();
        fs::write(proj.join("edit.jsonl"), "{}\n{}\n").unwrap();
        fs::remove_file(proj.join("gone.jsonl")).unwrap();
        fs::write(proj.join("new.jsonl"), "{}\n").unwrap();
        assert_eq!(
            changed(&before, &store.snapshot().unwrap()),
            ["edit", "gone", "new"]
        );
        assert!(changed(&before, &before).is_empty());
    }

    #[test]
    fn nfr_2_a_thousand_sessions_list_fast_from_the_cache() {
        let dir = Dir::new();
        let proj = dir.0.join("projects/-big");
        fs::create_dir_all(&proj).unwrap();
        for i in 0..1000 {
            let body = format!(
                "{{\"type\":\"user\",\"timestamp\":\"2026-12-19T08:{:02}:00.000Z\",\"cwd\":\"/big\",\"message\":{{\"content\":\"task {i}\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"2026-12-19T08:{:02}:09.000Z\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"ok\"}}]}}}}\n",
                i % 60,
                i % 60
            );
            fs::write(proj.join(format!("s{i:04}.jsonl")), body).unwrap();
        }
        let store = Store::open(&dir.0, Some(Dir::new().0.join("index.json"))).unwrap();
        let t = Instant::now();
        assert_eq!(store.list(Some("/big")).unwrap().len(), 1000);
        let cold = t.elapsed();
        let t = Instant::now();
        assert_eq!(store.list(Some("/big")).unwrap().len(), 1000);
        let warm = t.elapsed();
        println!("NFR-2: 1000 sessions, cold {cold:?}, warm {warm:?}");
        assert!(warm.as_millis() < 500, "warm list took {warm:?}");
    }

    /// With `FARMHAND_REAL_PROFILE` set to a real profile folder (never in CI): lists it read-only
    /// and prints counts, never titles or paths.
    #[test]
    fn real_store_smoke() {
        let Ok(folder) = std::env::var("FARMHAND_REAL_PROFILE") else {
            return;
        };
        let started = Instant::now();
        let list = Store::open(Path::new(&folder), None)
            .unwrap()
            .list(None)
            .unwrap();
        let untitled = list.iter().filter(|s| s.title == "(untitled)").count();
        let renamed = list.iter().filter(|s| s.renamed).count();
        println!(
            "real store: {} sessions, {renamed} renamed, {untitled} untitled, in {:?}",
            list.len(),
            started.elapsed()
        );
    }
}
