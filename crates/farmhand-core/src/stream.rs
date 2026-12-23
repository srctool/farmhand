// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The `stream-json` codec (FR-3, FR-4, FR-5): Claude Code's output lines in, Farmhand's
//! [`ChatEvent`]s out; user messages and interrupts in the other direction.
//!
//! Rules that come from the M0 spikes (`plans/spikes/M0-findings.md`):
//! - the stream also carries the user's hook output, plugin lists and account details, so known
//!   noise is dropped ([`Frame::Ignored`]) and only genuinely unknown kinds are kept, truncated, as
//!   `unsupported`;
//! - nothing here is fatal: a line that is not JSON, or a kind we do not know, becomes
//!   `unsupported`, never an error (Architecture › Errors).

use serde_json::{Value, json};

/// Longest tool output kept in a `toolResult` event; the full text is requested separately.
pub const OUTPUT_LIMIT: usize = 8 * 1024;
/// Longest raw line kept in an `unsupported` event.
pub const RAW_LIMIT: usize = 2 * 1024;
const SUMMARY_LIMIT: usize = 80;

/// One checklist row of a plan or a task list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub text: String,
    pub done: bool,
}

/// A file or image attached to a user message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    pub kind: AttachmentKind,
    pub path: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachmentKind {
    File,
    Image,
}

/// Farmhand's chat event model (Protocol › `ChatEvent`).
#[derive(Debug, Clone, PartialEq)]
pub enum ChatEvent {
    User {
        text: String,
        attachments: Vec<Attachment>,
    },
    TextDelta {
        message_id: String,
        text: String,
    },
    Text {
        message_id: String,
        markdown: String,
    },
    ToolUse {
        id: String,
        name: String,
        input: Value,
        summary: String,
    },
    ToolResult {
        id: String,
        ok: bool,
        summary: String,
        output: String,
    },
    Plan {
        items: Vec<Item>,
    },
    Tasks {
        items: Vec<Item>,
    },
    Permission {
        request_id: String,
        tool: String,
        input: Value,
        summary: String,
    },
    Usage {
        input_tokens: u64,
        output_tokens: u64,
        /// Tokens in the context window after the turn, and the window's size (from `result`).
        used_tokens: Option<u64>,
        window_tokens: Option<u64>,
        context_percent: Option<f64>,
    },
    Unsupported {
        raw: String,
    },
}

/// What one output line means to the chat runner.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// Something to show.
    Event(ChatEvent),
    /// `system/init`: the session this process is running.
    Init {
        session_id: String,
        cwd: String,
        model: String,
        permission_mode: String,
        /// The MCP servers the process connected, as `(name, status, tool count)`; no URLs or settings.
        servers: Vec<(String, String, u32)>,
        /// The `/` list Claude Code reports: its slash commands and skills, names without the slash.
        commands: Vec<String>,
    },
    /// The turn ended (`result`).
    Result {
        session_id: String,
        is_error: bool,
        stop_reason: String,
        denials: Vec<String>,
        /// The turn failed because the profile is not signed in (FR-37), judged from the error text.
        auth_failed: bool,
    },
    /// Answer to a control request we sent (an interrupt).
    Control { request_id: String, ok: bool },
    /// A known line with nothing to show (hooks, status, thinking, block markers).
    Ignored,
}

/// A user message to send (Protocol › `UserMessage`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UserMessage {
    pub text: String,
    pub attachments: Vec<Attachment>,
    pub mentions: Vec<String>,
}

/// Why a user message could not be encoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncodeError {
    /// An image file could not be read.
    ImageUnreadable(String),
    /// The bytes are not a PNG, JPEG, GIF or WebP.
    ImageType(String),
    /// More than [`image::MAX_IMAGE_BYTES`].
    ImageTooLarge(String),
}

impl std::fmt::Display for EncodeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EncodeError::ImageUnreadable(p) => write!(f, "could not read the image {p}"),
            EncodeError::ImageType(p) => write!(f, "{p} is not a PNG, JPEG, GIF or WebP image"),
            EncodeError::ImageTooLarge(p) => write!(f, "{p} is larger than 5 MB"),
        }
    }
}

impl std::error::Error for EncodeError {}

