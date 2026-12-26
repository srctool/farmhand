// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar over a JSON-RPC pipe, played by a fake host (FR-6, FR-13, Protocol › Chats).

use std::path::{Path, PathBuf};
use std::time::Duration;

use croft_protocol::codec::MessageCodec;
use croft_protocol::handshake::{self, IdRef, InitializeParams, SproutInfo};
use croft_protocol::{Id, Message, Notification, Request, Response};
use farmhand_core::claude::Lookup;
use farmhand_sidecar::app::{App, Config, sprout};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf, duplex, split};
use tokio_util::codec::{FramedRead, FramedWrite};

const WAIT: Duration = Duration::from_secs(10);

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/streams")
}

fn fake_claude() -> PathBuf {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = std::process::Command::new(cargo)
            .args(["build", "-p", "fake-claude"])
            .status()
            .expect("cargo build");
        assert!(status.success());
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

struct Host {
    input: FramedRead<ReadHalf<DuplexStream>, MessageCodec>,
    output: FramedWrite<WriteHalf<DuplexStream>, MessageCodec>,
    next_id: i64,
    /// Every `events.publish` the sidecar made: (topic, payload).
    published: Vec<(String, Value)>,
    responses: Vec<Response>,
    /// What the user will answer to the next `ui.quickPick`, `ui.input` or `ui.confirm`, in order.
    answers: std::collections::VecDeque<Value>,
    storage: PathBuf,
}

impl Host {
    async fn send(&mut self, m: impl Into<Message>) {
        self.output.send(m.into()).await.expect("send");
    }

    /// Reads one message; answers the sidecar's own requests (`events.publish`, `storage.path`).
    async fn step(&mut self) {
        let next = tokio::time::timeout(WAIT, self.input.next())
            .await
            .expect("sidecar answers in time");
        match next.expect("open").expect("framing").expect("message") {
            Message::Request(r) => {
                let params = r.params.clone().unwrap_or(Value::Null);
                let result = match r.method.as_str() {
                    // Recorded under the method name, so a test can wait for it.
                    "switchers.setItems" | "switchers.setCurrent" | "ui.badge" | "ui.notify" => {
                        self.published.push((r.method.clone(), params.clone()));
                        Value::Null
                    }
                    "ui.quickPick" | "ui.input" | "ui.confirm" => {
                        self.published.push((r.method.clone(), params.clone()));
                        self.answers
                            .pop_front()
                            .expect("an answer for each question")
                    }
                    "events.publish" => {
                        self.published.push((
                            params["topic"].as_str().unwrap_or("").to_owned(),
                            params["payload"].clone(),
                        ));
                        Value::Null
                    }
                    "storage.path" => json!({"path": self.storage.display().to_string()}),
                    _ => Value::Null,
                };
                self.send(r.ok(result)).await;
            }
            Message::Response(r) => self.responses.push(r),
            Message::Notification(_) => {}
        }
    }

    async fn start_request(&mut self, method: &str, params: Value) -> Id {
        self.next_id += 1;
        let id = Id::Number(self.next_id);
        self.send(Request::new(self.next_id, method, Some(params)))
            .await;
        id
    }

    async fn response(&mut self, id: &Id) -> Response {
        loop {
            if let Some(i) = self
                .responses
                .iter()
                .position(|r| r.id.as_ref() == Some(id))
            {
                return self.responses.remove(i);
            }
            self.step().await;
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Response {
        let id = self.start_request(method, params).await;
        self.response(&id).await
    }

    /// Steps until a published event matches.
    async fn until(&mut self, pred: impl Fn(&str, &Value) -> bool) -> Value {
        loop {
            if let Some((_, v)) = self.published.iter().find(|(t, v)| pred(t, v)) {
                return v.clone();
            }
            self.step().await;
        }
    }
}

fn start(config: Config) -> Host {
    let (host_io, sidecar_io) = duplex(256 * 1024);
    let (read, write) = split(sidecar_io);
    tokio::spawn(sprout(App::new(config)).serve(read, write));
    let (read, write) = split(host_io);
    Host {
        input: FramedRead::new(read, MessageCodec::default()),
        output: FramedWrite::new(write, MessageCodec::default()),
        next_id: 0,
        published: Vec::new(),
        responses: Vec::new(),
        answers: Default::default(),
        storage: std::env::temp_dir().join(format!(
            "farmhand-rpc-test-{}-{}",
            std::process::id(),
            rand_id()
        )),
    }
}

fn rand_id() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

fn config(stream: &str, extra: &[(&str, &str)], storage: &Path) -> Config {
    let mut env = vec![(
        "FARMHAND_FAKE_FIXTURE".to_owned(),
        fixtures()
            .join(format!("{stream}.jsonl"))
            .display()
            .to_string(),
    )];
    env.extend(
        extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
    Config {
        lookup: Lookup {
            setting: Some(fake_claude()),
            env_override: None,
            path_var: None,
        },
        storage: Some(storage.to_owned()),
        croft: Some(PathBuf::from("/opt/croft")),
        extra_env: env,
        home: Some(storage.join("home")),
        text_search_budget: None,
        login_poll: Some(Duration::from_millis(20)),
        login_wait: Some(Duration::from_secs(5)),
        caffeinate: None,
        pool: None,
    }
}

async fn ready(stream: &str, extra: &[(&str, &str)]) -> Host {
    ready_with(stream, extra, |_| {}).await
}

async fn ready_with(stream: &str, extra: &[(&str, &str)], tweak: impl FnOnce(&mut Config)) -> Host {
    let storage = std::env::temp_dir().join(format!(
        "farmhand-rpc-storage-{}-{}",
        std::process::id(),
        rand_id()
    ));
    let mut config = config(stream, extra, &storage);
    tweak(&mut config);
    let mut host = start(config);
    host.storage = storage;
    let params = InitializeParams {
        api_version: croft_protocol::api_version(),
        sprout: SproutInfo {
            id: "srctool.farmhand".into(),
            version: "0.0.0".into(),
        },
        field: IdRef {
            id: "software".into(),
        },
        device: IdRef { id: "local".into() },
        locale: "en".into(),
        theme: json!({}),
    };
    host.request("initialize", serde_json::to_value(params).expect("json"))
        .await;
    host.send(handshake::initialized()).await;
    host
}

fn start_params(root: &Path) -> Value {
    json!({"root": root.display().to_string(), "profileId": "personal", "message": {"text": "hello", "attachments": [], "mentions": []}})
}

fn is_state(state: &'static str) -> impl Fn(&str, &Value) -> bool {
    move |t, v| t == "srctool.farmhand.chat.state" && v["state"] == state
}

#[tokio::test]
async fn fr_3_starting_a_chat_publishes_its_events_and_states_to_the_host() {
    let mut host = ready("simple-reply", &[]).await;
    let r = host
        .request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await;
    let result = r.outcome.expect("start works");
    assert!(result["chatId"].as_str().is_some() && result["sessionId"].as_str().is_some());
    host.until(is_state("idle")).await;
    let kinds: Vec<&str> = host
        .published
        .iter()
        .filter(|(t, _)| t == "srctool.farmhand.chat.event")
        .filter_map(|(_, v)| v["event"]["kind"].as_str())
        .collect();
    assert_eq!(kinds.first(), Some(&"user"));
    assert!(kinds.contains(&"text"), "{kinds:?}");
    let states: Vec<&str> = host
        .published
        .iter()
        .filter(|(t, _)| t == "srctool.farmhand.chat.state")
        .filter_map(|(_, v)| v["state"].as_str())
        .collect();
    assert_eq!(states, ["starting", "running", "idle"]);
}

#[tokio::test]
async fn fr_13_the_chat_gets_a_croft_mcp_config_for_its_field_and_the_permission_tool() {
    let mut host = ready("simple-reply", &[]).await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    host.until(is_state("idle")).await;
    let dir = host.storage.join("mcp");
    let file = std::fs::read_dir(&dir)
        .expect("mcp folder")
        .next()
        .expect("a config")
        .unwrap()
        .path();
    let config: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    assert_eq!(config["mcpServers"]["croft"]["command"], "/opt/croft");
    assert_eq!(
        config["mcpServers"]["croft"]["args"],
        json!(["mcp", "--field", "software"])
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_6_a_permission_call_waits_for_the_users_answer_then_returns_allow() {
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    let chat = host
        .published
        .iter()
        .find(|(t, _)| t == "srctool.farmhand.chat.state")
        .map(|(_, v)| v["chatId"].clone());
    let _ = chat;
    // Claude Code asks for the tool call it just made.
    let call = host
        .start_request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "touch x"}, "tool_use_id": "toolu_touch"}}))
        .await;
    let event = host
        .until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission")
        .await;
    assert_eq!(event["event"]["tool"], "Bash");
    let request_id = event["event"]["requestId"].as_str().unwrap().to_owned();
    host.until(is_state("waiting")).await;
    let answered = host
        .request(
            "farmhand.chat.permission",
            json!({"chatId": event["chatId"], "requestId": request_id, "answer": "allowOnce"}),
        )
        .await;
    assert_eq!(answered.outcome.unwrap(), json!({"applied": true}));
    let out = host
        .response(&call)
        .await
        .outcome
        .expect("mcp.call answered");
    let decision: Value = serde_json::from_str(out["output"].as_str().unwrap()).unwrap();
    assert_eq!(
        decision,
        json!({"behavior": "allow", "updatedInput": {"command": "touch x"}})
    );
}

#[tokio::test]
async fn fr_6_deny_reaches_claude_and_stop_denies_what_is_waiting() {
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    let call = host
        .start_request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "rm x"}, "tool_use_id": "toolu_touch"}}))
        .await;
    let event = host
        .until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission")
        .await;
    let chat = event["chatId"].clone();
    host.request("farmhand.chat.stop", json!({"chatId": chat}))
        .await
        .outcome
        .expect("stop");
    let out = host.response(&call).await.outcome.expect("answered");
    let decision: Value = serde_json::from_str(out["output"].as_str().unwrap()).unwrap();
    assert_eq!(decision["behavior"], "deny");
}

#[tokio::test]
async fn fr_6_a_call_with_an_unknown_tool_use_id_uses_the_only_running_chat() {
    let mut host = ready("simple-reply", &[("FARMHAND_FAKE_HOLD", "1")]).await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    host.until(is_state("running")).await;
    let call = host
        .start_request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "ls"}, "tool_use_id": "toolu_unknown"}}))
        .await;
    let event = host
        .until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission")
        .await;
    host.request(
        "farmhand.chat.permission",
        json!({"requestId": event["event"]["requestId"], "answer": "deny"}),
    )
    .await;
    let out = host.response(&call).await.outcome.expect("answered");
    assert!(out["output"].as_str().unwrap().contains("deny"));
    host.request("farmhand.chat.stop", json!({"chatId": event["chatId"]}))
        .await;
}

#[tokio::test]
async fn fr_6_a_call_that_cannot_be_matched_to_a_chat_is_denied_not_guessed() {
    let mut host = ready("simple-reply", &[]).await;
    let r = host
        .request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "ls"}, "tool_use_id": "toolu_nobody"}}))
        .await;
    let out = r.outcome.expect("answered");
    let decision: Value = serde_json::from_str(out["output"].as_str().unwrap()).unwrap();
    assert_eq!(decision["behavior"], "deny");
    assert!(decision["message"].as_str().unwrap().contains("which chat"));
}

