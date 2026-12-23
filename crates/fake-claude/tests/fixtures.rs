// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Recorded-session fixtures stay valid and scrubbed (AGENTS.md §4, Development › The fake `claude`).

use std::fs;
use std::path::PathBuf;

fn fixtures() -> Vec<(String, String)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/streams");
    let mut out = Vec::new();
    for entry in fs::read_dir(&dir).expect("fixtures dir") {
        let path = entry.expect("entry").path();
        if path.extension().is_some_and(|e| e == "jsonl") {
            let name = path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned();
            out.push((name, fs::read_to_string(&path).expect("read fixture")));
        }
    }
    out
}

#[test]
fn fixtures_exist_for_every_planned_stream() {
    let names: Vec<String> = fixtures().into_iter().map(|(n, _)| n).collect();
    for want in [
        "simple-reply",
        "tool-edit-bash",
        "permission-ask",
        "plan-tasks",
        "exit-midway",
    ] {
        assert!(
            names.iter().any(|n| n == &format!("{want}.jsonl")),
            "missing fixture {want}"
        );
    }
}

#[test]
fn every_fixture_line_is_a_json_object_with_a_type() {
    for (name, text) in fixtures() {
        for (i, line) in text.lines().enumerate() {
            assert!(
                line.starts_with("{\"type\":\"") && line.ends_with('}'),
                "{name}:{}: not a typed JSON object",
                i + 1
            );
        }
    }
}

#[test]
fn fixtures_hold_no_token_patterns_or_personal_paths() {
    // Prefixes of real credentials and of this machine; built by concatenation so this file passes its own scan.
    let bad = [
        concat!("sk-", "ant-"),
        concat!("gh", "p_"),
        concat!("eyJ", "h"),
        concat!("/Users", "/"),
        concat!("@", "gmail"),
        "accountUuid",
    ];
    for (name, text) in fixtures() {
        for pattern in bad {
            assert!(!text.contains(pattern), "{name} contains {pattern:?}");
        }
    }
}

#[test]
fn fr_1_version_flag_prints_a_version_line() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_fake-claude"))
        .arg("--version")
        .output()
        .expect("run");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        fake_claude::DEFAULT_VERSION
    );
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_fake-claude"))
        .arg("--version")
        .env("FARMHAND_FAKE_VERSION", "1.0.0 (Claude Code)")
        .output()
        .expect("run");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "1.0.0 (Claude Code)"
    );
}
