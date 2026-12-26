// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The chat runner (FR-2, FR-7, FR-8; FH-5): one `claude` process per **active** chat.
//!
//! A chat is a Claude Code session plus, while a turn runs, a process. When the turn ends
//! (`result`) the runner closes the process's stdin, `claude` exits, and the chat is `idle` with no
//! process; the next message resumes the session (`--resume`). Stop sends an interrupt on stdin
//! and kills the process only if it does not finish in time. The session stays resumable.
//!
//! Plain threads and channels, no async runtime: the sidecar's RPC layer reads [`Notice`]s from the
//! receiver [`ChatManager::new`] returns and turns them into `srctool.farmhand.chat.event` and
//! `srctool.farmhand.chat.state` notifications.

use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::spawn::{Control, Spawner, wait};
use farmhand_core::claude::{ChatCommand, Session, new_session_id};
use farmhand_core::stream::{
    ChatEvent, Decoder, EncodeError, Frame, LineBuffer, UserMessage, encode_interrupt,
    encode_user_message,
};

/// How long a stopped turn gets to finish before the process is killed.
pub const STOP_GRACE: Duration = Duration::from_secs(3);
/// Lines of stderr kept for the "process ended" message.
pub const STDERR_LINES: usize = 20;
const STDERR_LINE_LIMIT: usize = 500;

/// A chat's id. It is also what the views address; the session id may be unknown until `init`.
pub type ChatId = String;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChatState {
    Starting,
    Running,
    /// Waiting for the user (an approval or an answer); set by the permission bridge (M1-6).
    Waiting,
    Idle,
    Exited,
}

/// What the runner tells the RPC layer.
#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    /// A shell command finished and is to be shown in Tend (FR-23).
    Command {
        chat_id: ChatId,
        command: String,
        cwd: String,
        output: String,
    },
    Event {
        chat_id: ChatId,
        event: ChatEvent,
    },
    State {
        chat_id: ChatId,
        state: ChatState,
        exit_code: Option<i32>,
        stderr_tail: Vec<String>,
    },
    /// The MCP servers a process connected, for `chat.connectors`. Not published to the host.
    Servers {
        chat_id: ChatId,
        servers: Vec<(String, String, u32)>,
    },
    /// A chat just began to wait for the user (FH-18): the app decides, per profile, whether that
    /// is a Mac notification. Not published as it is.
    Alert {
        chat_id: ChatId,
        profile_id: Option<String>,
    },
    /// The `/` list Claude Code reported at start-up, for `chat.commands`. Not published to the host.
    Commands {
        chat_id: ChatId,
        commands: Vec<String>,
    },
    /// A turn failed because the profile is not signed in (FR-37). Not published as it is: the app
    /// turns it into the profile's "Signed out" state.
    AuthFailed {
        chat_id: ChatId,
        profile_id: Option<String>,
    },
}

/// Why a chat operation failed. Codes are the Protocol's error names.
#[derive(Debug)]
pub enum ChatError {
    /// `claude` could not be started.
    Spawn {
        code: &'static str,
        source: io::Error,
    },
    UnknownChat(String),
    /// The message could not be encoded (e.g. an image before M3-2).
    Encode(EncodeError),
    /// Writing to the process failed; it probably just ended.
    Write(io::Error),
    /// A folder the session panel may not add (FR-15); the text says why.
    Folder(String),
}

impl ChatError {
    pub fn code(&self) -> &'static str {
        match self {
            ChatError::Spawn { code, .. } => code,
            ChatError::UnknownChat(_) => "farmhand-chat-find-notFound",
            ChatError::Encode(_) => "farmhand-chat-message-unsupported",
            ChatError::Write(_) => "farmhand-chat-run-exited",
            ChatError::Folder(_) => "farmhand-chat-folder-refused",
        }
    }
}

impl std::fmt::Display for ChatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChatError::Spawn { source, .. } => write!(f, "could not start claude: {source}"),
            ChatError::UnknownChat(id) => write!(f, "no chat {id}"),
            ChatError::Encode(e) => write!(f, "{e}"),
            ChatError::Write(e) => write!(f, "could not write to claude: {e}"),
            ChatError::Folder(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for ChatError {}

/// A chat as a freeze sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatInfo {
    pub chat_id: ChatId,
    pub session_id: String,
    pub root: PathBuf,
    pub profile_id: Option<String>,
    /// The Croft field whose sprouts' tools the chat's MCP config lists (FR-28).
    pub field: Option<String>,
    pub running: bool,
}

