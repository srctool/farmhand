// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Archived sessions (FR-36, FH-17). Two sources, both read-only for Claude Code's and Claude
//! desktop's files:
//! - Farmhand's own archive flag (kept in Farmhand's settings, see the sidecar's `meta`);
//! - Claude desktop's records, found in the M0-5 spike: one JSON file per session under
//!   `<Application Support>/Claude/claude-code-sessions/<account>/<org>/local_<id>.json`, with
//!   `isArchived`, `archiveSetAtMs`, `cliSessionId`, `title` and `cwd`.
//!
//! The desktop format is private and holds personal data in 100+ keys (M0-5): only the five keys
//! above are read and nothing else is kept. A missing, unreadable or unexpected folder means "no
//! desktop archive", never an error.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

/// How deep under the records folder to look (account / org / file), and how much to read.
const MAX_DEPTH: usize = 3;
const MAX_FILES: usize = 5000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
/// How much of one session's file is searched for text (FR-36); the rest is not looked at.
pub const MAX_SEARCH_BYTES: u64 = 8 * 1024 * 1024;

/// What is kept of one archived record of Claude desktop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopArchived {
    /// The id of Claude Code's own session file.
    pub session_id: String,
    pub title: Option<String>,
    pub cwd: Option<String>,
    pub archived_at_ms: Option<u64>,
}

/// The archived records under `dir`. Anything that does not read is skipped.
pub fn read_desktop(dir: &Path) -> Vec<DesktopArchived> {
    let mut found = Vec::new();
    let mut seen = 0usize;
    walk(dir, 0, &mut seen, &mut found);
    found.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    found.dedup_by(|a, b| a.session_id == b.session_id);
    found
}

fn walk(dir: &Path, depth: usize, seen: &mut usize, out: &mut Vec<DesktopArchived>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        if *seen >= MAX_FILES {
            return;
        }
        let path = entry.path();
        // `file_type` does not follow links: a link out of the folder is not walked.
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            if depth + 1 < MAX_DEPTH {
                walk(&path, depth + 1, seen, out);
            }
        } else if kind.is_file() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // `deleted_*` entries are sessions that were removed, not archived.
            if !name.starts_with("local_") || !name.ends_with(".json") {
                continue;
            }
            *seen += 1;
            if let Some(record) = read_record(&path) {
                out.push(record);
            }
        }
    }
}

fn read_record(path: &Path) -> Option<DesktopArchived> {
    if fs::metadata(path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let v: Value = serde_json::from_str(&fs::read_to_string(path).ok()?).ok()?;
    if v["isArchived"].as_bool() != Some(true) {
        return None;
    }
    let id = v["cliSessionId"].as_str().filter(|i| plain_id(i))?;
    Some(DesktopArchived {
        session_id: id.to_owned(),
        title: v["title"].as_str().map(str::to_owned),
        cwd: v["cwd"].as_str().map(str::to_owned),
        archived_at_ms: v["archiveSetAtMs"].as_u64(),
    })
}

/// An id that is safe to match against a file name in the store.
fn plain_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// What a text search of one session file found, and how much it read (for a search budget).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Searched {
    pub found: bool,
    pub bytes: u64,
}

/// Whether a stored session's messages hold every one of `words_lower` (already lower case; they
/// may be in different messages). Only message text is searched, not the keys and bookkeeping of
/// each line. Reads at most [`MAX_SEARCH_BYTES`].
pub fn text_contains_all(session_file: &Path, words_lower: &[String]) -> Searched {
    let none = Searched {
        found: false,
        bytes: 0,
    };
    let Ok(file) = fs::File::open(session_file) else {
        return none;
    };
    let mut missing: Vec<&String> = words_lower.iter().collect();
    let mut read = 0u64;
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        read += line.len() as u64 + 1;
        if read > MAX_SEARCH_BYTES {
            break;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let content = &v["message"]["content"];
        let texts: Vec<&str> = match content {
            Value::String(s) => vec![s.as_str()],
            Value::Array(blocks) => blocks.iter().filter_map(|b| b["text"].as_str()).collect(),
            _ => Vec::new(),
        };
        for text in texts {
            let lower = text.to_lowercase();
            missing.retain(|w| !lower.contains(w.as_str()));
        }
        if missing.is_empty() {
            return Searched {
                found: !words_lower.is_empty(),
                bytes: read,
            };
        }
    }
    Searched {
        found: false,
        bytes: read.min(MAX_SEARCH_BYTES),
    }
}

/// The words of a search box: lower case, split on spaces, empty ones dropped.
pub fn words(query: &str) -> Vec<String> {
    query.split_whitespace().map(str::to_lowercase).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp(name: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("farmhand-archive-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).expect("temp");
        p
    }

    #[test]
    fn fr_36_desktop_archived_records_give_five_facts_and_nothing_else() {
        let dir = temp("desktop");
        let org = dir.join("acct").join("org");
        fs::create_dir_all(&org).expect("org");
        let write = |name: &str, v: Value| fs::write(org.join(name), v.to_string()).expect("file");
        write(
            "local_a.json",
            serde_json::json!({"isArchived": true, "archiveSetAtMs": 5, "cliSessionId": "aaaa-1",
                "title": "Old plan", "cwd": "/work/demo", "prompt": "SECRET prompt", "branch": "x"}),
        );
        write(
            "local_b.json",
            serde_json::json!({"isArchived": false, "cliSessionId": "bbbb-2"}),
        );
        write(
            "deleted_c.json",
            serde_json::json!({"isArchived": true, "cliSessionId": "cccc-3"}),
        );
        write(
            "local_d.json",
            serde_json::json!({"isArchived": true, "cliSessionId": "../escape"}),
        );
        fs::write(org.join("local_e.json"), "not json").expect("junk");
        let got = read_desktop(&dir);
        assert_eq!(
            got,
            vec![DesktopArchived {
                session_id: "aaaa-1".into(),
                title: Some("Old plan".into()),
                cwd: Some("/work/demo".into()),
                archived_at_ms: Some(5)
            }]
        );
        assert!(!format!("{got:?}").contains("SECRET"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fr_36_a_missing_desktop_folder_is_no_archive_not_an_error() {
        assert!(read_desktop(Path::new("/no/such/folder/anywhere")).is_empty());
    }

    #[test]
    fn fr_36_text_search_looks_at_message_text_only() {
        let dir = temp("text");
        let file = dir.join("s.jsonl");
        fs::write(
            &file,
            [
                r#"{"type":"user","message":{"role":"user","content":"Please fix the Parser"}}"#,
                r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"Done with the lexer"}]}}"#,
                "garbage line",
            ]
            .join("\n"),
        )
        .expect("write");
        let has = |q: &str| text_contains_all(&file, &words(q)).found;
        assert!(has("parser"));
        assert!(has("LEXER"));
        assert!(has("parser lexer"), "words may be in different messages");
        assert!(!has("parser missing"));
        assert!(!has("assistant"), "keys are not text");
        assert!(!has("   "), "an empty search finds nothing here");
        assert!(!text_contains_all(Path::new("/no/such.jsonl"), &words("x")).found);
        let _ = fs::remove_dir_all(&dir);
    }
}
