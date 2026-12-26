// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Chat events and states as JSON on the wire (docs/design/03 - Protocol.md › Chats).

use farmhand_core::stream::{
    Attachment, AttachmentKind, ChatEvent, EncodeError, Item, UserMessage,
};
use serde_json::{Value, json};

use crate::chat::{ChatState, Notice};

fn items(items: &[Item]) -> Value {
    Value::Array(
        items
            .iter()
            .map(|i| json!({"text": i.text, "done": i.done}))
            .collect(),
    )
}

/// A `ChatEvent` in the Protocol's shape: `kind` and camelCase fields.
pub fn event(e: &ChatEvent) -> Value {
    match e {
        ChatEvent::User { text, attachments } => json!({
            "kind": "user", "text": text,
            "attachments": attachments.iter().map(|a| json!({"kind": kind(a.kind), "path": a.path})).collect::<Vec<_>>(),
        }),
        ChatEvent::TextDelta { message_id, text } => {
            json!({"kind": "textDelta", "messageId": message_id, "text": text})
        }
        ChatEvent::Text {
            message_id,
            markdown,
        } => json!({"kind": "text", "messageId": message_id, "markdown": markdown}),
        ChatEvent::ToolUse {
            id,
            name,
            input,
            summary,
        } => json!({"kind": "toolUse", "id": id, "name": name, "input": input, "summary": summary}),
        ChatEvent::ToolResult {
            id,
            ok,
            summary,
            output,
        } => {
            json!({"kind": "toolResult", "id": id, "ok": ok, "summary": summary, "output": output})
        }
        ChatEvent::Plan { items: i } => json!({"kind": "plan", "items": items(i)}),
        ChatEvent::Tasks { items: i } => json!({"kind": "tasks", "items": items(i)}),
        ChatEvent::Permission {
            request_id,
            tool,
            input,
            summary,
        } => {
            json!({"kind": "permission", "requestId": request_id, "tool": tool, "input": input, "summary": summary})
        }
        ChatEvent::Usage {
            input_tokens,
            output_tokens,
            used_tokens,
            window_tokens,
            context_percent,
        } => {
            json!({"kind": "usage", "inputTokens": input_tokens, "outputTokens": output_tokens,
                   "usedTokens": used_tokens, "windowTokens": window_tokens, "contextPercent": context_percent})
        }
        ChatEvent::Unsupported { raw } => json!({"kind": "unsupported", "raw": raw}),
    }
}

fn kind(k: AttachmentKind) -> &'static str {
    match k {
        AttachmentKind::File => "file",
        AttachmentKind::Image => "image",
    }
}

pub fn state_name(s: ChatState) -> &'static str {
    match s {
        ChatState::Starting => "starting",
        ChatState::Running => "running",
        ChatState::Waiting => "waiting",
        ChatState::Idle => "idle",
        ChatState::Exited => "exited",
    }
}

/// The event topic and payload a notice is published as (`srctool.farmhand.chat.event`, `srctool.farmhand.chat.state`).
/// The host event for a notice; `None` for notices that stay inside the sidecar.
pub fn notice(n: &Notice) -> Option<(&'static str, Value)> {
    Some(match n {
        Notice::Command {
            chat_id,
            command,
            cwd,
            output,
        } => (
            "srctool.farmhand.agent.command",
            json!({"agent": "Claude Code", "chat": {"id": chat_id},
                   "command": command, "cwd": cwd, "output": output}),
        ),
        Notice::Event { chat_id, event: e } => (
            "srctool.farmhand.chat.event",
            json!({"chatId": chat_id, "event": event(e)}),
        ),
        Notice::State {
            chat_id,
            state,
            exit_code,
            stderr_tail,
        } => (
            "srctool.farmhand.chat.state",
            json!({"chatId": chat_id, "state": state_name(*state), "exitCode": exit_code, "stderrTail": stderr_tail}),
        ),
        Notice::Servers { .. }
        | Notice::Commands { .. }
        | Notice::Alert { .. }
        | Notice::AuthFailed { .. } => return None,
    })
}

/// Reads a `UserMessage` from the wire. Images are refused until M3-2.
pub fn user_message(v: &Value) -> Result<UserMessage, EncodeError> {
    let attachments = v["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let path = a["path"].as_str()?.to_owned();
            let kind = if a["kind"] == "image" {
                AttachmentKind::Image
            } else {
                AttachmentKind::File
            };
            Some(Attachment { kind, path })
        })
        .collect();
    let mentions = v["mentions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| m.as_str().map(str::to_owned))
        .collect();
    Ok(UserMessage {
        text: v["text"].as_str().unwrap_or("").to_owned(),
        attachments,
        mentions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_3_events_use_the_protocols_kind_and_camel_case_fields() {
        let e = event(&ChatEvent::TextDelta {
            message_id: "m1".into(),
            text: "hi".into(),
        });
        assert_eq!(
            e,
            json!({"kind": "textDelta", "messageId": "m1", "text": "hi"})
        );
        let p = event(&ChatEvent::Permission {
            request_id: "perm-1".into(),
            tool: "Bash".into(),
            input: json!({"command": "ls"}),
            summary: "ls".into(),
        });
        assert_eq!(p["requestId"], "perm-1");
        assert_eq!(p["kind"], "permission");
    }

    #[test]
    fn fr_3_a_state_notice_carries_the_state_name_and_stderr_tail() {
        let (topic, v) = notice(&Notice::State {
            chat_id: "c".into(),
            state: ChatState::Exited,
            exit_code: Some(1),
            stderr_tail: vec!["boom".into()],
        })
        .expect("a state notice is published");
        assert_eq!(topic, "srctool.farmhand.chat.state");
        assert_eq!(
            v,
            json!({"chatId": "c", "state": "exited", "exitCode": 1, "stderrTail": ["boom"]})
        );
    }

    #[test]
    fn fr_12_a_user_message_is_read_from_the_wire() {
        let m = user_message(&json!({"text": "fix @a", "attachments": [{"kind": "file", "path": "a.txt"}], "mentions": ["a"]})).unwrap();
        assert_eq!(
            (m.text.as_str(), m.mentions.as_slice()),
            ("fix @a", ["a".to_owned()].as_slice())
        );
        assert_eq!(m.attachments.len(), 1);
        assert_eq!(user_message(&json!({})).unwrap().text, "");
    }
}
