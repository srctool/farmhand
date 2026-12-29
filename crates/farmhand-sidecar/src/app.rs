// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The sidecar's state and its JSON-RPC handlers (docs/design/03 - Protocol.md): chat start, send and
//! stop, the permission answer, `mcp.call` for the permission tool, and `farmhand.check`.
//! Chat events are published to the views as host events `srctool.farmhand.chat.event` and `.state`.
//!
//! Profiles and the session list live here too; their settings are kept in the sprout's storage folder.
//! Chat context, compact, outputs and connectors read what the runner saw (`Shared`).

mod ask;
mod manage;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use croft_protocol::{ErrorCode, RpcError};
use farmhand_core::claude::{self, ClaudeError, Lookup};
use farmhand_core::mcp;
use farmhand_core::options::{Effort, Mode, Options};
use farmhand_core::outputs::Outputs;
use farmhand_core::profiles::{
    ConfigDir, Profile, ProfileError, ProfileSet, SignIn, StatusCache, auth_status_spec,
    store_folder,
};
use farmhand_core::store::Store;
use farmhand_core::stream::ChatEvent;
use farmhand_core::transcript;
use serde_json::{Value, json};
use srctool_sprout::{Context, Sprout};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::chat::{ChatManager, ChatSpec, ChatState, Notice};
use crate::login::{Ended, Logins};
use crate::meta::MetaStore;
use crate::permission::{Answer, Decision, PermissionBridge, Request};
use crate::remote::{KeepAwake, Remote, State as RemoteState};
use crate::spawn::{HostSpawner, Spawner};
use crate::wire;
use farmhand_core::archive::{self, DesktopArchived};

/// The MCP tool Claude Code asks before a tool runs (FH-2).
pub const PERMISSION_TOOL: &str = "farmhand_permission";
/// Version of the state `lifecycle.saveState` returns.
pub const STATE_VERSION: u64 = 1;
const MAX_RESTORED: usize = 50;
const TOOL_USE_WAIT: Duration = Duration::from_millis(1500);

/// The id of the profile switcher in the manifest (`[[contributes.switchers]]`).
const SWITCHER: &str = "profile";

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
    /// The user's home (`None`: `$HOME`); the default profile's store is `<home>/.claude`.
    pub home: Option<PathBuf>,
    /// How many bytes of chat text one list search reads (`None`: 128 MiB).
    pub text_search_budget: Option<u64>,
    /// How often "Sign in again" looks at its login and how long it waits (`None`: 1 s, 10 min).
    pub login_poll: Option<Duration>,
    pub login_wait: Option<Duration>,
    /// Replaces `caffeinate` for keep-awake (FR-32). Tests pass a stub; `None` runs `caffeinate`.
    pub caffeinate: Option<PathBuf>,
    /// The runtime that waits for Croft's answers. `Some`: programs start through Croft's process
    /// API (#66) and handlers run on that runtime, so waiting never stops the connection from
    /// being read. `None`: programs start directly (tests).
    pub pool: Option<tokio::runtime::Handle>,
}

#[derive(Default)]
struct Shared {
    /// What the chat view has not sent, and which chat it is in (FR-26). One per window, in memory
    /// only: it is for the view that replaces this one, not for the next start.
    draft: Option<Value>,
    /// References from other sprouts that no view has taken yet (`ask`).
    asks: std::collections::VecDeque<Value>,
    /// Which chat a tool call belongs to: seen in its `toolUse` event.
    tool_chat: HashMap<String, String>,
    /// Per chat: tokens in the window and its size, from the last finished turn.
    context: HashMap<String, (u64, u64)>,
    servers: HashMap<String, Vec<(String, String, u32)>>,
    outputs: HashMap<String, Outputs>,
    /// Per chat: the `/` list its Claude Code reported.
    commands: HashMap<String, Vec<String>>,
    /// Per chat with a live process: running or waiting for the user (FR-14). A chat that went idle
    /// or exited has no entry.
    live: HashMap<String, ChatState>,
    /// Per chat: the profile it belongs to, set when the chat is made.
    chat_profile: HashMap<String, Option<String>>,
    /// Per profile id: its name and whether it notifies and badges (FH-18). Copied from the
    /// profiles whenever they change, so the notice path never waits on the profiles' lock.
    alerts: HashMap<String, Alerts>,
    /// The surface in use (FR-26): the companion while it shows, otherwise the workbench.
    companion: bool,
    /// The number the dock badge was last set to.
    badge: usize,
    /// Publish finished shell commands for Tend (FR-23); copied from the saved setting.
    mirror: bool,
    /// Per chat: its project folder.
    chat_root: HashMap<String, String>,
    /// Shell calls still running, by tool call id: their command line.
    shell_calls: HashMap<String, String>,
}

#[derive(Debug, Clone)]
struct Alerts {
    name: String,
    notify: bool,
    badge: bool,
}

impl Shared {
    /// Whether a chat's profile has the alert on. A chat with no known profile alerts: a missing
    /// setting must never hide a chat that waits.
    fn alerts_on(&self, chat: &str, pick: impl Fn(&Alerts) -> bool) -> bool {
        self.chat_profile
            .get(chat)
            .and_then(Option::as_ref)
            .and_then(|p| self.alerts.get(p))
            .is_none_or(pick)
    }

    /// How many chats wait for the user and count in the dock badge (FR-14, FH-18).
    fn waiting(&self) -> usize {
        self.live
            .iter()
            .filter(|(chat, s)| **s == ChatState::Waiting && self.alerts_on(chat, |a| a.badge))
            .count()
    }
}

/// Sets the dock badge to the number of chats that wait, when it differs from what it was.
async fn update_badge(shared: &Mutex<Shared>, client: &srctool_sprout::Client) {
    let (waiting, changed) = {
        let mut s = lock(shared);
        let waiting = s.waiting();
        let changed = waiting != s.badge;
        s.badge = waiting;
        (waiting, changed)
    };
    if changed {
        let params = if waiting == 0 {
            json!({})
        } else {
            json!({"count": waiting})
        };
        let _: Result<Value, _> = client.call("ui.badge", &params).await;
    }
}

