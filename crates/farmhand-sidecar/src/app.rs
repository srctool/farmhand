// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar's state and its JSON-RPC handlers (docs/design/03 - Protocol.md): chat start, send and
//! stop, the permission answer, `mcp.call` for the permission tool, and `farmhand.check`.
//! Chat events are published to the views as host events `farmhand.chat.event` and `.state`.
//!
//! Not here yet: profile and session methods (they need Farmhand's settings through the host).

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use croft_protocol::{ErrorCode, RpcError};
use farmhand_core::claude::{self, ClaudeError, Lookup};
use farmhand_core::mcp;
use farmhand_core::options::{Effort, Mode, Options};
use farmhand_core::profiles::{ConfigDir, ProfileSet};
use farmhand_core::stream::ChatEvent;
use serde_json::{Value, json};
use srctool_sprout::{Context, Sprout};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::chat::{ChatManager, ChatSpec, Notice};
use crate::permission::{Answer, Decision, PermissionBridge, Request};
use crate::wire;

/// The MCP tool Claude Code asks before a tool runs (FH-2).
pub const PERMISSION_TOOL: &str = "farmhand_permission";
/// Version of the state `lifecycle.saveState` returns.
pub const STATE_VERSION: u64 = 1;
const MAX_RESTORED: usize = 50;
const TOOL_USE_WAIT: Duration = Duration::from_millis(1500);

/// What the sidecar needs from its surroundings; tests change it, `main` uses the defaults.
#[derive(Debug, Clone, Default)]
pub struct Config {
    pub lookup: Lookup,
    /// Where per-chat MCP configs go. `None`: ask the host for the sprout's storage folder.
    pub storage: Option<PathBuf>,
    /// The `croft` CLI to run as the MCP server.
    pub croft: Option<PathBuf>,
    /// Added to every chat's environment (tests point the fake `claude` with these).
    pub extra_env: Vec<(String, String)>,
}

#[derive(Default)]
struct Shared {
    /// Which chat a tool call belongs to: seen in its `toolUse` event.
    tool_chat: HashMap<String, String>,
}

