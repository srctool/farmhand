// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar's library half: the chat runner, the permission bridge, and the JSON-RPC handlers over
//! the Croft plugin API (`app`). Methods: `docs/design/03 - Protocol.md`.

pub mod app;
pub mod chat;
pub mod login;
pub mod meta;
pub mod permission;
pub mod remote;
pub mod spawn;
pub mod wire;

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