pub struct App {
    config: Config,
    manager: Mutex<Option<ChatManager>>,
    bridge: PermissionBridge,
    shared: Arc<Mutex<Shared>>,
    profiles: Mutex<ProfileSet>,
    meta: Mutex<MetaStore>,
    remote: Mutex<Remote>,
    /// Whether the profile switcher's items have been sent to the host.
    switcher_sent: Mutex<bool>,
    /// The keep-awake process, while the helper runs and keep-awake is on (FR-32).
    keep_awake: Mutex<KeepAwake>,
    /// The last `srctool.farmhand.helper.status` event sent, so a change is sent once.
    helper_last: Mutex<Option<Value>>,
    /// Claude desktop's archived records, read at most every 30 seconds (FR-36).
    desktop: Mutex<Option<(u64, Vec<DesktopArchived>)>>,
    status: Arc<Mutex<StatusCache>>,
    logins: Arc<Mutex<Logins>>,
    /// How `claude` and the helper's programs are started (#66).
    spawner: Spawner,
    loaded: Mutex<bool>,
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
            match &notice {
                Notice::Event {
                    chat_id,
                    event:
                        ChatEvent::ToolUse {
                            id, name, input, ..
                        },
                } => {
                    let mut s = lock(&shared);
                    s.tool_chat.insert(id.clone(), chat_id.clone());
                    if let Some(command) = input["command"].as_str()
                        && name == "Bash"
                        && s.mirror
                    {
                        s.shell_calls.insert(id.clone(), command.to_owned());
                    }
                    s.outputs
                        .entry(chat_id.clone())
                        .or_default()
                        .record(name, input, |p| std::path::Path::new(p).exists());
                }
                Notice::Event {
                    chat_id,
                    event: ChatEvent::ToolResult { id, output, .. },
                } => {
                    let mut s = lock(&shared);
                    if let Some(command) = s.shell_calls.remove(id) {
                        let cwd = s.chat_root.get(chat_id).cloned().unwrap_or_default();
                        drop(s);
                        let _ = out.send(Notice::Command {
                            chat_id: chat_id.clone(),
                            command,
                            cwd,
                            output: output.clone(),
                        });
                    }
                }
                Notice::Event {
                    chat_id,
                    event:
                        ChatEvent::Usage {
                            used_tokens: Some(used),
                            window_tokens: Some(window),
                            ..
                        },
                } => {
                    lock(&shared)
                        .context
                        .insert(chat_id.clone(), (*used, *window));
                }
                Notice::State { chat_id, state, .. } => {
                    let mut s = lock(&shared);
                    let before = match state {
                        ChatState::Idle | ChatState::Exited => s.live.remove(chat_id),
                        other => s.live.insert(chat_id.clone(), *other),
                    };
                    // Only the step into waiting alerts; a second approval while waiting does not.
                    if *state == ChatState::Waiting && before != Some(ChatState::Waiting) {
                        let profile_id = s.chat_profile.get(chat_id).cloned().flatten();
                        drop(s);
                        let _ = out.send(Notice::Alert {
                            chat_id: chat_id.clone(),
                            profile_id,
                        });
                    }
                }
                Notice::Commands { chat_id, commands } => {
                    lock(&shared)
                        .commands
                        .insert(chat_id.clone(), commands.clone());
                }
                Notice::Servers { chat_id, servers } => {
                    lock(&shared)
                        .servers
                        .insert(chat_id.clone(), servers.clone());
                }
                _ => {}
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
        (None, "farmhand-chat-find-notFound" | "farmhand-session-find-notFound") => {
            ErrorCode::NotFound
        }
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

/// The longest draft kept, in characters.
const MAX_DRAFT: usize = 200_000;

/// A view's draft, rebuilt from the fields it may hold; `None` if one is missing or wrong.
fn draft_of(v: &Value) -> Option<Value> {
    let short = |name: &str| v[name].as_str().filter(|s| s.len() <= 4096);
    let id = |name: &str| match &v[name] {
        Value::Null => Some(Value::Null),
        Value::String(s) if safe_id(s) => Some(json!(s)),
        _ => None,
    };
    let text = v["text"]
        .as_str()
        .filter(|t| t.chars().count() <= MAX_DRAFT)?;
    let attachments = v["attachments"]
        .as_array()
        .filter(|a| a.len() <= 50)?
        .iter()
        .map(|a| {
            let kind = a["kind"]
                .as_str()
                .filter(|k| matches!(*k, "file" | "image"))?;
            let path = a["path"].as_str().filter(|p| p.len() <= 4096)?;
            Some(json!({"kind": kind, "path": path}))
        })
        .collect::<Option<Vec<_>>>()?;
    Some(json!({
        "chatId": id("chatId")?,
        "sessionId": id("sessionId")?,
        "profileId": short("profileId")?,
        "profileName": short("profileName")?,
        "signInCommand": short("signInCommand")?,
        "root": short("root")?,
        "text": text,
        "attachments": attachments,
        "surface": if v["surface"] == "companion" { "companion" } else { "workbench" },
        "scroll": v["scroll"].as_u64().unwrap_or(0),
    }))
}

/// The user's home folder. Windows sets `USERPROFILE` and usually no `HOME`; Croft passes a sidecar
/// whichever the system has.
fn home_from(home: Option<OsString>, user_profile: Option<OsString>) -> PathBuf {
    [home, user_profile]
        .into_iter()
        .flatten()
        .find(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// A field id read from saved state: used in a file the chat's MCP config names, so it is checked.
/// How many bytes of chat text one `sessions.list` search reads (FR-11).
const TEXT_SEARCH_BUDGET: u64 = 128 * 1024 * 1024;

fn field_ok(f: &str) -> bool {
    !f.is_empty() && f.len() <= 100 && f.chars().all(|c| c.is_ascii_graphic())
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn invalid(what: &str) -> RpcError {
    RpcError::with_message(
        ErrorCode::InvalidParams,
        format!("missing or wrong: {what}"),
    )
}

impl App {
    pub fn new(config: Config) -> Arc<App> {
        let spawner = config.pool.clone().map_or(Spawner::Direct, |pool| {
            Spawner::Host(HostSpawner::new(pool))
        });
        let (bridge_tx, bridge_rx) = channel();
        let (out, forward) = unbounded_channel();
        let app = Arc::new(App {
            config,
            manager: Mutex::new(None),
            bridge: PermissionBridge::new(bridge_tx),
            shared: Arc::default(),
            profiles: Mutex::new(ProfileSet::new()),
            meta: Mutex::new(MetaStore::new()),
            remote: Mutex::new(Remote::default()),
            switcher_sent: Mutex::new(false),
            keep_awake: Mutex::new(KeepAwake::default()),
            helper_last: Mutex::new(None),
            desktop: Mutex::new(None),
            status: Arc::default(),
            logins: Arc::default(),
            spawner,
            loaded: Mutex::new(false),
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
        let shared = self.shared.clone();
        let status = self.status.clone();
        tokio::spawn(async move {
            while let Some(notice) = rx.recv().await {
                // A chat began to wait: a Mac notification, if its profile has that on (FH-18).
                if let Notice::Alert { chat_id, .. } = &notice {
                    let title = {
                        let s = lock(&shared);
                        s.alerts_on(chat_id, |a| a.notify).then(|| {
                            s.chat_profile
                                .get(chat_id)
                                .and_then(Option::as_ref)
                                .and_then(|p| s.alerts.get(p))
                                .map_or_else(
                                    || "Farmhand".to_owned(),
                                    |a| format!("Farmhand · {}", a.name),
                                )
                        })
                    };
                    if let Some(title) = title {
                        // Words only: no tool, command or file name reaches a lock screen.
                        let _: Result<Value, _> = client
                            .call(
                                "ui.notify",
                                &json!({"level": "info", "title": title,
                                        "message": "A chat is waiting for your approval."}),
                            )
                            .await;
                    }
                }
                // A real chat that could not authenticate outranks `auth status` (M0-4): the
                // profile is signed out until Claude Code says otherwise (FR-37).
                if let Notice::AuthFailed {
                    profile_id: Some(profile),
                    ..
                } = &notice
                {
                    lock(&status).mark_signed_out(profile, now_secs());
                    let _: Result<Value, _> = client
                        .call(
                            "events.publish",
                            &json!({"topic": "srctool.farmhand.profile.status",
                                    "payload": {"profileId": profile, "signedIn": false}}),
                        )
                        .await;
                }
                let Some((topic, payload)) = wire::notice(&notice) else {
                    continue;
                };
                // The dock badge counts the chats that wait for the user (FR-14, FH-18).
                if matches!(notice, Notice::State { .. }) {
                    update_badge(&shared, &client).await;
                }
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
            let manager = manager.with_spawner(self.spawner.clone());
            *guard = Some(manager);
            spawn_pump(rx, self.shared.clone(), self.out.clone());
        }
        guard
    }

    fn claude(&self) -> Result<PathBuf, RpcError> {
        self.check_claude()
            .map(|c| c.path)
            .map_err(|e: ClaudeError| rpc_error(e.code(), e.to_string()))
    }

    /// Finds `claude` and its version. Through Croft the program is found by the host, by its bare
    /// name, so the answer is `claude --version` run there; a path from a setting is not used (#66).
    fn check_claude(&self) -> Result<claude::Check, ClaudeError> {
        if self.spawner.is_host() {
            claude::check_named("claude", |path| {
                self.spawner.output(&claude::version_spec(path))
            })
        } else {
            claude::check(&self.config.lookup)
        }
    }

    /// `claude auth status --json` for a profile's config folder.
    fn auth_status(
        spawner: &Spawner,
        claude: &Path,
        config: &ConfigDir,
    ) -> std::io::Result<String> {
        spawner.output(&auth_status_spec(claude, config))
    }

    /// `farmhand.check`: is a usable Claude Code installed?
    pub fn check(&self) -> Result<Value, RpcError> {
        let c = self
            .check_claude()
            .map_err(|e| rpc_error(e.code(), e.to_string()))?;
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
        pinned_field: Option<&str>,
    ) -> Result<ChatSpec, RpcError> {
        let root = params["root"].as_str().ok_or_else(|| invalid("root"))?;
        let mut spec = ChatSpec::new(PathBuf::from(root));
        // FR-27: a chat started without a profile gets the profile being shown.
        self.load(ctx).await?;
        let profile_id = params["profileId"]
            .as_str()
            .map(str::to_owned)
            .or_else(|| lock(&self.profiles).current().map(|p| p.id.clone()));
        spec.config_dir = self.config_dir(profile_id.as_deref())?;
        spec.profile_id = profile_id;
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
        // FR-28: the field is the one the chat was made in; a restored chat keeps its own, so a
        // window switch never widens its tools.
        let field = pinned_field.map(str::to_owned).unwrap_or_else(|| {
            ctx.initialize_params()
                .map(|i| i.field.id.clone())
                .unwrap_or_default()
        });
        spec.field = Some(field.clone());
        let croft = self
            .config
            .croft
            .clone()
            .unwrap_or_else(|| PathBuf::from("croft"));
        let config = mcp::write_config(&storage, chat_key, &croft, &field, &[])
            .map_err(|e| invalid(&e.to_string()))?;
        spec.mcp_config = Some(config);
        spec.permission_tool = Some(mcp::PERMISSION_TOOL.to_owned());
        self.load(ctx).await?;
        spec.append_system_prompt = lock(&self.profiles)
            .tend()
            .run_in_tend
            .then(|| mcp::TEND_PROMPT.to_owned());
        spec.env = self.config.extra_env.clone();
        Ok(spec)
    }

    pub async fn chat_start(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.ensure_forwarder(&ctx);
        let message = wire::user_message(&params["message"])
            .map_err(|e| rpc_error("farmhand-chat-message-unsupported", e.to_string()))?;
        let claude = self.claude()?;
        let key = format!(
            "start-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos())
        );
        let spec = self.spec(&ctx, &params, &key, None).await?;
        let profile_of_spec = spec.profile_id.clone();
        let root_of_spec = spec.root.display().to_string();
        self.ensure_signed_in(spec.profile_id.as_deref())?;
        let (chat, session) = {
            let mut guard = self.manager(claude);
            let manager = guard.as_mut().ok_or_else(|| invalid("manager"))?;
            manager
                .start(spec, &message)
                .map_err(|e| rpc_error(e.code(), e.to_string()))?
        };
        self.bridge.chat_started(&chat);
        {
            let mut shared = lock(&self.shared);
            shared.chat_profile.insert(chat.clone(), profile_of_spec);
            shared.chat_root.insert(chat.clone(), root_of_spec);
        }
        if let Some(parent) = params["parentId"].as_str().filter(|p| safe_id(p)) {
            lock(&self.meta).set_parent(&session, Some(parent));
            self.persist(&ctx).await;
        }
        Ok(json!({"chatId": chat, "sessionId": session}))
    }

    /// Sends a message to a chat, or (FR-8, restore) to a session: the chat attached to it, or a new
    /// chat opened on it that resumes the session. The second form needs `root` and `profileId`.
    pub async fn chat_send(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.ensure_forwarder(&ctx);
        let message = wire::user_message(&params["message"])
            .map_err(|e| rpc_error("farmhand-chat-message-unsupported", e.to_string()))?;
        let chat = match (params["chatId"].as_str(), params["sessionId"].as_str()) {
            (Some(chat), _) => chat.to_owned(),
            (None, Some(session)) => self.chat_for_session(&ctx, &params, session, None).await?,
            (None, None) => return Err(invalid("chatId or sessionId")),
        };
        let profile = lock(&self.manager)
            .as_ref()
            .and_then(|m| m.infos().into_iter().find(|c| c.chat_id == chat))
            .and_then(|c| c.profile_id);
        self.ensure_signed_in(profile.as_deref())?;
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
        pinned_field: Option<&str>,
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
        let spec = self
            .spec(ctx, params, &format!("open-{session}"), pinned_field)
            .await?;
        let profile = spec.profile_id.clone();
        let root = spec.root.display().to_string();
        let mut guard = self.manager(claude);
        let manager = guard.as_mut().ok_or_else(|| invalid("manager"))?;
        let chat = manager.open(spec, session);
        let mut shared = lock(&self.shared);
        shared.chat_profile.insert(chat.clone(), profile);
        shared.chat_root.insert(chat.clone(), root);
        Ok(chat)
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
                    "field": c.field,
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
                let field = saved["field"].as_str().filter(|f| field_ok(f));
                let _ = self.chat_for_session(&ctx, &p, session, field).await;
            }
        }
        Ok(Value::Null)
    }

    // ---- profiles and sessions -------------------------------------------------------------

    fn home(&self) -> PathBuf {
        self.config
            .home
            .clone()
            .unwrap_or_else(|| home_from(std::env::var_os("HOME"), std::env::var_os("USERPROFILE")))
    }

    /// Reads the saved profiles and session metadata once.
    async fn load(&self, ctx: &Context) -> Result<(), RpcError> {
        if *lock(&self.loaded) {
            return Ok(());
        }
        let dir = self.storage(ctx).await?;
        let read = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        };
        if let Some(v) = read("profiles.json") {
            *lock(&self.profiles) = ProfileSet::from_json(&v);
        }
        *lock(&self.meta) = MetaStore::load(&dir.join("sessions.json"));
        *lock(&self.loaded) = true;
        self.sync_alerts(ctx);
        // Remote Control that was left on comes back with the sidecar (FR-32).
        self.reconcile_remote();
        self.publish_helper(ctx).await;
        Ok(())
    }

    /// Saves both. A failure is not fatal for the call that changed something: the change holds in
    /// memory and the next save retries. Nothing is written inside a profile folder.
    async fn persist(&self, ctx: &Context) {
        self.sync_alerts(ctx);
        let Ok(dir) = self.storage(ctx).await else {
            return;
        };
        let folders: Vec<PathBuf> = lock(&self.profiles)
            .profiles()
            .iter()
            .map(|p| store_folder(p, &self.home()))
            .collect();
        if folders.iter().any(|f| dir.starts_with(f)) {
            return;
        }
        let _ = std::fs::create_dir_all(&dir);
        let json = lock(&self.profiles).to_json().to_string();
        let _ = std::fs::write(dir.join("profiles.json"), json);
        let refs: Vec<&std::path::Path> = folders.iter().map(PathBuf::as_path).collect();
        let _ = lock(&self.meta).save(&dir.join("sessions.json"), &refs);
    }

    /// Copies each profile's name and alert settings where the notice path reads them, and sets the
    /// dock badge again: turning a profile's badge off must clear it at once.
    fn sync_alerts(&self, ctx: &Context) {
        let alerts = lock(&self.profiles)
            .profiles()
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    Alerts {
                        name: p.name.clone(),
                        notify: p.notify,
                        badge: p.badge,
                    },
                )
            })
            .collect();
        let mirror = lock(&self.profiles).tend().mirror;
        let mut shared = lock(&self.shared);
        shared.alerts = alerts;
        shared.mirror = mirror;
        drop(shared);
        let shared = self.shared.clone();
        let client = ctx.client.clone();
        tokio::spawn(async move { update_badge(&shared, &client).await });
    }

    fn profile_json(&self, p: &Profile) -> Value {
        let status =
            lock(&self.status).get(p, now_secs(), |_| Err(std::io::Error::other("not asked")));
        let (signed_in, account) = match status.map(|s| s.sign_in) {
            Some(SignIn::SignedIn { account } | SignIn::Unverified { account }) => {
                (json!(true), json!(account))
            }
            Some(SignIn::SignedOut) => (json!(false), Value::Null),
            None => (Value::Null, Value::Null),
        };
        json!({"id": p.id, "name": p.name, "icon": p.icon, "folder": p.folder, "signedIn": signed_in, "account": account,
               "notify": p.notify, "badge": p.badge})
    }

    /// Makes the Remote Control processes match the profiles, then keep-awake matches the helper:
    /// it runs only while the helper runs and keep-awake is on (FR-32). Without `claude` no Remote
    /// Control process starts, so the helper is not running and keep-awake stays off.
    fn reconcile_remote(&self) {
        let profiles = lock(&self.profiles).clone();
        if let Ok(claude) = self.claude() {
            lock(&self.remote).reconcile(&self.spawner, &claude, &profiles, &self.config.extra_env);
        }
        let running = lock(&self.remote).running();
        lock(&self.keep_awake).reconcile(
            &self.spawner,
            running && profiles.keep_awake(),
            self.config.caffeinate.as_deref(),
        );
    }

    /// `{running, keepAwake}`: the helper's state, as `farmhand.helper.status` and its event `srctool.farmhand.helper.status` carry it.
    fn helper_json(&self) -> Value {
        let running = lock(&self.remote).running();
        let keep_awake = lock(&self.profiles).keep_awake();
        json!({"running": running, "keepAwake": keep_awake})
    }

    /// Publishes the event `srctool.farmhand.helper.status` when the state has changed since the last one sent (FR-32).
    async fn publish_helper(&self, ctx: &Context) {
        let payload = self.helper_json();
        {
            let mut last = lock(&self.helper_last);
            if last.as_ref() == Some(&payload) {
                return;
            }
            *last = Some(payload.clone());
        }
        let _: Result<Value, _> = ctx
            .client
            .call(
                "events.publish",
                &json!({"topic": "srctool.farmhand.helper.status", "payload": payload}),
            )
            .await;
    }

    /// `farmhand.helper.status`: whether the helper runs and whether keep-awake is on (FR-32).
    pub async fn helper_status(&self, ctx: Context, _params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        Ok(self.helper_json())
    }

    /// `farmhand.helper.setKeepAwake {on}`: keep-awake is optional and off by default (FR-32). It
    /// is saved with the other remote settings and applies at once while the helper runs.
    pub async fn helper_set_keep_awake(
        &self,
        ctx: Context,
        params: Value,
    ) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let on = params["on"].as_bool().ok_or_else(|| invalid("on"))?;
        lock(&self.profiles).set_keep_awake(on);
        self.persist(&ctx).await;
        self.reconcile_remote();
        self.publish_helper(&ctx).await;
        Ok(json!({"keepAwake": on}))
    }

    fn remote_json(&self) -> Value {
        let status = lock(&self.remote).status();
        let profiles = lock(&self.profiles).clone();
        let running = status.iter().any(|(_, s)| *s == RemoteState::Running);
        let rows: Vec<Value> = profiles
            .profiles()
            .iter()
            .map(|p| {
                let folders: Vec<Value> =
                    p.folders
                        .iter()
                        .map(|f| {
                            let state = status
                                .iter()
                                .find(|(t, _)| t.profile_id == p.id && &t.folder == f)
                                .map_or(if p.remote { "unavailable" } else { "off" }, |(_, s)| {
                                    match s {
                                        RemoteState::Running => "running",
                                        RemoteState::Exited => "exited",
                                    }
                                });
                            json!({"path": f, "state": state})
                        })
                        .collect();
                json!({"id": p.id, "name": p.name, "enabled": p.remote, "folders": folders})
            })
            .collect();
        json!({"helperRunning": running, "profiles": rows})
    }

    fn mode_name(companion: bool) -> &'static str {
        if companion { "companion" } else { "workbench" }
    }

    /// `farmhand.mode.set {mode}`: a view says which surface is now in use (FR-26). The view itself
    /// asks Croft to show or hide the companion: Croft keeps a companion with the view's project.
    pub async fn mode_set(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        let companion = match params["mode"].as_str() {
            Some("companion") => true,
            Some("workbench") => false,
            _ => return Err(invalid("mode")),
        };
        let changed = std::mem::replace(&mut lock(&self.shared).companion, companion) != companion;
        if changed {
            let _: Result<Value, _> = ctx
                .client
                .call(
                    "events.publish",
                    &json!({"topic": "srctool.farmhand.mode.changed",
                            "payload": {"mode": Self::mode_name(companion)}}),
                )
                .await;
        }
        Ok(json!({}))
    }

    fn tend_json(&self) -> Value {
        let tend = lock(&self.profiles).tend();
        json!({"runInTend": tend.run_in_tend, "mirror": tend.mirror})
    }

    /// `farmhand.tend.settings`: what Farmhand does about Tend (FR-23).
    pub async fn tend_settings(&self, ctx: Context, _params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        Ok(self.tend_json())
    }

    /// `farmhand.tend.set {runInTend?, mirror?}`: changes what is given; new processes and later
    /// commands follow it.
    pub async fn tend_set(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let flag = |key: &str| match &params[key] {
            Value::Null => Ok(None),
            Value::Bool(b) => Ok(Some(*b)),
            _ => Err(invalid(key)),
        };
        let (run, mirror) = (flag("runInTend")?, flag("mirror")?);
        {
            let mut profiles = lock(&self.profiles);
            let mut tend = profiles.tend();
            tend.run_in_tend = run.unwrap_or(tend.run_in_tend);
            tend.mirror = mirror.unwrap_or(tend.mirror);
            profiles.set_tend(tend);
        }
        self.persist(&ctx).await;
        Ok(self.tend_json())
    }

    /// `farmhand.remote.status`: which profiles have Remote Control on and how each folder is doing.
    pub async fn remote_status(&self, ctx: Context, _params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        Ok(self.remote_json())
    }

    /// `farmhand.remote.set`: turns Remote Control on or off for a profile (off unless asked, FH-11).
    pub async fn remote_set(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["profileId"]
            .as_str()
            .ok_or_else(|| invalid("profileId"))?;
        let enabled = params["enabled"]
            .as_bool()
            .ok_or_else(|| invalid("enabled"))?;
        if enabled {
            // Fails first when there is no `claude`, so the setting is not saved for nothing.
            self.claude()?;
        }
        lock(&self.profiles)
            .set_remote(id, enabled)
            .map_err(Self::profile_err)?;
        self.persist(&ctx).await;
        self.reconcile_remote();
        self.publish_helper(&ctx).await;
        Ok(self.remote_json())
    }

    /// Tells the host which profiles the switcher offers and which is shown (Croft ADR-50): it
    /// makes "Switch profile…", "Next profile" and one "Switch to <name>" command per item. Sent
    /// in the background, because nothing here depends on the host's answer.
    fn sync_switcher(&self, ctx: &Context) {
        let (items, current) = {
            let set = lock(&self.profiles);
            let items: Vec<Value> = set
                .profiles()
                .iter()
                .map(|p| json!({"id": p.id, "label": p.name}))
                .collect();
            (items, set.current().map(|p| p.id.clone()))
        };
        let client = ctx.client.clone();
        tokio::spawn(async move {
            let _: Result<Value, _> = client
                .call(
                    "switchers.setItems",
                    &json!({"switcherId": SWITCHER, "items": items}),
                )
                .await;
            if let Some(id) = current {
                let _: Result<Value, _> = client
                    .call(
                        "switchers.setCurrent",
                        &json!({"switcherId": SWITCHER, "itemId": id}),
                    )
                    .await;
            }
        });
    }

    /// `switchers.selected`: the user picked a profile in the host's picker or pressed its key.
    /// Switching shows another profile; chats keep running in their own (FR-20).
    pub async fn switcher_selected(&self, ctx: Context, params: Value) {
        if params["switcherId"] != SWITCHER {
            return;
        }
        let Some(id) = params["itemId"].as_str() else {
            return;
        };
        if self.load(&ctx).await.is_err() || lock(&self.profiles).switch(id).is_err() {
            return;
        }
        self.persist(&ctx).await;
        // The session list and the chat headers follow.
        let _: Result<Value, _> = ctx
            .client
            .call(
                "events.publish",
                &json!({"topic": "srctool.farmhand.profile.changed", "payload": {"current": id}}),
            )
            .await;
    }

    /// `commands.execute`: the host ran one of Farmhand's commands (a menu item or a key). The views
    /// do the work, so it is handed to them as an event.
    pub async fn commands_execute(
        self: Arc<Self>,
        ctx: Context,
        params: Value,
    ) -> Result<Value, RpcError> {
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        if !id.starts_with("farmhand.") {
            return Err(invalid("id"));
        }
        if id == "farmhand.manageProfiles" {
            tokio::spawn(async move { self.manage_profiles(ctx).await });
            return Ok(Value::Null);
        }
        // Both views hear ⌥⌘I; only the one in use may act on it (FR-26).
        let args = if id == "farmhand.switchMode" {
            json!({"from": Self::mode_name(lock(&self.shared).companion)})
        } else {
            params["args"].clone()
        };
        let _: Result<Value, _> = ctx
            .client
            .call(
                "events.publish",
                &json!({"topic": "srctool.farmhand.command", "payload": {"id": id, "args": args}}),
            )
            .await;
        Ok(Value::Null)
    }

    fn profile_err(e: ProfileError) -> RpcError {
        rpc_error(e.code(), e.to_string())
    }

    pub async fn profiles_list(&self, ctx: Context, _params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        // The first list is the first sign of a host with views: the switcher's items go out now.
        if !std::mem::replace(&mut *lock(&self.switcher_sent), true) {
            self.sync_switcher(&ctx);
        }
        let profiles = lock(&self.profiles).clone();
        Ok(json!({
            "profiles": profiles.profiles().iter().map(|p| self.profile_json(p)).collect::<Vec<_>>(),
            "current": profiles.current().map(|p| p.id.clone()),
        }))
    }

    pub async fn profiles_add(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let name = params["name"].as_str().ok_or_else(|| invalid("name"))?;
        let icon = params["icon"].as_str().unwrap_or("");
        let folder = params["folder"].as_str().filter(|f| !f.is_empty());
        let profile = lock(&self.profiles)
            .add(name, icon, folder)
            .map_err(Self::profile_err)?
            .clone();
        self.persist(&ctx).await;
        self.sync_switcher(&ctx);
        Ok(json!({"profile": self.profile_json(&profile)}))
    }

    pub async fn profiles_update(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        let profile = lock(&self.profiles)
            .update(id, params["name"].as_str(), params["icon"].as_str())
            .map_err(Self::profile_err)?
            .clone();
        // The waiting alerts (FH-18): each is its own switch, and a missing one stays as it was.
        lock(&self.profiles)
            .set_alerts(id, params["notify"].as_bool(), params["badge"].as_bool())
            .map_err(Self::profile_err)?;
        let profile = lock(&self.profiles).get(id).cloned().unwrap_or(profile);
        self.persist(&ctx).await;
        self.sync_switcher(&ctx);
        Ok(json!({"profile": self.profile_json(&profile)}))
    }

    pub async fn profiles_remove(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        lock(&self.profiles).remove(id).map_err(Self::profile_err)?;
        lock(&self.status).forget(id);
        self.persist(&ctx).await;
        self.reconcile_remote();
        self.sync_switcher(&ctx);
        Ok(json!({}))
    }

    pub async fn profiles_switch(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        let current = lock(&self.profiles)
            .switch(id)
            .map_err(Self::profile_err)?
            .id
            .clone();
        self.persist(&ctx).await;
        self.sync_switcher(&ctx);
        Ok(json!({"current": current}))
    }

    /// Refuses to start or continue a chat on a profile that is signed out (FR-37). The chat is not
    /// lost: its messages are in Claude Code's store and the view keeps the draft. A mark left by a
    /// failed chat is checked again first, so signing in from a terminal needs no Farmhand step.
    fn ensure_signed_in(&self, profile_id: Option<&str>) -> Result<(), RpcError> {
        let Some(profile) = profile_id.and_then(|id| lock(&self.profiles).get(id).cloned()) else {
            return Ok(());
        };
        let marked = lock(&self.status)
            .peek(&profile.id)
            .is_some_and(|s| s.sign_in == SignIn::SignedOut);
        if !marked {
            return Ok(());
        }
        let claude = self.claude()?;
        let mut cache = lock(&self.status);
        cache.forget(&profile.id);
        let now = now_secs();
        let status = cache.get(&profile, now, |cfg| {
            Self::auth_status(&self.spawner, &claude, cfg)
        });
        match status.map(|s| s.sign_in) {
            Some(SignIn::SignedOut) => {
                // Keep the mark, so the next check of the list still shows "Signed out".
                cache.mark_signed_out(&profile.id, now);
                Err(rpc_error(
                    "farmhand-claude-auth-signedOut",
                    format!("{} isn't signed in", profile.name),
                ))
            }
            _ => Ok(()),
        }
    }

    /// `farmhand.profiles.signIn`: runs Claude Code's own login for the profile (FR-37, FH-19), then
    /// watches it. The answer comes at once (`started`); the result is the event
    /// `srctool.farmhand.profile.status` with `signedIn` true, or `signInFailed` true.
    pub async fn profiles_sign_in(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"]
            .as_str()
            .ok_or_else(|| invalid("id"))?
            .to_owned();
        let profile = lock(&self.profiles).get(&id).cloned().ok_or_else(|| {
            rpc_error("farmhand-profile-find-notFound", format!("no profile {id}"))
        })?;
        let claude = self.claude()?;
        let started = lock(&self.logins)
            .start(
                &self.spawner,
                &id,
                &claude,
                &profile.config_dir(),
                &self.config.extra_env,
            )
            .map_err(|e| rpc_error("farmhand-claude-auth-login", e.to_string()))?;
        if started {
            let logins = self.logins.clone();
            let status = self.status.clone();
            let spawner = self.spawner.clone();
            let client = ctx.client.clone();
            let poll = self.config.login_poll.unwrap_or(Duration::from_secs(1));
            let wait = self.config.login_wait.unwrap_or(Duration::from_secs(600));
            tokio::spawn(async move {
                let began = std::time::Instant::now();
                let ended = loop {
                    let state = lock(&logins).state(&profile.id);
                    match state {
                        Some(Ended::Running) if began.elapsed() < wait => {
                            tokio::time::sleep(poll).await;
                        }
                        Some(Ended::Running) => {
                            lock(&logins).stop(&profile.id);
                            break Ended::Failed;
                        }
                        Some(done) => break done,
                        None => break Ended::Failed,
                    }
                };
                // Exit 0 is not proof (M0-4): Claude Code's own status has the last word.
                let signed_in = ended == Ended::Success && {
                    let mut cache = lock(&status);
                    cache.forget(&profile.id);
                    matches!(
                        cache
                            .get(&profile, now_secs(), |cfg| {
                                Self::auth_status(&spawner, &claude, cfg)
                            })
                            .map(|s| s.sign_in),
                        Some(SignIn::SignedIn { .. } | SignIn::Unverified { .. })
                    )
                };
                let payload = if signed_in {
                    json!({"profileId": profile.id, "signedIn": true})
                } else {
                    json!({"profileId": profile.id, "signedIn": false, "signInFailed": true})
                };
                let _: Result<Value, _> = client
                    .call(
                        "events.publish",
                        &json!({"topic": "srctool.farmhand.profile.status", "payload": payload}),
                    )
                    .await;
            });
        }
        Ok(json!({"started": started}))
    }

    /// Asks `claude auth status` for the profile (cached 10 minutes).
    pub async fn profiles_status(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        let profile = lock(&self.profiles).get(id).cloned().ok_or_else(|| {
            rpc_error("farmhand-profile-find-notFound", format!("no profile {id}"))
        })?;
        let claude = self.claude()?;
        let now = now_secs();
        // A short command; it runs here rather than on a blocking thread.
        let status = lock(&self.status).get(&profile, now, |cfg| {
            Self::auth_status(&self.spawner, &claude, cfg)
        });
        let Some(status) = status else {
            return Err(rpc_error(
                "farmhand-claude-auth-signedOut",
                "claude auth status gave no readable answer",
            ));
        };
        let (signed_in, account, verified) = match status.sign_in {
            SignIn::SignedIn { account } => (true, account, true),
            SignIn::Unverified { account } => (true, account, false),
            SignIn::SignedOut => (false, None, true),
        };
        Ok(
            json!({"signedIn": signed_in, "verified": verified, "account": account, "checkedAt": status.checked_at}),
        )
    }

    fn store_for(
        &self,
        profile_id: Option<&str>,
        cache: Option<PathBuf>,
    ) -> Result<Store, RpcError> {
        let profiles = lock(&self.profiles);
        let folder = match profile_id.and_then(|id| profiles.get(id)) {
            Some(p) => store_folder(p, &self.home()),
            None if profile_id.is_none() || profiles.profiles().is_empty() => {
                self.home().join(".claude")
            }
            None => {
                return Err(rpc_error(
                    "farmhand-profile-find-notFound",
                    format!("no profile {}", profile_id.unwrap_or("")),
                ));
            }
        };
        Store::open(&folder, cache)
            .map_err(|e| rpc_error("farmhand-profile-folder-missing", e.to_string()))
    }

    /// Claude desktop's archived sessions: read-only, optional, cached for 30 seconds. Where it
    /// keeps them is the macOS place found in M0-5; elsewhere there is none.
    fn desktop_archived(&self) -> Vec<DesktopArchived> {
        let now = now_secs();
        let mut cache = lock(&self.desktop);
        if let Some((at, rows)) = cache.as_ref()
            && now.saturating_sub(*at) < 30
        {
            return rows.clone();
        }
        let dir = self
            .home()
            .join("Library/Application Support/Claude/claude-code-sessions");
        let rows = archive::read_desktop(&dir);
        *cache = Some((now, rows.clone()));
        rows
    }

    /// `farmhand.sessions.archive`: archives or brings back a session in Farmhand's own settings.
    /// A session archived in Claude desktop is only ever read; it is brought back there.
    pub async fn sessions_archive(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"]
            .as_str()
            .filter(|i| safe_id(i))
            .ok_or_else(|| invalid("id"))?;
        let archived = params["archived"]
            .as_bool()
            .ok_or_else(|| invalid("archived"))?;
        lock(&self.meta).archive(id, archived);
        self.persist(&ctx).await;
        Ok(json!({}))
    }

    /// `farmhand.sessions.archived`: archived sessions of every profile, by title, folder or text.
    pub async fn sessions_archived(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let query = params["query"].as_str().unwrap_or("").trim().to_lowercase();
        let words = archive::words(&query);
        let desktop = self.desktop_archived();
        let profiles: Vec<(Option<String>, String)> = {
            let set = lock(&self.profiles);
            if set.profiles().is_empty() {
                vec![(None, "Default".to_owned())]
            } else {
                set.profiles()
                    .iter()
                    .map(|p| (Some(p.id.clone()), p.name.clone()))
                    .collect()
            }
        };
        let storage = self.storage(&ctx).await?;
        let mut rows: Vec<(Option<String>, Value)> = Vec::new();
        for (profile, name) in profiles {
            let cache = storage.join(format!(
                "index-{}.json",
                profile
                    .as_deref()
                    .map_or_else(|| "default".to_owned(), |p| p.replace(['/', '\\'], "_"))
            ));
            // A profile whose folder cannot be read has nothing to list; the others still do.
            let Ok(store) = self.store_for(profile.as_deref(), Some(cache)) else {
                continue;
            };
            let Ok(sessions) = store.list(None) else {
                continue;
            };
            for info in sessions {
                let (mine, hidden, title) = {
                    let meta = lock(&self.meta);
                    let m = meta.get(&info.id);
                    (m.archived, m.hidden, m.title)
                };
                let from_desktop = desktop.iter().find(|d| d.session_id == info.id);
                if hidden || !(mine || from_desktop.is_some()) {
                    continue;
                }
                let title = title.unwrap_or_else(|| info.title.clone());
                let folder = info
                    .cwd
                    .clone()
                    .or_else(|| from_desktop.and_then(|d| d.cwd.clone()))
                    .unwrap_or_default();
                let matches = query.is_empty()
                    || title.to_lowercase().contains(&query)
                    || folder.to_lowercase().contains(&query)
                    || store
                        .session_file(&info.id, None)
                        .is_some_and(|f| archive::text_contains_all(&f, &words).found);
                if !matches {
                    continue;
                }
                rows.push((
                    info.last_time.clone(),
                    json!({"id": info.id, "profileId": profile, "profileName": name,
                           "title": title, "folder": folder, "lastActivity": info.last_time,
                           "source": if mine { "farmhand" } else { "desktop" }}),
                ));
            }
        }
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        rows.truncate(500);
        Ok(json!({"sessions": rows.into_iter().map(|r| r.1).collect::<Vec<_>>()}))
    }

    /// `farmhand.sessions.list`: the store's sessions for a folder, with renames, pins and parents applied.
    pub async fn sessions_list(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let root = params["root"].as_str().ok_or_else(|| invalid("root"))?;
        let profile = params["profileId"].as_str();
        let cache = self.storage(&ctx).await?.join(format!(
            "index-{}.json",
            profile.map_or_else(|| "default".to_owned(), |p| p.replace(['/', '\\'], "_"))
        ));
        let store = self.store_for(profile, Some(cache))?;
        let sessions = store
            .list(Some(root))
            .map_err(|e| rpc_error("farmhand-profile-folder-missing", e.to_string()))?;
        let query = params["query"].as_str().unwrap_or("").trim().to_lowercase();
        let active = lock(&self.manager)
            .as_ref()
            .map(ChatManager::infos)
            .unwrap_or_default();
        let desktop = self.desktop_archived();
        let listed = lock(&self.meta).overlay(sessions);
        // FR-11: every word of the search is in the title, or in the messages of the chat. The text
        // of the newest chats is read first and the reading stops at a budget, so a folder with
        // very many chats still answers; `partial` says that older chats were checked by title only.
        let words = archive::words(&query);
        let store_ref = &store;
        let mut budget = self.config.text_search_budget.unwrap_or(TEXT_SEARCH_BUDGET);
        let mut partial = false;
        let live = lock(&self.shared).live.clone();
        let rows: Vec<Value> = listed
            .into_iter()
            // A session archived in Claude desktop is in the Archived section, not here.
            .filter(|s| !desktop.iter().any(|d| d.session_id == s.info.id))
            .filter(|s| {
                if words.is_empty() {
                    return true;
                }
                let title = s.title.to_lowercase();
                if words.iter().all(|w| title.contains(w.as_str())) {
                    return true;
                }
                if budget == 0 {
                    partial = true;
                    return false;
                }
                let Some(file) = store_ref.session_file(&s.info.id, Some(root)) else {
                    return false;
                };
                let found = archive::text_contains_all(&file, &words);
                budget = budget.saturating_sub(found.bytes.max(1));
                found.found
            })
            .map(|s| {
                let state = match active.iter().find(|c| c.session_id == s.info.id) {
                    Some(c) if c.running => match live.get(&c.chat_id) {
                        Some(ChatState::Waiting) => "waiting",
                        _ => "running",
                    },
                    _ => "idle",
                };
                json!({"id": s.info.id, "title": s.title, "pinned": s.pinned,
                       "lastActivity": s.info.last_time, "state": state, "parentId": s.parent})
            })
            .collect();
        Ok(json!({"sessions": rows, "cursor": null, "partial": partial}))
    }

    /// `farmhand.sessions.get`: a window of a stored session as chat events (FR-8). Without
    /// `fromEvent` it is the last `count` events; `count` is 200 by default and at most 500.
    pub async fn sessions_get(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"].as_str().ok_or_else(|| invalid("id"))?;
        let store = self.store_for(params["profileId"].as_str(), None)?;
        let path = store
            .session_file(id, params["root"].as_str())
            .ok_or_else(|| {
                rpc_error("farmhand-session-find-notFound", format!("no session {id}"))
            })?;
        let events = transcript::read_events(&path)
            .map_err(|e| rpc_error("farmhand-session-find-notFound", e.to_string()))?;
        let from = params["fromEvent"].as_u64().map(|n| n as usize);
        let count = params["count"]
            .as_u64()
            .map_or(200, |n| (n as usize).clamp(1, 500));
        let (shown, total) = transcript::window(events, from, count);
        Ok(json!({"events": shown.iter().map(wire::event).collect::<Vec<_>>(), "total": total}))
    }

    pub async fn sessions_rename(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"]
            .as_str()
            .filter(|i| safe_id(i))
            .ok_or_else(|| invalid("id"))?;
        let title = params["title"].as_str().ok_or_else(|| invalid("title"))?;
        lock(&self.meta).rename(id, title);
        self.persist(&ctx).await;
        Ok(json!({}))
    }

    pub async fn sessions_pin(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        let id = params["id"]
            .as_str()
            .filter(|i| safe_id(i))
            .ok_or_else(|| invalid("id"))?;
        let pinned = params["pinned"]
            .as_bool()
            .ok_or_else(|| invalid("pinned"))?;
        lock(&self.meta).pin(id, pinned);
        self.persist(&ctx).await;
        Ok(json!({}))
    }

    /// `farmhand.chat.context`: how full the window was after the last finished turn (FR-16).
    /// Before a chat has finished a turn the numbers are `null`.
    pub async fn chat_context(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        self.known_chat(chat)?;
        Ok(match lock(&self.shared).context.get(chat) {
            Some((used, window)) => json!({"usedTokens": used, "windowTokens": window,
                "percent": *used as f64 * 100.0 / *window as f64}),
            None => json!({"usedTokens": null, "windowTokens": null, "percent": null}),
        })
    }

    /// `farmhand.chat.compact`: sends `/compact` to the chat (resuming it when idle). The result
    /// shows in the chat as usual and the next `chat.context` reflects the smaller window.
    pub async fn chat_compact(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        self.known_chat(chat)?;
        self.chat_send(
            ctx,
            json!({"chatId": chat, "message": {"text": "/compact"}}),
        )
        .await?;
        Ok(json!({}))
    }

    /// `farmhand.chat.outputs`: files the chat wrote. Line counts need Graft (M2-2): `adds`/`dels` are `null`.
    pub async fn chat_outputs(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        self.known_chat(chat)?;
        let files: Vec<Value> = lock(&self.shared)
            .outputs
            .get(chat)
            .map(|o| {
                o.files()
                    .iter()
                    .map(|f| json!({"path": f.path, "created": f.created, "adds": null, "dels": null}))
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({"files": files}))
    }

    /// `farmhand.chat.draft`: with `save`, keeps it; always without, answers what is kept (FR-26).
    /// The two modes are two views, and this is how the second starts where the first stopped.
    pub async fn chat_draft(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        if let Some(save) = params.get("save") {
            let draft = draft_of(save).ok_or_else(|| invalid("save"))?;
            lock(&self.shared).draft = Some(draft);
            return Ok(json!({}));
        }
        Ok(json!({"draft": lock(&self.shared).draft}))
    }

    /// `farmhand.chat.connectors`: the MCP servers the chat's process connected, from its `init` line.
    pub async fn chat_connectors(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        self.known_chat(chat)?;
        let servers: Vec<Value> = lock(&self.shared)
            .servers
            .get(chat)
            .map(|s| {
                s.iter()
                    .map(|(name, status, tools)| {
                        json!({"name": name, "status": status,
                        "needsSignIn": status == "needs-auth", "tools": tools})
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(json!({"servers": servers}))
    }

    /// `farmhand.chat.folders`: the working folder and the folders added to the chat (FR-15).
    pub async fn chat_folders(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        let found = lock(&self.manager).as_ref().and_then(|m| m.folders(chat));
        let (root, added) = found
            .ok_or_else(|| rpc_error("farmhand-chat-find-notFound", format!("no chat {chat}")))?;
        Ok(json!({"root": root.display().to_string(), "added": paths(&added)}))
    }

    /// `farmhand.chat.addFolder`: adds a folder to the chat; it reaches Claude Code at the chat's
    /// next process start (`--add-dir`).
    pub async fn chat_add_folder(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["chatId"].as_str().ok_or_else(|| invalid("chatId"))?;
        let folder = params["folder"].as_str().ok_or_else(|| invalid("folder"))?;
        let mut guard = lock(&self.manager);
        let manager = guard
            .as_mut()
            .ok_or_else(|| rpc_error("farmhand-chat-find-notFound", format!("no chat {chat}")))?;
        let added = manager
            .add_folder(chat, Path::new(folder))
            .map_err(|e| rpc_error(e.code(), e.to_string()))?;
        Ok(json!({"added": paths(&added)}))
    }

    fn known_chat(&self, chat: &str) -> Result<(), RpcError> {
        let known = lock(&self.manager)
            .as_ref()
            .is_some_and(|m| m.infos().iter().any(|c| c.chat_id == chat));
        if known {
            Ok(())
        } else {
            Err(rpc_error(
                "farmhand-chat-find-notFound",
                format!("no chat {chat}"),
            ))
        }
    }

    /// `farmhand.chat.running`: the chats that have a process, with whether each waits for the user
    /// (FR-14). The session list uses it to mark rows after a `srctool.farmhand.chat.state` event.
    pub async fn chat_running(&self, _ctx: Context, _params: Value) -> Result<Value, RpcError> {
        let live = lock(&self.shared).live.clone();
        let chats: Vec<Value> = lock(&self.manager)
            .as_ref()
            .map(ChatManager::infos)
            .unwrap_or_default()
            .into_iter()
            .filter(|c| c.running)
            .map(|c| {
                let waiting = live.get(&c.chat_id) == Some(&ChatState::Waiting);
                json!({"chatId": c.chat_id, "sessionId": c.session_id, "profileId": c.profile_id,
                       "state": if waiting { "waiting" } else { "running" }})
            })
            .collect();
        let waiting = chats.iter().filter(|c| c["state"] == "waiting").count();
        Ok(json!({"chats": chats, "waiting": waiting}))
    }

    /// `farmhand.chat.commands`: the `/` list. A chat whose Claude Code has started gives its own
    /// list (`source: "claude"`); otherwise the profile's and the project's folders are read.
    pub async fn chat_commands(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        self.load(&ctx).await?;
        if let Some(chat) = params["chatId"].as_str() {
            self.known_chat(chat)?;
            if let Some(list) = lock(&self.shared)
                .commands
                .get(chat)
                .filter(|l| !l.is_empty())
            {
                let commands: Vec<Value> = list
                    .iter()
                    .map(|n| json!({"name": n, "source": "claude"}))
                    .collect();
                return Ok(json!({"commands": commands}));
            }
        }
        let root = PathBuf::from(params["root"].as_str().ok_or_else(|| invalid("root"))?);
        let profile = params["profileId"].as_str();
        let folder = {
            let profiles = lock(&self.profiles);
            match profile.and_then(|id| profiles.get(id)) {
                Some(p) => store_folder(p, &self.home()),
                None => self.home().join(".claude"),
            }
        };
        let commands: Vec<Value> = farmhand_core::commands::scan(&folder, &root)
            .into_iter()
            .map(|c| json!({"name": c.name, "kind": c.kind, "source": c.source}))
            .collect();
        Ok(json!({"commands": commands}))
    }

    /// `farmhand.chat.attach`: saves a pasted or dropped image (base64) in the sprout's own storage
    /// folder and returns its path for `attachments`. Nothing is written into the user's folders.
    pub async fn chat_attach(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        let bytes = params["data"]
            .as_str()
            .and_then(farmhand_core::image::base64_decode)
            .ok_or_else(|| invalid("data"))?;
        if bytes.len() > farmhand_core::image::MAX_IMAGE_BYTES {
            return Err(rpc_error(
                "farmhand-chat-message-unsupported",
                "the image is larger than 5 MB",
            ));
        }
        let media = farmhand_core::image::media_type(&bytes).ok_or_else(|| {
            rpc_error(
                "farmhand-chat-message-unsupported",
                "only PNG, JPEG, GIF and WebP images can be attached",
            )
        })?;
        let dir = self.storage(&ctx).await?.join("attachments");
        std::fs::create_dir_all(&dir)
            .map_err(|e| rpc_error("farmhand-storage-write", e.to_string()))?;
        let name = format!(
            "paste-{}.{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
            farmhand_core::image::extension(media)
        );
        let path = dir.join(name);
        std::fs::write(&path, &bytes)
            .map_err(|e| rpc_error("farmhand-storage-write", e.to_string()))?;
        Ok(json!({"path": path.display().to_string(), "kind": "image"}))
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

impl Drop for App {
    fn drop(&mut self) {
        // The fields drop next and would kill their programs one by one through Croft.
        if let Spawner::Host(host) = &self.spawner {
            host.detach();
        }
    }
}

impl App {
    /// Remembers the connection to Croft for starting programs (the first handler that runs has it).
    fn attach(&self, ctx: &Context) {
        if let Spawner::Host(host) = &self.spawner {
            host.attach(&ctx.client);
        }
    }

    /// Runs a handler on the pool when there is one. A handler may wait for Croft (a program's
    /// start, its input, its end); on the connection's own runtime that would stop the connection
    /// from reading the answer (#66).
    async fn on_pool<T: Send + 'static>(
        self: &Arc<Self>,
        ctx: &Context,
        work: impl std::future::Future<Output = Result<T, RpcError>> + Send + 'static,
    ) -> Result<T, RpcError> {
        self.attach(ctx);
        match &self.config.pool {
            None => work.await,
            Some(pool) => pool.spawn(work).await.unwrap_or_else(|e| {
                Err(RpcError::with_message(
                    ErrorCode::InternalError,
                    format!("handler failed: {e}"),
                ))
            }),
        }
    }
}

/// A view knows the project only by Croft's address (`croft://…`); `claude`, its history and the
/// folder checks need the folder, which Croft gives a sidecar only (ADR-64, `fs.direct`).
async fn local_root(ctx: &Context, mut params: Value) -> Result<Value, RpcError> {
    let Some(uri) = params["root"]
        .as_str()
        .filter(|r| r.starts_with("croft://"))
    else {
        return Ok(params);
    };
    let found: Value = ctx
        .client
        .call("fs.localPath", &json!({"uri": uri}))
        .await?;
    params["root"] = json!(
        found["path"]
            .as_str()
            .ok_or_else(|| invalid("fs.localPath"))?
    );
    Ok(params)
}

/// The sidecar with every method Farmhand serves.
pub fn sprout(app: Arc<App>) -> Sprout {
    let a = app.clone();
    let mut s = Sprout::new().method("farmhand.check", move |ctx, _p: Value| {
        let a = a.clone();
        async move {
            let b = a.clone();
            a.on_pool(&ctx, async move { b.check() }).await
        }
    });
    let a = app.clone();
    s = s.method("providers.call", move |ctx, p: Value| {
        let a = a.clone();
        async move {
            let b = a.clone();
            let c = ctx.clone();
            a.on_pool(&ctx, async move { b.providers_call(c, p).await })
                .await
        }
    });
    let a = app.clone();
    s = s.method("farmhand.ask.take", move |_ctx, _p: Value| {
        let a = a.clone();
        async move { Ok::<_, RpcError>(a.ask_take()) }
    });
    macro_rules! route {
        ($name:literal, $method:ident) => {{
            let a = app.clone();
            s = s.method($name, move |ctx, p: Value| {
                let a = a.clone();
                async move {
                    let (b, c) = (a.clone(), ctx.clone());
                    a.on_pool(&ctx, async move {
                        let p = local_root(&c, p).await?;
                        b.$method(c, p).await
                    })
                    .await
                }
            });
        }};
    }
    route!("farmhand.profiles.list", profiles_list);
    route!("farmhand.profiles.add", profiles_add);
    route!("farmhand.profiles.update", profiles_update);
    route!("farmhand.profiles.remove", profiles_remove);
    route!("farmhand.profiles.switch", profiles_switch);
    route!("farmhand.profiles.status", profiles_status);
    route!("farmhand.profiles.signIn", profiles_sign_in);
    route!("farmhand.mode.set", mode_set);
    route!("farmhand.tend.settings", tend_settings);
    route!("farmhand.tend.set", tend_set);
    route!("farmhand.remote.status", remote_status);
    route!("farmhand.remote.set", remote_set);
    route!("farmhand.helper.status", helper_status);
    route!("farmhand.helper.setKeepAwake", helper_set_keep_awake);
    route!("farmhand.sessions.list", sessions_list);
    route!("farmhand.sessions.get", sessions_get);
    route!("farmhand.sessions.rename", sessions_rename);
    route!("farmhand.sessions.pin", sessions_pin);
    route!("farmhand.sessions.archive", sessions_archive);
    route!("farmhand.sessions.archived", sessions_archived);
    route!("farmhand.chat.start", chat_start);
    route!("farmhand.chat.send", chat_send);
    route!("farmhand.chat.stop", chat_stop);
    route!("farmhand.chat.running", chat_running);
    route!("farmhand.chat.commands", chat_commands);
    route!("farmhand.chat.attach", chat_attach);
    route!("farmhand.chat.context", chat_context);
    route!("farmhand.chat.compact", chat_compact);
    route!("farmhand.chat.outputs", chat_outputs);
    route!("farmhand.chat.connectors", chat_connectors);
    route!("farmhand.chat.draft", chat_draft);
    route!("farmhand.chat.permission", chat_permission);
    route!("farmhand.chat.folders", chat_folders);
    route!("farmhand.chat.addFolder", chat_add_folder);
    route!("lifecycle.saveState", save_state);
    route!("lifecycle.restoreState", restore_state);
    let a = app.clone();
    s = s.method("commands.execute", move |ctx, p: Value| {
        let a = a.clone();
        async move {
            let (b, c) = (a.clone(), ctx.clone());
            a.on_pool(&ctx, async move { b.commands_execute(c, p).await })
                .await
        }
    });
    let a = app.clone();
    s = s.notification("switchers.selected", move |ctx, p: Value| {
        let a = a.clone();
        async move {
            a.attach(&ctx);
            match a.config.pool.clone() {
                // It may start or stop programs: not on the connection's own runtime.
                Some(pool) => {
                    let work = a.clone();
                    drop(pool.spawn(async move { work.switcher_selected(ctx, p).await }));
                }
                None => a.switcher_selected(ctx, p).await,
            }
        }
    });
    let a = app.clone();
    s = s.method("mcp.call", move |ctx, p: Value| {
        let a = a.clone();
        async move {
            let (b, c) = (a.clone(), ctx.clone());
            a.on_pool(&ctx, async move { b.mcp_call(c, p).await }).await
        }
    });
    // What a program started through Croft prints and how it ends arrives as notifications. They
    // are handled on the connection's own runtime, in the order they come, so output stays in order.
    if let Spawner::Host(host) = &app.spawner {
        let hub = host.hub();
        s = s.notification("process.output", move |_ctx, p: Value| {
            let hub = hub.clone();
            async move { hub.output(&p) }
        });
        let hub = host.hub();
        s = s.notification("process.exit", move |_ctx, p: Value| {
            let hub = hub.clone();
            async move { hub.exit(&p) }
        });
    }
    // Croft starts the sidecar at login (`contributes.startActions`, FR-32) and nobody has asked it
    // anything yet: read the saved profiles now, which brings Remote Control and keep-awake back,
    // instead of waiting for the first request (M4-2, #72).
    let a = app;
    s.on_initialized(move |ctx| async move {
        let b = a.clone();
        let c = ctx.clone();
        let _ = a.on_pool(&ctx, async move { b.load(&c).await }).await;
    })
}

fn paths(list: &[PathBuf]) -> Vec<String> {
    list.iter().map(|p| p.display().to_string()).collect()
}

#[cfg(test)]
mod home_tests {
    use super::home_from;
    use std::path::PathBuf;

    #[test]
    fn nfr_6_windows_has_no_home_so_the_user_profile_stands_in() {
        let dir = |d: &str| Some(d.into());
        assert_eq!(
            home_from(None, dir("C:/Users/a")),
            PathBuf::from("C:/Users/a")
        );
        assert_eq!(
            home_from(dir(""), dir("C:/Users/a")),
            PathBuf::from("C:/Users/a")
        );
        assert_eq!(
            home_from(dir("/home/a"), dir("C:/x")),
            PathBuf::from("/home/a")
        );
        assert_eq!(home_from(None, None), PathBuf::new());
    }
}
