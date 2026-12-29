// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Handoff between chats (FR-29, FH-7): chosen files and a note go to a chat in another open
//! project. Croft does the copy (`fs.copyTo`) and asks the user each time; Farmhand never writes
//! there itself. The other chat gets the note and the copies, nothing about where they came from.

use std::collections::HashSet;
use std::path::{Component, Path, PathBuf};

use croft_protocol::{ErrorCode, RpcError};
use serde_json::{Value, json};
use srctool_sprout::Context;

use super::{App, invalid, lock, rpc_error};

/// Croft copies no larger file in one call.
const FILE_LIMIT: u64 = 4 * 1024 * 1024;

/// What `prepare` checked and `send` carries out.
#[derive(Debug, Clone)]
pub(super) struct Handoff {
    /// The source chat's project folder.
    root: String,
    /// Paths inside `root`, `/`-separated.
    files: Vec<String>,
    note: String,
}

fn refused(code: &str, message: impl Into<String>) -> RpcError {
    rpc_error(code, message)
}

/// `path` (absolute, or relative to `root`) as the `/`-separated path of a file inside `root`.
fn inside(root: &Path, path: &str) -> Result<String, RpcError> {
    let outside = || {
        refused(
            "farmhand-handoff-file-outside",
            format!("{path} isn't a file of this chat's folder."),
        )
    };
    let root = std::fs::canonicalize(root).map_err(|_| outside())?;
    let real = std::fs::canonicalize(root.join(path)).map_err(|_| outside())?;
    let meta = std::fs::metadata(&real).map_err(|_| outside())?;
    let relative = real.strip_prefix(&root).map_err(|_| outside())?;
    if !meta.is_file() {
        return Err(outside());
    }
    if meta.len() > FILE_LIMIT {
        return Err(refused(
            "farmhand-handoff-file-tooLarge",
            format!("{path} is larger than 4 MiB, the most Croft copies."),
        ));
    }
    let parts: Option<Vec<&str>> = relative
        .components()
        .map(|c| c.as_os_str().to_str())
        .collect();
    // A `?` would be read as the start of an address's query.
    parts
        .map(|p| p.join("/"))
        .filter(|p| !p.contains(['?', '\\']))
        .ok_or_else(outside)
}