/// Encodes a user message as one stdin line (without the newline).
///
/// File attachments and mentions become `@path` references after the text, which is how Claude
/// Code reads files in a prompt. An image becomes an `image` content block with its bytes in
/// base64, checked by its first bytes and its size; the file is read here, at send time.
pub fn encode_user_message(message: &UserMessage) -> Result<String, EncodeError> {
    let mut text = message.text.clone();
    for path in &message.mentions {
        text.push_str(&format!("\n@{path}"));
    }
    let mut images = Vec::new();
    for a in &message.attachments {
        match a.kind {
            AttachmentKind::File => text.push_str(&format!("\n@{}", a.path)),
            AttachmentKind::Image => images.push(image_block(&a.path)?),
        }
    }
    let mut content = images;
    content.push(json!({"type": "text", "text": text}));
    Ok(json!({"type": "user", "message": {"role": "user", "content": content}}).to_string())
}

fn image_block(path: &str) -> Result<serde_json::Value, EncodeError> {
    use crate::image::{MAX_IMAGE_BYTES, base64_encode, media_type};
    let name = std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned());
    let len = std::fs::metadata(path)
        .map_err(|_| EncodeError::ImageUnreadable(name.clone()))?
        .len();
    // Checked before reading, so a huge file is never loaded.
    if len > MAX_IMAGE_BYTES as u64 {
        return Err(EncodeError::ImageTooLarge(name));
    }
    let bytes = std::fs::read(path).map_err(|_| EncodeError::ImageUnreadable(name.clone()))?;
    let media = media_type(&bytes).ok_or(EncodeError::ImageType(name))?;
    Ok(
        json!({"type": "image", "source": {"type": "base64", "media_type": media, "data": base64_encode(&bytes)}}),
    )
}

/// Encodes an interrupt request (the way to stop a turn, M0-2).
pub fn encode_interrupt(request_id: &str) -> String {
    json!({"type": "control_request", "request_id": request_id, "request": {"subtype": "interrupt"}}).to_string()
}

/// Splits bytes from a pipe into complete lines; keeps a partial line until its newline arrives.
#[derive(Debug, Default)]
pub struct LineBuffer {
    pending: Vec<u8>,
}

impl LineBuffer {
    /// Adds `bytes` and returns every line completed by them (newline and any `\r` removed,
    /// blank lines skipped). Bytes are split before UTF-8 decoding, so a character cut in half
    /// between two reads is safe.
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let mut lines = Vec::new();
        while let Some(i) = self.pending.iter().position(|b| *b == b'\n') {
            let rest = self.pending.split_off(i + 1);
            let mut line = std::mem::replace(&mut self.pending, rest);
            line.pop();
            if line.last() == Some(&b'\r') {
                line.pop();
            }
            if !line.is_empty() {
                lines.push(String::from_utf8_lossy(&line).into_owned());
            }
        }
        lines
    }

    /// A last line without a newline, when the stream ends.
    pub fn finish(&mut self) -> Option<String> {
        let line = std::mem::take(&mut self.pending);
        (!line.is_empty()).then(|| String::from_utf8_lossy(&line).into_owned())
    }
}

/// Decodes output lines. Keeps the id of the message being streamed, so deltas know their message.
#[derive(Debug, Default)]
pub struct Decoder {
    message_id: String,
}

impl Decoder {
    pub fn new() -> Decoder {
        Decoder::default()
    }