/// What a chat is started with; the session and process come from the runner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatSpec {
    pub root: PathBuf,
    /// The Farmhand profile id the chat belongs to (kept so a restore can put it back).
    pub profile_id: Option<String>,
    /// The Croft field the chat was pinned to when it was made (FR-28).
    pub field: Option<String>,
    /// The profile's `CLAUDE_CONFIG_DIR` (`None` = unset, the default profile).
    pub config_dir: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub permission_mode: Option<String>,
    pub mcp_config: Option<PathBuf>,
    pub permission_tool: Option<String>,
    pub append_system_prompt: Option<String>,
    pub add_dirs: Vec<PathBuf>,
    pub env: Vec<(String, String)>,
}

impl ChatSpec {
    pub fn new(root: PathBuf) -> ChatSpec {
        ChatSpec {
            root,
            profile_id: None,
            field: None,
            config_dir: None,
            model: None,
            effort: None,
            permission_mode: None,
            mcp_config: None,
            permission_tool: None,
            append_system_prompt: None,
            add_dirs: Vec::new(),
            env: Vec::new(),
        }
    }

    fn command(&self, claude: &Path, session: Session) -> ChatCommand {
        ChatCommand {
            claude: claude.to_owned(),
            root: self.root.clone(),
            session,
            config_dir: self.config_dir.clone(),
            model: self.model.clone(),
            effort: self.effort.clone(),
            permission_mode: self.permission_mode.clone(),
            mcp_config: self.mcp_config.clone(),
            permission_tool: self.permission_tool.clone(),
            append_system_prompt: self.append_system_prompt.clone(),
            add_dirs: self.add_dirs.clone(),
            env: self.env.clone(),
        }
    }
}

/// A running process of a chat.
struct Process {
    /// Which process this is, so a late timer never kills its successor.
    generation: u64,
    stdin: Stdin,
    child: Arc<dyn Control>,
}

/// A process's input; taking it out closes it.
type Stdin = Arc<Mutex<Option<Box<dyn Write + Send>>>>;

struct Chat {
    session_id: String,
    spec: ChatSpec,
    process: Option<Process>,
    generation: u64,
}

type Chats = Arc<Mutex<HashMap<ChatId, Chat>>>;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Owns the chats and their processes.
pub struct ChatManager {
    claude: PathBuf,
    spawner: Spawner,
    notices: Sender<Notice>,
    chats: Chats,
    next_chat: u64,
    stop_grace: Duration,
}

impl ChatManager {
    /// `claude` is the binary to run (from `farmhand_core::claude::check`). Notices arrive on the receiver.
    pub fn new(claude: PathBuf) -> (ChatManager, Receiver<Notice>) {
        let (notices, rx) = channel();
        let manager = ChatManager {
            claude,
            spawner: Spawner::Direct,
            notices,
            chats: Arc::default(),
            next_chat: 0,
            stop_grace: STOP_GRACE,
        };
        (manager, rx)
    }

    /// Starts `claude` through `spawner` (Croft's process API in the sidecar; #66).
    pub fn with_spawner(mut self, spawner: Spawner) -> ChatManager {
        self.spawner = spawner;
        self
    }

    /// Changes how long a stopped turn may take before the kill (tests use a short one).
    pub fn with_stop_grace(mut self, grace: Duration) -> ChatManager {
        self.stop_grace = grace;
        self
    }

    /// Starts a chat: a new session and its first process, and sends the first message.
    /// Returns the chat id and the session id (chosen here, so it is known at once).
    pub fn start(
        &mut self,
        spec: ChatSpec,
        message: &UserMessage,
    ) -> Result<(ChatId, String), ChatError> {
        let line = encode_user_message(message).map_err(ChatError::Encode)?;
        self.next_chat += 1;
        let chat_id = format!("chat-{}", self.next_chat);
        let session_id = new_session_id();
        lock(&self.chats).insert(
            chat_id.clone(),
            Chat {
                session_id: session_id.clone(),
                spec,
                process: None,
                generation: 0,
            },
        );
        if let Err(e) = self.launch(&chat_id, Session::New(session_id.clone()), &line, message) {
            lock(&self.chats).remove(&chat_id);
            return Err(e);
        }
        Ok((chat_id, session_id))
    }

