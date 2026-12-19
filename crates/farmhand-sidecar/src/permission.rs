// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The permission bridge (FR-6, FH-2): Claude Code asks `farmhand_permission` before a tool runs;
//! the bridge turns that into a `permission` chat event, waits for the user's answer, and returns
//! allow or deny in the shape Claude Code expects (M0-2: a JSON text block).
//!
//! Plain threads and channels, like the chat runner. A request blocks its caller (the `mcp.call`
//! handler thread) until answered, stopped or timed out, so two requests can wait at once.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use farmhand_core::stream::{ChatEvent, tool_summary};
use serde_json::{Value, json};

use crate::chat::{ChatId, ChatState, Notice};

/// How long a request waits for the user before it is denied.
pub const ANSWER_TIMEOUT: Duration = Duration::from_secs(600);

/// What the user picks (Protocol › Permission bridge).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    AllowOnce,
    AllowChat,
    Deny,
}

/// What goes back to Claude Code.
#[derive(Debug, Clone, PartialEq)]
pub enum Decision {
    Allow { updated_input: Value },
    Deny { message: String },
}

impl Decision {
    /// The text Claude Code reads from the tool result (M0-2 findings).
    pub fn to_text(&self) -> String {
        match self {
            Decision::Allow { updated_input } => {
                json!({"behavior": "allow", "updatedInput": updated_input})
            }
            Decision::Deny { message } => json!({"behavior": "deny", "message": message}),
        }
        .to_string()
    }
}

/// The tool call Claude Code asks about.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub tool_name: String,
    pub input: Value,
    pub tool_use_id: Option<String>,
}

impl Request {
    /// Reads the `farmhand_permission` tool's input; `None` when it has no tool name.
    pub fn from_tool_input(v: &Value) -> Option<Request> {
        Some(Request {
            tool_name: v["tool_name"].as_str()?.to_owned(),
            input: v.get("input").cloned().unwrap_or(Value::Null),
            tool_use_id: v["tool_use_id"].as_str().map(str::to_owned),
        })
    }
}

/// What "allow for this chat" remembers: the tool and, where it can be told safely, what it acts on.
/// A Bash command is remembered by its program only when it is one simple command; anything with
/// `; & | < > $ \` ( )` or a line break is remembered exactly, so "allow ls" never allows `ls; rm -rf ~`.
pub fn pattern(tool: &str, input: &Value) -> String {
    if tool == "Bash" {
        let cmd = input["command"].as_str().unwrap_or("").trim();
        let simple = !cmd.is_empty() && !cmd.chars().any(|c| ";&|<>$`()\n\r\\\"'".contains(c));
        return match (simple, cmd.split_whitespace().next()) {
            (true, Some(program)) => format!("Bash:{program}"),
            _ => format!("Bash!{cmd}"),
        };
    }
    match input["file_path"].as_str().and_then(|p| p.rsplit_once('/')) {
        Some((dir, _)) => format!("{tool}:{dir}"),
        None => tool.to_owned(),
    }
}

struct Waiting {
    chat_id: ChatId,
    reply: Sender<Decision>,
    request: Request,
}

#[derive(Default)]
struct Inner {
    next: u64,
    waiting: HashMap<String, Waiting>,
    remembered: HashMap<ChatId, HashSet<String>>,
    /// Chats that were stopped: requests from the old process are denied until `chat_started`.
    stopped: HashSet<ChatId>,
}

/// Shared by the chat runner's owner and the `mcp.call` handler.
#[derive(Clone)]
pub struct PermissionBridge {
    inner: Arc<Mutex<Inner>>,
    notices: Sender<Notice>,
    timeout: Duration,
}

