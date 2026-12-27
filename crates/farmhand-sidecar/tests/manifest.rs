// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! What the manifest promises the host.

#[test]
fn m4_71_the_sidecar_may_ask_for_the_projects_folder() {
    let manifest = include_str!("../../../sprout.toml");
    assert!(manifest.contains(r#"direct = ["project"]"#));
}

#[test]
fn fr_25_the_manifest_makes_farmhand_window_scoped() {
    let manifest = include_str!("../../../sprout.toml");
    let scope = manifest
        .split("\n[")
        .find(|table| table.starts_with("scope]"))
        .expect("sprout.toml has no [scope] table");
    assert!(
        scope
            .lines()
            .any(|line| line.trim() == "state = \"window\"")
    );
}
