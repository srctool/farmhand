// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Runs Farmhand's sidecar on stdin and stdout and exits with the plugin API's exit code.
//!
//! Two runtimes (#66): this one reads the host's messages, one at a time and in order, which keeps a
//! started program's output in order; the pool runs the handlers, which may wait for Croft (a
//! program's start, its input) and so must not hold up the reading.

use farmhand_sidecar::app::{App, Config, sprout};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let pool = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("farmhand-pool")
        .enable_all()
        .build()
    {
        Ok(pool) => pool,
        Err(error) => {
            eprintln!("farmhand-sidecar: no runtime: {error}");
            std::process::exit(2);
        }
    };
    let config = Config {
        lookup: farmhand_core::claude::Lookup::from_env(None),
        pool: Some(pool.handle().clone()),
        ..Config::default()
    };
    let result = sprout(App::new(config)).run_stdio().await;
    // Stop what the pool still runs; a chat's process was ended with the app.
    pool.shutdown_background();
    match result {
        Ok(exit) => std::process::exit(exit.code()),
        Err(error) => {
            // stdout carries the protocol: log to stderr.
            eprintln!("farmhand-sidecar: {error}");
            std::process::exit(2);
        }
    }
}
