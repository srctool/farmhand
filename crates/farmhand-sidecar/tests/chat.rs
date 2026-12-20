// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The chat runner against `fake-claude` (FR-2, FR-7, FR-8, FH-5).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use farmhand_core::stream::{Attachment, AttachmentKind, ChatEvent, UserMessage};
use farmhand_sidecar::chat::{ChatManager, ChatSpec, ChatState, Notice};

const TIMEOUT: Duration = Duration::from_secs(10);

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/streams")
}

/// `fake-claude` next to the test binary. `cargo test -p farmhand-sidecar` does not rebuild another
/// package's binary, so it is built (a no-op when current) once per test run.
fn fake_claude() -> PathBuf {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "-p", "fake-claude"])
            .status()
            .expect("cargo build");
        assert!(status.success(), "building fake-claude failed");
    });
    // Locate the binary from the workspace root, not from the test executable's
    // path, so it resolves the same way on every runner (honouring CARGO_TARGET_DIR).
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    let exe = target.join("debug").join(if cfg!(windows) {
        "fake-claude.exe"
    } else {
        "fake-claude"
    });
    assert!(exe.is_file(), "fake-claude not found at {}", exe.display());
    exe
}

struct Fixture {
    dir: PathBuf,
    record: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "farmhand-chat-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("temp dir");
        Fixture {
            record: dir.join("record.txt"),
            dir,
        }
    }

    fn spec(&self, stream: &str) -> ChatSpec {
        let mut spec = ChatSpec::new(self.dir.clone());
        spec.env = vec![
            (
                "FARMHAND_FAKE_FIXTURE".into(),
                fixtures()
                    .join(format!("{stream}.jsonl"))
                    .display()
                    .to_string(),
            ),
            (
                "FARMHAND_FAKE_RECORD".into(),
                self.record.display().to_string(),
            ),
        ];
        spec
    }

    fn record(&self) -> Vec<String> {
        std::fs::read_to_string(&self.record)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn wait_record(&self, pred: impl Fn(&[String]) -> bool) -> Vec<String> {
        let start = Instant::now();
        loop {
            let lines = self.record();
            if pred(&lines) || start.elapsed() > TIMEOUT {
                return lines;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn with(spec: &mut ChatSpec, key: &str, value: &str) {
    spec.env.push((key.into(), value.into()));
}

fn msg(text: &str) -> UserMessage {
    UserMessage {
        text: text.into(),
        ..UserMessage::default()
    }
}

/// Collects notices until `pred` matches one (included); panics on timeout.
fn until(rx: &Receiver<Notice>, pred: impl Fn(&Notice) -> bool) -> Vec<Notice> {
    let start = Instant::now();
    let mut seen = Vec::new();
    while let Some(left) = TIMEOUT.checked_sub(start.elapsed()) {
        match rx.recv_timeout(left) {
            Ok(n) => {
                let hit = pred(&n);
                seen.push(n);
                if hit {
                    return seen;
                }
            }
            Err(_) => break,
        }
    }
    panic!("timed out; saw {seen:#?}");
}

fn is_state(state: ChatState) -> impl Fn(&Notice) -> bool {
    move |n| matches!(n, Notice::State { state: s, .. } if *s == state)
}

fn states(notices: &[Notice]) -> Vec<ChatState> {
    notices
        .iter()
        .filter_map(|n| {
            if let Notice::State { state, .. } = n {
                Some(*state)
            } else {
                None
            }
        })
        .collect()
}

fn wait_inactive(m: &ChatManager) {
    let start = Instant::now();
    while m.active() > 0 && start.elapsed() < TIMEOUT {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn fr_2_a_chat_streams_a_turn_then_goes_idle_with_no_process() {
    let fx = Fixture::new();
    let (mut m, rx) = ChatManager::new(fake_claude());
    let (chat, session) = m.start(fx.spec("simple-reply"), &msg("ping")).unwrap();
    let notices = until(&rx, is_state(ChatState::Idle));
    assert_eq!(
        states(&notices),
        [ChatState::Starting, ChatState::Running, ChatState::Idle]
    );
    let events: Vec<&ChatEvent> = notices
        .iter()
        .filter_map(|n| {
            if let Notice::Event { event, .. } = n {
                Some(event)
            } else {
                None
            }
        })
        .collect();
    assert!(matches!(events[0], ChatEvent::User { text, .. } if text == "ping"));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ChatEvent::Text { markdown, .. } if markdown == "pong"))
    );
    assert!(notices.iter().all(|n| matches!(n, Notice::Event { chat_id, .. } | Notice::Servers { chat_id, .. } | Notice::Commands { chat_id, .. } | Notice::State { chat_id, .. } if *chat_id == chat)));
    wait_inactive(&m);
    assert_eq!(m.active(), 0, "an idle chat has no process (FH-5)");
    assert_eq!(m.session_id(&chat).as_deref(), Some(session.as_str()));
}

#[test]
fn fr_2_the_process_gets_headless_flags_a_chosen_session_id_the_project_root_and_the_message() {
    let fx = Fixture::new();
    let (mut m, rx) = ChatManager::new(fake_claude());
    let (_, session) = m
        .start(fx.spec("simple-reply"), &msg("hello there"))
        .unwrap();
    until(&rx, is_state(ChatState::Idle));
    let rec = fx.wait_record(|l| l.iter().any(|x| x.starts_with("stdin ")));
    let argv = rec
        .iter()
        .find(|l| l.starts_with("argv "))
        .expect("argv recorded");
    for want in [
        "-p",
        "--input-format stream-json",
        "--output-format stream-json",
        "--verbose",
    ] {
        assert!(argv.contains(want), "{want} missing: {argv}");
    }
    assert!(argv.contains(&format!("--session-id {session}")), "{argv}");
    assert!(
        rec.contains(&"env CLAUDE_CONFIG_DIR=UNSET".to_owned()),
        "default profile leaves it unset: {rec:?}"
    );
    let cwd = rec
        .iter()
        .find_map(|l| l.strip_prefix("cwd "))
        .expect("cwd recorded");
    assert_eq!(
        std::fs::canonicalize(cwd).unwrap(),
        std::fs::canonicalize(&fx.dir).unwrap()
    );
    let stdin = rec
        .iter()
        .find_map(|l| l.strip_prefix("stdin "))
        .expect("user line recorded");
    assert!(
        stdin.contains("\"type\":\"user\"") && stdin.contains("hello there"),
        "{stdin}"
    );
}

#[test]
fn fr_2_a_profiles_config_dir_reaches_the_process_exactly() {
    let fx = Fixture::new();
    let mut spec = fx.spec("simple-reply");
    spec.config_dir = Some("/home/me/.claude-work/".into());
    let (mut m, rx) = ChatManager::new(fake_claude());
    m.start(spec, &msg("x")).unwrap();
    until(&rx, is_state(ChatState::Idle));
    assert!(
        fx.record()
            .contains(&"env CLAUDE_CONFIG_DIR=/home/me/.claude-work/".to_owned())
    );
}

#[test]
fn fr_8_an_idle_chat_resumes_its_session_in_a_new_process() {
    let fx = Fixture::new();
    let (mut m, rx) = ChatManager::new(fake_claude());
    let (chat, session) = m.start(fx.spec("simple-reply"), &msg("one")).unwrap();
    until(&rx, is_state(ChatState::Idle));
    wait_inactive(&m);
    m.send(&chat, &msg("two")).unwrap();
    let notices = until(&rx, is_state(ChatState::Idle));
    assert_eq!(
        states(&notices),
        [ChatState::Starting, ChatState::Running, ChatState::Idle]
    );
    let rec = fx.wait_record(|l| l.iter().filter(|x| x.starts_with("argv ")).count() == 2);
    let argvs: Vec<&String> = rec.iter().filter(|l| l.starts_with("argv ")).collect();
    assert!(argvs[0].contains("--session-id") && !argvs[0].contains("--resume"));
    assert!(
        argvs[1].contains(&format!("--resume {session}")) && !argvs[1].contains("--session-id"),
        "{}",
        argvs[1]
    );
}

#[test]
fn fr_8_a_chat_opened_on_an_existing_session_resumes_it_on_the_first_message() {
    let fx = Fixture::new();
    let (mut m, rx) = ChatManager::new(fake_claude());
    let chat = m.open(
        fx.spec("simple-reply"),
        "11111111-2222-4333-8444-555555555555",
    );
    assert_eq!(m.active(), 0, "opening starts nothing");
    m.send(&chat, &msg("continue")).unwrap();
    until(&rx, is_state(ChatState::Idle));
    assert!(
        fx.record().iter().any(|l| l.starts_with("argv ")
            && l.contains("--resume 11111111-2222-4333-8444-555555555555"))
    );
}

#[test]
fn fr_7_stop_interrupts_the_turn_and_the_chat_stays_resumable() {
    let fx = Fixture::new();
    let mut spec = fx.spec("tool-edit-bash");
    with(&mut spec, "FARMHAND_FAKE_HOLD", "1");
    with(&mut spec, "FARMHAND_FAKE_INTERRUPT_OK", "1");
    let (mut m, rx) = ChatManager::new(fake_claude());
    let (chat, _) = m.start(spec, &msg("long job")).unwrap();
    until(
        &rx,
        |n| matches!(n, Notice::Event { event: ChatEvent::ToolUse { name, .. }, .. } if name == "Bash"),
    );
    assert_eq!(m.active(), 1);
    m.stop(&chat).unwrap();
    let notices = until(&rx, |n| {
        matches!(
            n,
            Notice::State {
                state: ChatState::Idle | ChatState::Exited,
                ..
            }
        )
    });
    assert_eq!(
        states(&notices).last(),
        Some(&ChatState::Idle),
        "the turn ended through the interrupt, not a kill"
    );
    assert!(
        fx.wait_record(|l| l.iter().any(|x| x.contains("\"subtype\":\"interrupt\"")))
            .iter()
            .any(|x| x.starts_with("stdin ") && x.contains("interrupt"))
    );
    wait_inactive(&m);
    // Still resumable.
    m.send(&chat, &msg("next")).unwrap();
    until(&rx, |n| {
        matches!(
            n,
            Notice::State {
                state: ChatState::Running,
                ..
            }
        )
    });
}

#[test]
fn fr_7_a_turn_that_ignores_the_interrupt_is_killed_after_the_grace_period() {
    let fx = Fixture::new();
    let mut spec = fx.spec("tool-edit-bash");
    with(&mut spec, "FARMHAND_FAKE_HOLD", "1"); // deaf: no FARMHAND_FAKE_INTERRUPT_OK
    let (mut m, rx) = ChatManager::new(fake_claude());
    let m = {
        let (chat, _) = m.start(spec, &msg("stuck")).unwrap();
        until(&rx, is_state(ChatState::Running));
        let m = m.with_stop_grace(Duration::from_millis(300));
        m.stop(&chat).unwrap();
        m
    };
    let notices = until(&rx, |n| {
        matches!(
            n,
            Notice::State {
                state: ChatState::Exited | ChatState::Idle,
                ..
            }
        )
    });
    assert_eq!(
        states(&notices).last(),
        Some(&ChatState::Exited),
        "killed, so the turn never ended"
    );
    wait_inactive(&m);
    assert_eq!(m.active(), 0);
    m.shutdown();
}

#[test]
fn fr_2_a_message_during_a_turn_goes_to_the_same_process() {
    let fx = Fixture::new();
    let mut spec = fx.spec("simple-reply");
    with(&mut spec, "FARMHAND_FAKE_HOLD", "1");
    let (mut m, rx) = ChatManager::new(fake_claude());
    let (chat, _) = m.start(spec, &msg("first")).unwrap();
    until(&rx, is_state(ChatState::Running));
    m.send(&chat, &msg("second")).unwrap();
    // Waits for the text, not just the line count: the fake writes a line in several pieces, so a
    // line that has begun ("stdin ") may not yet hold the message.
    let rec = fx.wait_record(|l| {
        l.iter().filter(|x| x.starts_with("stdin ")).count() == 2
            && l.iter().any(|x| x.contains("second"))
    });
    assert_eq!(
        rec.iter().filter(|l| l.starts_with("argv ")).count(),
        1,
        "one process for the chat"
    );
    assert_eq!(m.active(), 1);
    m.shutdown();
}

#[test]
fn fh_5_each_active_chat_has_its_own_process() {
    let fx = Fixture::new();
    let (mut m, rx) = ChatManager::new(fake_claude());
    let mut chats = Vec::new();
    for i in 0..3 {
        let mut spec = fx.spec("simple-reply");
        with(&mut spec, "FARMHAND_FAKE_HOLD", "1");
        with(&mut spec, "FARMHAND_FAKE_INTERRUPT_OK", "1");
        chats.push(m.start(spec, &msg(&format!("chat {i}"))).unwrap().0);
    }
    assert_eq!(m.active(), 3);
    assert_eq!(
        chats.iter().collect::<std::collections::HashSet<_>>().len(),
        3
    );
    for c in &chats {
        m.stop(c).unwrap();
    }
    let mut idle = 0;
    while idle < 3 {
        until(&rx, is_state(ChatState::Idle));
        idle += 1;
    }
    wait_inactive(&m);
    assert_eq!(m.active(), 0);
}

#[test]
fn farmhand_chat_run_exited_a_process_that_ends_mid_turn_reports_its_stderr() {
    let fx = Fixture::new();
    let mut spec = fx.spec("exit-midway");
    with(&mut spec, "FARMHAND_FAKE_STDERR", "boom: something broke");
    let (mut m, rx) = ChatManager::new(fake_claude());
    m.start(spec, &msg("x")).unwrap();
    let notices = until(&rx, is_state(ChatState::Exited));
    let Some(Notice::State {
        stderr_tail,
        exit_code,
        ..
    }) = notices.last()
    else {
        panic!("no state")
    };
    assert_eq!(stderr_tail, &["boom: something broke".to_owned()]);
    assert_eq!(*exit_code, Some(0));
    wait_inactive(&m);
    assert_eq!(m.active(), 0);
}

#[test]
fn a_missing_claude_is_a_typed_error_and_leaves_no_chat_behind() {
    let (mut m, _rx) = ChatManager::new(PathBuf::from("/definitely/not/claude"));
    let err = m
        .start(ChatSpec::new(std::env::temp_dir()), &msg("x"))
        .unwrap_err();
    assert_eq!(err.code(), "farmhand-claude-find-notFound");
    assert_eq!(m.active(), 0);
}

#[test]
fn unknown_chats_and_unsupported_messages_are_errors_not_panics() {
    let fx = Fixture::new();
    let (mut m, _rx) = ChatManager::new(fake_claude());
    assert_eq!(
        m.send("nope", &msg("x")).unwrap_err().code(),
        "farmhand-chat-find-notFound"
    );
    assert_eq!(
        m.stop("nope").unwrap_err().code(),
        "farmhand-chat-find-notFound"
    );
    let image = UserMessage {
        attachments: vec![Attachment {
            kind: AttachmentKind::Image,
            path: "/no/such/a.png".into(),
        }],
        ..UserMessage::default()
    };
    assert_eq!(
        m.start(fx.spec("simple-reply"), &image).unwrap_err().code(),
        "farmhand-chat-message-unsupported"
    );
}

/// With `FARMHAND_REAL_CLAUDE` set to a real `claude` (never in CI): a Haiku round trip and a resume.
#[test]
fn real_claude_smoke() {
    let Ok(claude) = std::env::var("FARMHAND_REAL_CLAUDE") else {
        return;
    };
    let fx = Fixture::new();
    let mut spec = ChatSpec::new(fx.dir.clone());
    spec.model = Some("haiku".into());
    let (mut m, rx) = ChatManager::new(PathBuf::from(claude));
    let (chat, _) = m.start(spec, &msg("Reply with exactly: pong")).unwrap();
    let first = until(&rx, is_state(ChatState::Idle));
    assert!(first.iter().any(|n| matches!(n, Notice::Event { event: ChatEvent::Text { markdown, .. }, .. } if markdown.contains("pong"))), "{first:#?}");
    wait_inactive(&m);
    m.send(
        &chat,
        &msg("What word did I ask you to reply with? One word."),
    )
    .unwrap();
    let second = until(&rx, is_state(ChatState::Idle));
    assert!(second.iter().any(|n| matches!(n, Notice::Event { event: ChatEvent::Text { markdown, .. }, .. } if markdown.to_lowercase().contains("pong"))), "{second:#?}");
    println!("real claude: started, streamed, went idle with no process, resumed with context");
}

#[test]
fn fr_15_added_folders_are_kept_for_the_chat_and_refused_when_wrong_or_foreign() {
    let fx = Fixture::new();
    let extra = fx.dir.join("extra");
    let foreign = fx.dir.join("foreign");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::create_dir_all(foreign.join("sub")).unwrap();
    let (mut m, _rx) = ChatManager::new(fake_claude());
    let mut mine = fx.spec("simple-reply");
    mine.profile_id = Some("personal".into());
    let mut theirs = fx.spec("simple-reply");
    theirs.root = foreign.clone();
    theirs.profile_id = Some("work".into());
    let chat = m.open(mine, "11111111-2222-4333-8444-555555555555");
    m.open(theirs, "22222222-2222-4333-8444-555555555555");
    let (_, added) = m.folders(&chat).unwrap();
    assert!(added.is_empty());
    let added = m.add_folder(&chat, &extra).unwrap();
    assert_eq!(added.len(), 1);
    for (bad, why) in [
        (extra.clone(), "already part"),
        (fx.dir.join("missing"), "not a folder"),
        (foreign.join("sub"), "another profile"),
        (fx.dir.clone(), "already part"),
        (fx.dir.parent().unwrap().to_owned(), "another profile"),
    ] {
        let e = m.add_folder(&chat, &bad).unwrap_err();
        assert_eq!(e.code(), "farmhand-chat-folder-refused");
        assert!(e.to_string().contains(why), "{e} should say {why}");
    }
    assert_eq!(m.folders(&chat).unwrap().1.len(), 1, "refusals add nothing");
}
