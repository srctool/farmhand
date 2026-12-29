// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar starting `claude` through Croft's process API (#66), against a fake host that runs
//! the fake `claude` and sends `process.output` and `process.exit` the way Croft v0.8.0 does.
//! What the host would refuse (an absolute path, a folder the user did not allow) it refuses here.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use croft_protocol::codec::MessageCodec;
use croft_protocol::handshake::{self, IdRef, InitializeParams, SproutInfo};
use croft_protocol::{ErrorCode, Id, Message, Notification, Request, Response, RpcError};
use farmhand_sidecar::app::{App, Config, sprout};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::io::{DuplexStream, ReadHalf, WriteHalf, duplex, split};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_util::codec::{FramedRead, FramedWrite};

const WAIT: Duration = Duration::from_secs(15);

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/streams")
}

fn fake_claude() -> PathBuf {
    static BUILD: std::sync::Once = std::sync::Once::new();
    BUILD.call_once(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let status = Command::new(cargo)
            .args(["build", "-p", "fake-claude"])
            .status()
            .expect("cargo build");
        assert!(status.success());
    });
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"));
    target.join("debug").join(if cfg!(windows) {
        "fake-claude.exe"
    } else {
        "fake-claude"
    })
}

/// A program the fake host started.
struct Started {
    child: Arc<Mutex<Child>>,
    stdin: Option<ChildStdin>,
}

/// What the fake host does when `process.spawn` is called.
#[derive(Default, Clone, Copy, PartialEq)]
enum Refuse {
    #[default]
    Nothing,
    /// No `claude` on the host's `PATH`.
    NotFound,
    /// The user said no to the folder.
    Folder,
}