#[tokio::test]
async fn protocol_errors_carry_farmhand_codes() {
    let mut host = ready("simple-reply", &[]).await;
    let r = host
        .request("mcp.call", json!({"tool": "other", "input": {}}))
        .await;
    assert!(r.outcome.is_err());
    let r = host
        .request(
            "farmhand.chat.send",
            json!({"chatId": "nope", "message": {"text": "x"}}),
        )
        .await;
    let e = r.outcome.unwrap_err();
    assert_eq!(
        e.error_data().and_then(|d| d.code).as_deref(),
        Some("farmhand-chat-find-notFound")
    );
    let r = host
        .request("farmhand.chat.start", json!({"profileId": "p"}))
        .await;
    assert!(r.outcome.is_err(), "root is required");
}

#[tokio::test]
async fn fr_1_check_reports_the_claude_it_found_or_the_farmhand_error() {
    let mut host = ready("simple-reply", &[]).await;
    let ok = host
        .request("farmhand.check", json!({}))
        .await
        .outcome
        .expect("fake claude is fine");
    assert_eq!(ok["supported"], true);
    let mut missing = start(Config {
        lookup: Lookup {
            setting: Some(PathBuf::from("/definitely/not/claude")),
            env_override: None,
            path_var: None,
        },
        ..Config::default()
    });
    missing
        .request("farmhand.check", json!({}))
        .await
        .outcome
        .expect_err("missing claude");
}