    /// Attaches a chat to an existing session without starting a process; the first `send` resumes it.
    pub fn open(&mut self, spec: ChatSpec, session_id: &str) -> ChatId {
        self.next_chat += 1;
        let chat_id = format!("chat-{}", self.next_chat);
        lock(&self.chats).insert(
            chat_id.clone(),
            Chat {
                session_id: session_id.to_owned(),
                spec,
                process: None,
                generation: 0,
            },
        );
        chat_id
    }

    /// Sends a message. A turn in progress gets it on the same process; an idle chat is resumed.
    pub fn send(&mut self, chat_id: &str, message: &UserMessage) -> Result<(), ChatError> {
        let line = encode_user_message(message).map_err(ChatError::Encode)?;
        let (session_id, running_stdin) = {
            let chats = lock(&self.chats);
            let chat = chats
                .get(chat_id)
                .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
            (
                chat.session_id.clone(),
                chat.process.as_ref().map(|p| p.stdin.clone()),
            )
        };
        // If the process ended between the check and the write, fall through and resume instead.
        if let Some(stdin) = running_stdin
            && write_line(&stdin, &line).is_ok()
        {
            self.emit_user(chat_id, message);
            return Ok(());
        }
        self.launch(chat_id, Session::Resume(session_id), &line, message)
    }

    /// Stops the running turn: an interrupt on stdin, then a kill if it does not finish in time.
    /// The session stays resumable. A chat with no process is left alone.
    pub fn stop(&self, chat_id: &str) -> Result<(), ChatError> {
        let chats = lock(&self.chats);
        let chat = chats
            .get(chat_id)
            .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
        let Some(process) = &chat.process else {
            return Ok(());
        };
        // A failed write means the process is already ending.
        let _ = write_line(
            &process.stdin,
            &encode_interrupt(&format!("stop-{}", process.generation)),
        );
        let (generation, child, chats_ref, id, grace) = (
            process.generation,
            process.child.clone(),
            self.chats.clone(),
            chat_id.to_owned(),
            self.stop_grace,
        );
        thread::spawn(move || {
            thread::sleep(grace);
            let still_running = lock(&chats_ref)
                .get(&id)
                .and_then(|c| c.process.as_ref())
                .is_some_and(|p| p.generation == generation);
            if still_running {
                child.kill();
            }
        });
        Ok(())
    }

    /// The chat attached to a session, if there is one.
    pub fn find_by_session(&self, session_id: &str) -> Option<ChatId> {
        lock(&self.chats)
            .iter()
            .find(|(_, c)| c.session_id == session_id)
            .map(|(id, _)| id.clone())
    }

    /// Every chat, for freezing: what a restore needs to attach them again.
    pub fn infos(&self) -> Vec<ChatInfo> {
        let mut all: Vec<ChatInfo> = lock(&self.chats)
            .iter()
            .map(|(id, c)| ChatInfo {
                chat_id: id.clone(),
                session_id: c.session_id.clone(),
                root: c.spec.root.clone(),
                profile_id: c.spec.profile_id.clone(),
                field: c.spec.field.clone(),
                running: c.process.is_some(),
            })
            .collect();
        all.sort_by(|a, b| a.chat_id.cmp(&b.chat_id));
        all
    }

    /// The chat's working folder and the folders added to it (FR-15).
    pub fn folders(&self, chat_id: &str) -> Option<(PathBuf, Vec<PathBuf>)> {
        lock(&self.chats)
            .get(chat_id)
            .map(|c| (c.spec.root.clone(), c.spec.add_dirs.clone()))
    }