struct Host {
    input: FramedRead<ReadHalf<DuplexStream>, MessageCodec>,
    output: FramedWrite<WriteHalf<DuplexStream>, MessageCodec>,
    next_id: i64,
    published: Vec<(String, Value)>,
    responses: Vec<Response>,
    storage: PathBuf,
    /// The params of every `process.spawn`.
    spawns: Vec<Value>,
    /// Every `process.write`, decoded.
    writes: Vec<String>,
    calls: Vec<String>,
    started: HashMap<String, Started>,
    refuse: Refuse,
    notices_tx: UnboundedSender<(&'static str, Value)>,
    notices: UnboundedReceiver<(&'static str, Value)>,
    next_process: u32,
}

fn error(code: ErrorCode, data_code: &str, message: &str) -> RpcError {
    RpcError::with_message(code, message).with_data_code(data_code, None)
}

impl Host {
    async fn send(&mut self, m: impl Into<Message>) {
        self.output.send(m.into()).await.expect("send");
    }

    /// Reads one message from the sidecar, or forwards what a started program printed.
    async fn step(&mut self) {
        tokio::select! {
            next = tokio::time::timeout(WAIT, self.input.next()) => {
                let next = next.expect("sidecar answers in time");
                match next.expect("open").expect("framing").expect("message") {
                    Message::Request(r) => self.answer(r).await,
                    Message::Response(r) => self.responses.push(r),
                    Message::Notification(_) => {}
                }
            }
            Some((method, params)) = self.notices.recv() => {
                self.send(Notification::new(method, Some(params))).await;
            }
        }
    }

    async fn answer(&mut self, r: Request) {
        let params = r.params.clone().unwrap_or(Value::Null);
        self.calls.push(r.method.clone());
        let result: Result<Value, RpcError> = match r.method.as_str() {
            "events.publish" => {
                self.published.push((
                    params["topic"].as_str().unwrap_or("").to_owned(),
                    params["payload"].clone(),
                ));
                Ok(Value::Null)
            }
            "switchers.setItems" | "switchers.setCurrent" | "ui.badge" | "ui.notify" => {
                self.published.push((r.method.clone(), params));
                Ok(Value::Null)
            }
            // The project's address is Croft's; only the sidecar gets the folder (ADR-64).
            "fs.localPath" => {
                assert_eq!(params["uri"], "croft://local/p1/");
                Ok(json!({"path": std::env::temp_dir().display().to_string()}))
            }
            "storage.path" => Ok(json!({"path": self.storage.display().to_string()})),
            "process.spawn" => self.spawn(&params),
            "process.write" => {
                let id = params["processId"].as_str().unwrap_or("");
                let bytes = STANDARD
                    .decode(params["data"].as_str().unwrap_or(""))
                    .expect("base64");
                self.writes
                    .push(String::from_utf8_lossy(&bytes).into_owned());
                match self.started.get_mut(id).and_then(|p| p.stdin.as_mut()) {
                    Some(stdin) => stdin
                        .write_all(&bytes)
                        .and_then(|()| stdin.flush())
                        .map(|()| Value::Null)
                        .map_err(|_| {
                            error(
                                ErrorCode::InternalError,
                                "croft-process-write-failed",
                                "not reading",
                            )
                        }),
                    None => Err(error(
                        ErrorCode::InvalidParams,
                        "croft-process-write-closed",
                        "The program's input is closed.",
                    )),
                }
            }
            "process.closeStdin" => {
                if let Some(p) = self
                    .started
                    .get_mut(params["processId"].as_str().unwrap_or(""))
                {
                    drop(p.stdin.take());
                }
                Ok(Value::Null)
            }
            "process.kill" => {
                if let Some(p) = self.started.get(params["processId"].as_str().unwrap_or("")) {
                    let _ = p.child.lock().expect("lock").kill();
                }
                Ok(Value::Null)
            }
            _ => Ok(Value::Null),
        };
        match result {
            Ok(value) => self.send(r.ok(value)).await,
            Err(e) => self.send(r.err(e)).await,
        }
    }

    fn spawn(&mut self, params: &Value) -> Result<Value, RpcError> {
        self.spawns.push(params.clone());
        // Croft takes a bare name only, and a folder only through `cwdPath`.
        let name = params["command"].as_str().unwrap_or("");
        assert!(!name.contains('/'), "an absolute path: {name}");
        assert!(params.get("cwd").is_none());
        if self.refuse == Refuse::NotFound || name != "claude" {
            return Err(error(
                ErrorCode::NotFound,
                "croft-process-spawn-notFound",
                "No such program on this device.",
            ));
        }
        if self.refuse == Refuse::Folder && params.get("cwdPath").is_some() {
            return Err(error(
                ErrorCode::PermissionDenied,
                "croft-broker-call-denied",
                "The folder was not allowed.",
            ));
        }
        let mut cmd = Command::new(fake_claude());
        cmd.args(
            params["args"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .filter_map(Value::as_str),
        )
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
        if let Some(dir) = params["cwdPath"].as_str() {
            cmd.current_dir(dir);
        }
        for (k, v) in params["env"].as_object().into_iter().flatten() {
            cmd.env(k, v.as_str().unwrap_or(""));
        }
        let mut child = cmd.spawn().expect("fake claude starts");
        self.next_process += 1;
        let id = format!("pr{}", self.next_process);
        let pump = |mut pipe: Box<dyn Read + Send>,
                    stream: &'static str,
                    id: String,
                    tx: UnboundedSender<(&'static str, Value)>| {
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 16 * 1024];
                while let Ok(n) = pipe.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let _ = tx.send(("process.output", json!({"processId": id, "stream": stream, "data": STANDARD.encode(&buf[..n]), "encoding": "base64"})));
                }
            })
        };
        let out = pump(
            Box::new(child.stdout.take().expect("out")),
            "stdout",
            id.clone(),
            self.notices_tx.clone(),
        );
        let err = pump(
            Box::new(child.stderr.take().expect("err")),
            "stderr",
            id.clone(),
            self.notices_tx.clone(),
        );
        let stdin = child.stdin.take();
        let child = Arc::new(Mutex::new(child));
        let (waiting, tx, id2) = (child.clone(), self.notices_tx.clone(), id.clone());
        std::thread::spawn(move || {
            let status = loop {
                if let Some(s) = waiting.lock().expect("lock").try_wait().expect("wait") {
                    break s;
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            let _ = out.join();
            let _ = err.join();
            let mut exit = json!({"processId": id2});
            if let Some(code) = status.code() {
                exit["code"] = json!(code);
            }
            let _ = tx.send(("process.exit", exit));
        });
        self.started.insert(id.clone(), Started { child, stdin });
        Ok(json!({"processId": id}))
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

    async fn until(&mut self, pred: impl Fn(&str, &Value) -> bool) -> Value {
        loop {
            if let Some((_, v)) = self.published.iter().find(|(t, v)| pred(t, v)) {
                return v.clone();
            }
            self.step().await;
        }
    }
}

/// Starts the sidecar with a pool, as `main` does, and the handshake done.
async fn ready(extra: &[(&str, &str)], refuse: Refuse) -> (Host, tokio::runtime::Runtime) {
    let pool = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("pool");
    let storage = std::env::temp_dir().join(format!(
        "farmhand-hosted-{}-{}",
        std::process::id(),
        Instant::now_id()
    ));
    let mut env = vec![(
        "FARMHAND_FAKE_FIXTURE".to_owned(),
        fixtures().join("simple-reply.jsonl").display().to_string(),
    )];
    env.extend(
        extra
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned())),
    );
    let config = Config {
        storage: Some(storage.clone()),
        croft: Some(PathBuf::from("/opt/croft")),
        extra_env: env,
        home: Some(storage.join("home")),
        pool: Some(pool.handle().clone()),
        ..Config::default()
    };
    let (host_io, sidecar_io) = duplex(256 * 1024);
    let (read, write) = split(sidecar_io);
    tokio::spawn(sprout(App::new(config)).serve(read, write));
    let (read, write) = split(host_io);
    let (notices_tx, notices) = unbounded_channel();
    let mut host = Host {
        input: FramedRead::new(read, MessageCodec::default()),
        output: FramedWrite::new(write, MessageCodec::default()),
        next_id: 0,
        published: Vec::new(),
        responses: Vec::new(),
        storage,
        spawns: Vec::new(),
        writes: Vec::new(),
        calls: Vec::new(),
        started: HashMap::new(),
        refuse,
        notices_tx,
        notices,
        next_process: 0,
    };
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
    (host, pool)
}

