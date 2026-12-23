// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Replays a recorded `stream-json` session on stdout, one line at a time, ignoring whatever
//! arguments a real `claude` would take. Tests point Farmhand at it with `FARMHAND_CLAUDE`.
//!
//! The `--fake-*` flags are ours; anything else on the command line is accepted and (when
//! `--fake-record` is set) written down, so tests can assert the argv Farmhand built.

use std::io::{self, BufRead, Write};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What `fake-claude --version` prints unless `$FARMHAND_FAKE_VERSION` says otherwise: the minimum Farmhand supports.
pub const DEFAULT_VERSION: &str = "2.1.351 (Claude Code)";

/// What the fake does, parsed from `--fake-*` flags.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Options {
    /// Recorded session to replay (`--fake-fixture`, or `$FARMHAND_FAKE_FIXTURE`).
    pub fixture: Option<String>,
    /// Prefix every line with the send time in microseconds since the epoch and a tab (`--fake-stamp`).
    pub stamp: bool,
    /// Pause between lines, in milliseconds (`--fake-delay-ms`).
    pub delay_ms: u64,
    /// Append the argv, then every stdin line, to this file (`--fake-record`).
    pub record: Option<String>,
    /// Copy stdin to stdout line by line instead of replaying: a stand-in for the host (`--fake-echo`).
    pub echo: bool,
    /// Stop before the `result` line and wait for stdin (`--fake-hold`, env `FARMHAND_FAKE_HOLD`).
    pub hold: bool,
    /// While holding, answer an interrupt request and finish the turn (`--fake-interrupt-ok`).
    /// Without it the fake ignores interrupts, like a stuck `claude`.
    pub interrupt_ok: bool,
}

impl Options {
    /// Parses `args` (without the program name). Unknown arguments are returned as the argv a
    /// real `claude` would have seen.
    pub fn parse(args: &[String], env_fixture: Option<String>) -> (Options, Vec<String>) {
        let mut o = Options {
            fixture: env_fixture,
            ..Options::default()
        };
        let mut rest = Vec::new();
        let mut it = args.iter();
        while let Some(a) = it.next() {
            match a.as_str() {
                "--fake-fixture" => o.fixture = it.next().cloned(),
                "--fake-record" => o.record = it.next().cloned(),
                "--fake-delay-ms" => {
                    o.delay_ms = it.next().and_then(|v| v.parse().ok()).unwrap_or(0)
                }
                "--fake-stamp" => o.stamp = true,
                "--fake-echo" => o.echo = true,
                "--fake-hold" => o.hold = true,
                "--fake-interrupt-ok" => o.interrupt_ok = true,
                _ => rest.push(a.clone()),
            }
        }
        (o, rest)
    }
}

/// Microseconds since the Unix epoch; the same clock on both ends of a same-machine pipe.
pub fn now_micros() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros())
}

/// Splits a fixture at its first `result` line: the turn's body and the lines that end it.
pub fn split_at_result(fixture: &str) -> (&str, &str) {
    let mut offset = 0;
    for line in fixture.split_inclusive('\n') {
        if line.starts_with("{\"type\":\"result\"") {
            return fixture.split_at(offset);
        }
        offset += line.len();
    }
    (fixture, "")
}

/// The `request_id` of a stdin control request, if the line is an interrupt.
pub fn interrupt_request_id(line: &str) -> Option<String> {
    if !line.contains("\"subtype\":\"interrupt\"") {
        return None;
    }
    let rest = line.split("\"request_id\":\"").nth(1)?;
    Some(rest.split('"').next()?.to_owned())
}

/// Writes each non-empty line of `fixture` to `out`, flushing after every line as a real
/// `claude` does, so a reader sees them as they are "produced".
pub fn replay<W: Write>(fixture: &str, out: &mut W, opts: &Options) -> io::Result<usize> {
    let mut n = 0;
    for line in fixture.lines().filter(|l| !l.trim().is_empty()) {
        if n > 0 && opts.delay_ms > 0 {
            std::thread::sleep(Duration::from_millis(opts.delay_ms));
        }
        if opts.stamp {
            write!(out, "{}\t", now_micros())?;
        }
        writeln!(out, "{line}")?;
        out.flush()?;
        n += 1;
    }
    Ok(n)
}

/// Copies `input` to `out` line by line, flushing each, until EOF.
pub fn echo<R: BufRead, W: Write>(input: R, out: &mut W) -> io::Result<()> {
    for line in input.lines() {
        writeln!(out, "{}", line?)?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parse_splits_our_flags_from_claudes() {
        let (o, rest) = Options::parse(
            &args(&[
                "-p",
                "--resume",
                "abc",
                "--fake-stamp",
                "--fake-delay-ms",
                "5",
                "--fake-fixture",
                "x.jsonl",
            ]),
            None,
        );
        assert!(o.stamp);
        assert_eq!(o.delay_ms, 5);
        assert_eq!(o.fixture.as_deref(), Some("x.jsonl"));
        assert_eq!(rest, args(&["-p", "--resume", "abc"]));
    }

    #[test]
    fn replay_skips_blank_lines_and_stamps_on_request() {
        let mut out = Vec::new();
        let n = replay(
            "{\"a\":1}\n\n{\"b\":2}\n",
            &mut out,
            &Options {
                stamp: true,
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(n, 2);
        let text = String::from_utf8(out).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0]
                .split_once('\t')
                .is_some_and(|(t, json)| t.parse::<u128>().is_ok() && json == "{\"a\":1}")
        );
    }

    #[test]
    fn the_fixture_splits_before_its_result_line() {
        let (head, tail) = split_at_result("{\"type\":\"a\"}\n{\"type\":\"result\",\"x\":1}\n");
        assert_eq!(
            (head, tail),
            ("{\"type\":\"a\"}\n", "{\"type\":\"result\",\"x\":1}\n")
        );
        assert_eq!(
            split_at_result("{\"type\":\"a\"}\n"),
            ("{\"type\":\"a\"}\n", "")
        );
    }

    #[test]
    fn interrupts_are_recognised_with_their_request_id() {
        let line =
            r#"{"type":"control_request","request_id":"req-7","request":{"subtype":"interrupt"}}"#;
        assert_eq!(interrupt_request_id(line).as_deref(), Some("req-7"));
        assert_eq!(interrupt_request_id(r#"{"type":"user"}"#), None);
    }

    #[test]
    fn echo_copies_lines() {
        let mut out = Vec::new();
        echo("one\ntwo\n".as_bytes(), &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "one\ntwo\n");
    }
}