/// The folder in the other project to copy into; empty is its top.
fn folder(destination: &str) -> Result<String, RpcError> {
    let wrong = || {
        refused(
            "farmhand-handoff-destination-invalid",
            "The destination is a folder inside the other project, such as docs/inbox.",
        )
    };
    let mut parts = Vec::new();
    for part in Path::new(destination.trim()).components() {
        match part {
            Component::Normal(name) => parts.push(name.to_str().ok_or_else(wrong)?),
            Component::CurDir => {}
            _ => return Err(wrong()),
        }
    }
    let folder = parts.join("/");
    if folder.contains(['?', '\\']) {
        return Err(wrong());
    }
    Ok(folder)
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// What a failed `fs.copyTo` means to the person handing over.
fn copy_error(e: &RpcError, target: &str, copied: &[String]) -> RpcError {
    let data = e
        .data
        .as_ref()
        .and_then(|d| serde_json::to_value(d).ok())
        .and_then(|d| d["code"].as_str().map(str::to_owned));
    let (code, message) = if e.code == ErrorCode::MethodNotFound {
        (
            "farmhand-handoff-host-tooOld",
            "Copying into another project needs Croft 0.10.0 or newer.".to_owned(),
        )
    } else if data.as_deref() == Some("croft-fs-call-exists") {
        (
            "farmhand-handoff-copy-exists",
            format!("{target} is already in the other project. Nothing was sent."),
        )
    } else {
        (
            "farmhand-handoff-copy-refused",
            format!("{target} was not copied ({}). Nothing was sent.", e.message),
        )
    };
    let so_far = if copied.is_empty() {
        String::new()
    } else {
        format!(" Already copied: {}.", copied.join(", "))
    };
    refused(code, message + &so_far)
}

impl App {
    /// Croft's project addresses as the folders the sidecar was given for them.
    pub(super) async fn local_root(
        &self,
        ctx: &Context,
        mut params: Value,
    ) -> Result<Value, RpcError> {
        let Some(uri) = params["root"]
            .as_str()
            .filter(|r| r.starts_with("croft://"))
            .map(str::to_owned)
        else {
            return Ok(params);
        };
        params["root"] = json!(self.folder_of(ctx, &uri).await?);
        Ok(params)
    }

    async fn folder_of(&self, ctx: &Context, uri: &str) -> Result<String, RpcError> {
        let found: Value = ctx
            .client
            .call("fs.localPath", &json!({"uri": uri}))
            .await?;
        let path = found["path"]
            .as_str()
            .ok_or_else(|| invalid("fs.localPath"))?
            .to_owned();
        // Croft answers only for the calling project: a handoff into another one needs what was
        // learned while Farmhand was open there.
        lock(&self.shared)
            .roots
            .insert(uri.to_owned(), path.clone());
        Ok(path)
    }

    pub async fn handoff_prepare(&self, _ctx: Context, params: Value) -> Result<Value, RpcError> {
        let chat = params["fromChatId"]
            .as_str()
            .ok_or_else(|| invalid("fromChatId"))?;
        let note = params["note"].as_str().unwrap_or("").trim().to_owned();
        let files = params["files"].as_array().ok_or_else(|| invalid("files"))?;
        if files.is_empty() && note.is_empty() {
            return Err(invalid("files or note"));
        }
        let mut shared = lock(&self.shared);
        let root = shared
            .chat_root
            .get(chat)
            .cloned()
            .ok_or_else(|| refused("farmhand-chat-find-notFound", format!("no chat {chat}")))?;
        let mut names = HashSet::new();
        let mut chosen = Vec::new();
        for file in files {
            let file = file.as_str().ok_or_else(|| invalid("files"))?;
            let relative = inside(Path::new(&root), file)?;
            if !names.insert(relative.rsplit('/').next().unwrap_or("").to_owned()) {
                return Err(invalid("two files with the same name"));
            }
            chosen.push(relative);
        }
        shared.next_handoff += 1;
        let id = format!("handoff-{}", shared.next_handoff);
        shared.handoffs.insert(
            id.clone(),
            Handoff {
                root,
                files: chosen,
                note,
            },
        );
        Ok(json!({"handoffId": id}))
    }

    pub async fn handoff_send(&self, ctx: Context, params: Value) -> Result<Value, RpcError> {
        let id = params["handoffId"]
            .as_str()
            .ok_or_else(|| invalid("handoffId"))?;
        let handoff = lock(&self.shared)
            .handoffs
            .get(id)
            .cloned()
            .ok_or_else(|| refused("farmhand-handoff-find-notFound", "That handoff is gone."))?;
        let destination = folder(params["destination"].as_str().unwrap_or(""))?;
        let unknown = || {
            refused(
                "farmhand-handoff-target-unknown",
                "Open Farmhand in that project once, then hand off again.",
            )
        };

        let chat = params["to"]["chatId"].as_str().map(str::to_owned);
        // Where the other chat works: its folder and Croft's address for it.
        let (root, address) = {
            let shared = lock(&self.shared);
            match &chat {
                Some(chat) => {
                    let root = shared.chat_root.get(chat).cloned().ok_or_else(unknown)?;
                    let address = shared
                        .roots
                        .iter()
                        .find(|(_, path)| **path == root)
                        .map(|(uri, _)| uri.clone());
                    (root, address)
                }
                None => {
                    let to = params["to"]["root"].as_str().ok_or_else(|| invalid("to"))?;
                    let root = shared.roots.get(to).cloned().ok_or_else(unknown)?;
                    (root, Some(to.to_owned()))
                }
            }
        };

        let mut copied = Vec::new();
        if root != handoff.root {
            let from = lock(&self.shared)
                .roots
                .iter()
                .find(|(_, path)| **path == handoff.root)
                .map(|(uri, _)| uri.clone())
                .ok_or_else(unknown)?;
            let to = address.ok_or_else(unknown)?;
            for file in &handoff.files {
                let name = file.rsplit('/').next().unwrap_or(file);
                let target = join(&destination, name);
                let call = json!({
                    "uri": format!("{}/{file}", from.trim_end_matches('/')),
                    "to": format!("{}/{target}", to.trim_end_matches('/')),
                });
                let _: Value = ctx
                    .client
                    .call("fs.copyTo", &call)
                    .await
                    .map_err(|e| copy_error(&e, &target, &copied))?;
                copied.push(target);
            }
        }

        // The same folder needs no copy: the note points at the files where they are.
        let listed = if root == handoff.root {
            &handoff.files
        } else {
            &copied
        };
        let mut text = "Handoff from another chat.".to_owned();
        if !handoff.note.is_empty() {
            text += &format!("\n\n{}", handoff.note);
        }
        if !listed.is_empty() {
            text += &format!("\n\nFiles:\n- {}", listed.join("\n- "));
        }
        let message = json!({"text": text, "attachments": [], "mentions": []});
        let chat = match chat {
            Some(chat) => {
                self.chat_send(ctx, json!({"chatId": chat, "message": message}))
                    .await?;
                chat
            }
            None => {
                let started = self
                    .chat_start(
                        ctx,
                        json!({"root": PathBuf::from(&root), "message": message,
                               "profileId": params["to"]["profileId"]}),
                    )
                    .await?;
                started["chatId"]
                    .as_str()
                    .ok_or_else(|| invalid("chatId"))?
                    .to_owned()
            }
        };
        lock(&self.shared).handoffs.remove(id);
        Ok(json!({"chatId": chat, "copied": copied}))
    }
}
