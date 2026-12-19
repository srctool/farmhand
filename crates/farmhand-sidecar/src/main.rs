// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Runs Farmhand's sidecar on stdin and stdout and exits with the plugin API's exit code.

use farmhand_sidecar::app::{App, Config, sprout};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let config = Config {
        lookup: farmhand_core::claude::Lookup::from_env(None),
        ..Config::default()
    };
    match sprout(App::new(config)).run_stdio().await {
        Ok(exit) => std::process::exit(exit.code()),
        Err(error) => {
            // stdout carries the protocol: log to stderr.
            eprintln!("farmhand-sidecar: {error}");
            std::process::exit(2);
        }
    }
}
