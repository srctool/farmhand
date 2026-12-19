// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use fake_claude::{Options, echo, replay};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (opts, claude_args) = Options::parse(&args, std::env::var("FARMHAND_FAKE_FIXTURE").ok());
    match run(&opts, &claude_args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("fake-claude: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(opts: &Options, claude_args: &[String]) -> io::Result<()> {
    let stdout = io::stdout();
    let mut out = stdout.lock();
    if claude_args.iter().any(|a| a == "--version") {
        let version = std::env::var("FARMHAND_FAKE_VERSION")
            .unwrap_or_else(|_| fake_claude::DEFAULT_VERSION.to_owned());
        return writeln!(out, "{version}");
    }
    if opts.echo {
        return echo(io::stdin().lock(), &mut out);
    }
    let mut record = match &opts.record {
        Some(path) => Some(OpenOptions::new().create(true).append(true).open(path)?),
        None => None,
    };
    if let Some(f) = record.as_mut() {
        writeln!(f, "argv {}", claude_args.join(" "))?;
    }
    let fixture = match &opts.fixture {
        Some(path) => std::fs::read_to_string(path)?,
        None => {
            return Err(io::Error::other(
                "no fixture: pass --fake-fixture or set FARMHAND_FAKE_FIXTURE",
            ));
        }
    };
    // A real `claude -p --input-format stream-json` waits for user lines; record them without blocking the replay.
    if let Some(mut f) = record {
        std::thread::spawn(move || {
            for line in io::stdin().lock().lines().map_while(Result::ok) {
                let _ = writeln!(f, "stdin {line}");
            }
        });
    }
    replay(&fixture, &mut out, opts)?;
    Ok(())
}