struct Instant;
impl Instant {
    fn now_id() -> u128 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    }
}

fn start_params(root: &std::path::Path) -> Value {
    json!({"root": root.display().to_string(), "profileId": "personal", "message": {"text": "hello", "attachments": [], "mentions": []}})
}

fn is_state(state: &'static str) -> impl Fn(&str, &Value) -> bool {
    move |t, v| t == "srctool.farmhand.chat.state" && v["state"] == state
}

#[tokio::test]
async fn m4_66_a_chat_runs_through_the_hosts_process_api() {
    let (mut host, pool) = ready(&[], Refuse::Nothing).await;
    let root = std::env::temp_dir();
    let r = host
        .request("farmhand.chat.start", start_params(&root))
        .await;
    r.outcome.expect("start works");
    host.until(is_state("idle")).await;

    let states: Vec<&str> = host
        .published
        .iter()
        .filter(|(t, _)| t == "srctool.farmhand.chat.state")
        .filter_map(|(_, v)| v["state"].as_str())
        .collect();
    assert_eq!(states, ["starting", "running", "idle"]);
    let kinds: Vec<&str> = host
        .published
        .iter()
        .filter(|(t, _)| t == "srctool.farmhand.chat.event")
        .filter_map(|(_, v)| v["event"]["kind"].as_str())
        .collect();
    assert_eq!(kinds.first(), Some(&"user"));
    assert!(kinds.contains(&"text"), "{kinds:?}");

    // The version was asked with the bare name; the chat with the folder as `cwdPath`.
    assert_eq!(host.spawns[0]["command"], "claude");
    assert_eq!(host.spawns[0]["args"], json!(["--version"]));
    let chat = host
        .spawns
        .iter()
        .find(|s| s["args"].to_string().contains("stream-json"))
        .expect("the chat was started");
    assert_eq!(chat["command"], "claude");
    assert_eq!(chat["cwdPath"], root.display().to_string());
    // The user's message went in through `process.write`, and the turn's end closed the input.
    assert!(
        host.writes.iter().any(|w| w.contains("hello")),
        "{:?}",
        host.writes
    );
    assert!(host.calls.iter().any(|c| c == "process.closeStdin"));
    pool.shutdown_background();
}

#[tokio::test]
async fn m4_66_only_the_profiles_own_variables_go_to_the_host() {
    let (mut host, pool) = ready(&[], Refuse::Nothing).await;
    host.request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    host.until(is_state("idle")).await;
    for spawn in &host.spawns {
        let keys: Vec<&String> = spawn["env"].as_object().expect("env").keys().collect();
        // Nothing of the user's environment and no credential: what the test points the fake with.
        assert!(
            keys.iter()
                .all(|k| k.starts_with("FARMHAND_FAKE_") || *k == "CLAUDE_CONFIG_DIR"),
            "{keys:?}"
        );
    }
    pool.shutdown_background();
}

#[tokio::test]
async fn m4_66_a_missing_claude_is_the_find_error_with_no_chat() {
    let (mut host, pool) = ready(&[], Refuse::NotFound).await;
    let r = host
        .request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await;
    let error = r.outcome.expect_err("no claude");
    assert_eq!(error.code.code(), -32010, "{error:?}");
    assert!(
        host.published
            .iter()
            .all(|(t, _)| t != "srctool.farmhand.chat.state")
    );
    pool.shutdown_background();
}

#[tokio::test]
async fn m4_66_a_folder_the_user_did_not_allow_is_a_start_error() {
    let (mut host, pool) = ready(&[], Refuse::Folder).await;
    let r = host
        .request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await;
    let error = r.outcome.expect_err("folder refused");
    assert!(error.message.contains("not allowed"), "{error:?}");
    pool.shutdown_background();
}