    /// Decodes one line. One line can mean several events (an assistant message with text and a tool use).
    pub fn decode_line(&mut self, line: &str) -> Vec<Frame> {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            return vec![unsupported(line)];
        };
        match str_of(&v, "type") {
            "system" => vec![system(&v, line)],
            "stream_event" => self.stream_event(&v),
            "assistant" => self.assistant(&v),
            "user" => user(&v),
            "result" => with_usage(&v),
            // Real `result` lines carry no `type` in some versions; they are recognised by their keys.
            "" if v.get("stop_reason").is_some() && v.get("session_id").is_some() => with_usage(&v),
            "control_response" => vec![control(&v)],
            // Usage-window bookkeeping about the account: not a chat event, never forwarded.
            "rate_limit_event" => vec![Frame::Ignored],
            _ => vec![unsupported(line)],
        }
    }

    fn stream_event(&mut self, v: &Value) -> Vec<Frame> {
        let event = &v["event"];
        match str_of(event, "type") {
            "message_start" => {
                self.message_id = str_of(&event["message"], "id").to_owned();
                vec![Frame::Ignored]
            }
            "content_block_delta" if str_of(&event["delta"], "type") == "text_delta" => {
                let id = if self.message_id.is_empty() {
                    str_of(v, "api_message_id")
                } else {
                    &self.message_id
                };
                vec![Frame::Event(ChatEvent::TextDelta {
                    message_id: id.to_owned(),
                    text: str_of(&event["delta"], "text").to_owned(),
                })]
            }
            "message_delta" if event["usage"].is_object() => vec![Frame::Event(ChatEvent::Usage {
                input_tokens: event["usage"]["input_tokens"].as_u64().unwrap_or(0),
                output_tokens: event["usage"]["output_tokens"].as_u64().unwrap_or(0),
                used_tokens: None,
                window_tokens: None,
                context_percent: None,
            })],
            _ => vec![Frame::Ignored],
        }
    }

    fn assistant(&mut self, v: &Value) -> Vec<Frame> {
        let message = &v["message"];
        let id = str_of(message, "id");
        if !id.is_empty() {
            self.message_id = id.to_owned();
        }
        let mut frames = Vec::new();
        for block in message["content"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            match str_of(block, "type") {
                "text" => frames.push(Frame::Event(ChatEvent::Text {
                    message_id: id.to_owned(),
                    markdown: str_of(block, "text").to_owned(),
                })),
                "tool_use" => frames.push(Frame::Event(tool_use(block))),
                // Thinking carries a signature and the model's private reasoning: never shown or kept.
                _ => {}
            }
        }
        if frames.is_empty() {
            frames.push(Frame::Ignored);
        }
        frames
    }
}

fn str_of<'a>(v: &'a Value, key: &str) -> &'a str {
    v.get(key).and_then(Value::as_str).unwrap_or("")
}

fn unsupported(line: &str) -> Frame {
    Frame::Event(ChatEvent::Unsupported {
        raw: truncate(line, RAW_LIMIT),
    })
}

fn truncate(s: &str, limit: usize) -> String {
    if s.len() <= limit {
        return s.to_owned();
    }
    let mut end = limit;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

fn system(v: &Value, line: &str) -> Frame {
    match str_of(v, "subtype") {
        "init" => Frame::Init {
            session_id: str_of(v, "session_id").to_owned(),
            cwd: str_of(v, "cwd").to_owned(),
            model: str_of(v, "model").to_owned(),
            permission_mode: str_of(v, "permissionMode").to_owned(),
            commands: {
                let mut names: Vec<String> = ["slash_commands", "skills"]
                    .iter()
                    .filter_map(|k| v[*k].as_array())
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|n| n.trim_start_matches('/').to_owned())
                    .collect();
                names.sort();
                names.dedup();
                names
            },
            servers: v["mcp_servers"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|s| {
                            let name = str_of(s, "name");
                            let prefix = format!("mcp__{name}__");
                            let tools = v["tools"].as_array().map_or(0, |t| {
                                t.iter()
                                    .filter_map(Value::as_str)
                                    .filter(|n| n.starts_with(&prefix))
                                    .count()
                            });
                            (
                                name.to_owned(),
                                str_of(s, "status").to_owned(),
                                tools as u32,
                            )
                        })
                        .collect()
                })
                .unwrap_or_default(),
        },
        // Hooks and listings echo the user's own context into the stream: drop, never forward.
        "hook_started" | "hook_response" | "hook_progress" | "status" | "commands_changed"
        | "compact_boundary" | "post_turn_summary" | "task_started" | "task_summary"
        | "task_notification" => Frame::Ignored,
        _ => unsupported(line),
    }
}