fn record_of(host: &Host) -> Vec<String> {
    std::fs::read_to_string(host.storage.join("record.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

async fn ready_recording(stream: &str, extra: &[(&str, &str)]) -> Host {
    // The record file sits in the storage folder, which the host owns and removes.
    let storage = std::env::temp_dir().join(format!(
        "farmhand-rpc-storage-{}-{}",
        std::process::id(),
        rand_id()
    ));
    std::fs::create_dir_all(&storage).expect("storage");
    let record = storage.join("record.txt").display().to_string();
    let mut all: Vec<(&str, &str)> = extra.to_vec();
    all.push(("FARMHAND_FAKE_RECORD", record.as_str()));
    let mut host = start(config(stream, &all, &storage));
    host.storage = storage;
    let params = InitializeParams {
        api_version: croft_protocol::api_version(),
        sprout: SproutInfo {
            id: "srctool.farmhand".into(),
            version: "0.0.0".into(),
        },
        field: IdRef {
            id: "software".into(),
        },
        device: IdRef { id: "local".into() },
        locale: "en".into(),
        theme: json!({}),
    };
    host.request("initialize", serde_json::to_value(params).expect("json"))
        .await;
    host.send(handshake::initialized()).await;
    host
}

#[tokio::test]
async fn fr_8_a_message_to_a_session_resumes_it_in_a_new_chat() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let sid = "0f4a9c1e-7b2d-4e6a-9c3b-5d8e1a2b3c4d";
    let r = host
        .request(
            "farmhand.chat.send",
            json!({"sessionId": sid, "root": std::env::temp_dir().display().to_string(), "profileId": "personal",
                   "message": {"text": "continue", "attachments": [], "mentions": []}}),
        )
        .await;
    let chat = r.outcome.expect("send by session works")["chatId"].clone();
    host.until(is_state("idle")).await;
    assert!(
        record_of(&host)
            .iter()
            .any(|l| l.starts_with("argv ") && l.contains(&format!("--resume {sid}")))
    );
    // The second message finds the same chat instead of opening another.
    let again = host
        .request(
            "farmhand.chat.send",
            json!({"sessionId": sid, "root": "/x", "message": {"text": "more"}}),
        )
        .await;
    assert_eq!(again.outcome.expect("second send")["chatId"], chat);
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_8_a_session_id_that_could_be_a_flag_is_refused() {
    let mut host = ready("simple-reply", &[]).await;
    for bad in ["--dangerously-skip-permissions", "a b", "../x", ""] {
        let r = host
            .request(
                "farmhand.chat.send",
                json!({"sessionId": bad, "root": "/x", "message": {"text": "x"}}),
            )
            .await;
        assert!(r.outcome.is_err(), "{bad:?}");
    }
}

#[tokio::test]
async fn fr_27_save_state_lists_chats_without_transcripts_and_says_which_run() {
    let mut host = ready("simple-reply", &[("FARMHAND_FAKE_HOLD", "1")]).await;
    let empty = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    assert_eq!(empty["state"], json!({"version": 1, "chats": []}));
    let root = std::env::temp_dir().display().to_string();
    host.request(
        "farmhand.chat.start",
        json!({"root": root, "profileId": "personal", "message": {"text": "go"}}),
    )
    .await
    .outcome
    .expect("start");
    host.until(is_state("running")).await;
    let saved = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    let chats = saved["state"]["chats"].as_array().expect("chats");
    assert_eq!(chats.len(), 1);
    assert_eq!(
        chats[0]["running"], true,
        "a running chat is reported so the host keeps Farmhand live"
    );
    assert_eq!(chats[0]["profileId"], "personal");
    assert_eq!(chats[0]["root"], root);
    let keys: Vec<&String> = chats[0].as_object().expect("object").keys().collect();
    assert_eq!(keys.len(), 5, "only ids, folder, field and flag: {keys:?}");
}

#[tokio::test]
async fn fr_27_restore_state_attaches_idle_chats_and_the_first_message_resumes_them() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let sid = "11111111-2222-4333-8444-555555555555";
    let root = std::env::temp_dir().display().to_string();
    host.request(
        "lifecycle.restoreState",
        json!({"state": {"version": 1, "chats": [
            {"sessionId": sid, "root": root, "profileId": "personal", "running": true},
            {"sessionId": "--bad", "root": root},
            {"root": root},
            "junk"
        ]}}),
    )
    .await
    .outcome
    .expect("restore never fails");
    // Nothing runs after a restore (idle chats hold no process, FH-5).
    assert!(record_of(&host).is_empty());
    let saved = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    assert_eq!(
        saved["state"]["chats"].as_array().map(Vec::len),
        Some(1),
        "only the good entry came back"
    );
    assert_eq!(saved["state"]["chats"][0]["running"], false);
    host.request(
        "farmhand.chat.send",
        json!({"sessionId": sid, "root": root, "message": {"text": "hi"}}),
    )
    .await
    .outcome
    .expect("send");
    host.until(is_state("idle")).await;
    assert!(
        record_of(&host)
            .iter()
            .any(|l| l.contains(&format!("--resume {sid}")))
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_27_a_state_of_another_version_or_shape_restores_nothing_and_does_not_fail() {
    let mut host = ready("simple-reply", &[]).await;
    for state in [
        json!({"version": 99, "chats": [{"sessionId": "a", "root": "/r"}]}),
        json!(null),
        json!("x"),
        json!({"version": 1}),
    ] {
        host.request("lifecycle.restoreState", json!({"state": state}))
            .await
            .outcome
            .expect("ok");
    }
    let saved = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    assert_eq!(saved["state"]["chats"], json!([]));
}

/// A fake `~/.claude` under the test's storage folder with the given sessions for `root`.
fn seed_sessions(host: &Host, root: &str, sessions: &[(&str, &str, &str)]) {
    let dir = host
        .storage
        .join("home/.claude/projects")
        .join(farmhand_core::store::encode_project_key(root));
    std::fs::create_dir_all(&dir).expect("project dir");
    for (id, prompt, time) in sessions {
        let line = json!({"type": "user", "cwd": root, "timestamp": time,
            "message": {"role": "user", "content": prompt}});
        std::fs::write(dir.join(format!("{id}.jsonl")), format!("{line}\n")).expect("session");
    }
}

#[tokio::test]
async fn fr_11_sessions_list_applies_rename_pin_and_search_and_survives_a_restart_of_the_state() {
    let mut host = ready("simple-reply", &[]).await;
    seed_sessions(
        &host,
        "/work/app",
        &[
            ("s1", "fix the login", "2026-12-01T10:00:00Z"),
            ("s2", "write docs", "2026-12-02T10:00:00Z"),
        ],
    );
    let list = |q: Value| json!({"root": "/work/app", "profileId": null, "query": q});
    let r = host
        .request("farmhand.sessions.list", list(json!(null)))
        .await
        .outcome
        .expect("list");
    let ids: Vec<&str> = r["sessions"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|s| s["id"].as_str())
        .collect();
    assert_eq!(ids, ["s2", "s1"], "newest first");
    host.request("farmhand.sessions.pin", json!({"id": "s1", "pinned": true}))
        .await
        .outcome
        .expect("pin");
    host.request(
        "farmhand.sessions.rename",
        json!({"id": "s2", "title": "Docs\nwork"}),
    )
    .await
    .outcome
    .expect("rename");
    let r = host
        .request("farmhand.sessions.list", list(json!(null)))
        .await
        .outcome
        .expect("list");
    assert_eq!(r["sessions"][0]["id"], "s1");
    assert_eq!(r["sessions"][0]["pinned"], true);
    assert_eq!(r["sessions"][1]["title"], "Docs work");
    let r = host
        .request("farmhand.sessions.list", list(json!("docs")))
        .await
        .outcome
        .expect("search");
    assert_eq!(r["sessions"].as_array().map(Vec::len), Some(1));
    // The overrides are on disk in the sprout's storage, never in the Claude folder.
    assert!(host.storage.join("sessions.json").is_file());
    assert!(!host.storage.join("home/.claude/sessions.json").exists());
    let bad = host
        .request(
            "farmhand.sessions.rename",
            json!({"id": "../x", "title": "t"}),
        )
        .await;
    assert!(bad.outcome.is_err());
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_34_a_chat_started_from_a_session_is_listed_under_it() {
    let mut host = ready("simple-reply", &[]).await;
    let root = std::env::temp_dir().display().to_string();
    let started = host
        .request(
            "farmhand.chat.start",
            json!({"root": root, "parentId": "parent-1", "message": {"text": "go"}}),
        )
        .await
        .outcome
        .expect("start");
    let child = started["sessionId"]
        .as_str()
        .expect("session id")
        .to_owned();
    host.until(is_state("idle")).await;
    seed_sessions(
        &host,
        &root,
        &[
            ("parent-1", "the plan", "2026-12-01T10:00:00Z"),
            (child.as_str(), "child work", "2026-12-01T11:00:00Z"),
        ],
    );
    let r = host
        .request(
            "farmhand.sessions.list",
            json!({"root": root, "profileId": null}),
        )
        .await
        .outcome
        .expect("list");
    let row = r["sessions"]
        .as_array()
        .expect("rows")
        .iter()
        .find(|s| s["id"] == child)
        .expect("child listed");
    assert_eq!(row["parentId"], "parent-1");
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_19_profiles_add_switch_update_remove_and_persist_without_touching_the_folder() {
    let mut host = ready("simple-reply", &[]).await;
    let work = host.storage.join("work-claude");
    std::fs::create_dir_all(&work).expect("folder");
    std::fs::write(work.join("keep.txt"), "x").expect("file");
    let add = |n: &str, f: Value| json!({"name": n, "icon": "home", "folder": f});
    host.request("farmhand.profiles.add", add("Personal", json!(null)))
        .await
        .outcome
        .expect("add 1");
    let w = host
        .request(
            "farmhand.profiles.add",
            add("Work", json!(work.display().to_string())),
        )
        .await
        .outcome
        .expect("add 2");
    let wid = w["profile"]["id"].as_str().expect("id").to_owned();
    assert!(
        host.request("farmhand.profiles.add", add("Work", json!(null)))
            .await
            .outcome
            .is_err(),
        "duplicate name"
    );
    assert!(
        host.request("farmhand.profiles.add", add("X", json!("/no/such/folder")))
            .await
            .outcome
            .is_err()
    );
    host.request("farmhand.profiles.switch", json!({"id": wid}))
        .await
        .outcome
        .expect("switch");
    host.request(
        "farmhand.profiles.update",
        json!({"id": wid, "name": "Job"}),
    )
    .await
    .outcome
    .expect("update");
    let l = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(l["current"], wid.as_str());
    assert_eq!(l["profiles"][1]["name"], "Job");
    assert_eq!(l["profiles"][1]["signedIn"], Value::Null, "not asked yet");
    assert!(host.storage.join("profiles.json").is_file());
    host.request("farmhand.profiles.remove", json!({"id": wid}))
        .await
        .outcome
        .expect("remove");
    assert!(
        work.join("keep.txt").is_file(),
        "a profile's folder is never deleted"
    );
    let l = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(l["profiles"].as_array().map(Vec::len), Some(1));
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_8_sessions_get_returns_a_window_of_the_stored_conversation() {
    let mut host = ready("simple-reply", &[]).await;
    let root = "/work/app";
    let dir = host
        .storage
        .join("home/.claude/projects")
        .join(farmhand_core::store::encode_project_key(root));
    std::fs::create_dir_all(&dir).expect("dir");
    let lines: Vec<String> = (0..5)
        .map(|i| json!({"type": "user", "cwd": root, "message": {"content": format!("m{i}")}}).to_string())
        .chain([json!({"type": "assistant", "message": {"id": "a", "content": [{"type": "text", "text": "ok"}]}}).to_string()])
        .collect();
    std::fs::write(dir.join("sess-1.jsonl"), lines.join("\n")).expect("file");
    let get = |extra: Value| {
        let mut p = json!({"profileId": null, "root": root, "id": "sess-1"});
        p.as_object_mut()
            .expect("object")
            .extend(extra.as_object().expect("object").clone());
        p
    };
    let r = host
        .request("farmhand.sessions.get", get(json!({"count": 2})))
        .await
        .outcome
        .expect("get");
    assert_eq!(r["total"], 6);
    assert_eq!(r["events"][0]["text"], "m4", "the last events by default");
    assert_eq!(r["events"][1]["kind"], "text");
    let r = host
        .request(
            "farmhand.sessions.get",
            get(json!({"fromEvent": 1, "count": 2})),
        )
        .await
        .outcome
        .expect("get");
    assert_eq!(r["events"][0]["text"], "m1");
    for bad in ["../sess-1", "nope", "a/b", ""] {
        let e = host
            .request("farmhand.sessions.get", get(json!({"id": bad})))
            .await;
        assert!(e.outcome.is_err(), "{bad:?}");
    }
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_16_to_18_context_outputs_connectors_and_compact_follow_the_chat() {
    let mut host = ready_recording("context-turn", &[]).await;
    let root = std::env::temp_dir().display().to_string();
    let started = host
        .request(
            "farmhand.chat.start",
            json!({"root": root, "message": {"text": "go"}}),
        )
        .await
        .outcome
        .expect("start");
    let chat = started["chatId"].clone();
    host.until(is_state("idle")).await;
    let ask = |m: &str| (m.to_owned(), json!({"chatId": chat}));
    let (m, p) = ask("farmhand.chat.context");
    let r = host.request(&m, p).await.outcome.expect("context");
    assert_eq!(r["usedTokens"], 40_000);
    assert_eq!(r["windowTokens"], 200_000);
    assert_eq!(r["percent"], 20.0);
    let (m, p) = ask("farmhand.chat.outputs");
    let r = host.request(&m, p).await.outcome.expect("outputs");
    let files = r["files"].as_array().expect("files");
    assert_eq!(
        files.len(),
        1,
        "a relative or root path is not a file: {files:?}"
    );
    assert_eq!(files[0]["created"], true);
    assert_eq!(
        files[0]["adds"],
        Value::Null,
        "line counts come with Graft (M2-2)"
    );
    let (m, p) = ask("farmhand.chat.connectors");
    let r = host.request(&m, p).await.outcome.expect("connectors");
    assert_eq!(
        r["servers"][0],
        json!({"name": "croft", "status": "connected", "needsSignIn": false, "tools": 1})
    );
    assert_eq!(r["servers"][1]["needsSignIn"], true);
    let (m, p) = ask("farmhand.chat.compact");
    host.request(&m, p).await.outcome.expect("compact");
    // The idle state of the first turn is already behind us: wait for the process to take the line.
    for _ in 0..100 {
        if record_of(&host).iter().any(|l| l.contains("/compact")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(
        record_of(&host).iter().any(|l| l.contains("/compact")),
        "{:?}",
        record_of(&host)
    );
    for method in [
        "farmhand.chat.context",
        "farmhand.chat.outputs",
        "farmhand.chat.connectors",
        "farmhand.chat.compact",
    ] {
        let e = host.request(method, json!({"chatId": "nope"})).await;
        assert!(e.outcome.is_err(), "{method}");
    }
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_20_profiles_status_reports_signed_in_unverified_signed_out_and_unreadable_per_profile()
{
    let mut host = ready("simple-reply", &[]).await;
    let email = "someone@example.test";
    let states = [
        (
            "In",
            Some(format!(
                r#"{{"loggedIn":true,"loginExpiresAt":"2027-01-13T07:03:26Z","email":"{email}"}}"#
            )),
        ),
        ("Unverified", Some(r#"{"loggedIn":true}"#.to_owned())),
        ("Out", Some(r#"{"loggedIn":false}"#.to_owned())),
        ("Garbled", Some("not json".to_owned())),
        ("Unknown", None),
    ];
    let mut ids = Vec::new();
    for (name, answer) in &states {
        let folder = host.storage.join(format!("claude-{name}"));
        std::fs::create_dir_all(&folder).expect("folder");
        if let Some(text) = answer {
            std::fs::write(folder.join("fake-auth.json"), text).expect("fake auth");
        }
        let added = host
            .request(
                "farmhand.profiles.add",
                json!({"name": name, "icon": "home", "folder": folder.display().to_string()}),
            )
            .await
            .outcome
            .expect("add");
        ids.push(added["profile"]["id"].as_str().expect("id").to_owned());
    }
    let status = |id: &str| json!({"id": id});
    let r = host
        .request("farmhand.profiles.status", status(&ids[0]))
        .await
        .outcome
        .expect("signed in");
    assert_eq!(r["signedIn"], true);
    assert_eq!(r["verified"], true);
    assert_eq!(r["account"], email);
    let r = host
        .request("farmhand.profiles.status", status(&ids[1]))
        .await
        .outcome
        .expect("unverified");
    assert_eq!(
        (&r["signedIn"], &r["verified"]),
        (&json!(true), &json!(false))
    );
    let r = host
        .request("farmhand.profiles.status", status(&ids[2]))
        .await
        .outcome
        .expect("signed out");
    assert_eq!(
        (&r["signedIn"], &r["verified"]),
        (&json!(false), &json!(true))
    );
    for id in &ids[3..] {
        let e = host
            .request("farmhand.profiles.status", status(id))
            .await
            .outcome
            .expect_err("no readable answer is an error, not a guess");
        assert!(
            format!("{e:?}").contains("farmhand-claude-auth-signedOut"),
            "{e:?}"
        );
    }
    // The list now shows what was asked, and nothing of it is written to disk (AGENTS 2).
    let l = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(l["profiles"][0]["signedIn"], true);
    for entry in std::fs::read_dir(&host.storage).expect("storage").flatten() {
        if entry.path().is_file() {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            assert!(
                !text.contains(email),
                "{} stores the account",
                entry.path().display()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_6_allow_for_this_chat_answers_the_next_call_without_asking_and_a_bad_answer_is_refused()
{
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    let ask = |command: &str| json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": command}, "tool_use_id": "toolu_touch"}});
    let call = host.start_request("mcp.call", ask("ls -la")).await;
    let event = host
        .until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission")
        .await;
    let request_id = event["event"]["requestId"].as_str().unwrap().to_owned();
    let bad = host
        .request(
            "farmhand.chat.permission",
            json!({"chatId": event["chatId"], "requestId": request_id, "answer": "always"}),
        )
        .await;
    assert!(bad.outcome.is_err(), "an unknown answer is not applied");
    let answered = host
        .request(
            "farmhand.chat.permission",
            json!({"chatId": event["chatId"], "requestId": request_id, "answer": "allowChat"}),
        )
        .await;
    assert_eq!(answered.outcome.unwrap(), json!({"applied": true}));
    let first = host.response(&call).await.outcome.expect("first call");
    let first: Value = serde_json::from_str(first["output"].as_str().unwrap()).unwrap();
    assert_eq!(first["behavior"], "allow");
    // The same program in the same chat is decided at once: the call returns with no answer given.
    let second = host
        .request("mcp.call", ask("ls src"))
        .await
        .outcome
        .expect("second call");
    let second: Value = serde_json::from_str(second["output"].as_str().unwrap()).unwrap();
    assert_eq!(second["behavior"], "allow");
    // Answering a request that is gone is not an error for the view.
    let late = host
        .request(
            "farmhand.chat.permission",
            json!({"chatId": event["chatId"], "requestId": request_id, "answer": "deny"}),
        )
        .await;
    assert_eq!(late.outcome.unwrap(), json!({"applied": false}));
}

#[tokio::test]
async fn fr_15_the_panel_lists_a_chats_folders_and_adds_one_or_refuses_it() {
    let mut host = ready("simple-reply", &[]).await;
    let started = host
        .request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    let chat = started["chatId"].clone();
    let listed = host
        .request("farmhand.chat.folders", json!({"chatId": chat}))
        .await
        .outcome
        .expect("folders");
    assert_eq!(listed["added"], json!([]));
    assert!(listed["root"].as_str().is_some_and(|r| !r.is_empty()));
    let extra = host.storage.join("extra-folder");
    std::fs::create_dir_all(&extra).expect("folder");
    let added = host
        .request(
            "farmhand.chat.addFolder",
            json!({"chatId": chat, "folder": extra.display().to_string()}),
        )
        .await
        .outcome
        .expect("add");
    assert_eq!(added["added"].as_array().map(Vec::len), Some(1));
    let again = host
        .request(
            "farmhand.chat.addFolder",
            json!({"chatId": chat, "folder": extra.display().to_string()}),
        )
        .await;
    assert!(
        format!("{:?}", again.outcome.expect_err("twice")).contains("farmhand-chat-folder-refused")
    );
    let unknown = host
        .request("farmhand.chat.folders", json!({"chatId": "nope"}))
        .await;
    assert!(format!("{:?}", unknown.outcome.expect_err("unknown")).contains("notFound"));
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_27_a_chat_without_a_profile_gets_the_shown_one_and_is_pinned_with_its_field() {
    let mut host = ready("simple-reply", &[]).await;
    let folder = host.storage.join("work-claude");
    std::fs::create_dir_all(&folder).expect("folder");
    let added = host
        .request(
            "farmhand.profiles.add",
            json!({"name": "Work", "icon": "home", "folder": folder.display().to_string()}),
        )
        .await
        .outcome
        .expect("add");
    let work = added["profile"]["id"].as_str().expect("id").to_owned();
    host.request("farmhand.profiles.switch", json!({"id": work}))
        .await
        .outcome
        .expect("switch");
    let root = std::env::temp_dir().display().to_string();
    host.request(
        "farmhand.chat.start",
        json!({"root": root, "message": {"text": "hi"}}),
    )
    .await
    .outcome
    .expect("start");
    let saved = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    assert_eq!(saved["state"]["chats"][0]["profileId"], work.as_str());
    assert_eq!(saved["state"]["chats"][0]["field"], "software");
    // Another profile asked for later does not move the chat (FR-27: never changed).
    let sid = saved["state"]["chats"][0]["sessionId"]
        .as_str()
        .expect("session")
        .to_owned();
    host.request(
        "farmhand.chat.send",
        json!({"sessionId": sid, "root": "/elsewhere", "profileId": "other", "message": {"text": "again"}}),
    )
    .await
    .outcome
    .expect("send");
    let saved = host
        .request("lifecycle.saveState", json!({}))
        .await
        .outcome
        .expect("save");
    assert_eq!(saved["state"]["chats"].as_array().map(Vec::len), Some(1));
    assert_eq!(saved["state"]["chats"][0]["profileId"], work.as_str());
    assert_eq!(saved["state"]["chats"][0]["root"], root.as_str());
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_28_a_restored_chat_keeps_the_field_it_was_made_in_and_a_bad_field_falls_back() {
    let mut host = ready("simple-reply", &[]).await;
    let root = std::env::temp_dir().display().to_string();
    let good = "11111111-2222-4333-8444-555555555555";
    let bad = "22222222-2222-4333-8444-555555555555";
    host.request(
        "lifecycle.restoreState",
        json!({"state": {"version": 1, "chats": [
            {"sessionId": good, "root": root, "field": "design"},
            {"sessionId": bad, "root": root, "field": "../escape --x"}
        ]}}),
    )
    .await
    .outcome
    .expect("restore");
    let read = |key: &str| -> Value {
        let file = host.storage.join("mcp").join(format!("{key}.json"));
        serde_json::from_str(&std::fs::read_to_string(file).expect("config")).expect("json")
    };
    assert_eq!(
        read(&format!("open-{good}"))["mcpServers"]["croft"]["args"],
        json!(["mcp", "--field", "design"])
    );
    assert_eq!(
        read(&format!("open-{bad}"))["mcpServers"]["croft"]["args"],
        json!(["mcp", "--field", "software"]),
        "an unreadable field is replaced by the window's, never used"
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[cfg(unix)]
fn pid_alive(pid: &str) -> bool {
    std::process::Command::new("kill")
        .args(["-0", pid])
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// AC-11 with the fake `claude remote-control`: Work has Remote Control on, Personal does not.
#[tokio::test]
async fn ac_11_remote_control_in_work_only_opens_a_work_folder_and_not_a_personal_one() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let storage = host.storage.clone();
    let (personal, work) = (storage.join("proj-personal"), storage.join("proj-work"));
    let work_cfg = storage.join("claude-work");
    for dir in [&personal, &work, &work_cfg] {
        std::fs::create_dir_all(dir).expect("folder");
    }
    let saved = json!({"version": 1, "next_id": 3, "current": "p1", "profiles": [
        {"id": "p1", "name": "Personal", "icon": "", "folder": null,
         "folders": [personal.display().to_string()], "remote": false},
        {"id": "p2", "name": "Work", "icon": "", "folder": work_cfg.display().to_string(),
         "folders": [work.display().to_string()], "remote": false}]});
    // The sidecar reads this on its first profile call.
    std::fs::write(storage.join("profiles.json"), saved.to_string()).expect("profiles");
    let status = host
        .request("farmhand.remote.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(status["helperRunning"], false, "off by default (FH-11)");
    assert!(
        record_of(&host).iter().all(|l| !l.starts_with("remote")),
        "nothing is started while no profile has it on (FH-12)"
    );
    let on = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": true}),
        )
        .await
        .outcome
        .expect("set on");
    assert_eq!(on["helperRunning"], true);
    assert_eq!(on["profiles"][1]["folders"][0]["state"], "running");
    assert_eq!(on["profiles"][0]["folders"][0]["state"], "off");
    // The fake writes its record as it starts.
    let mut started = Vec::new();
    for _ in 0..100 {
        started = record_of(&host)
            .into_iter()
            .filter(|l| l.starts_with("remote"))
            .collect();
        if started.iter().any(|l| l.starts_with("remote pid")) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let work_real = std::fs::canonicalize(&work)
        .expect("canon")
        .display()
        .to_string();
    let cwds: Vec<&String> = started
        .iter()
        .filter(|l| l.starts_with("remote cwd "))
        .collect();
    assert_eq!(cwds.len(), 1, "one process: {started:?}");
    assert!(cwds[0].ends_with(&work_real) || cwds[0].ends_with(&work.display().to_string()));
    assert!(
        started.iter().all(|l| !l.contains("proj-personal")),
        "the Personal folder is never opened: {started:?}"
    );
    assert!(
        started
            .iter()
            .any(|l| l.contains(&format!("CLAUDE_CONFIG_DIR={}", work_cfg.display())))
    );
    // Liveness is checked with `kill -0`, which only exists on Unix; on Windows the
    // helper's start is still covered by the cwd and config assertions above.
    #[cfg(unix)]
    let pid = started
        .iter()
        .find_map(|l| l.strip_prefix("remote pid "))
        .expect("pid")
        .to_owned();
    #[cfg(unix)]
    assert!(pid_alive(&pid));
    // The choice is kept for the next start.
    assert!(
        std::fs::read_to_string(host.storage.join("profiles.json"))
            .expect("saved")
            .contains("\"remote\":true")
    );
    // Turning it off stops the helper (FH-12).
    let off = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": false}),
        )
        .await
        .outcome
        .expect("set off");
    assert_eq!(off["helperRunning"], false);
    #[cfg(unix)]
    {
        for _ in 0..100 {
            if !pid_alive(&pid) {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        assert!(!pid_alive(&pid), "the process was stopped");
    }
    let missing = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "nope", "enabled": false}),
        )
        .await;
    assert!(missing.outcome.is_err());
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_36_archived_lists_both_sources_across_profiles_and_searches_title_folder_and_text() {
    let mut host = ready("simple-reply", &[]).await;
    let storage = host.storage.clone();
    let work_cfg = storage.join("work-claude");
    let saved = json!({"version": 1, "next_id": 3, "current": "p1", "profiles": [
        {"id": "p1", "name": "Personal", "icon": "", "folder": null, "folders": []},
        {"id": "p2", "name": "Work", "icon": "", "folder": work_cfg.display().to_string(), "folders": []}]});
    std::fs::create_dir_all(&storage).expect("storage");
    std::fs::write(storage.join("profiles.json"), saved.to_string()).expect("profiles");
    seed_sessions(
        &host,
        "/work/app",
        &[
            ("s1", "plan the zebra migration", "2026-12-01T10:00:00Z"),
            ("s2", "write docs", "2026-12-02T10:00:00Z"),
            ("s3", "still active", "2026-12-03T10:00:00Z"),
        ],
    );
    // A session of the Work profile, in its own config folder.
    let work_dir = work_cfg
        .join("projects")
        .join(farmhand_core::store::encode_project_key("/clients/shop"));
    std::fs::create_dir_all(&work_dir).expect("work project");
    let line = json!({"type": "user", "cwd": "/clients/shop", "timestamp": "2026-12-04T10:00:00Z",
        "message": {"role": "user", "content": "invoice export"}});
    std::fs::write(work_dir.join("s4.jsonl"), format!("{line}\n")).expect("s4");
    // Claude desktop's record archives s2 (read-only); Farmhand archives s1 and s4.
    let rec = storage.join("home/Library/Application Support/Claude/claude-code-sessions/acct/org");
    std::fs::create_dir_all(&rec).expect("records");
    std::fs::write(
        rec.join("local_x.json"),
        json!({"isArchived": true, "cliSessionId": "s2", "title": "Docs from desktop",
               "cwd": "/work/app", "prompt": "PRIVATE"})
        .to_string(),
    )
    .expect("record");
    for id in ["s1", "s4"] {
        host.request(
            "farmhand.sessions.archive",
            json!({"id": id, "archived": true}),
        )
        .await
        .outcome
        .expect("archive");
    }
    let archived = |q: Value| json!({"query": q});
    let ids = |r: &Value| -> Vec<String> {
        r["sessions"]
            .as_array()
            .expect("rows")
            .iter()
            .filter_map(|s| s["id"].as_str().map(str::to_owned))
            .collect()
    };
    let all = host
        .request("farmhand.sessions.archived", archived(json!(null)))
        .await
        .outcome
        .expect("archived");
    assert_eq!(
        ids(&all),
        ["s4", "s2", "s1"],
        "newest first, across both profiles"
    );
    let by_id = |id: &str| {
        all["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == id)
            .cloned()
            .unwrap()
    };
    assert_eq!(by_id("s4")["profileName"], "Work");
    assert_eq!(by_id("s4")["folder"], "/clients/shop");
    assert_eq!(by_id("s2")["source"], "desktop");
    assert_eq!(by_id("s1")["source"], "farmhand");
    assert!(
        !all.to_string().contains("PRIVATE"),
        "only five facts are read from desktop"
    );
    for (query, want) in [
        ("zebra", vec!["s1"]),   // text of the first message
        ("INVOICE", vec!["s4"]), // text, any case
        ("clients", vec!["s4"]), // folder
        ("docs", vec!["s2"]),    // title
        ("nothing like this", vec![]),
    ] {
        let r = host
            .request("farmhand.sessions.archived", archived(json!(query)))
            .await
            .outcome
            .expect("search");
        assert_eq!(ids(&r), want, "{query}");
    }
    // Archived sessions leave the normal list; the active one stays.
    let list = host
        .request(
            "farmhand.sessions.list",
            json!({"root": "/work/app", "profileId": "p1"}),
        )
        .await
        .outcome
        .expect("list");
    assert_eq!(ids(&list), ["s3"]);
    // Bringing one back puts it in the list again; the desktop one is only read, never changed.
    host.request(
        "farmhand.sessions.archive",
        json!({"id": "s1", "archived": false}),
    )
    .await
    .outcome
    .expect("unarchive");
    let list = host
        .request(
            "farmhand.sessions.list",
            json!({"root": "/work/app", "profileId": "p1"}),
        )
        .await
        .outcome
        .expect("list");
    assert_eq!(ids(&list), ["s3", "s1"]);
    assert!(
        std::fs::read_to_string(rec.join("local_x.json"))
            .expect("record")
            .contains("PRIVATE"),
        "Claude desktop's file is untouched"
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Adds a message line to a seeded session, so its text differs from its title.
fn add_message(host: &Host, root: &str, id: &str, role: &str, text: &str) {
    // The session's own day (s1 is the 1st, s2 the 2nd, ...), so adding text never reorders the list.
    let day = id.trim_start_matches('s');
    use std::io::Write;
    let file = host
        .storage
        .join("home/.claude/projects")
        .join(farmhand_core::store::encode_project_key(root))
        .join(format!("{id}.jsonl"));
    let line = json!({"type": role, "cwd": root, "timestamp": format!("2026-12-0{day}T10:00:00Z"),
        "message": {"role": role, "content": [{"type": "text", "text": text}]}});
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(file)
        .expect("session file");
    writeln!(f, "{line}").expect("append");
}

fn listed_ids(r: &Value) -> Vec<String> {
    r["sessions"]
        .as_array()
        .expect("rows")
        .iter()
        .filter_map(|s| s["id"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn fr_11_sessions_list_searches_titles_and_the_text_of_the_chats() {
    let mut host = ready("simple-reply", &[]).await;
    let root = "/work/app";
    seed_sessions(
        &host,
        root,
        &[
            ("s1", "fix the login", "2026-12-01T10:00:00Z"),
            ("s2", "write docs", "2026-12-02T10:00:00Z"),
            ("s3", "plan the week", "2026-12-03T10:00:00Z"),
        ],
    );
    add_message(
        &host,
        root,
        "s1",
        "assistant",
        "The zebra crossing is fixed",
    );
    add_message(&host, root, "s3", "assistant", "A zebra appeared");
    add_message(&host, root, "s3", "user", "and a crossing too");
    let search = |q: &str| json!({"root": root, "profileId": null, "query": q});
    for (query, want) in [
        ("zebra", vec!["s3", "s1"]),
        ("ZEBRA crossing", vec!["s3", "s1"]), // words may be in different messages
        ("docs", vec!["s2"]),                 // the title
        ("login zebra", vec!["s1"]),          // a title word and a text word
        ("giraffe", vec![]),
    ] {
        let r = host
            .request("farmhand.sessions.list", search(query))
            .await
            .outcome
            .expect("list");
        assert_eq!(listed_ids(&r), want, "{query}");
        assert_eq!(r["partial"], false);
    }
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_11_a_search_stops_reading_chat_text_at_its_budget_and_says_so() {
    let mut host = ready_with("simple-reply", &[], |c| c.text_search_budget = Some(1)).await;
    let root = "/work/app";
    seed_sessions(
        &host,
        root,
        &[
            ("s1", "older chat", "2026-12-01T10:00:00Z"),
            ("s2", "newer chat", "2026-12-02T10:00:00Z"),
            ("s3", "zebra in the title", "2026-12-03T10:00:00Z"),
        ],
    );
    add_message(&host, root, "s1", "assistant", "zebra");
    add_message(&host, root, "s2", "assistant", "zebra");
    let r = host
        .request(
            "farmhand.sessions.list",
            json!({"root": root, "profileId": null, "query": "zebra"}),
        )
        .await
        .outcome
        .expect("list");
    let ids = listed_ids(&r);
    assert!(
        ids.contains(&"s3".to_owned()),
        "a title match never needs the budget"
    );
    assert!(
        ids.contains(&"s2".to_owned()),
        "the newest chat is read first: {ids:?}"
    );
    assert!(
        !ids.contains(&"s1".to_owned()),
        "the oldest was past the budget: {ids:?}"
    );
    assert_eq!(r["partial"], true);
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_14_two_chats_run_at_once_the_one_that_waits_is_marked_and_the_dock_badge_counts_it() {
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    for _ in 0..2 {
        host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
            .await
            .outcome
            .expect("start");
    }
    let running = host
        .request("farmhand.chat.running", json!({}))
        .await
        .outcome
        .expect("running");
    assert_eq!(running["chats"].as_array().map(Vec::len), Some(2));
    assert_eq!(running["waiting"], 0);
    // One of them asks for a tool.
    let call = host
        .start_request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "touch x"}, "tool_use_id": "toolu_touch"}}))
        .await;
    let event = host
        .until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission")
        .await;
    let waiting_chat = event["chatId"].as_str().expect("chat").to_owned();
    let badge = host.until(|t, v| t == "ui.badge" && v["count"] == 1).await;
    assert_eq!(badge["count"], 1);
    let running = host
        .request("farmhand.chat.running", json!({}))
        .await
        .outcome
        .expect("running");
    assert_eq!(running["waiting"], 1);
    let states: Vec<(&str, &str)> = running["chats"]
        .as_array()
        .expect("chats")
        .iter()
        .map(|c| (c["chatId"].as_str().unwrap(), c["state"].as_str().unwrap()))
        .collect();
    assert!(states.contains(&(waiting_chat.as_str(), "waiting")));
    assert_eq!(states.iter().filter(|(_, s)| *s == "running").count(), 1);
    // Answering clears the badge: the host is told with no count.
    host.published.clear();
    let request_id = event["event"]["requestId"].as_str().unwrap().to_owned();
    host.request(
        "farmhand.chat.permission",
        json!({"chatId": waiting_chat, "requestId": request_id, "answer": "allowOnce"}),
    )
    .await
    .outcome
    .expect("answer");
    host.until(|t, v| t == "ui.badge" && v.get("count").is_none())
        .await;
    host.response(&call).await.outcome.expect("mcp.call");
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// 1x1 PNG, base64: a real, tiny image for the attachment tests.
const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/q842iQAAAABJRU5ErkJggg==";

#[tokio::test]
async fn fr_12_a_pasted_image_is_saved_in_storage_and_sent_to_claude_as_an_image_block() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let saved = host
        .request("farmhand.chat.attach", json!({"data": PNG_B64}))
        .await
        .outcome
        .expect("attach");
    let path = saved["path"].as_str().expect("path").to_owned();
    assert!(
        Path::new(&path).starts_with(host.storage.join("attachments")),
        "stored beside the sprout's own files, never in the user's folders"
    );
    assert!(path.ends_with(".png"));
    assert_eq!(saved["kind"], "image");
    let mut params = start_params(&std::env::temp_dir());
    params["message"]["attachments"] = json!([{"kind": "image", "path": path}]);
    host.request("farmhand.chat.start", params)
        .await
        .outcome
        .expect("start with an image");
    host.until(is_state("idle")).await;
    let sent: Value = record_of(&host)
        .iter()
        .find_map(|l| {
            l.strip_prefix("stdin ")
                .and_then(|j| serde_json::from_str(j).ok())
        })
        .expect("the message Claude got");
    assert_eq!(sent["message"]["content"][0]["type"], "image");
    assert_eq!(sent["message"]["content"][0]["source"]["data"], PNG_B64);
    assert_eq!(sent["message"]["content"][1]["text"], "hello");
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_12_attach_refuses_what_is_not_an_image_or_not_base64() {
    let mut host = ready("simple-reply", &[]).await;
    // "hello" in base64: valid, but not an image.
    for data in ["aGVsbG8=", "%%%", ""] {
        let r = host
            .request("farmhand.chat.attach", json!({"data": data}))
            .await;
        assert!(r.outcome.is_err(), "{data:?} is refused");
    }
    let r = host.request("farmhand.chat.attach", json!({})).await;
    assert!(r.outcome.is_err());
    // A message naming an image that is not there is refused by name, and no chat is started.
    let mut params = start_params(&std::env::temp_dir());
    params["message"]["attachments"] = json!([{"kind": "image", "path": "/no/such/x.png"}]);
    let err = host
        .request("farmhand.chat.start", params)
        .await
        .outcome
        .expect_err("refused");
    assert!(err.message.contains("x.png"), "{}", err.message);
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_12_the_slash_list_comes_from_claude_when_a_chat_runs_and_from_the_folders_before() {
    let mut host = ready_recording("with-commands", &[]).await;
    // Before any chat: the project's commands, read from its folder.
    let project = host.storage.join("project");
    std::fs::create_dir_all(project.join(".claude/commands")).expect("dirs");
    std::fs::write(project.join(".claude/commands/ship.md"), "x").expect("file");
    let before = host
        .request(
            "farmhand.chat.commands",
            json!({"root": project.display().to_string(), "profileId": "personal"}),
        )
        .await
        .outcome
        .expect("commands");
    assert!(
        before["commands"]
            .as_array()
            .expect("list")
            .iter()
            .any(|c| c["name"] == "ship" && c["source"] == "project")
    );
    // With a chat that has started: Claude Code's own list, names without the slash, once each.
    let started = host
        .request("farmhand.chat.start", start_params(&project))
        .await
        .outcome
        .expect("start");
    host.until(is_state("idle")).await;
    let after = host
        .request(
            "farmhand.chat.commands",
            json!({"chatId": started["chatId"], "root": project.display().to_string()}),
        )
        .await
        .outcome
        .expect("commands");
    let names: Vec<&str> = after["commands"]
        .as_array()
        .expect("list")
        .iter()
        .map(|c| c["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["compact", "init", "pdf", "review"]);
    assert!(
        host.request(
            "farmhand.chat.commands",
            json!({"chatId": "nope", "root": "/"})
        )
        .await
        .outcome
        .is_err()
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Adds a profile named Work with its own folder and returns its id.
async fn add_work_profile(host: &mut Host) -> String {
    let folder = host.storage.join("claude-Work");
    std::fs::create_dir_all(&folder).expect("folder");
    let added = host
        .request(
            "farmhand.profiles.add",
            json!({"name": "Work", "icon": "home", "folder": folder.display().to_string()}),
        )
        .await
        .outcome
        .expect("add");
    added["profile"]["id"].as_str().expect("id").to_owned()
}

/// One profile named Work whose chat asks for a tool and waits; returns its chat id and the call.
async fn work_chat_waits(host: &mut Host, work: &str) -> (String, Id) {
    host.request("farmhand.chat.start", {
        let mut p = start_params(&std::env::temp_dir());
        p["profileId"] = json!(work);
        p
    })
    .await
    .outcome
    .expect("start");
    let call = host
        .start_request("mcp.call", json!({"tool": "farmhand_permission", "input": {"tool_name": "Bash", "input": {"command": "rm -rf secret-folder"}, "tool_use_id": "toolu_touch"}}))
        .await;
    let event = tokio::time::timeout(
        Duration::from_secs(5),
        host.until(|t, v| t == "srctool.farmhand.chat.event" && v["event"]["kind"] == "permission"),
    )
    .await
    .unwrap_or_else(|_| panic!("no permission event: {:?}", host.published));
    tokio::time::timeout(Duration::from_secs(5), host.until(is_state("waiting")))
        .await
        .unwrap_or_else(|_| panic!("never waiting: {:?}", host.published));
    (event["chatId"].as_str().expect("chat").to_owned(), call)
}

#[tokio::test]
async fn ac_12_a_waiting_chat_raises_a_notification_and_a_badge_that_say_which_profile_and_nothing_more()
 {
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    let work = add_work_profile(&mut host).await;
    let (chat, _call) = work_chat_waits(&mut host, &work).await;
    let note = host
        .published
        .iter()
        .find(|(t, _)| t == "ui.notify")
        .map(|(_, v)| v.clone())
        .expect("a notification");
    assert_eq!(note["title"], "Farmhand · Work");
    assert!(
        !note.to_string().contains("secret-folder") && !note.to_string().contains("Bash"),
        "no command or tool name on a lock screen: {note}"
    );
    host.until(|t, v| t == "ui.badge" && v["count"] == 1).await;
    // Stopping denies the waiting request, so nothing is left blocking the test's runtime.
    host.request("farmhand.chat.stop", json!({"chatId": chat}))
        .await;
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn ac_12_both_alerts_turn_off_per_profile_and_the_badge_clears_at_once() {
    let mut host = ready(
        "permission-ask",
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
    )
    .await;
    let work = add_work_profile(&mut host).await;
    let updated = host
        .request(
            "farmhand.profiles.update",
            json!({"id": work, "notify": false, "badge": false}),
        )
        .await
        .outcome
        .expect("update");
    assert_eq!(updated["profile"]["notify"], false);
    assert_eq!(updated["profile"]["badge"], false);
    let (chat, _call) = work_chat_waits(&mut host, &work).await;
    assert!(
        !host
            .published
            .iter()
            .any(|(t, _)| t == "ui.notify" || t == "ui.badge"),
        "{:?}",
        host.published.iter().map(|(t, _)| t).collect::<Vec<_>>()
    );
    // Turning the badge on shows it at once; turning it off again clears it.
    host.request(
        "farmhand.profiles.update",
        json!({"id": work, "badge": true}),
    )
    .await
    .outcome
    .expect("badge on");
    host.until(|t, v| t == "ui.badge" && v["count"] == 1).await;
    host.published.clear();
    let again = host
        .request(
            "farmhand.profiles.update",
            json!({"id": work, "badge": false}),
        )
        .await
        .outcome
        .expect("badge off");
    assert_eq!(
        again["profile"]["notify"], false,
        "the other switch is untouched"
    );
    host.until(|t, v| t == "ui.badge" && v.get("count").is_none())
        .await;
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    let row = &list["profiles"][0];
    assert_eq!(
        (row["notify"].clone(), row["badge"].clone()),
        (json!(false), json!(false))
    );
    host.request("farmhand.chat.stop", json!({"chatId": chat}))
        .await;
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Adds a profile whose folder says it is signed in, and returns its id.
async fn add_profile(host: &mut Host, name: &str, signed_in: bool) -> String {
    let folder = host.storage.join(format!("claude-{name}"));
    std::fs::create_dir_all(&folder).expect("folder");
    let auth = if signed_in {
        r#"{"loggedIn":true,"loginExpiresAt":"2999-01-01T00:00:00Z"}"#
    } else {
        r#"{"loggedIn":false}"#
    };
    std::fs::write(folder.join("fake-auth.json"), auth).expect("fake auth");
    let added = host
        .request(
            "farmhand.profiles.add",
            json!({"name": name, "icon": "home", "folder": folder.display().to_string()}),
        )
        .await
        .outcome
        .expect("add");
    added["profile"]["id"].as_str().expect("id").to_owned()
}

fn start_on(profile: &str) -> Value {
    let mut p = start_params(&std::env::temp_dir());
    p["profileId"] = json!(profile);
    p
}

async fn signed_in_flag(host: &mut Host, id: &str) -> Value {
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    list["profiles"]
        .as_array()
        .expect("profiles")
        .iter()
        .find(|p| p["id"] == id)
        .expect("profile")["signedIn"]
        .clone()
}

#[tokio::test]
async fn ac_13_a_chat_that_fails_to_sign_in_marks_only_its_profile_and_pauses_new_messages() {
    let mut host = ready("auth-failed", &[]).await;
    let work = add_profile(&mut host, "Work", false).await;
    let personal = add_profile(&mut host, "Personal", true).await;
    // Work's chat fails with "Not logged in": the host is told, and the list shows "Signed out".
    host.request("farmhand.chat.start", start_on(&work))
        .await
        .outcome
        .expect("the first chat starts: the failure comes from Claude Code");
    let event = host
        .until(|t, v| t == "srctool.farmhand.profile.status" && v["signedIn"] == false)
        .await;
    assert_eq!(event["profileId"], work.as_str());
    assert_eq!(signed_in_flag(&mut host, &work).await, false);
    assert_ne!(
        signed_in_flag(&mut host, &personal).await,
        false,
        "Personal is not touched"
    );
    // Work is paused: a new message is refused with the sign-in error, nothing is started.
    let refused = host
        .request("farmhand.chat.start", start_on(&work))
        .await
        .outcome
        .expect_err("paused");
    assert_eq!(
        refused.data.as_ref().and_then(|d| d["code"].as_str()),
        Some("farmhand-claude-auth-signedOut")
    );
    // Personal still starts.
    host.request("farmhand.chat.start", start_on(&personal))
        .await
        .outcome
        .expect("Personal keeps running");
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn ac_13_sign_in_again_runs_claudes_own_login_for_that_profile_and_the_chats_resume() {
    let mut host = ready_recording("auth-failed", &[("FARMHAND_FAKE_LOGIN_MS", "150")]).await;
    let work = add_profile(&mut host, "Work", false).await;
    host.request("farmhand.chat.start", start_on(&work))
        .await
        .outcome
        .expect("start");
    host.until(|t, v| t == "srctool.farmhand.profile.status" && v["signedIn"] == false)
        .await;
    host.published.clear();
    let first = host
        .request("farmhand.profiles.signIn", json!({"id": work}))
        .await
        .outcome
        .expect("sign in");
    assert_eq!(first["started"], true);
    let again = host
        .request("farmhand.profiles.signIn", json!({"id": work}))
        .await
        .outcome
        .expect("sign in twice");
    assert_eq!(
        again["started"], false,
        "a second click opens no second login"
    );
    let done = host
        .until(|t, v| t == "srctool.farmhand.profile.status" && v["signedIn"] == true)
        .await;
    assert_eq!(done["profileId"], work.as_str());
    assert_eq!(signed_in_flag(&mut host, &work).await, true);
    // Claude Code's own login ran with this profile's folder, byte for byte.
    let folder = host.storage.join("claude-Work").display().to_string();
    let record = record_of(&host);
    assert!(
        record.iter().any(|l| l == "login argv auth login"),
        "{record:?}"
    );
    assert!(
        record
            .iter()
            .any(|l| l == &format!("login env CLAUDE_CONFIG_DIR={folder}"))
    );
    // The paused profile takes messages again, with no restart.
    host.request("farmhand.chat.start", start_on(&work))
        .await
        .outcome
        .expect("resumed");
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn ac_13_a_login_that_fails_leaves_the_profile_signed_out_and_says_so() {
    let mut host = ready("auth-failed", &[("FARMHAND_FAKE_LOGIN_FAIL", "1")]).await;
    let work = add_profile(&mut host, "Work", false).await;
    host.request("farmhand.profiles.signIn", json!({"id": work}))
        .await
        .outcome
        .expect("started");
    let event = host
        .until(|t, v| t == "srctool.farmhand.profile.status" && v["signInFailed"] == true)
        .await;
    assert_eq!(event["signedIn"], false);
    assert!(
        host.request("farmhand.profiles.signIn", json!({"id": "nope"}))
            .await
            .outcome
            .is_err()
    );
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_24_the_profile_switcher_gets_its_items_and_a_pick_switches_the_shown_profile() {
    let mut host = ready("simple-reply", &[]).await;
    let folder = host.storage.join("work-claude");
    std::fs::create_dir_all(&folder).expect("folder");
    host.request(
        "farmhand.profiles.add",
        json!({"name": "Personal", "icon": "", "folder": null}),
    )
    .await
    .outcome
    .expect("add");
    let work = host
        .request(
            "farmhand.profiles.add",
            json!({"name": "Work", "icon": "", "folder": folder.display().to_string()}),
        )
        .await
        .outcome
        .expect("add");
    let work_id = work["profile"]["id"].as_str().expect("id").to_owned();
    // The host is told the items and the shown profile (Croft makes "Switch to Work" etc. from them).
    let items = host
        .until(|t, v| {
            t == "switchers.setItems" && v["items"].as_array().is_some_and(|i| i.len() == 2)
        })
        .await;
    assert_eq!(items["switcherId"], "profile");
    assert_eq!(items["items"][1], json!({"id": work_id, "label": "Work"}));
    host.until(|t, v| t == "switchers.setCurrent" && v["itemId"] != work_id.as_str())
        .await;
    // The user picks Work in the host's picker.
    host.send(Notification::new(
        "switchers.selected",
        Some(json!({"switcherId": "profile", "itemId": work_id})),
    ))
    .await;
    let changed = host
        .until(|t, _| t == "srctool.farmhand.profile.changed")
        .await;
    assert_eq!(changed["current"], work_id.as_str());
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(list["current"], work_id.as_str());
    // Another switcher, or a profile that is not there, changes nothing.
    host.send(Notification::new(
        "switchers.selected",
        Some(json!({"switcherId": "other", "itemId": "x"})),
    ))
    .await;
    host.send(Notification::new(
        "switchers.selected",
        Some(json!({"switcherId": "profile", "itemId": "nope"})),
    ))
    .await;
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(list["current"], work_id.as_str());
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_24_a_command_the_host_runs_reaches_the_views_as_an_event_and_only_farmhands_own() {
    let mut host = ready("simple-reply", &[]).await;
    host.request("commands.execute", json!({"id": "farmhand.findInChat"}))
        .await
        .outcome
        .expect("execute");
    let event = host.until(|t, _| t == "srctool.farmhand.command").await;
    assert_eq!(event["id"], "farmhand.findInChat");
    let other = host
        .request("commands.execute", json!({"id": "graft.commit"}))
        .await;
    assert!(other.outcome.is_err(), "only farmhand.* commands");
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// The `remote-control` processes the fake recorded so far: (working folder, pid), in start order.
fn remote_starts(host: &Host) -> Vec<(String, String)> {
    let (mut out, mut cwd) = (Vec::new(), String::new());
    for line in record_of(host) {
        if let Some(c) = line.strip_prefix("remote cwd ") {
            cwd = c.to_owned();
        } else if let Some(pid) = line.strip_prefix("remote pid ") {
            out.push((std::mem::take(&mut cwd), pid.to_owned()));
        }
    }
    out
}

/// Waits until the fake has recorded `n` starts (it writes its record as each process starts).
async fn wait_for_starts(host: &Host, n: usize) -> Vec<(String, String)> {
    for _ in 0..100 {
        let starts = remote_starts(host);
        if starts.len() >= n {
            return starts;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "expected {n} helper start(s), got {:?}",
        remote_starts(host)
    );
}

/// Waits until a process has ended. `pid_alive` only exists on Unix.
#[cfg(unix)]
async fn wait_until_gone(pid: &str) {
    for _ in 0..100 {
        if !pid_alive(pid) {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!("process {pid} is still running");
}

/// Writes a profiles file with a Personal and a Work profile, each with one folder, and returns
/// the two folders. Remote Control is off in both to start with (FH-11).
fn two_profiles_on_disk(storage: &Path) -> (PathBuf, PathBuf) {
    let (personal, work) = (storage.join("proj-personal"), storage.join("proj-work"));
    let (personal_cfg, work_cfg) = (storage.join("claude-personal"), storage.join("claude-work"));
    for dir in [&personal, &work, &personal_cfg, &work_cfg] {
        std::fs::create_dir_all(dir).expect("folder");
    }
    let saved = json!({"version": 1, "next_id": 3, "current": "p1", "profiles": [
        {"id": "p1", "name": "Personal", "icon": "", "folder": personal_cfg.display().to_string(),
         "folders": [personal.display().to_string()], "remote": false},
        {"id": "p2", "name": "Work", "icon": "", "folder": work_cfg.display().to_string(),
         "folders": [work.display().to_string()], "remote": false}]});
    std::fs::write(storage.join("profiles.json"), saved.to_string()).expect("profiles");
    (personal, work)
}

/// FR-32, M4-2: Croft starts the sidecar at login and sends no request. The saved Remote Control
/// comes back at once, from `initialized`, not at the first request.
#[tokio::test]
async fn fr_32_remote_control_that_was_left_on_starts_without_any_request() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let storage = host.storage.clone();
    let folder = storage.join("proj-work");
    let cfg = storage.join("claude-work");
    for dir in [&folder, &cfg] {
        std::fs::create_dir_all(dir).expect("folder");
    }
    let saved = json!({"version": 1, "next_id": 2, "current": "p1", "profiles": [
        {"id": "p1", "name": "Work", "icon": "", "folder": cfg.display().to_string(),
         "folders": [folder.display().to_string()], "remote": true}]});
    std::fs::write(storage.join("profiles.json"), saved.to_string()).expect("profiles");

    // Only the host's own answers are given: no request of the views is sent.
    let status = host
        .until(|t, v| t == "srctool.farmhand.helper.status" && v["running"] == true)
        .await;
    assert_eq!(status["running"], true);
    let starts = wait_for_starts(&host, 1).await;
    assert!(starts[0].0.ends_with("proj-work"), "{starts:?}");
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-32: the helper runs only while some profile has Remote Control on. Turning the last one off
/// stops every process it started.
#[tokio::test]
async fn fr_32_the_helper_runs_only_while_a_profile_has_remote_control_on() {
    let mut host = ready_recording("simple-reply", &[]).await;
    let storage = host.storage.clone();
    two_profiles_on_disk(&storage);
    let status = host
        .request("farmhand.remote.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(status["helperRunning"], false, "no profile is on (FH-12)");
    assert!(remote_starts(&host).is_empty(), "nothing started");

    let work_on = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": true}),
        )
        .await
        .outcome
        .expect("work on");
    assert_eq!(work_on["helperRunning"], true);
    let first = wait_for_starts(&host, 1).await;
    assert!(first[0].0.ends_with("proj-work"), "{first:?}");

    // Personal on as well: the helper now serves both profiles' folders.
    let both = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p1", "enabled": true}),
        )
        .await
        .outcome
        .expect("personal on");
    assert_eq!(both["helperRunning"], true);
    let all = wait_for_starts(&host, 2).await;
    assert!(all[1].0.ends_with("proj-personal"), "{all:?}");

    // Work off: the helper keeps running for Personal, and Work's process ends.
    let work_off = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": false}),
        )
        .await
        .outcome
        .expect("work off");
    assert_eq!(work_off["helperRunning"], true, "Personal is still on");
    assert_eq!(work_off["profiles"][0]["folders"][0]["state"], "running");
    assert_eq!(work_off["profiles"][1]["folders"][0]["state"], "off");
    #[cfg(unix)]
    {
        wait_until_gone(&first[0].1).await;
        assert!(pid_alive(&all[1].1), "Personal's process is still running");
    }

    // The last one off: nothing runs any more.
    let none = host
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p1", "enabled": false}),
        )
        .await
        .outcome
        .expect("personal off");
    assert_eq!(none["helperRunning"], false);
    #[cfg(unix)]
    wait_until_gone(&all[1].1).await;
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Starts a sidecar over an existing storage folder: a second start of the same storage is a restart.
async fn sidecar_at(storage: &Path, caffeinate: Option<PathBuf>) -> Host {
    let record = storage.join("record.txt").display().to_string();
    let mut cfg = config(
        "simple-reply",
        &[("FARMHAND_FAKE_RECORD", record.as_str())],
        storage,
    );
    cfg.caffeinate = caffeinate;
    let mut host = start(cfg);
    host.storage = storage.to_owned();
    let params = InitializeParams {
        api_version: croft_protocol::api_version(),
        sprout: SproutInfo {
            id: "srctool.farmhand".into(),
            version: "0.0.0".into(),
        },
        field: IdRef {
            id: "software".into(),
        },
        device: IdRef { id: "local".into() },
        locale: "en".into(),
        theme: json!({}),
    };
    host.request("initialize", serde_json::to_value(params).expect("json"))
        .await;
    host.send(handshake::initialized()).await;
    host
}

/// FR-32: the helper survives a restart. A new sidecar over the same storage brings it back from the
/// saved setting, without a turn or a chat (the setting is the only thing that carries over).
#[tokio::test]
async fn fr_32_a_new_sidecar_brings_the_helper_back_from_the_saved_setting() {
    let mut first = ready_recording("simple-reply", &[]).await;
    let storage = first.storage.clone();
    let (_, work) = two_profiles_on_disk(&storage);
    let on = first
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": true}),
        )
        .await
        .outcome
        .expect("work on");
    assert_eq!(on["helperRunning"], true);
    let before = wait_for_starts(&first, 1).await;
    assert!(before[0].0.ends_with("proj-work"), "{}", work.display());
    // Croft restarts: the sidecar goes, and the helper with it.
    drop(first);

    let mut second = sidecar_at(&storage, None).await;
    let status = second
        .request("farmhand.remote.status", json!({}))
        .await
        .outcome
        .expect("status after restart");
    assert_eq!(
        status["helperRunning"], true,
        "the saved setting brings it back"
    );
    assert_eq!(status["profiles"][1]["folders"][0]["state"], "running");
    let after = wait_for_starts(&second, 2).await;
    let new_pid = &after[1].1;
    assert_ne!(new_pid, &before[0].1, "a new process after the restart");
    #[cfg(unix)]
    assert!(pid_alive(new_pid));

    let off = second
        .request(
            "farmhand.remote.set",
            json!({"profileId": "p2", "enabled": false}),
        )
        .await
        .outcome
        .expect("work off");
    assert_eq!(off["helperRunning"], false);
    #[cfg(unix)]
    {
        wait_until_gone(new_pid).await;
        // The first sidecar's process ends with it; if the host left it running, end it here.
        if pid_alive(&before[0].1) {
            let _ = std::process::Command::new("kill")
                .arg(&before[0].1)
                .status();
        }
    }
    let _ = std::fs::remove_dir_all(&storage);
}

/// A stand-in for `caffeinate`: it records its arguments and its pid, then sleeps like the real one.
/// Tests never run the real `caffeinate`, which would keep the Mac awake.
#[cfg(unix)]
fn caffeinate_stub(storage: &Path) -> (PathBuf, PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let record = storage.join("caffeinate.txt");
    let script = storage.join("caffeinate-stub.sh");
    let body = format!(
        "#!/bin/sh\necho \"caffeinate $*\" >> '{0}'\necho \"caffeinate pid $$\" >> '{0}'\nexec sleep 3600\n",
        record.display()
    );
    std::fs::write(&script, body).expect("stub");
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("mode");
    (script, record)
}

/// The stub's starts so far: (arguments, pid), in start order.
#[cfg(unix)]
fn caffeinate_starts(record: &Path) -> Vec<(String, String)> {
    let (mut out, mut args) = (Vec::new(), String::new());
    for line in std::fs::read_to_string(record).unwrap_or_default().lines() {
        // The pid line starts with the same word as the arguments line, so it is checked first.
        if let Some(pid) = line.strip_prefix("caffeinate pid ") {
            out.push((std::mem::take(&mut args), pid.to_owned()));
        } else if let Some(a) = line.strip_prefix("caffeinate ") {
            args = a.to_owned();
        }
    }
    out
}

#[cfg(target_os = "macos")]
async fn wait_for_caffeinate(record: &Path, n: usize) -> Vec<(String, String)> {
    for _ in 0..100 {
        let starts = caffeinate_starts(record);
        if starts.len() >= n {
            return starts;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    panic!(
        "expected {n} keep-awake start(s), got {:?}",
        caffeinate_starts(record)
    );
}

/// The `srctool.farmhand.helper.status` events the sidecar has sent, in order. Used by the unix status test.
#[cfg(unix)]
fn helper_events(host: &Host) -> Vec<Value> {
    host.published
        .iter()
        .filter(|(topic, _)| topic == "srctool.farmhand.helper.status")
        .map(|(_, payload)| payload.clone())
        .collect()
}

/// FR-32: keep-awake is a `caffeinate` bound to the sidecar. It runs only while the helper runs and
/// keep-awake is on, and it stops when either one stops.
#[cfg(target_os = "macos")]
#[tokio::test]
async fn fr_32_keep_awake_runs_only_while_the_helper_runs_and_is_on() {
    let storage = std::env::temp_dir().join(format!(
        "farmhand-rpc-keepawake-{}-{}",
        std::process::id(),
        rand_id()
    ));
    std::fs::create_dir_all(&storage).expect("storage");
    let (stub, record) = caffeinate_stub(&storage);
    two_profiles_on_disk(&storage);
    let mut host = sidecar_at(&storage, Some(stub)).await;

    // On, but the helper is off: nothing runs (FR-32).
    let on = host
        .request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("keep-awake on");
    assert_eq!(on["keepAwake"], true);
    let status = host
        .request("farmhand.helper.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(status, json!({"running": false, "keepAwake": true}));
    assert!(
        caffeinate_starts(&record).is_empty(),
        "no helper, no keep-awake"
    );

    // The helper starts: keep-awake starts with it, bound to this sidecar's pid.
    host.request(
        "farmhand.remote.set",
        json!({"profileId": "p2", "enabled": true}),
    )
    .await
    .outcome
    .expect("helper on");
    let first = wait_for_caffeinate(&record, 1).await;
    assert_eq!(
        first[0].0,
        format!("-i -w {}", std::process::id()),
        "{first:?}"
    );

    // Keep-awake off: it stops and the helper keeps running.
    let off = host
        .request("farmhand.helper.setKeepAwake", json!({"on": false}))
        .await
        .outcome
        .expect("keep-awake off");
    assert_eq!(off["keepAwake"], false);
    wait_until_gone(&first[0].1).await;
    let status = host
        .request("farmhand.helper.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(status, json!({"running": true, "keepAwake": false}));

    // On again while the helper runs: it starts again.
    host.request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("on again");
    let second = wait_for_caffeinate(&record, 2).await;
    assert!(pid_alive(&second[1].1));

    // The helper stops: its keep-awake stops with it.
    host.request(
        "farmhand.remote.set",
        json!({"profileId": "p2", "enabled": false}),
    )
    .await
    .outcome
    .expect("helper off");
    wait_until_gone(&second[1].1).await;
    let _ = std::fs::remove_dir_all(&storage);
}

/// FR-32: where keep-awake is not built (any system but macOS), no keep-awake process starts while
/// the helper runs with keep-awake on.
#[cfg(all(unix, not(target_os = "macos")))]
#[tokio::test]
async fn fr_32_keep_awake_is_not_started_where_it_is_not_built() {
    let storage = std::env::temp_dir().join(format!(
        "farmhand-rpc-keepawake-{}-{}",
        std::process::id(),
        rand_id()
    ));
    std::fs::create_dir_all(&storage).expect("storage");
    let (stub, record) = caffeinate_stub(&storage);
    two_profiles_on_disk(&storage);
    let mut host = sidecar_at(&storage, Some(stub)).await;
    host.request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("keep-awake on");
    host.request(
        "farmhand.remote.set",
        json!({"profileId": "p2", "enabled": true}),
    )
    .await
    .outcome
    .expect("helper on");
    wait_for_starts(&host, 1).await;
    assert!(caffeinate_starts(&record).is_empty(), "not built here");
    let _ = std::fs::remove_dir_all(&storage);
}

/// FR-32: the `srctool.farmhand.helper.status` event is sent on each change of the helper's state, and not otherwise.
#[cfg(unix)]
#[tokio::test]
async fn fr_32_the_helper_status_event_is_sent_on_each_change_and_not_otherwise() {
    let storage = std::env::temp_dir().join(format!(
        "farmhand-rpc-helper-event-{}-{}",
        std::process::id(),
        rand_id()
    ));
    std::fs::create_dir_all(&storage).expect("storage");
    let (stub, _record) = caffeinate_stub(&storage);
    two_profiles_on_disk(&storage);
    let mut host = sidecar_at(&storage, Some(stub)).await;
    host.request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("keep-awake on");
    // The same value again is not a change.
    host.request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("keep-awake on again");
    host.request(
        "farmhand.remote.set",
        json!({"profileId": "p2", "enabled": true}),
    )
    .await
    .outcome
    .expect("helper on");
    host.request(
        "farmhand.remote.set",
        json!({"profileId": "p2", "enabled": false}),
    )
    .await
    .outcome
    .expect("helper off");
    assert_eq!(
        helper_events(&host),
        vec![
            // The first request loads the saved state: the helper off, keep-awake off.
            json!({"running": false, "keepAwake": false}),
            json!({"running": false, "keepAwake": true}),
            json!({"running": true, "keepAwake": true}),
            json!({"running": false, "keepAwake": true}),
        ]
    );
    let _ = std::fs::remove_dir_all(&storage);
}

/// FR-32: the keep-awake setting is saved with the other remote settings, so it is still on after a
/// restart.
#[tokio::test]
async fn fr_32_the_keep_awake_setting_survives_a_restart() {
    let mut first = ready_recording("simple-reply", &[]).await;
    let storage = first.storage.clone();
    two_profiles_on_disk(&storage);
    first
        .request("farmhand.helper.setKeepAwake", json!({"on": true}))
        .await
        .outcome
        .expect("keep-awake on");
    drop(first);
    let mut second = sidecar_at(&storage, None).await;
    let status = second
        .request("farmhand.helper.status", json!({}))
        .await
        .outcome
        .expect("status after restart");
    assert_eq!(status, json!({"running": false, "keepAwake": true}));
    let _ = std::fs::remove_dir_all(&storage);
}

#[tokio::test]
async fn fr_26_the_draft_one_view_saves_is_what_the_next_view_reads() {
    let mut host = ready("simple-reply", &[]).await;
    let none = host
        .request("farmhand.chat.draft", json!({}))
        .await
        .outcome
        .expect("read");
    assert_eq!(none, json!({"draft": null}));
    let draft = json!({
        "chatId": "chat-1",
        "sessionId": "11111111-2222-4333-8444-555555555555",
        "profileId": "personal",
        "profileName": "Default",
        "signInCommand": "claude",
        "root": "/p",
        "text": "half a thought",
        "attachments": [{"kind": "file", "path": "src/a.ts"}],
        "surface": "workbench", "scroll": 0
    });
    host.request("farmhand.chat.draft", json!({"save": draft}))
        .await
        .outcome
        .expect("save");
    let read = host
        .request("farmhand.chat.draft", json!({}))
        .await
        .outcome
        .expect("read");
    assert_eq!(read, json!({"draft": draft}));
    let _ = std::fs::remove_dir_all(&host.storage);
}

#[tokio::test]
async fn fr_26_a_draft_of_the_wrong_shape_or_size_is_refused_and_the_old_one_kept() {
    let mut host = ready("simple-reply", &[]).await;
    let draft = |text: String, attachments: Value| {
        json!({
            "chatId": null, "sessionId": null, "profileId": "personal", "profileName": "Default",
            "signInCommand": "claude", "root": "/p", "text": text, "attachments": attachments
        })
    };
    let good = draft("keep me".into(), json!([]));
    host.request("farmhand.chat.draft", json!({"save": good}))
        .await
        .outcome
        .expect("save");
    for bad in [
        json!("text"),
        json!({"text": "no pin", "attachments": []}),
        draft("x".repeat(200_001), json!([])),
        draft(String::new(), json!([{"kind": "other", "path": "a"}])),
    ] {
        let refused = host
            .request("farmhand.chat.draft", json!({"save": bad}))
            .await;
        assert!(refused.outcome.is_err());
    }
    let read = host
        .request("farmhand.chat.draft", json!({}))
        .await
        .outcome
        .expect("read");
    assert_eq!(read["draft"]["text"], "keep me");
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Every argument the fake `claude` was started with, as one text.
fn recorded_args(storage: &Path) -> String {
    std::fs::read_to_string(storage.join("record.txt")).unwrap_or_default()
}

/// FR-23: with Run in Tend on (the default) a chat is told to use Tend's tools; off, it is not.
#[tokio::test]
async fn fr_23_the_tend_instruction_follows_the_run_in_tend_setting() {
    for on in [true, false] {
        let mut host = ready_recording("simple-reply", &[]).await;
        let settings = host
            .request("farmhand.tend.set", json!({"runInTend": on}))
            .await
            .outcome
            .expect("set");
        assert_eq!(settings, json!({"runInTend": on, "mirror": false}));
        host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
            .await
            .outcome
            .expect("start");
        host.until(is_state("idle")).await;
        assert_eq!(recorded_args(&host.storage).contains("tend_"), on);
        let _ = std::fs::remove_dir_all(&host.storage);
    }
}

/// FR-23: with mirroring on, a finished shell command is published for Tend; off, it is not.
#[tokio::test]
async fn fr_23_a_finished_shell_command_is_published_only_while_mirroring_is_on() {
    for on in [true, false] {
        let mut host = ready("tool-edit-bash", &[]).await;
        host.request("farmhand.tend.set", json!({"mirror": on}))
            .await
            .outcome
            .expect("set");
        let root = std::env::temp_dir();
        let chat = host
            .request("farmhand.chat.start", start_params(&root))
            .await
            .outcome
            .expect("start")["chatId"]
            .clone();
        host.until(is_state("idle")).await;
        let mirrored: Vec<&Value> = host
            .published
            .iter()
            .filter(|(t, _)| t == "srctool.farmhand.agent.command")
            .map(|(_, v)| v)
            .collect();
        if on {
            assert_eq!(
                mirrored,
                [&json!({"agent": "Claude Code", "chat": {"id": chat},
                         "command": "echo hello-farmhand", "cwd": root.display().to_string(),
                         "output": "hello-farmhand"})],
                "the Edit call is not a command"
            );
        } else {
            assert!(mirrored.is_empty(), "{mirrored:?}");
        }
        let _ = std::fs::remove_dir_all(&host.storage);
    }
}

/// FR-23: both settings survive a restart.
#[tokio::test]
async fn fr_23_the_tend_settings_are_saved() {
    let mut first = ready_recording("simple-reply", &[]).await;
    let storage = first.storage.clone();
    two_profiles_on_disk(&storage);
    first
        .request(
            "farmhand.tend.set",
            json!({"runInTend": false, "mirror": true}),
        )
        .await
        .outcome
        .expect("set");
    drop(first);
    let mut second = sidecar_at(&storage, None).await;
    let settings = second
        .request("farmhand.tend.settings", json!({}))
        .await
        .outcome
        .expect("read");
    assert_eq!(settings, json!({"runInTend": false, "mirror": true}));
    let _ = std::fs::remove_dir_all(&storage);
}

fn mode_events(host: &Host) -> Vec<Value> {
    host.published
        .iter()
        .filter(|(t, _)| t == "srctool.farmhand.mode.changed")
        .map(|(_, v)| v.clone())
        .collect()
}

/// FR-26: which surface is in use is recorded, and each change is told to the views once.
#[tokio::test]
async fn fr_26_the_mode_a_view_reports_is_published_on_change_only() {
    let mut host = ready("simple-reply", &[]).await;
    for mode in ["workbench", "companion", "companion", "workbench"] {
        host.request("farmhand.mode.set", json!({"mode": mode}))
            .await
            .outcome
            .expect("set");
    }
    assert_eq!(
        mode_events(&host),
        [json!({"mode": "companion"}), json!({"mode": "workbench"})]
    );
    let wrong = host
        .request("farmhand.mode.set", json!({"mode": "sideways"}))
        .await;
    assert!(wrong.outcome.is_err());
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-26: ⌥⌘I reaches both views, so it says which one has to act: the surface in use.
#[tokio::test]
async fn fr_26_the_switch_command_names_the_surface_in_use() {
    let mut host = ready("simple-reply", &[]).await;
    for mode in ["workbench", "companion"] {
        host.request("farmhand.mode.set", json!({"mode": mode}))
            .await
            .outcome
            .expect("set");
        host.published.clear();
        host.request("commands.execute", json!({"id": "farmhand.switchMode"}))
            .await
            .outcome
            .expect("run");
        let sent = host.until(|t, _| t == "srctool.farmhand.command").await;
        assert_eq!(
            sent,
            json!({"id": "farmhand.switchMode", "args": {"from": mode}})
        );
    }
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-26: the draft also says which surface wrote it and how far the chat was scrolled.
#[tokio::test]
async fn fr_26_the_draft_keeps_its_surface_and_scroll_position() {
    let mut host = ready("simple-reply", &[]).await;
    let draft = json!({
        "chatId": null, "sessionId": null, "profileId": "personal", "profileName": "Default",
        "signInCommand": "claude", "root": "/p", "text": "x", "attachments": [],
        "surface": "companion", "scroll": 420
    });
    host.request("farmhand.chat.draft", json!({"save": draft}))
        .await
        .outcome
        .expect("save");
    let read = host
        .request("farmhand.chat.draft", json!({}))
        .await
        .outcome
        .expect("read");
    assert_eq!(read, json!({"draft": draft}));
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// Runs the Profiles menu (UI spec F10) with the user's answers, and waits for it to end.
async fn manage(host: &mut Host, answers: &[Value]) {
    host.answers = answers.iter().cloned().collect();
    host.published.clear();
    host.request("commands.execute", json!({"id": "farmhand.manageProfiles"}))
        .await
        .outcome
        .expect("run");
    // The menu ends by saying which profile is shown, whatever was done in it.
    host.until(|t, _| t == "srctool.farmhand.profile.changed")
        .await;
    assert!(
        host.answers.is_empty(),
        "questions not asked: {:?}",
        host.answers
    );
}

async fn profile_names(host: &mut Host) -> Vec<String> {
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    list["profiles"]
        .as_array()
        .expect("profiles")
        .iter()
        .map(|p| p["name"].as_str().unwrap_or("").to_owned())
        .collect()
}

fn pick(id: &str) -> Value {
    json!({"ids": [id]})
}

fn text(value: &str) -> Value {
    json!({"value": value})
}

fn yes(confirmed: bool) -> Value {
    json!({"confirmed": confirmed})
}

/// FR-19, AC-4: a second profile can be added, with the folder written the way a shell takes it.
#[tokio::test]
async fn fr_19_the_menu_adds_a_profile_for_a_folder_under_home() {
    let mut host = ready("simple-reply", &[]).await;
    // Joined part by part: Windows would keep a written "/" and the paths would differ.
    let folder = host.storage.join("home").join(".claude-work");
    std::fs::create_dir_all(&folder).expect("folder");
    manage(
        &mut host,
        &[pick("add"), text("Work"), text("~/.claude-work")],
    )
    .await;
    let list = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list");
    assert_eq!(list["profiles"][1]["name"], "Work");
    assert_eq!(list["profiles"][1]["folder"], folder.display().to_string());
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-19: a dismissed question changes nothing; a folder that isn't there is said, not saved.
#[tokio::test]
async fn fr_19_the_menu_adds_nothing_when_dismissed_or_wrong() {
    let mut host = ready("simple-reply", &[]).await;
    manage(&mut host, &[json!({"ids": null})]).await;
    manage(&mut host, &[pick("add"), json!({"value": null})]).await;
    manage(&mut host, &[pick("add"), text("Work"), text("~/nowhere")]).await;
    assert!(
        host.published
            .iter()
            .any(|(t, v)| t == "ui.notify" && v["level"] == "error"),
        "{:?}",
        host.published
    );
    assert_eq!(profile_names(&mut host).await.len(), 1);
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-19: rename, and remove only after a yes.
#[tokio::test]
async fn fr_19_the_menu_renames_and_removes_a_profile() {
    let mut host = ready("simple-reply", &[]).await;
    std::fs::create_dir_all(host.storage.join("home/.claude-work")).expect("folder");
    manage(
        &mut host,
        &[pick("add"), text("Work"), text("~/.claude-work")],
    )
    .await;
    let id = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list")["profiles"][1]["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let row = pick(&format!("profile:{id}"));
    manage(&mut host, &[row.clone(), pick("rename"), text("Client")]).await;
    assert_eq!(profile_names(&mut host).await[1], "Client");
    manage(&mut host, &[row.clone(), pick("remove"), yes(false)]).await;
    assert_eq!(profile_names(&mut host).await.len(), 2);
    manage(&mut host, &[row, pick("remove"), yes(true)]).await;
    assert_eq!(profile_names(&mut host).await.len(), 1);
    let _ = std::fs::remove_dir_all(&host.storage);
}

/// FR-31, FR-32: Remote Control per profile and keep-awake have their switches here.
#[tokio::test]
async fn fr_31_the_menu_turns_remote_control_and_keep_awake_on() {
    let mut host = ready("simple-reply", &[]).await;
    // Opening the menu saves the default profile's row.
    manage(&mut host, &[json!({"ids": null})]).await;
    let id = host
        .request("farmhand.profiles.list", json!({}))
        .await
        .outcome
        .expect("list")["current"]
        .as_str()
        .expect("current")
        .to_owned();
    manage(&mut host, &[pick(&format!("profile:{id}")), pick("remote")]).await;
    let remote = host
        .request("farmhand.remote.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(remote["profiles"][0]["enabled"], true);
    manage(&mut host, &[pick("awake")]).await;
    let helper = host
        .request("farmhand.helper.status", json!({}))
        .await
        .outcome
        .expect("status");
    assert_eq!(helper["keepAwake"], true);
    let _ = std::fs::remove_dir_all(&host.storage);
}