#[tokio::test]
async fn m4_66_stop_sends_the_interrupt_through_the_host() {
    let (mut host, pool) = ready(
        &[
            ("FARMHAND_FAKE_HOLD", "1"),
            ("FARMHAND_FAKE_INTERRUPT_OK", "1"),
        ],
        Refuse::Nothing,
    )
    .await;
    let started = host
        .request("farmhand.chat.start", start_params(&std::env::temp_dir()))
        .await
        .outcome
        .expect("start");
    host.until(is_state("running")).await;
    host.request("farmhand.chat.stop", json!({"chatId": started["chatId"]}))
        .await
        .outcome
        .expect("stop");
    host.until(|t, v| {
        t == "srctool.farmhand.chat.state" && (v["state"] == "idle" || v["state"] == "exited")
    })
    .await;
    assert!(
        host.writes.iter().any(|w| w.contains("interrupt")),
        "{:?}",
        host.writes
    );
    pool.shutdown_background();
}

#[tokio::test]
async fn m4_71_a_chat_started_at_crofts_address_runs_in_the_projects_folder() {
    let (mut host, pool) = ready(&[], Refuse::Nothing).await;
    let mut params = start_params(&std::env::temp_dir());
    params["root"] = json!("croft://local/p1/");
    host.request("farmhand.chat.start", params)
        .await
        .outcome
        .expect("start works");
    host.until(is_state("idle")).await;
    let folder = std::env::temp_dir().display().to_string();
    let chat = host.spawns.last().expect("a spawn");
    assert_eq!(chat["cwdPath"], json!(folder));
    pool.shutdown_background();
}

// Tend's "Ask Farmhand about this" (Tend FR-25): Farmhand provides `srctool.farmhand/ask@1`.
fn attach(params: Value) -> Value {
    json!({"interface": "srctool.farmhand/ask@1", "method": "attach", "params": params})
}

fn reference() -> Value {
    json!({"root": "croft://local/p1", "path": "lib/main.dart", "startLine": 12, "endLine": 14,
           "text": "class Greeting {}", "unsaved": false, "languageId": "dart", "symbol": "Greeting"})
}

#[tokio::test]
async fn tend_fr_25_a_reference_waits_for_a_view_and_brings_up_the_companion() {
    let (mut host, pool) = ready(&[], Refuse::Nothing).await;
    let answer = host.request("providers.call", attach(reference())).await;
    assert_eq!(answer.outcome.expect("attach"), json!({}));
    assert!(
        host.published
            .iter()
            .any(|(t, _)| t == "srctool.farmhand.ask"),
        "the views are told"
    );
    assert!(host.calls.iter().any(|c| c == "companions.show"));
    assert!(host.writes.is_empty(), "nothing is sent to Claude");

    let taken = host.request("farmhand.ask.take", json!({})).await;
    assert_eq!(taken.outcome.expect("take"), json!({"asks": [reference()]}));
    let again = host.request("farmhand.ask.take", json!({})).await;
    assert_eq!(
        again.outcome.expect("take"),
        json!({"asks": []}),
        "taken once"
    );
    pool.shutdown_background();
}

#[tokio::test]
async fn tend_fr_25_another_method_or_a_wrong_reference_is_refused() {
    let (mut host, pool) = ready(&[], Refuse::Nothing).await;
    let other = json!({"interface": "srctool.farmhand/ask@1", "method": "send", "params": {}});
    let answer = host.request("providers.call", other).await;
    assert_eq!(
        answer.outcome.expect_err("refused").code,
        ErrorCode::MethodNotFound
    );

    let wrong = [
        ("root", json!("/Users/x/project")),
        ("path", json!("../secret")),
        ("path", json!("/etc/hosts")),
        ("path", json!("a\nb")),
        ("startLine", json!(0)),
        ("endLine", json!(11)),
        ("text", json!("x".repeat(8 * 1024 + 1))),
        ("unsaved", json!("no")),
        ("languageId", json!("dart\n```")),
        ("symbol", json!("a\nb")),
    ];
    for (field, value) in wrong {
        let mut params = reference();
        params[field] = value.clone();
        let answer = host.request("providers.call", attach(params)).await;
        let code = answer.outcome.err().map(|e| e.code);
        assert_eq!(code, Some(ErrorCode::InvalidParams), "{field} {value}");
    }
    let taken = host.request("farmhand.ask.take", json!({})).await;
    assert_eq!(taken.outcome.expect("take"), json!({"asks": []}));
    pool.shutdown_background();
}

#[test]
fn tend_fr_25_the_manifest_provides_the_interface() {
    let manifest = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../sprout.toml"),
    )
    .expect("sprout.toml");
    assert!(manifest.contains(r#"provides = ["srctool.farmhand/ask@1"]"#));
}
