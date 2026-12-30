// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! `srctool.farmhand/ask@1`: another sprout (Tend's "Ask Farmhand about this") refers to a piece
//! of code. The reference waits here until a chat view takes it into its prompt; nothing is ever
//! sent to Claude Code by itself.

use std::sync::Arc;

use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Map, Value, json};
use srctool_sprout::Context;

use super::{App, invalid, lock};

const INTERFACE: &str = "srctool.farmhand/ask@1";
/// The most code one reference carries, in bytes; the interface's limit.
const MAX_TEXT: usize = 8 * 1024;
/// The most references kept for a view that has not taken them; the oldest goes first.
const MAX_WAITING: usize = 20;

/// One line of text of at most `max` bytes: these end up in the prompt around the code.
fn line(v: &Value, max: usize) -> Option<&str> {
    v.as_str()
        .filter(|t| !t.is_empty() && t.len() <= max && !t.chars().any(char::is_control))
}

/// The reference rebuilt from the fields it may hold, or the name of the one that is wrong.
/// What arrives is another sprout's, so nothing else is passed on to the views.
fn reference(p: &Value) -> Result<Value, &'static str> {
    let root = line(&p["root"], 4096)
        .filter(|r| r.starts_with("croft://"))
        .ok_or("root")?;
    let path = line(&p["path"], 4096)
        .filter(|path| !path.starts_with('/') && !path.split('/').any(|part| part == ".."))
        .ok_or("path")?;
    let start = p["startLine"]
        .as_u64()
        .filter(|n| *n >= 1)
        .ok_or("startLine")?;
    let end = p["endLine"]
        .as_u64()
        .filter(|n| *n >= start)
        .ok_or("endLine")?;
    let text = p["text"]
        .as_str()
        .filter(|t| t.len() <= MAX_TEXT)
        .ok_or("text")?;
    let unsaved = p["unsaved"].as_bool().ok_or("unsaved")?;
    let mut out = Map::from_iter(
        [
            ("root", json!(root)),
            ("path", json!(path)),
            ("startLine", json!(start)),
            ("endLine", json!(end)),
            ("text", json!(text)),
            ("unsaved", json!(unsaved)),
        ]
        .map(|(k, v)| (k.to_owned(), v)),
    );
    if let Some(v) = p.get("languageId") {
        let id = line(v, 40)
            .filter(|id| {
                id.chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-+#".contains(c))
            })
            .ok_or("languageId")?;
        out.insert("languageId".into(), json!(id));
    }
    if let Some(v) = p.get("symbol") {
        out.insert("symbol".into(), json!(line(v, 500).ok_or("symbol")?));
    }
    Ok(Value::Object(out))
}

impl App {
    /// `providers.call`: Croft delivers another sprout's call here (never to a view).
    pub(super) async fn providers_call(
        self: Arc<Self>,
        ctx: Context,
        params: Value,
    ) -> Result<Value, RpcError> {
        if params["interface"] != INTERFACE || params["method"] != "attach" {
            return Err(RpcError::with_message(
                ErrorCode::MethodNotFound,
                "Farmhand has no such method.",
            ));
        }
        let found = reference(&params["params"]).map_err(invalid)?;
        {
            let mut shared = lock(&self.shared);
            shared.asks.push_back(found);
            while shared.asks.len() > MAX_WAITING {
                shared.asks.pop_front();
            }
        }
        // A view that is up takes it now; one that `companions.show` starts takes it on its own.
        let _: Result<Value, _> = ctx
            .client
            .call(
                "events.publish",
                &json!({"topic": "srctool.farmhand.ask", "payload": {}}),
            )
            .await;
        // Not being shown is no reason to fail: the reference waits for the next view.
        let _: Result<Value, _> = ctx
            .client
            .call("companions.show", &json!({"viewId": "chat"}))
            .await;
        Ok(json!({}))
    }

    /// `farmhand.ask.take`: the references no view has taken yet, each given out once.
    pub(super) fn ask_take(&self) -> Value {
        let asks: Vec<Value> = lock(&self.shared).asks.drain(..).collect();
        json!({ "asks": asks })
    }
}
