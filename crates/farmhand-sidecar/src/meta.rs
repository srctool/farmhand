// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Rename, pin and hide for sessions (FR-10, FH-3), kept in **Farmhand's own settings**, keyed by
//! session id, never in Claude Code's files (NFR-5). A rename here beats Claude Code's own
//! `custom-title`; hiding only removes a session from Farmhand's list.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use farmhand_core::store::SessionInfo;
use serde_json::{Value, json};

/// Longest title Farmhand keeps for a rename.
pub const TITLE_LIMIT: usize = 120;

/// What Farmhand remembers about one session.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionMeta {
    /// A title chosen in Farmhand; `None` uses Claude Code's.
    pub title: Option<String>,
    pub pinned: bool,
    /// "Delete from list": the session is not shown, its files are untouched.
    pub hidden: bool,
    /// Archived in Farmhand (FR-36): out of the normal list, shown in the Archived section.
    pub archived: bool,
    /// The session this one was started from (FR-34). Claude Code does not record it in a session
    /// file, so Farmhand does, when it starts the child.
    pub parent: Option<String>,
}

impl SessionMeta {
    fn is_default(&self) -> bool {
        self.title.is_none()
            && !self.pinned
            && !self.hidden
            && !self.archived
            && self.parent.is_none()
    }
}

/// A session as the list shows it: Claude Code's facts with Farmhand's overrides applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedSession {
    pub info: SessionInfo,
    pub title: String,
    pub pinned: bool,
    pub parent: Option<String>,
}

/// Why saving failed.
#[derive(Debug)]
pub enum SaveError {
    /// The settings file would be inside a Claude Code profile folder, where Farmhand never writes.
    InsideProfile(String),
    Io(io::Error),
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SaveError::InsideProfile(p) => write!(f, "{p} is inside a Claude Code profile folder"),
            SaveError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for SaveError {}

impl From<io::Error> for SaveError {
    fn from(e: io::Error) -> Self {
        SaveError::Io(e)
    }
}

/// All session metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MetaStore {
    entries: BTreeMap<String, SessionMeta>,
}

impl MetaStore {
    pub fn new() -> MetaStore {
        MetaStore::default()
    }

    pub fn get(&self, session_id: &str) -> SessionMeta {
        self.entries.get(session_id).cloned().unwrap_or_default()
    }

    /// Renames a session. Control characters and line breaks become spaces, the text is trimmed and
    /// cut at [`TITLE_LIMIT`]; an empty title removes the rename.
    pub fn rename(&mut self, session_id: &str, title: &str) {
        let cleaned: String = title
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        let cleaned: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
        let cleaned: String = cleaned.chars().take(TITLE_LIMIT).collect();
        self.update(session_id, |m| {
            m.title = (!cleaned.is_empty()).then_some(cleaned)
        });
    }

    pub fn pin(&mut self, session_id: &str, pinned: bool) {
        self.update(session_id, |m| m.pinned = pinned);
    }

    /// Records that `child` was started from `parent`. A session cannot be its own parent.
    pub fn set_parent(&mut self, child: &str, parent: Option<&str>) {
        let parent = parent.filter(|p| *p != child).map(str::to_owned);
        self.update(child, |m| m.parent = parent);
    }

    /// Archives a session in Farmhand's own settings, or brings it back (FR-36).
    pub fn archive(&mut self, session_id: &str, archived: bool) {
        self.update(session_id, |m| m.archived = archived);
    }

    pub fn is_archived(&self, session_id: &str) -> bool {
        self.get(session_id).archived
    }

    /// Hides a session from the list, or shows it again.
    pub fn hide(&mut self, session_id: &str, hidden: bool) {
        self.update(session_id, |m| m.hidden = hidden);
    }

    fn update(&mut self, session_id: &str, change: impl FnOnce(&mut SessionMeta)) {
        let mut meta = self.get(session_id);
        change(&mut meta);
        if meta.is_default() {
            self.entries.remove(session_id);
        } else {
            self.entries.insert(session_id.to_owned(), meta);
        }
    }