    /// Adds a folder to the chat (`--add-dir` from the next process start; a running process keeps
    /// the folders it was started with). Refused when it is not a folder, is already part of the
    /// chat, or overlaps the project of a chat under another profile (Architecture › folder isolation).
    pub fn add_folder(&mut self, chat_id: &str, folder: &Path) -> Result<Vec<PathBuf>, ChatError> {
        let folder = std::fs::canonicalize(folder)
            .ok()
            .filter(|f| f.is_dir())
            .ok_or_else(|| ChatError::Folder(format!("{} is not a folder", folder.display())))?;
        let mut chats = lock(&self.chats);
        let own = chats
            .get(chat_id)
            .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
        let (own_profile, own_root) = (own.spec.profile_id.clone(), own.spec.root.clone());
        let canon = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_owned());
        if canon(&own_root) == folder || own.spec.add_dirs.iter().any(|d| canon(d) == folder) {
            return Err(ChatError::Folder(format!(
                "{} is already part of this chat",
                folder.display()
            )));
        }
        let overlaps = |root: &Path| {
            let root = canon(root);
            folder.starts_with(&root) || root.starts_with(&folder)
        };
        if chats.iter().any(|(id, c)| {
            id != chat_id && c.spec.profile_id != own_profile && overlaps(&c.spec.root)
        }) {
            return Err(ChatError::Folder(format!(
                "{} belongs to a project open under another profile",
                folder.display()
            )));
        }
        let chat = chats
            .get_mut(chat_id)
            .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
        chat.spec.add_dirs.push(folder);
        Ok(chat.spec.add_dirs.clone())
    }

    /// The session id of a chat.
    pub fn session_id(&self, chat_id: &str) -> Option<String> {
        lock(&self.chats).get(chat_id).map(|c| c.session_id.clone())
    }

    /// Chats that have a process right now. Idle chats have none (FH-5).
    pub fn active(&self) -> usize {
        lock(&self.chats)
            .values()
            .filter(|c| c.process.is_some())
            .count()
    }

    /// The one chat with a process, when exactly one has.
    pub fn sole_active(&self) -> Option<ChatId> {
        let chats = lock(&self.chats);
        let mut active = chats
            .iter()
            .filter(|(_, c)| c.process.is_some())
            .map(|(id, _)| id.clone());
        match (active.next(), active.next()) {
            (Some(one), None) => Some(one),
            _ => None,
        }
    }

    /// Kills every process (shutdown).
    pub fn shutdown(&self) {
        for chat in lock(&self.chats).values() {
            if let Some(p) = &chat.process {
                p.child.kill();
            }
        }
    }

    fn emit_user(&self, chat_id: &str, message: &UserMessage) {
        let _ = self.notices.send(Notice::Event {
            chat_id: chat_id.to_owned(),
            event: ChatEvent::User {
                text: message.text.clone(),
                attachments: message.attachments.clone(),
            },
        });
    }

    fn launch(
        &self,
        chat_id: &str,
        session: Session,
        line: &str,
        message: &UserMessage,
    ) -> Result<(), ChatError> {
        let process = {
            let chats = lock(&self.chats);
            let chat = chats
                .get(chat_id)
                .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
            chat.spec.command(&self.claude, session).spec()
        };
        let spawned = self
            .spawner
            .spawn(&process)
            .map_err(|source| ChatError::Spawn {
                code: if source.kind() == io::ErrorKind::NotFound {
                    "farmhand-claude-find-notFound"
                } else {
                    "farmhand-chat-run-exited"
                },
                source,
            })?;
        let (stdout, stderr) = (spawned.stdout, spawned.stderr);
        let stdin: Stdin = Arc::new(Mutex::new(spawned.stdin));
        let child = spawned.control;
        let generation = {
            let mut chats = lock(&self.chats);
            let chat = chats
                .get_mut(chat_id)
                .ok_or_else(|| ChatError::UnknownChat(chat_id.to_owned()))?;
            chat.generation += 1;
            chat.process = Some(Process {
                generation: chat.generation,
                stdin: stdin.clone(),
                child: child.clone(),
            });
            chat.generation
        };
        self.state(chat_id, ChatState::Starting, None, Vec::new());
        self.emit_user(chat_id, message);
        write_line(&stdin, line).map_err(ChatError::Write)?;

        let tail = Arc::new(Mutex::new(VecDeque::new()));
        let stderr_reader = stderr.map(|stderr| {
            let tail = tail.clone();
            thread::spawn(move || read_stderr(stderr, &tail))
        });
        let (notices, chats, chat_id) =
            (self.notices.clone(), self.chats.clone(), chat_id.to_owned());
        thread::spawn(move || {
            let Some(stdout) = stdout else { return };
            watch(
                stdout,
                &stdin,
                &child,
                (&tail, stderr_reader),
                &notices,
                &chats,
                &chat_id,
                generation,
            );
        });
        Ok(())
    }

    fn state(
        &self,
        chat_id: &str,
        state: ChatState,
        exit_code: Option<i32>,
        stderr_tail: Vec<String>,
    ) {
        let _ = self.notices.send(Notice::State {
            chat_id: chat_id.to_owned(),
            state,
            exit_code,
            stderr_tail,
        });
    }
}