/// A `result` line, preceded by a `usage` event when it says how full the context window is.
fn with_usage(v: &Value) -> Vec<Frame> {
    let mut frames = Vec::new();
    // The last model call of the turn holds what the window contains now; the totals add all calls.
    let last = v["usage"]["iterations"]
        .as_array()
        .and_then(|a| a.last())
        .unwrap_or(&v["usage"]);
    let used: u64 = [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
    ]
    .iter()
    .filter_map(|k| last[*k].as_u64())
    .sum();
    let window = v["modelUsage"]
        .as_object()
        .and_then(|m| m.values().find_map(|u| u["contextWindow"].as_u64()))
        .filter(|w| *w > 0);
    if let Some(window) = window
        && used > 0
    {
        frames.push(Frame::Event(ChatEvent::Usage {
            input_tokens: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
            output_tokens: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
            used_tokens: Some(used),
            window_tokens: Some(window),
            context_percent: Some(used as f64 * 100.0 / window as f64),
        }));
    }
    frames.push(result(v));
    frames
}

fn result(v: &Value) -> Frame {
    let denials = v["permission_denials"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|d| str_of(d, "tool_use_id").to_owned())
                .collect()
        })
        .unwrap_or_default();
    let is_error = v["is_error"].as_bool().unwrap_or(false);
    Frame::Result {
        session_id: str_of(v, "session_id").to_owned(),
        is_error,
        stop_reason: str_of(v, "stop_reason").to_owned(),
        denials,
        auth_failed: is_error
            && (v["api_error_status"] == 401 || is_auth_failure(str_of(v, "result"))),
    }
}

/// Whether an error text from Claude Code means "not signed in" (M0-4: "Not logged in · Please run
/// /login", "Failed to authenticate: this login reached its time limit"). Judged on the words, in
/// any case; a model's own answer is never an error result, so it cannot trip this.
pub fn is_auth_failure(text: &str) -> bool {
    let t = text.to_lowercase();
    [
        "not logged in",
        "please run /login",
        "failed to authenticate",
        "authentication_error",
        "invalid api key",
    ]
    .iter()
    .any(|m| t.contains(m))
}

fn control(v: &Value) -> Frame {
    let r = &v["response"];
    Frame::Control {
        request_id: str_of(r, "request_id").to_owned(),
        ok: str_of(r, "subtype") == "success",
    }
}

fn user(v: &Value) -> Vec<Frame> {
    let content = &v["message"]["content"];
    if let Some(text) = content.as_str() {
        return vec![Frame::Event(ChatEvent::User {
            text: text.to_owned(),
            attachments: Vec::new(),
        })];
    }
    let mut frames = Vec::new();
    for block in content.as_array().map(Vec::as_slice).unwrap_or_default() {
        match str_of(block, "type") {
            "tool_result" => {
                let output = tool_result_text(&block["content"]);
                let ok = !block["is_error"].as_bool().unwrap_or(false);
                frames.push(Frame::Event(ChatEvent::ToolResult {
                    id: str_of(block, "tool_use_id").to_owned(),
                    ok,
                    summary: first_line(&output),
                    output: truncate(&output, OUTPUT_LIMIT),
                }));
            }
            "text" => frames.push(Frame::Event(ChatEvent::User {
                text: str_of(block, "text").to_owned(),
                attachments: Vec::new(),
            })),
            _ => {}
        }
    }
    if frames.is_empty() {
        frames.push(Frame::Ignored);
    }
    frames
}

/// A tool result's content is a string or a list of blocks; only the text blocks are kept.
fn tool_result_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| b["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn first_line(s: &str) -> String {
    truncate(
        s.lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim(),
        SUMMARY_LIMIT,
    )
}

fn tool_use(block: &Value) -> ChatEvent {
    let name = str_of(block, "name");
    let input = &block["input"];
    match name {
        "TodoWrite" => {
            let items = input["todos"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|t| Item {
                            text: str_of(t, "content").to_owned(),
                            done: str_of(t, "status") == "completed",
                        })
                        .collect()
                })
                .unwrap_or_default();
            ChatEvent::Tasks { items }
        }
        "ExitPlanMode" => ChatEvent::Plan {
            items: str_of(input, "plan")
                .lines()
                .map(|l| {
                    l.trim()
                        .trim_start_matches(|c: char| {
                            c.is_ascii_digit() || c == '.' || c == '-' || c == '*' || c == ')'
                        })
                        .trim()
                })
                .filter(|l| !l.is_empty())
                .map(|l| Item {
                    text: l.to_owned(),
                    done: false,
                })
                .collect(),
        },
        _ => ChatEvent::ToolUse {
            id: str_of(block, "id").to_owned(),
            name: name.to_owned(),
            input: input.clone(),
            summary: tool_summary(name, input),
        },
    }
}