    /// Applies the overrides to a list from the store: hidden sessions drop out, pinned ones come
    /// first, each group newest activity first.
    pub fn overlay(&self, sessions: Vec<SessionInfo>) -> Vec<ListedSession> {
        let mut listed: Vec<ListedSession> = sessions
            .into_iter()
            .filter_map(|info| {
                let meta = self.get(&info.id);
                (!meta.hidden && !meta.archived).then(|| ListedSession {
                    title: meta.title.unwrap_or_else(|| info.title.clone()),
                    pinned: meta.pinned,
                    parent: meta.parent,
                    info,
                })
            })
            .collect();
        listed.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.info.last_time.cmp(&a.info.last_time))
                .then_with(|| a.info.id.cmp(&b.info.id))
        });
        listed
    }

    /// The settings form.
    pub fn to_json(&self) -> Value {
        json!({
            "version": 1,
            "sessions": self.entries.iter().map(|(id, m)| (id.clone(), json!({
                "title": m.title, "pinned": m.pinned, "hidden": m.hidden, "archived": m.archived, "parent": m.parent,
            }))).collect::<serde_json::Map<_, _>>(),
        })
    }

    /// Reads [`to_json`](Self::to_json) back; entries that do not parse are dropped.
    pub fn from_json(v: &Value) -> MetaStore {
        let mut store = MetaStore::new();
        for (id, e) in v["sessions"].as_object().into_iter().flatten() {
            let meta = SessionMeta {
                title: e["title"].as_str().map(str::to_owned),
                pinned: e["pinned"].as_bool().unwrap_or(false),
                hidden: e["hidden"].as_bool().unwrap_or(false),
                archived: e["archived"].as_bool().unwrap_or(false),
                parent: e["parent"].as_str().map(str::to_owned),
            };
            if !meta.is_default() {
                store.entries.insert(id.clone(), meta);
            }
        }
        store
    }

    /// Reads a settings file; a missing or broken file is an empty store.
    pub fn load(path: &Path) -> MetaStore {
        fs::read_to_string(path)
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map(|v| MetaStore::from_json(&v))
            .unwrap_or_default()
    }

    /// Writes the settings file (to a temporary file first, then renamed, so a crash never leaves
    /// half a file). Refuses a path inside any of `profile_folders`: Claude Code's files are not ours.
    pub fn save(&self, path: &Path, profile_folders: &[&Path]) -> Result<(), SaveError> {
        if profile_folders.iter().any(|p| path.starts_with(p)) {
            return Err(SaveError::InsideProfile(path.display().to_string()));
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temp = path.with_extension("tmp");
        fs::write(&temp, self.to_json().to_string())?;
        fs::rename(&temp, path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Dir {
            static N: AtomicU32 = AtomicU32::new(0);
            let p = std::env::temp_dir().join(format!(
                "farmhand-meta-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&p).expect("temp dir");
            Dir(p)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn info(id: &str, title: &str, last: &str) -> SessionInfo {
        SessionInfo {
            id: id.into(),
            project_key: "-p".into(),
            cwd: None,
            title: title.into(),
            renamed: false,
            first_time: None,
            last_time: Some(last.into()),
            message_count: 1,
            size: 1,
            modified_ms: 1,
        }
    }

    fn sample() -> Vec<SessionInfo> {
        vec![
            info("a", "Add a README", "2026-12-18T09:00:00Z"),
            info("b", "Fix the build", "2026-12-19T08:00:00Z"),
            info("c", "Plan the migration", "2026-12-16T10:00:00Z"),
        ]
    }

    fn titles(list: &[ListedSession]) -> Vec<&str> {
        list.iter().map(|s| s.title.as_str()).collect()
    }

    #[test]
    fn fr_10_a_rename_replaces_the_title_and_clearing_it_restores_claudes() {
        let mut m = MetaStore::new();
        m.rename("a", "Docs work");
        assert_eq!(
            titles(&m.overlay(sample())),
            ["Fix the build", "Docs work", "Plan the migration"]
        );
        m.rename("a", "   ");
        assert_eq!(
            titles(&m.overlay(sample())),
            ["Fix the build", "Add a README", "Plan the migration"]
        );
        assert_eq!(
            m,
            MetaStore::new(),
            "a cleared rename leaves no entry behind"
        );
    }

    #[test]
    fn fr_10_titles_are_one_clean_line_of_bounded_length() {
        let mut m = MetaStore::new();
        m.rename("a", "  two\nlines\twith\u{7}control  and   gaps ");
        assert_eq!(
            m.get("a").title.as_deref(),
            Some("two lines with control and gaps")
        );
        m.rename("a", &"x".repeat(500));
        assert_eq!(m.get("a").title.unwrap().chars().count(), TITLE_LIMIT);
    }

    #[test]
    fn fr_10_pinned_sessions_come_first_then_newest_first() {
        let mut m = MetaStore::new();
        m.pin("c", true);
        let list = m.overlay(sample());
        assert_eq!(
            titles(&list),
            ["Plan the migration", "Fix the build", "Add a README"]
        );
        assert_eq!(
            list.iter().map(|s| s.pinned).collect::<Vec<_>>(),
            [true, false, false]
        );
        m.pin("c", false);
        assert_eq!(
            titles(&m.overlay(sample())),
            ["Fix the build", "Add a README", "Plan the migration"]
        );
    }

    #[test]
    fn fh_3_delete_from_list_only_hides_and_can_be_undone() {
        let mut m = MetaStore::new();
        m.hide("b", true);
        assert_eq!(
            titles(&m.overlay(sample())),
            ["Add a README", "Plan the migration"]
        );
        m.hide("b", false);
        assert_eq!(m.overlay(sample()).len(), 3);
    }

    #[test]
    fn fr_10_settings_round_trip_and_survive_junk() {
        let mut m = MetaStore::new();
        m.rename("a", "Docs");
        m.pin("a", true);
        m.hide("b", true);
        assert_eq!(MetaStore::from_json(&m.to_json()), m);
        let junk = json!({"sessions": {"x": 5, "y": {"title": 3, "pinned": "yes"}, "z": {"pinned": true}}});
        let loaded = MetaStore::from_json(&junk);
        assert!(loaded.get("z").pinned);
        assert_eq!(loaded.get("x"), SessionMeta::default());
        assert_eq!(loaded.get("y"), SessionMeta::default());
        assert_eq!(MetaStore::from_json(&json!(null)), MetaStore::new());
    }

    #[test]
    fn fr_10_saved_settings_hold_ids_titles_and_flags_only() {
        let dir = Dir::new();
        let mut m = MetaStore::new();
        m.rename("a", "Docs");
        let file = dir.0.join("farmhand/sessions.json");
        m.save(&file, &[]).unwrap();
        assert_eq!(MetaStore::load(&file), m);
        assert!(
            !dir.0.join("farmhand/sessions.tmp").exists(),
            "no temporary file left"
        );
        assert_eq!(
            MetaStore::load(&dir.0.join("missing.json")),
            MetaStore::new()
        );
        fs::write(dir.0.join("broken.json"), "{not json").unwrap();
        assert_eq!(
            MetaStore::load(&dir.0.join("broken.json")),
            MetaStore::new()
        );
    }

    #[test]
    fn nfr_5_farmhand_never_saves_inside_a_claude_code_profile_folder() {
        let dir = Dir::new();
        let profile = dir.0.join(".claude-work");
        let inside = profile.join("farmhand-sessions.json");
        let err = MetaStore::new()
            .save(&inside, &[&profile, &dir.0.join(".claude")])
            .unwrap_err();
        assert!(matches!(err, SaveError::InsideProfile(_)));
        assert!(!profile.exists(), "nothing was created");
    }

    #[test]
    fn nfr_5_renaming_and_pinning_leave_claude_codes_store_untouched() {
        fn tree(p: &Path, out: &mut Vec<(PathBuf, u64)>) {
            for e in fs::read_dir(p).unwrap().flatten() {
                let meta = e.metadata().unwrap();
                if meta.is_dir() {
                    tree(&e.path(), out);
                } else {
                    out.push((e.path(), meta.len()));
                }
            }
        }
        let store =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/stores/two-profiles");
        let (mut before, mut after) = (Vec::new(), Vec::new());
        tree(&store, &mut before);
        let listed = farmhand_core::store::Store::open(&store.join("personal"), None)
            .unwrap()
            .list(None)
            .unwrap();
        let mut m = MetaStore::new();
        let id = listed[0].id.clone();
        m.rename(&id, "Renamed in Farmhand");
        m.pin(&id, true);
        let out = m.overlay(listed);
        assert_eq!(out[0].title, "Renamed in Farmhand");
        assert!(out[0].pinned);
        tree(&store, &mut after);
        before.sort();
        after.sort();
        assert_eq!(before, after);
    }

    #[test]
    fn fr_10_a_farmhand_rename_beats_claude_codes_own_custom_title() {
        let mut claude_titled = info("a", "Build failure", "2026-12-19T08:00:00Z");
        claude_titled.renamed = true;
        let mut m = MetaStore::new();
        assert_eq!(
            m.overlay(vec![claude_titled.clone()])[0].title,
            "Build failure"
        );
        m.rename("a", "Mine");
        assert_eq!(m.overlay(vec![claude_titled])[0].title, "Mine");
    }

    #[test]
    fn fr_34_a_parent_is_kept_shown_and_never_the_session_itself() {
        let mut m = MetaStore::new();
        m.set_parent("c", Some("p"));
        m.set_parent("self", Some("self"));
        let listed = m.overlay(vec![
            info("c", "C", "2026-01-01"),
            info("self", "S", "2026-01-02"),
        ]);
        assert_eq!(
            listed
                .iter()
                .find(|l| l.info.id == "c")
                .and_then(|l| l.parent.as_deref()),
            Some("p")
        );
        assert!(
            listed
                .iter()
                .all(|l| l.info.id != "self" || l.parent.is_none())
        );
        let back = MetaStore::from_json(&m.to_json());
        assert_eq!(back.get("c").parent.as_deref(), Some("p"));
        m.set_parent("c", None);
        assert_eq!(m, MetaStore::new());
    }
}
