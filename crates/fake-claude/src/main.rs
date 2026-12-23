// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

use std::fs::OpenOptions;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use fake_claude::{Options, echo, interrupt_request_id, replay, split_at_result};

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // The same options through the environment, because Farmhand builds the real argv and a test
    // can only reach the fake through `FARMHAND_CLAUDE` and the environment.
    for (var, flag, takes_value) in [
        ("FARMHAND_FAKE_RECORD", "--fake-record", true),
        ("FARMHAND_FAKE_DELAY_MS", "--fake-delay-ms", true),
        ("FARMHAND_FAKE_HOLD", "--fake-hold", false),
        ("FARMHAND_FAKE_INTERRUPT_OK", "--fake-interrupt-ok", false),
    ] {
        if let Ok(value) = std::env::var(var) {
            args.push(flag.to_owned());
            if takes_value {
                args.push(value);
            }
        }
    }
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
    if claude_args.first().map(String::as_str) == Some("auth")
        && claude_args.get(1).map(String::as_str) == Some("status")
    {
        return auth_status(&mut out);
    }
    if claude_args.first().map(String::as_str) == Some("auth")
        && claude_args.get(1).map(String::as_str) == Some("login")
    {
        return auth_login(opts, claude_args);
    }
    if claude_args.first().map(String::as_str) == Some("remote-control") {
        return remote_control(opts, claude_args);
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
        let config = std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| "UNSET".to_owned());
        writeln!(f, "env CLAUDE_CONFIG_DIR={config}")?;
        writeln!(
            f,
            "cwd {}",
            std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        )?;
    }
    if let Ok(text) = std::env::var("FARMHAND_FAKE_STDERR") {
        eprintln!("{text}");
    }
    let fixture = match &opts.fixture {
        Some(path) => std::fs::read_to_string(path)?,
        None => {
            return Err(io::Error::other(
                "no fixture: pass --fake-fixture or set FARMHAND_FAKE_FIXTURE",
            ));
        }
    };
    // A real `claude -p --input-format stream-json` reads the first user line before it answers,
    // and keeps reading while it does: one thread records every stdin line and forwards them.
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            if let Some(f) = record.as_mut() {
                let _ = writeln!(f, "stdin {line}");
            }
            let _ = tx.send(line);
        }
    });
    // Wait for the first line (or the end of stdin) so the sender never writes into a closed pipe.
    let _ = rx.recv_timeout(std::time::Duration::from_secs(5));
    if !opts.hold {
        replay(&fixture, &mut out, opts)?;
        return Ok(());
    }
    let (head, tail) = split_at_result(&fixture);
    replay(head, &mut out, opts)?;
    // Held: wait for an interrupt (when allowed). Ending stdin ends the wait, like `claude` does.
    while let Ok(line) = rx.recv() {
        let Some(request_id) = interrupt_request_id(&line) else {
            continue;
        };
        if opts.interrupt_ok {
            writeln!(
                out,
                "{{\"type\":\"control_response\",\"response\":{{\"subtype\":\"success\",\"request_id\":\"{request_id}\",\"response\":{{}}}}}}"
            )?;
            out.flush()?;
            replay(tail, &mut out, opts)?;
            return Ok(());
        }
    }
    Ok(())
}

/// `claude auth status --json`. The answer comes from `fake-auth.json` in the profile's
/// `CLAUDE_CONFIG_DIR` (so one test can give each profile its own state), else from
/// `FARMHAND_FAKE_AUTH`. With neither it fails with no output, like a `claude` that cannot answer.
fn auth_status(out: &mut impl Write) -> io::Result<()> {
    let from_dir = std::env::var("CLAUDE_CONFIG_DIR").ok().and_then(|d| {
        std::fs::read_to_string(std::path::Path::new(&d).join("fake-auth.json")).ok()
    });
    match from_dir.or_else(|| std::env::var("FARMHAND_FAKE_AUTH").ok()) {
        Some(text) => writeln!(out, "{text}"),
        None => Err(io::Error::other(
            "no fake-auth.json and no FARMHAND_FAKE_AUTH",
        )),
    }
}

/// `claude auth login`: after `FARMHAND_FAKE_LOGIN_MS` (the user in the browser) it signs the profile
/// in by writing `fake-auth.json` in its `CLAUDE_CONFIG_DIR`, like the real one writes its login.
/// With `FARMHAND_FAKE_LOGIN_FAIL` set it gives up with exit code 1 instead. Never talks to a network.
fn auth_login(opts: &Options, claude_args: &[String]) -> io::Result<()> {
    if let Some(path) = &opts.record {
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(f, "login argv {}", claude_args.join(" "))?;
        writeln!(
            f,
            "login env CLAUDE_CONFIG_DIR={}",
            std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| "UNSET".to_owned())
        )?;
    }
    let wait: u64 = std::env::var("FARMHAND_FAKE_LOGIN_MS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    std::thread::sleep(std::time::Duration::from_millis(wait));
    if std::env::var_os("FARMHAND_FAKE_LOGIN_FAIL").is_some() {
        std::process::exit(1);
    }
    let dir = std::env::var("CLAUDE_CONFIG_DIR").map_err(|_| io::Error::other("no config dir"))?;
    std::fs::write(
        std::path::Path::new(&dir).join("fake-auth.json"),
        r#"{"loggedIn":true,"email":"person@example.test","loginExpiresAt":"2999-01-01T00:00:00Z"}"#,
    )
}

/// `claude remote-control`: records how it was started (argv, config folder, working folder, pid),
/// then stays up until it is killed, like the real one. Never talks to a network.
fn remote_control(opts: &Options, claude_args: &[String]) -> io::Result<()> {
    if let Some(path) = &opts.record {
        let mut f = OpenOptions::new().create(true).append(true).open(path)?;
        writeln!(f, "remote argv {}", claude_args.join(" "))?;
        writeln!(
            f,
            "remote env CLAUDE_CONFIG_DIR={}",
            std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_else(|_| "UNSET".to_owned())
        )?;
        writeln!(
            f,
            "remote cwd {}",
            std::env::current_dir()
                .map(|p| p.display().to_string())
                .unwrap_or_default()
        )?;
        writeln!(f, "remote pid {}", std::process::id())?;
    }
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
