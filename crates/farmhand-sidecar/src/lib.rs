// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar's library half: the chat runner now, RPC wiring and the permission bridge next (M1-5, M1-6).

pub mod chat;
pub mod permission;

pub mod meta;

/// The sidecar's name, as the manifest's `[sidecar] command` spells it.
pub const NAME: &str = "farmhand-sidecar";

#[cfg(test)]
mod tests {
    use super::NAME;

    #[test]
    fn name_matches_the_manifest_command() {
        let manifest = include_str!("../../../sprout.toml");
        assert!(manifest.contains(&format!("command = \"bin/{NAME}\"")));
    }
}