fn lock(m: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A request that has been announced; `wait` blocks until it is decided.
pub struct Pending {
    pub request_id: String,
    rx: Receiver<Decision>,
    timeout: Duration,
}

impl Pending {
    pub fn wait(self) -> Decision {
        self.rx
            .recv_timeout(self.timeout)
            .unwrap_or(Decision::Deny {
                message: "No answer in time.".into(),
            })
    }
}

impl PermissionBridge {
    pub fn new(notices: Sender<Notice>) -> PermissionBridge {
        PermissionBridge {
            inner: Arc::default(),
            notices,
            timeout: ANSWER_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> PermissionBridge {
        self.timeout = timeout;
        self
    }

    /// Announces a request: emits the `permission` event and the `waiting` state. Requests already
    /// settled (remembered for the chat, or the chat was stopped) come back decided.
    pub fn ask(&self, chat_id: &str, request: Request) -> Result<Pending, Decision> {
        let key = pattern(&request.tool_name, &request.input);
        let (tx, rx) = channel();
        let request_id = {
            let mut inner = lock(&self.inner);
            if inner.stopped.contains(chat_id) {
                return Err(Decision::Deny {
                    message: "The chat was stopped.".into(),
                });
            }
            if inner
                .remembered
                .get(chat_id)
                .is_some_and(|s| s.contains(&key))
            {
                return Err(Decision::Allow {
                    updated_input: request.input,
                });
            }
            inner.next += 1;
            let id = format!("perm-{}", inner.next);
            inner.waiting.insert(
                id.clone(),
                Waiting {
                    chat_id: chat_id.to_owned(),
                    reply: tx,
                    request: request.clone(),
                },
            );
            id
        };
        let summary = tool_summary(&request.tool_name, &request.input);
        let _ = self.notices.send(Notice::Event {
            chat_id: chat_id.to_owned(),
            event: ChatEvent::Permission {
                request_id: request_id.clone(),
                tool: request.tool_name,
                input: request.input,
                summary,
            },
        });
        self.state(chat_id, ChatState::Waiting);
        Ok(Pending {
            request_id,
            rx,
            timeout: self.timeout,
        })
    }

    /// Asks and waits. Blocks the calling thread.
    pub fn request(&self, chat_id: &str, request: Request) -> Decision {
        match self.ask(chat_id, request) {
            Ok(pending) => {
                let id = pending.request_id.clone();
                let decision = pending.wait();
                // A timeout leaves the entry behind; drop it so a late answer finds nothing.
                if lock(&self.inner).waiting.remove(&id).is_some() {
                    self.state(chat_id, ChatState::Running);
                }
                decision
            }
            Err(decided) => decided,
        }
    }

    /// Records the user's answer. `false` when no such request is waiting (answered twice, stopped).
    pub fn answer(&self, request_id: &str, answer: Answer) -> bool {
        let (waiting, others_left) = {
            let mut inner = lock(&self.inner);
            let Some(waiting) = inner.waiting.remove(request_id) else {
                return false;
            };
            if answer == Answer::AllowChat {
                let key = pattern(&waiting.request.tool_name, &waiting.request.input);
                inner
                    .remembered
                    .entry(waiting.chat_id.clone())
                    .or_default()
                    .insert(key);
            }
            let others = inner.waiting.values().any(|w| w.chat_id == waiting.chat_id);
            (waiting, others)
        };
        let decision = match answer {
            Answer::Deny => Decision::Deny {
                message: "The user denied this.".into(),
            },
            _ => Decision::Allow {
                updated_input: waiting.request.input.clone(),
            },
        };
        let _ = waiting.reply.send(decision);
        if !others_left {
            self.state(&waiting.chat_id, ChatState::Running);
        }
        true
    }

    /// The chat was stopped: everything waiting is denied and later requests from the old process too.
    pub fn chat_stopped(&self, chat_id: &str) {
        let mut inner = lock(&self.inner);
        inner.stopped.insert(chat_id.to_owned());
        let ids: Vec<String> = inner
            .waiting
            .iter()
            .filter(|(_, w)| w.chat_id == chat_id)
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            if let Some(w) = inner.waiting.remove(&id) {
                let _ = w.reply.send(Decision::Deny {
                    message: "The chat was stopped.".into(),
                });
            }
        }
    }

    /// A new process for the chat has started: requests are accepted again.
    pub fn chat_started(&self, chat_id: &str) {
        lock(&self.inner).stopped.remove(chat_id);
    }

    /// Forgets a chat's "allow for this chat" answers (the chat was closed).
    pub fn chat_closed(&self, chat_id: &str) {
        let mut inner = lock(&self.inner);
        inner.remembered.remove(chat_id);
        inner.stopped.remove(chat_id);
    }

    pub fn waiting(&self) -> usize {
        lock(&self.inner).waiting.len()
    }

    fn state(&self, chat_id: &str, state: ChatState) {
        let _ = self.notices.send(Notice::State {
            chat_id: chat_id.to_owned(),
            state,
            exit_code: None,
            stderr_tail: Vec::new(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    fn bridge() -> (PermissionBridge, Receiver<Notice>) {
        let (tx, rx) = channel();
        (
            PermissionBridge::new(tx).with_timeout(Duration::from_secs(5)),
            rx,
        )
    }

    fn bash(cmd: &str) -> Request {
        Request {
            tool_name: "Bash".into(),
            input: json!({"command": cmd}),
            tool_use_id: Some("t1".into()),
        }
    }

    fn request_id(rx: &Receiver<Notice>) -> String {
        loop {
            if let Notice::Event {
                event: ChatEvent::Permission { request_id, .. },
                ..
            } = rx.recv_timeout(Duration::from_secs(5)).unwrap()
            {
                return request_id;
            }
        }
    }

    fn ask_in_thread(b: &PermissionBridge, chat: &str, r: Request) -> thread::JoinHandle<Decision> {
        let (b, chat) = (b.clone(), chat.to_owned());
        thread::spawn(move || b.request(&chat, r))
    }

    #[test]
    fn fr_6_allow_once_runs_the_call_and_asks_again_next_time() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("ls -la"));
        let id = request_id(&rx);
        assert!(b.answer(&id, Answer::AllowOnce));
        assert_eq!(
            h.join().unwrap(),
            Decision::Allow {
                updated_input: json!({"command": "ls -la"})
            }
        );
        let h = ask_in_thread(&b, "c1", bash("ls -la"));
        let id2 = request_id(&rx);
        assert_ne!(id, id2, "once means asked again");
        b.answer(&id2, Answer::Deny);
        h.join().unwrap();
    }

    #[test]
    fn fr_6_allow_for_this_chat_is_remembered_per_pattern_and_only_for_that_chat() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("ls -la"));
        b.answer(&request_id(&rx), Answer::AllowChat);
        h.join().unwrap();
        // Same program, same chat: decided at once, no event.
        assert!(matches!(
            b.ask("c1", bash("ls src")),
            Err(Decision::Allow { .. })
        ));
        // Another program, or another chat, still asks.
        assert!(b.ask("c1", bash("rm file")).is_ok());
        assert!(b.ask("c2", bash("ls src")).is_ok());
    }

    #[test]
    fn fr_6_a_remembered_simple_command_never_covers_a_compound_one() {
        assert_eq!(pattern("Bash", &json!({"command": "ls -la"})), "Bash:ls");
        for evil in [
            "ls; rm -rf ~",
            "ls && rm x",
            "ls | sh",
            "ls $(rm x)",
            "ls `x`",
            "ls > f",
            "ls\nrm x",
        ] {
            assert!(
                pattern("Bash", &json!({"command": evil})).starts_with("Bash!"),
                "{evil}"
            );
        }
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("ls -la"));
        b.answer(&request_id(&rx), Answer::AllowChat);
        h.join().unwrap();
        assert!(
            b.ask("c1", bash("ls; rm -rf ~")).is_ok(),
            "the compound command is asked about"
        );
    }

    #[test]
    fn fr_6_file_tools_are_remembered_per_folder() {
        let edit = |p: &str| Request {
            tool_name: "Edit".into(),
            input: json!({"file_path": p}),
            tool_use_id: None,
        };
        let (b, rx) = bridge();
        let b2 = b.clone();
        let h = thread::spawn(move || b2.request("c1", edit("/p/src/a.rs")));
        b.answer(&request_id(&rx), Answer::AllowChat);
        h.join().unwrap();
        assert!(matches!(
            b.ask("c1", edit("/p/src/b.rs")),
            Err(Decision::Allow { .. })
        ));
        assert!(b.ask("c1", edit("/p/other/b.rs")).is_ok());
    }

    #[test]
    fn fr_6_deny_tells_claude_why_in_the_shape_it_expects() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("rm x"));
        b.answer(&request_id(&rx), Answer::Deny);
        let text = h.join().unwrap().to_text();
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["behavior"], "deny");
        assert!(v["message"].as_str().unwrap().len() > 3);
        let allow: Value = serde_json::from_str(
            &Decision::Allow {
                updated_input: json!({"a": 1}),
            }
            .to_text(),
        )
        .unwrap();
        assert_eq!(
            allow,
            json!({"behavior": "allow", "updatedInput": {"a": 1}})
        );
    }

    #[test]
    fn fr_6_a_request_after_stop_is_denied_until_the_chat_starts_again() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("sleep 9"));
        request_id(&rx);
        b.chat_stopped("c1");
        assert!(
            matches!(h.join().unwrap(), Decision::Deny { .. }),
            "the waiting one is denied"
        );
        assert!(
            matches!(b.ask("c1", bash("ls")), Err(Decision::Deny { .. })),
            "a late one too"
        );
        b.chat_started("c1");
        assert!(b.ask("c1", bash("ls")).is_ok());
        assert_eq!(b.waiting(), 1);
    }

    #[test]
    fn fr_6_two_requests_at_once_are_answered_independently() {
        let (b, rx) = bridge();
        let h1 = ask_in_thread(&b, "c1", bash("ls"));
        let id1 = request_id(&rx);
        let h2 = ask_in_thread(&b, "c1", bash("pwd"));
        let id2 = request_id(&rx);
        assert_ne!(id1, id2);
        assert_eq!(b.waiting(), 2);
        b.answer(&id2, Answer::Deny);
        b.answer(&id1, Answer::AllowOnce);
        assert!(matches!(h1.join().unwrap(), Decision::Allow { .. }));
        assert!(matches!(h2.join().unwrap(), Decision::Deny { .. }));
    }

    #[test]
    fn fr_6_the_chat_waits_until_every_request_is_answered_then_runs_again() {
        let (b, rx) = bridge();
        let p1 = b.ask("c1", bash("ls")).unwrap();
        let p2 = b.ask("c1", bash("pwd")).unwrap();
        b.answer(&p1.request_id, Answer::AllowOnce);
        b.answer(&p2.request_id, Answer::AllowOnce);
        let states: Vec<ChatState> = rx
            .try_iter()
            .filter_map(|n| {
                if let Notice::State { state, .. } = n {
                    Some(state)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(
            states,
            [ChatState::Waiting, ChatState::Waiting, ChatState::Running]
        );
    }

    #[test]
    fn fr_6_an_unanswered_request_is_denied_after_the_timeout_and_a_late_answer_is_ignored() {
        let (tx, rx) = channel();
        let b = PermissionBridge::new(tx).with_timeout(Duration::from_millis(100));
        let d = b.request("c1", bash("ls"));
        assert!(matches!(d, Decision::Deny { .. }));
        assert!(!b.answer(&request_id(&rx), Answer::AllowOnce));
        assert_eq!(b.waiting(), 0);
    }

    #[test]
    fn fr_6_answering_twice_or_an_unknown_request_does_nothing() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("ls"));
        let id = request_id(&rx);
        assert!(b.answer(&id, Answer::AllowOnce));
        assert!(!b.answer(&id, Answer::Deny));
        assert!(!b.answer("perm-999", Answer::AllowOnce));
        h.join().unwrap();
    }

    #[test]
    fn fr_6_the_permission_event_carries_tool_input_and_a_summary() {
        let (b, rx) = bridge();
        let pending = b.ask("c1", bash("cargo test")).unwrap();
        let Notice::Event {
            chat_id,
            event:
                ChatEvent::Permission {
                    tool,
                    summary,
                    input,
                    ..
                },
        } = rx.recv().unwrap()
        else {
            panic!()
        };
        assert_eq!(
            (chat_id.as_str(), tool.as_str(), summary.as_str()),
            ("c1", "Bash", "cargo test")
        );
        assert_eq!(input, json!({"command": "cargo test"}));
        drop(pending);
    }

    #[test]
    fn fh_2_the_tool_input_claude_code_sends_is_read_and_a_nameless_one_is_refused() {
        let r = Request::from_tool_input(
            &json!({"tool_name": "Bash", "input": {"command": "ls"}, "tool_use_id": "toolu_1"}),
        )
        .unwrap();
        assert_eq!(
            (r.tool_name.as_str(), r.tool_use_id.as_deref()),
            ("Bash", Some("toolu_1"))
        );
        assert!(Request::from_tool_input(&json!({"input": {}})).is_none());
    }

    #[test]
    fn closing_a_chat_forgets_what_was_allowed_for_it() {
        let (b, rx) = bridge();
        let h = ask_in_thread(&b, "c1", bash("ls"));
        b.answer(&request_id(&rx), Answer::AllowChat);
        h.join().unwrap();
        b.chat_closed("c1");
        assert!(b.ask("c1", bash("ls")).is_ok());
    }
}