impl Drop for ChatManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn write_line(stdin: &Stdin, line: &str) -> io::Result<()> {
    let mut guard = lock(stdin);
    let pipe = guard
        .as_mut()
        .ok_or_else(|| io::Error::new(io::ErrorKind::BrokenPipe, "stdin closed"))?;
    writeln!(pipe, "{line}")?;
    pipe.flush()
}

fn read_stderr(mut stderr: impl Read, tail: &Mutex<VecDeque<String>>) {
    let mut buffer = LineBuffer::default();
    let mut bytes = [0u8; 4096];
    while let Ok(n) = stderr.read(&mut bytes) {
        if n == 0 {
            break;
        }
        for line in buffer.push(&bytes[..n]) {
            let mut tail = lock(tail);
            if tail.len() == STDERR_LINES {
                tail.pop_front();
            }
            tail.push_back(line.chars().take(STDERR_LINE_LIMIT).collect());
        }
    }
}

/// Reads one process's output until it ends, turning it into notices.
#[allow(clippy::too_many_arguments)]
fn watch(
    mut stdout: impl Read,
    stdin: &Stdin,
    child: &Arc<dyn Control>,
    (tail, stderr_reader): (&Mutex<VecDeque<String>>, Option<thread::JoinHandle<()>>),
    notices: &Sender<Notice>,
    chats: &Chats,
    chat_id: &str,
    generation: u64,
) {
    let send_state = |state, exit_code, stderr_tail| {
        let _ = notices.send(Notice::State {
            chat_id: chat_id.to_owned(),
            state,
            exit_code,
            stderr_tail,
        });
    };
    let (mut buffer, mut decoder, mut turn_ended) = (LineBuffer::default(), Decoder::new(), false);
    let mut bytes = [0u8; 8192];
    let mut handle = |line: String, turn_ended: &mut bool| {
        for frame in decoder.decode_line(&line) {
            match frame {
                Frame::Event(event) => {
                    let _ = notices.send(Notice::Event {
                        chat_id: chat_id.to_owned(),
                        event,
                    });
                }
                Frame::Init {
                    servers, commands, ..
                } => {
                    let _ = notices.send(Notice::Servers {
                        chat_id: chat_id.to_owned(),
                        servers,
                    });
                    let _ = notices.send(Notice::Commands {
                        chat_id: chat_id.to_owned(),
                        commands,
                    });
                    send_state(ChatState::Running, None, Vec::new());
                }
                Frame::Result { auth_failed, .. } => {
                    if auth_failed {
                        let profile_id = lock(chats)
                            .get(chat_id)
                            .and_then(|c| c.spec.profile_id.clone());
                        let _ = notices.send(Notice::AuthFailed {
                            chat_id: chat_id.to_owned(),
                            profile_id,
                        });
                    }
                    *turn_ended = true;
                    // The turn is over: closing stdin lets `claude` exit, so an idle chat holds no process.
                    lock(stdin).take();
                }
                Frame::Control { .. } | Frame::Ignored => {}
            }
        }
    };
    while let Ok(n) = stdout.read(&mut bytes) {
        if n == 0 {
            break;
        }
        for line in buffer.push(&bytes[..n]) {
            handle(line, &mut turn_ended);
        }
    }
    if let Some(line) = buffer.finish() {
        handle(line, &mut turn_ended);
    }
    let exit_code = wait(&**child);
    // The last stderr lines are part of the report: let the reader finish first.
    if let Some(reader) = stderr_reader {
        let _ = reader.join();
    }
    // Only the process that is still current clears the slot; a newer one (resume) keeps its own.
    if let Some(chat) = lock(chats).get_mut(chat_id)
        && chat
            .process
            .as_ref()
            .is_some_and(|p| p.generation == generation)
    {
        chat.process = None;
    }
    let stderr_tail: Vec<String> = lock(tail).iter().cloned().collect();
    if turn_ended {
        send_state(ChatState::Idle, exit_code, Vec::new());
    } else {
        send_state(ChatState::Exited, exit_code, stderr_tail);
    }
}
