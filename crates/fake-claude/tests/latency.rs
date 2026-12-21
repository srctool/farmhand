// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! M0-3 spike: latency from `claude` stdout to the view (NFR-1: under 100 ms).
//!
//! Pipeline, every hop a real OS pipe between real processes or threads:
//!   fake-claude (stamps each line) -> sidecar relay (parses, wraps as JSON-RPC)
//!   -> host stand-in (a second fake-claude in `--fake-echo` mode) -> view thread.
//! Not the real Croft host: the fake host does not exist yet. It measures our own hops, which is
//! the part Farmhand controls; the host's share is measured again once L2 ships.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::thread;

use fake_claude::now_micros;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../tests/fixtures/streams/simple-reply.jsonl"
);
const BIN: &str = env!("CARGO_BIN_EXE_fake-claude");
const ROUNDS: usize = 20;

fn percentile(sorted: &[u128], p: f64) -> u128 {
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted.get(idx).copied().unwrap_or(0)
}

#[test]
fn nfr_1_stdout_to_view_under_100ms() {
    let mut samples: Vec<u128> = Vec::new();
    for _ in 0..ROUNDS {
        let mut claude = Command::new(BIN)
            .args([
                "--fake-fixture",
                FIXTURE,
                "--fake-stamp",
                "--fake-delay-ms",
                "1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn fake claude");
        let mut host = Command::new(BIN)
            .arg("--fake-echo")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("spawn host stand-in");

        let mut host_in = host.stdin.take().expect("host stdin");
        let claude_out = claude.stdout.take().expect("claude stdout");
        // Sidecar relay: read a stamped line, wrap it as a JSON-RPC notification, send to the host.
        let relay = thread::spawn(move || {
            for line in BufReader::new(claude_out).lines().map_while(Result::ok) {
                let Some((stamp, json)) = line.split_once('\t') else {
                    continue;
                };
                let rpc = format!(
                    "{{\"jsonrpc\":\"2.0\",\"method\":\"srctool.farmhand.chat.event\",\"params\":{{\"sent\":{stamp},\"event\":{json}}}}}"
                );
                if writeln!(host_in, "{rpc}")
                    .and_then(|()| host_in.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        // View: read from the host and compute the age of each event on arrival.
        let host_out = host.stdout.take().expect("host stdout");
        let (tx, rx) = mpsc::channel();
        let view = thread::spawn(move || {
            for line in BufReader::new(host_out).lines().map_while(Result::ok) {
                let sent = line
                    .split("\"sent\":")
                    .nth(1)
                    .and_then(|r| r.split(',').next())
                    .and_then(|n| n.parse::<u128>().ok());
                if let Some(sent) = sent {
                    let _ = tx.send(now_micros().saturating_sub(sent));
                }
            }
        });
        relay.join().expect("relay");
        view.join().expect("view");
        claude.wait().expect("claude exit");
        host.wait().expect("host exit");
        samples.extend(rx.try_iter());
    }
    assert!(
        samples.len() >= ROUNDS,
        "no samples collected: {}",
        samples.len()
    );
    samples.sort_unstable();
    let (p50, p95, max) = (
        percentile(&samples, 0.5),
        percentile(&samples, 0.95),
        samples.last().copied().unwrap_or(0),
    );
    println!(
        "M0-3 latency over {} events: p50 {p50} us, p95 {p95} us, max {max} us",
        samples.len()
    );
    assert!(p95 < 100_000, "p95 {p95} us breaks NFR-1 (100 ms)");
}