pub struct App {
    config: Config,
    manager: Mutex<Option<ChatManager>>,
    bridge: PermissionBridge,
    shared: Arc<Mutex<Shared>>,
    profiles: Mutex<ProfileSet>,
    out: UnboundedSender<Notice>,
    forward: Mutex<Option<UnboundedReceiver<Notice>>>,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Moves notices from a runner's channel to the host, remembering which chat a tool call is in.
fn spawn_pump(rx: Receiver<Notice>, shared: Arc<Mutex<Shared>>, out: UnboundedSender<Notice>) {
    std::thread::spawn(move || {
        for notice in rx {
            if let Notice::Event {
                chat_id,
                event: ChatEvent::ToolUse { id, .. },
            } = &notice
            {
                lock(&shared).tool_chat.insert(id.clone(), chat_id.clone());
            }
            if out.send(notice).is_err() {
                break;
            }
        }
    });
}

/// The wire error for one of Farmhand's codes (Protocol › Errors).
pub fn rpc_error(code: &str, message: impl Into<String>) -> RpcError {
    let number = match code {
        "farmhand-claude-find-notFound" => Some(-32010),
        "farmhand-claude-version-tooOld" | "farmhand-claude-version-unreadable" => Some(-32011),
        "farmhand-claude-auth-signedOut" => Some(-32012),
        "farmhand-chat-run-exited" => Some(-32013),
        "farmhand-profile-folder-missing" => Some(-32014),
        _ => None,
    };
    let base = match (number.and_then(ErrorCode::sprout), code) {
        (Some(c), _) => c,
        (None, "farmhand-chat-find-notFound") => ErrorCode::NotFound,
        (None, _) => ErrorCode::InvalidParams,
    };
    RpcError::with_message(base, message.into()).with_data_code(code, None)
}

/// A session id is what Claude Code writes: letters, digits and dashes. Anything else never reaches `--resume`.
fn safe_id(id: &str) -> bool {
    id.len() <= 100
        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

fn invalid(what: &str) -> RpcError {
    RpcError::with_message(
        ErrorCode::InvalidParams,
        format!("missing or wrong: {what}"),
    )
}

impl App {
    pub fn new(config: Config) -> Arc<App> {
        let (bridge_tx, bridge_rx) = channel();
        let (out, forward) = unbounded_channel();
        let app = Arc::new(App {
            config,
            manager: Mutex::new(None),
            bridge: PermissionBridge::new(bridge_tx),
            shared: Arc::default(),
            profiles: Mutex::new(ProfileSet::new()),
            out,
            forward: Mutex::new(Some(forward)),
        });
        spawn_pump(bridge_rx, app.shared.clone(), app.out.clone());
        app
    }

    /// Starts publishing notices to the host, once the first request has given us its client.
    fn ensure_forwarder(&self, ctx: &Context) {
        let Some(mut rx) = lock(&self.forward).take() else {
            return;
        };
        let client = ctx.client.clone();
        tokio::spawn(async move {
            while let Some(notice) = rx.recv().await {
                let (topic, payload) = wire::notice(&notice);
                // A view that is not there yet is not an error; the host drops what nobody listens to.
                let _: Result<Value, _> = client
                    .call(
                        "events.publish",
                        &json!({"topic": topic, "payload": payload}),
                    )
                    .await;
            }
        });
    }

    fn manager(&self, claude: PathBuf) -> MutexGuard<'_, Option<ChatManager>> {
        let mut guard = lock(&self.manager);
        if guard.is_none() {
            let (manager, rx) = ChatManager::new(claude);
            *guard = Some(manager);
            spawn_pump(rx, self.shared.clone(), self.out.clone());
        }
        guard
    }

    fn claude(&self) -> Result<PathBuf, RpcError> {
        claude::check(&self.config.lookup)
            .map(|c| c.path)
            .map_err(|e: ClaudeError| rpc_error(e.code(), e.to_string()))
    }

    /// `farmhand.check`: is a usable Claude Code installed?
    pub fn check(&self) -> Result<Value, RpcError> {
        let c =
            claude::check(&self.config.lookup).map_err(|e| rpc_error(e.code(), e.to_string()))?;
        Ok(
            json!({"path": c.path.display().to_string(), "version": c.version.to_string(), "supported": c.supported}),
        )
    }

    async fn storage(&self, ctx: &Context) -> Result<PathBuf, RpcError> {
        if let Some(p) = &self.config.storage {
            return Ok(p.clone());
        }
        let v: Value = ctx.client.call("storage.path", &Value::Null).await?;
        v["path"]
            .as_str()
            .map(PathBuf::from)
            .ok_or_else(|| invalid("storage.path"))
    }

    fn config_dir(&self, profile_id: Option<&str>) -> Result<Option<String>, RpcError> {
        let profiles = lock(&self.profiles);
        let Some(id) = profile_id else {
            return Ok(None);
        };
        match profiles.get(id) {
            Some(p) => Ok(match p.config_dir() {
                ConfigDir::Unset => None,
                ConfigDir::Set(s) => Some(s),
            }),
            // No profiles set up yet: every id means the default profile.
            None if profiles.profiles().is_empty() => Ok(None),
            None => Err(rpc_error(
                "farmhand-profile-folder-missing",
                format!("no profile {id}"),
            )),
        }
    }

    async fn spec(
        &self,
        ctx: &Context,
        params: &Value,
        chat_key: &str,
    ) -> Result<ChatSpec, RpcError> {
        let root = params["root"].as_str().ok_or_else(|| invalid("root"))?;
        let mut spec = ChatSpec::new(PathBuf::from(root));
        spec.profile_id = params["profileId"].as_str().map(str::to_owned);
        spec.config_dir = self.config_dir(params["profileId"].as_str())?;
        let options = Options {
            model: params["model"].as_str().map(str::to_owned),
            effort: params["effort"].as_str().and_then(Effort::parse),
            mode: params["mode"]
                .as_str()
                .and_then(Mode::parse)
                .unwrap_or_default(),
        };
        let mut command = farmhand_core::claude::ChatCommand::new(
            PathBuf::new(),
            PathBuf::new(),
            farmhand_core::claude::Session::New(String::new()),
        );
        options
            .apply(&mut command)
            .map_err(|e| invalid(&e.to_string()))?;
        spec.model = command.model;
        spec.effort = command.effort;
        spec.permission_mode = command.permission_mode;
        let storage = self.storage(ctx).await?;
        let field = ctx
            .initialize_params()
            .map(|i| i.field.id.clone())
            .unwrap_or_default();
        let croft = self
            .config
            .croft
            .clone()
            .unwrap_or_else(|| PathBuf::from("croft"));
        let config = mcp::write_config(&storage, chat_key, &croft, &field, &[])
            .map_err(|e| invalid(&e.to_string()))?;
        spec.mcp_config = Some(config);
        spec.permission_tool = Some(mcp::PERMISSION_TOOL.to_owned());
        spec.append_system_prompt = Some(mcp::TEND_PROMPT.to_owned());
        spec.env = self.config.extra_env.clone();
        Ok(spec)
    }

    pub async fn chat_start(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.ensure_forwarder(&ctx);
        let message = wire::user_message(&params["message"])
            .map_err(|e| rpc_error("farmhand-chat-message-unsupported", format!("{e:?}")))?;
        let claude = self.claude()?;
        let key = format!(
            "start-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let spec = self.spec(&ctx, &params, &key).await?;
        let (chat, session) = {
            let mut guard = self.manager(claude);
            let manager = guard.as_mut().ok_or_else(|| invalid("manager"))?;
            manager
                .start(spec, &message)
                .map_err(|e| rpc_error(e.code(), e.to_string()))?
        };
        self.bridge.chat_started(&chat);
        Ok(json!({"chatId": chat, "sessionId": session}))
    }

    /// Sends a message to a chat, or (FR-8, restore) to a session: the chat attached to it, or a new
    /// chat opened on it that resumes the session. The second form needs `root` and `profileId`.
    pub async fn chat_send(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.ensure_forwarder(&ctx);
        let message = wire::user_message(&params["message"])
            .map_err(|e| rpc_error("farmhand-chat-message-unsupported", format!("{e:?}")))?;
        let chat = match (params["chatId"].as_str(), params["sessionId"].as_str()) {
            (Some(chat), _) => chat.to_owned(),
            (None, Some(session)) => self.chat_for_session(&ctx, &params, session).await?,
            (None, None) => return Err(invalid("chatId or sessionId")),
        };
        self.bridge.chat_started(&chat);
        let mut guard = lock(&self.manager);
        let manager = guard
            .as_mut()
            .ok_or_else(|| rpc_error("farmhand-chat-find-notFound", format!("no chat {chat}")))?;
        manager
            .send(&chat, &message)
            .map_err(|e| rpc_error(e.code(), e.to_string()))?;
        Ok(json!({"chatId": chat}))
    }

    async fn chat_for_session(
        &self,
        ctx: &Context,
        params: &Value,
        session: &str,
    ) -> Result<String, RpcError> {
        if !safe_id(session) {
            return Err(invalid("sessionId"));
        }
        if let Some(chat) = lock(&self.manager)
            .as_ref()
            .and_then(|m| m.find_by_session(session))
        {
            return Ok(chat);
        }
        let claude = self.claude()?;
        let spec = self.spec(ctx, params, &format!("open-{session}")).await?;
        let mut guard = self.manager(claude);
        let manager = guard.as_mut().ok_or_else(|| invalid("manager"))?;
        Ok(manager.open(spec, session))
    }

    /// `lifecycle.saveState`: which chats there are, so a restored Farmhand can attach them again.
    /// Transcripts are not saved: they are read from Claude Code's store (FH-3).
    pub async fn save_state(&self, _ctx: Context, _params: Value) -> Result<Value, RpcError> {
        let chats: Vec<Value> = lock(&self.manager)
            .as_ref()
            .map(ChatManager::infos)
            .unwrap_or_default()
            .into_iter()
            .map(|c| {
                json!({
                    "sessionId": c.session_id,
                    "root": c.root.display().to_string(),
                    "profileId": c.profile_id,
                    "running": c.running,
                })
            })
            .collect();
        Ok(json!({"state": {"version": STATE_VERSION, "chats": chats}}))
    }

    /// `lifecycle.restoreState`: attaches the saved chats as idle chats (no process; the first message
    /// resumes). Anything that does not read is skipped: a bad state must not stop the sidecar.
    pub async fn restore_state(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        let state = &params["state"];
        if state["version"] != STATE_VERSION {
            return Ok(Value::Null);
        }
        for saved in state["chats"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_RESTORED)
        {
            let (Some(session), Some(root)) = (saved["sessionId"].as_str(), saved["root"].as_str())
            else {
                continue;
            };
            if safe_id(session) {
                let p = json!({"root": root, "profileId": saved["profileId"]});
                // A profile or folder that is gone is skipped; the others still come back.
                let _ = self.chat_for_session(&ctx, &p, session).await;
            }
        }
        Ok(Value::Null)
    }

    pub async fn chat_stop(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        // Deny first: a request waiting on the user must not keep the process alive.
        self.bridge.chat_stopped(chat);
        let guard = lock(&self.manager);
        let manager = guard
            .as_ref()
            .ok_or_else(|| rpc_error("farmhand-chat-find-notFound", format!("no chat {chat}")))?;
        manager
            .stop(chat)
            .map_err(|e| rpc_error(e.code(), e.to_string()))?;
        Ok(json!({}))
    }

    /// The view's answer to a permission card.
    pub async fn chat_permission(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let id = params["requestId"]
            .as_str()
            .ok_or_else(|| invalid("requestId"))?;
        let answer = match params["answer"].as_str() {
            Some("allowOnce") => Answer::AllowOnce,
            Some("allowChat") => Answer::AllowChat,
            Some("deny") => Answer::Deny,
            _ => return Err(invalid("answer")),
        };
        // An answer for a request that is gone (stopped, timed out) is not an error for the view.
        Ok(json!({"applied": self.bridge.answer(id, answer)}))
    }

    /// `mcp.call`: Claude Code's permission prompt tool. Blocks (off the runtime thread) until answered.
    pub async fn mcp_call(self: Arc<Self>, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.ensure_forwarder(&ctx);
        if params["tool"].as_str() != Some(PERMISSION_TOOL) {
            return Err(rpc_error(
                "farmhand-mcp-tool-unknown",
                format!("no tool {}", params["tool"]),
            ));
        }
        let denied =
            |why: &str| json!({"output": Decision::Deny { message: why.into() }.to_text()});
        let Some(request) = Request::from_tool_input(&params["input"]) else {
            return Ok(denied("The permission request was not understood."));
        };
        let Some(chat) = self.chat_of(&request).await else {
            // Riskiest branch, kept narrow: see plans/progress.md.
            return Ok(denied("Farmhand could not tell which chat asked."));
        };
        let bridge = self.bridge.clone();
        let decision = tokio::task::spawn_blocking(move || bridge.request(&chat, request))
            .await
            .unwrap_or(Decision::Deny {
                message: "Farmhand stopped waiting.".into(),
            });
        Ok(json!({"output": decision.to_text()}))
    }

    /// The chat a permission request belongs to: by its tool call id, else the only active chat.
    async fn chat_of(&self, request: &Request) -> Option<String> {
        let start = std::time::Instant::now();
        loop {
            if let Some(id) = &request.tool_use_id
                && let Some(chat) = lock(&self.shared).tool_chat.get(id)
            {
                return Some(chat.clone());
            }
            if start.elapsed() >= TOOL_USE_WAIT {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        self.only_active_chat()
    }

    fn only_active_chat(&self) -> Option<String> {
        let guard = lock(&self.manager);
        guard.as_ref().and_then(ChatManager::sole_active)
    }
}

/// The sidecar with every method Farmhand serves.
pub fn sprout(app: Arc<App>) -> Sprout {
    let a = app.clone();
    let mut s = Sprout::new().method("farmhand.check", move |_ctx, _p: Value| {
        let a = a.clone();
        async move { a.check() }
    });
    macro_rules! route {
        ($name:literal, $method:ident) => {{
            let a = app.clone();
            s = s.method($name, move |ctx, p: Value| {
                let a = a.clone();
                async move { a.$method(ctx, p).await }
            });
        }};
    }
    route!("farmhand.chat.start", chat_start);
    route!("farmhand.chat.send", chat_send);
    route!("farmhand.chat.stop", chat_stop);
    route!("farmhand.chat.permission", chat_permission);
    route!("lifecycle.saveState", save_state);
    route!("lifecycle.restoreState", restore_state);
    let a = app;
    s.method("mcp.call", move |ctx, p: Value| {
        let a = a.clone();
        async move { a.mcp_call(ctx, p).await }
    })
}
