// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Reads a stored session (`<project>/<id>.jsonl`) as [`ChatEvent`]s for `farmhand.sessions.get` (FR-8).
//!
//! A stored file holds the same `user` and `assistant` lines as the live stream plus much else
//! (bookkeeping, hook output, snapshots, side-chain agent turns, compaction summaries). Only what a
//! person said and did is shown; everything else is skipped, not reported as `unsupported`: the file
//! is Claude Code's, not a protocol we promise to cover. The file is only read (FH-3).

use std::fs;
use std::io::{self, BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

use crate::stream::{ChatEvent, Decoder, Frame};

/// Lines longer than this (a pasted image, a huge tool output) are skipped, not parsed.
pub const LINE_LIMIT: usize = 8 * 1024 * 1024;

/// All shown events of a session file, oldest first.
pub fn read_events(path: &Path) -> io::Result<Vec<ChatEvent>> {
    let mut reader = BufReader::new(fs::File::open(path)?);
    let mut decoder = Decoder::new();
    let mut events = Vec::new();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        if reader.read_until(b'\n', &mut buf)? == 0 {
            break;
        }
        if buf.len() > LINE_LIMIT {
            continue;
        }
        let line = String::from_utf8_lossy(&buf);
        // Cheap filter first: most lines are not turns.
        if !line.contains("\"type\":\"user\"") && !line.contains("\"type\":\"assistant\"") {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim_end()) else {
            continue;
        };
        if hidden(&v) {
            continue;
        }
        for frame in decoder.decode_line(line.trim_end()) {
            if let Frame::Event(e) = frame
                && !matches!(e, ChatEvent::Unsupported { .. })
            {
                events.push(e);
            }
        }
    }
    Ok(events)
}

/// Lines that are in the file but not part of the conversation the user sees.
fn hidden(v: &Value) -> bool {
    [
        "isSidechain",
        "isMeta",
        "isCompactSummary",
        "isVisibleInTranscriptOnly",
    ]
    .iter()
    .any(|k| v[*k].as_bool().unwrap_or(false))
}

/// A window of `events`: `count` events from `from`, or the last `count` when `from` is `None`
/// (a chat opens at its end). Returns the window and the total.
pub fn window(
    events: Vec<ChatEvent>,
    from: Option<usize>,
    count: usize,
) -> (Vec<ChatEvent>, usize) {
    let total = events.len();
    let start = from
        .unwrap_or_else(|| total.saturating_sub(count))
        .min(total);
    (events.into_iter().skip(start).take(count).collect(), total)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn file(lines: &[Value]) -> std::path::PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "farmhand-transcript-{}-{}.jsonl",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        fs::write(&p, text).expect("write");
        p
    }

    fn user(text: &str) -> Value {
        json!({"type": "user", "message": {"role": "user", "content": text}})
    }

    #[test]
    fn fr_8_a_stored_conversation_reads_as_user_text_and_tool_events() {
        let p = file(&[
            json!({"type": "summary", "summary": "x"}),
            user("fix the bug"),
            json!({"type": "assistant", "message": {"id": "m1", "content": [
                {"type": "thinking", "thinking": "private", "signature": "s"},
                {"type": "text", "text": "Looking."},
                {"type": "tool_use", "id": "t1", "name": "Read", "input": {"file_path": "/a.rs"}}]}}),
            json!({"type": "user", "message": {"content": [
                {"type": "tool_result", "tool_use_id": "t1", "content": "fn main() {}"}]}}),
            json!({"type": "system", "subtype": "x"}),
            json!({"type": "file-history-snapshot"}),
        ]);
        let events = read_events(&p).expect("read");
        let _ = fs::remove_file(&p);
        assert_eq!(events.len(), 4, "{events:?}");
        assert!(matches!(&events[0], ChatEvent::User { text, .. } if text == "fix the bug"));
        assert!(matches!(&events[1], ChatEvent::Text { markdown, .. } if markdown == "Looking."));
        assert!(matches!(&events[2], ChatEvent::ToolUse { name, .. } if name == "Read"));
        assert!(matches!(&events[3], ChatEvent::ToolResult { id, ok: true, .. } if id == "t1"));
        assert!(
            !format!("{events:?}").contains("private"),
            "thinking is never shown"
        );
    }

    #[test]
    fn fr_8_side_chains_meta_and_compaction_lines_are_skipped_and_bad_lines_do_not_stop_the_read() {
        let mut side = user("agent work");
        side["isSidechain"] = json!(true);
        let mut meta = user("<system-reminder>");
        meta["isMeta"] = json!(true);
        let mut summary = user("This session is being continued");
        summary["isCompactSummary"] = json!(true);
        let p = file(&[side, meta, summary, user("real")]);
        fs::write(
            &p,
            format!(
                "{}not json {{\n\"type\":\"user\" broken\n",
                fs::read_to_string(&p).expect("read")
            ),
        )
        .expect("append");
        let events = read_events(&p).expect("read");
        let _ = fs::remove_file(&p);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], ChatEvent::User { text, .. } if text == "real"));
    }

    #[test]
    fn fr_8_a_long_tool_output_is_cut_like_in_a_live_chat() {
        let big = "x".repeat(20_000);
        let p = file(&[json!({"type": "user", "message": {"content": [
            {"type": "tool_result", "tool_use_id": "t", "content": big}]}})]);
        let events = read_events(&p).expect("read");
        let _ = fs::remove_file(&p);
        assert!(
            matches!(&events[0], ChatEvent::ToolResult { output, .. } if output.len() <= crate::stream::OUTPUT_LIMIT + 8)
        );
    }

    #[test]
    fn fr_8_the_window_starts_at_the_end_unless_a_start_is_given() {
        let ev: Vec<ChatEvent> = (0..10)
            .map(|i| ChatEvent::User {
                text: i.to_string(),
                attachments: vec![],
            })
            .collect();
        let text = |e: &ChatEvent| match e {
            ChatEvent::User { text, .. } => text.clone(),
            _ => String::new(),
        };
        let (last, total) = window(ev.clone(), None, 3);
        assert_eq!(
            (total, last.iter().map(text).collect::<Vec<_>>()),
            (10, vec!["7".into(), "8".into(), "9".into()])
        );
        let (mid, _) = window(ev.clone(), Some(2), 2);
        assert_eq!(mid.iter().map(text).collect::<Vec<_>>(), ["2", "3"]);
        let (none, _) = window(ev, Some(99), 5);
        assert!(none.is_empty());
    }

    /// Real-data check: `FARMHAND_REAL_SESSION=<file> cargo test -p farmhand-core real_session -- --ignored`.
    /// Prints only counts: a real session is private.
    #[test]
    #[ignore = "needs a real session file"]
    fn real_session_reads_without_unsupported_or_thinking() {
        let Ok(path) = std::env::var("FARMHAND_REAL_SESSION") else {
            return;
        };
        let events = read_events(Path::new(&path)).expect("read");
        assert!(!events.is_empty());
        eprintln!("real session: {} events", events.len());
    }
}