/// A short line for a collapsed tool row: the command, the file, or the first text argument.
pub fn tool_summary(name: &str, input: &Value) -> String {
    let key = match name {
        "Bash" => "command",
        "Edit" | "Write" | "Read" | "MultiEdit" | "NotebookEdit" => "file_path",
        "Grep" | "Glob" => "pattern",
        "WebFetch" => "url",
        "WebSearch" => "query",
        "Task" | "Agent" => "description",
        _ => "",
    };
    let value = input.get(key).and_then(Value::as_str).or_else(|| {
        input
            .as_object()
            .and_then(|o| o.values().find_map(Value::as_str))
    });
    match value {
        Some(v) => truncate(v.lines().next().unwrap_or(""), SUMMARY_LIMIT),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIMPLE: &str = include_str!("../../../tests/fixtures/streams/simple-reply.jsonl");
    const TOOLS: &str = include_str!("../../../tests/fixtures/streams/tool-edit-bash.jsonl");
    const PERMISSION: &str = include_str!("../../../tests/fixtures/streams/permission-ask.jsonl");
    const PLAN: &str = include_str!("../../../tests/fixtures/streams/plan-tasks.jsonl");
    const EXIT: &str = include_str!("../../../tests/fixtures/streams/exit-midway.jsonl");

    fn decode_all(fixture: &str) -> Vec<Frame> {
        let mut d = Decoder::new();
        fixture.lines().flat_map(|l| d.decode_line(l)).collect()
    }

    fn events(fixture: &str) -> Vec<ChatEvent> {
        decode_all(fixture)
            .into_iter()
            .filter_map(|f| {
                if let Frame::Event(e) = f {
                    Some(e)
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn fr_3_streamed_text_arrives_as_deltas_then_the_whole_message() {
        let ev = events(SIMPLE);
        let deltas: Vec<&str> = ev
            .iter()
            .filter_map(|e| {
                if let ChatEvent::TextDelta { text, .. } = e {
                    Some(text.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(deltas, ["po", "ng"]);
        assert!(ev.contains(&ChatEvent::Text {
            message_id: "msg_1".into(),
            markdown: "pong".into()
        }));
        assert!(ev.iter().all(
            |e| !matches!(e, ChatEvent::TextDelta { message_id, .. } if message_id != "msg_1")
        ));
    }

    #[test]
    fn fr_3_init_and_result_frames_carry_the_session() {
        let frames = decode_all(SIMPLE);
        assert!(
            matches!(&frames[0], Frame::Init { session_id, model, .. } if session_id.ends_with("0001") && model == "claude-haiku-5-5")
        );
        assert!(
            matches!(frames.last(), Some(Frame::Result { is_error: false, stop_reason, .. }) if stop_reason == "end_turn")
        );
    }

    #[test]
    fn fr_4_tool_rows_have_a_summary_and_a_result_with_the_same_id() {
        let ev = events(TOOLS);
        assert!(ev.iter().any(|e| matches!(e, ChatEvent::ToolUse { name, summary, .. } if name == "Edit" && summary == "/work/demo/src/main.rs")));
        assert!(ev.iter().any(|e| matches!(e, ChatEvent::ToolUse { id, name, summary, .. } if id == "toolu_bash" && name == "Bash" && summary == "echo hello-farmhand")));
        assert!(ev.contains(&ChatEvent::ToolResult {
            id: "toolu_bash".into(),
            ok: true,
            summary: "hello-farmhand".into(),
            output: "hello-farmhand".into()
        }));
    }

    #[test]
    fn fr_4_a_denied_tool_is_an_error_result_and_listed_on_the_turn() {
        let frames = decode_all(PERMISSION);
        assert!(frames.contains(&Frame::Event(ChatEvent::ToolResult {
            id: "toolu_touch".into(),
            ok: false,
            summary: "denied by stub".into(),
            output: "denied by stub".into()
        })));
        assert!(
            matches!(frames.last(), Some(Frame::Result { denials, .. }) if denials == &["toolu_touch"])
        );
    }

    #[test]
    fn fr_5_todo_writes_become_a_task_list_and_exit_plan_mode_a_plan() {
        let ev = events(PLAN);
        assert!(ev.contains(&ChatEvent::Tasks {
            items: vec![
                Item {
                    text: "Write the codec".into(),
                    done: true
                },
                Item {
                    text: "Test it".into(),
                    done: false
                }
            ]
        }));
        assert!(ev.contains(&ChatEvent::Plan {
            items: vec![
                Item {
                    text: "Write the codec".into(),
                    done: false
                },
                Item {
                    text: "Test it".into(),
                    done: false
                }
            ]
        }));
        assert!(!ev.iter().any(|e| matches!(e, ChatEvent::ToolUse { name, .. } if name == "TodoWrite" || name == "ExitPlanMode")));
    }

    #[test]
    fn a_stream_that_ends_midway_decodes_what_it_has_and_never_errors() {
        let frames = decode_all(EXIT);
        assert!(frames.contains(&Frame::Event(ChatEvent::TextDelta {
            message_id: "msg_1".into(),
            text: "Working on".into()
        })));
        assert!(!frames.iter().any(|f| matches!(f, Frame::Result { .. })));
    }

    #[test]
    fn unknown_and_broken_lines_become_unsupported_never_errors() {
        let mut d = Decoder::new();
        for line in [
            "not json",
            "{\"type\":\"brand_new_kind\",\"x\":1}",
            "[1,2]",
            "{}",
        ] {
            assert!(
                matches!(d.decode_line(line).as_slice(), [Frame::Event(ChatEvent::Unsupported { raw })] if raw == line),
                "{line}"
            );
        }
    }

    #[test]
    fn unsupported_raw_is_cut_to_the_limit_on_a_character_boundary() {
        let long = format!("{{\"type\":\"x\",\"s\":\"{}\"}}", "é".repeat(RAW_LIMIT));
        let frames = Decoder::new().decode_line(&long);
        let [Frame::Event(ChatEvent::Unsupported { raw })] = frames.as_slice() else {
            panic!("not unsupported")
        };
        assert!(raw.len() <= RAW_LIMIT + '…'.len_utf8());
        assert!(raw.ends_with('…'));
    }

    #[test]
    fn hooks_status_and_thinking_are_dropped_not_forwarded() {
        let mut d = Decoder::new();
        for line in [
            r#"{"type":"system","subtype":"hook_response","output":"private context"}"#,
            r#"{"type":"system","subtype":"status","status":"requesting"}"#,
            r#"{"type":"system","subtype":"commands_changed","commands":[]}"#,
            r#"{"type":"system","subtype":"task_summary","detail":"Printing"}"#,
            r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed"}}"#,
            r#"{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"thinking_delta","thinking":"secret"}}}"#,
            r#"{"type":"assistant","message":{"id":"m","content":[{"type":"thinking","thinking":"secret","signature":"abc"}]}}"#,
        ] {
            assert_eq!(d.decode_line(line), vec![Frame::Ignored], "{line}");
        }
    }

    #[test]
    fn usage_comes_from_message_delta() {
        let line = r#"{"type":"stream_event","event":{"type":"message_delta","usage":{"input_tokens":2,"output_tokens":4}}}"#;
        assert_eq!(
            Decoder::new().decode_line(line),
            vec![Frame::Event(ChatEvent::Usage {
                input_tokens: 2,
                output_tokens: 4,
                used_tokens: None,
                window_tokens: None,
                context_percent: None
            })]
        );
    }

    #[test]
    fn tool_result_content_may_be_blocks_and_output_is_truncated() {
        let big = "x".repeat(OUTPUT_LIMIT * 2);
        let line = json!({"type":"user","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"t","content":[{"type":"text","text":big}],"is_error":false}]}}).to_string();
        let frames = Decoder::new().decode_line(&line);
        let [
            Frame::Event(ChatEvent::ToolResult {
                output, summary, ..
            }),
        ] = frames.as_slice()
        else {
            panic!("not a tool result")
        };
        assert!(output.len() <= OUTPUT_LIMIT + '…'.len_utf8());
        assert_eq!(summary.chars().count(), SUMMARY_LIMIT + 1);
    }

    #[test]
    fn interrupt_acknowledgement_is_a_control_frame() {
        let line = r#"{"type":"control_response","response":{"subtype":"success","request_id":"req-1","response":{}}}"#;
        assert_eq!(
            Decoder::new().decode_line(line),
            vec![Frame::Control {
                request_id: "req-1".into(),
                ok: true
            }]
        );
    }

    #[test]
    fn fr_3_line_buffer_joins_partial_lines_and_split_characters() {
        let mut b = LineBuffer::default();
        let bytes = "{\"a\":\"é\"}\r\n{\"b\":2}\n\n{\"c\"".as_bytes();
        let cut = bytes.iter().position(|x| *x == 0xC3).unwrap() + 1; // between the two bytes of é
        assert!(b.push(&bytes[..cut]).is_empty());
        assert_eq!(b.push(&bytes[cut..]), ["{\"a\":\"é\"}", "{\"b\":2}"]);
        assert_eq!(b.push(b":3}\n"), ["{\"c\":3}"]);
        assert_eq!(b.finish(), None);
        assert!(b.push(b"tail").is_empty());
        assert_eq!(b.finish().as_deref(), Some("tail"));
    }

    #[test]
    fn user_message_encodes_text_mentions_and_file_attachments() {
        let m = UserMessage {
            text: "look at this".into(),
            attachments: vec![Attachment {
                kind: AttachmentKind::File,
                path: "docs/a.md".into(),
            }],
            mentions: vec!["src/main.rs".into()],
        };
        let line = encode_user_message(&m).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["type"], "user");
        assert_eq!(
            v["message"]["content"][0]["text"],
            "look at this\n@src/main.rs\n@docs/a.md"
        );
        assert!(!line.contains('\n'));
    }

    fn image_message(path: &std::path::Path) -> UserMessage {
        UserMessage {
            text: "what is this".into(),
            attachments: vec![Attachment {
                kind: AttachmentKind::Image,
                path: path.display().to_string(),
            }],
            ..UserMessage::default()
        }
    }

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("farmhand-img-{}-{name}", std::process::id()));
        std::fs::write(&dir, bytes).expect("write");
        dir
    }

    #[test]
    fn fr_12_an_image_becomes_a_base64_block_before_the_text() {
        let png = [&b"\x89PNG\r\n\x1a\n"[..], b"data"].concat();
        let path = temp_file("a.png", &png);
        let line = encode_user_message(&image_message(&path)).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        let content = &v["message"]["content"];
        assert_eq!(content[0]["type"], "image");
        assert_eq!(content[0]["source"]["media_type"], "image/png");
        assert_eq!(
            crate::image::base64_decode(content[0]["source"]["data"].as_str().unwrap()),
            Some(png)
        );
        assert_eq!(content[1], json!({"type": "text", "text": "what is this"}));
        assert!(!line.contains('\n'));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fr_12_an_image_that_is_missing_wrong_or_too_big_is_refused_by_name_only() {
        let missing = std::env::temp_dir().join("farmhand-no-such-image.png");
        assert_eq!(
            encode_user_message(&image_message(&missing)),
            Err(EncodeError::ImageUnreadable(
                "farmhand-no-such-image.png".into()
            ))
        );
        let text = temp_file("notes.png", b"just text, renamed");
        assert!(matches!(
            encode_user_message(&image_message(&text)),
            Err(EncodeError::ImageType(n)) if n.ends_with("notes.png")
        ));
        let mut big = b"\x89PNG\r\n\x1a\n".to_vec();
        big.resize(crate::image::MAX_IMAGE_BYTES + 1, 0);
        let huge = temp_file("big.png", &big);
        assert!(matches!(
            encode_user_message(&image_message(&huge)),
            Err(EncodeError::ImageTooLarge(_))
        ));
        let _ = std::fs::remove_file(text);
        let _ = std::fs::remove_file(huge);
    }

    #[test]
    fn interrupt_line_matches_what_claude_code_accepts() {
        let v: Value = serde_json::from_str(&encode_interrupt("req-9")).unwrap();
        assert_eq!(
            v,
            json!({"type":"control_request","request_id":"req-9","request":{"subtype":"interrupt"}})
        );
    }

    #[test]
    fn replayed_user_line_becomes_a_user_event() {
        let line = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"hi"}]},"uuid":"u"}"#;
        assert_eq!(
            Decoder::new().decode_line(line),
            vec![Frame::Event(ChatEvent::User {
                text: "hi".into(),
                attachments: vec![]
            })]
        );
    }

    /// Runs against a real recorded stream when `FARMHAND_REAL_STREAM` names one (never in CI): every
    /// line must decode without a panic and the turn must end in a `Result`.
    #[test]
    fn real_stream_smoke() {
        let Ok(path) = std::env::var("FARMHAND_REAL_STREAM") else {
            return;
        };
        let text = std::fs::read_to_string(path).unwrap();
        let frames = decode_all(&text);
        assert!(frames.iter().any(|f| matches!(f, Frame::Result { .. })));
        let unsupported: Vec<_> = frames
            .iter()
            .filter_map(|f| {
                if let Frame::Event(ChatEvent::Unsupported { raw }) = f {
                    Some(raw.chars().take(60).collect::<String>())
                } else {
                    None
                }
            })
            .collect();
        println!(
            "real stream: {} frames, {} unsupported: {unsupported:?}",
            frames.len(),
            unsupported.len()
        );
    }

    #[test]
    fn fr_16_a_result_with_a_model_usage_gives_a_context_usage_event_before_the_result() {
        let line = include_str!("../../../tests/fixtures/streams/context-turn.jsonl")
            .lines()
            .last()
            .expect("result line");
        let frames = Decoder::new().decode_line(line);
        assert_eq!(frames.len(), 2);
        // The last model call of the turn is what the window holds: 6 + 30000 + 9994.
        assert!(matches!(
            &frames[0],
            Frame::Event(ChatEvent::Usage { used_tokens: Some(40_000), window_tokens: Some(200_000), context_percent: Some(p), .. }) if (*p - 20.0).abs() < 1e-9
        ));
        assert!(matches!(&frames[1], Frame::Result { .. }));
        // No window known: no usage event, only the result.
        let bare = r#"{"type":"result","is_error":false,"session_id":"s","stop_reason":"end_turn","usage":{"input_tokens":1}}"#;
        assert_eq!(Decoder::new().decode_line(bare).len(), 1);
    }

    #[test]
    fn fr_17_init_lists_the_connected_servers_with_their_tool_counts_and_nothing_else() {
        let line = include_str!("../../../tests/fixtures/streams/context-turn.jsonl")
            .lines()
            .next()
            .expect("init line");
        let frames = Decoder::new().decode_line(line);
        let Frame::Init { servers, .. } = &frames[0] else {
            panic!("not init: {frames:?}")
        };
        assert_eq!(
            servers,
            &vec![
                ("croft".to_owned(), "connected".to_owned(), 1),
                ("docs".to_owned(), "needs-auth".to_owned(), 2)
            ]
        );
    }

    #[test]
    fn fr_37_a_result_that_says_not_logged_in_is_an_auth_failure_and_nothing_else_is() {
        let line = |text: &str, status: &str| {
            format!(
                r#"{{"type":"result","is_error":true,"session_id":"s","stop_reason":"stop_sequence","result":"{text}"{status}}}"#
            )
        };
        for (text, status, failed) in [
            ("Not logged in · Please run /login", "", true),
            (
                "Failed to authenticate: this login reached its time limit",
                "",
                true,
            ),
            ("anything", r#","api_error_status":401"#, true),
            ("Rate limit reached", "", false),
            ("Request failed", r#","api_error_status":500"#, false),
        ] {
            let frames = Decoder::new().decode_line(&line(text, status));
            assert!(
                matches!(frames.last(), Some(Frame::Result { auth_failed, .. }) if *auth_failed == failed),
                "{text}: {frames:?}"
            );
        }
        // A good turn that merely talks about logging in is not a failure.
        let ok = r#"{"type":"result","is_error":false,"session_id":"s","stop_reason":"end_turn","result":"Run /login to sign in"}"#;
        assert!(matches!(
            Decoder::new().decode_line(ok).last(),
            Some(Frame::Result {
                auth_failed: false,
                ..
            })
        ));
    }

    #[test]
    fn fr_16_a_compact_boundary_line_is_not_shown_as_unsupported() {
        let line = r#"{"type":"system","subtype":"compact_boundary","compact_metadata":{"trigger":"manual"}}"#;
        assert_eq!(Decoder::new().decode_line(line), vec![Frame::Ignored]);
    }
}
