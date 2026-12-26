// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The Profiles menu (UI spec F10, FR-19): Croft's Settings button and menu item run it, and it asks
//! with the host's own pickers. It lives in the sidecar because no view has to be open for it.

use serde_json::{Value, json};
use srctool_sprout::{Context, RpcError};

use super::*;

impl App {
    /// Shows the menu once: one change at most, then the views are told which profile is shown.
    pub(super) async fn manage_profiles(&self, ctx: Context) {
        if let Err(e) = self.profiles_menu(&ctx).await {
            let _: Result<Value, _> = ctx
                .client
                .call(
                    "ui.notify",
                    &json!({"level": "error", "title": "Farmhand profiles", "message": e.message}),
                )
                .await;
        }
        let current = lock(&self.profiles).current().map(|p| p.id.clone());
        let _: Result<Value, _> = ctx
            .client
            .call(
                "events.publish",
                &json!({"topic": "srctool.farmhand.profile.changed", "payload": {"current": current}}),
            )
            .await;
    }

    async fn profiles_menu(&self, ctx: &Context) -> Result<(), RpcError> {
        self.load(ctx).await?;
        // A fresh install has no saved profile and chats use Claude Code's own folder. It gets its
        // row first, so that adding a second profile doesn't take the first one away.
        if lock(&self.profiles).profiles().is_empty() {
            self.profiles_add(ctx.clone(), json!({"name": "Default"}))
                .await?;
        }
        let profiles = lock(&self.profiles).clone();
        let awake = profiles.keep_awake();
        let mut items: Vec<Value> = profiles
            .profiles()
            .iter()
            .map(|p| {
                let folder = p.folder.as_deref().unwrap_or("Claude Code's default folder");
                let remote = if p.remote { " · Remote Control on" } else { "" };
                json!({"id": format!("profile:{}", p.id), "label": p.name, "description": format!("{folder}{remote}")})
            })
            .collect();
        items.push(json!({"id": "add", "label": "Add a profile…"}));
        items.push(
            json!({"id": "awake", "label": on_off("Keep the Mac awake for Remote Control", awake)}),
        );
        match pick(ctx, "Profiles", items).await?.as_deref() {
            Some("add") => self.add_from_menu(ctx).await,
            Some("awake") => {
                self.helper_set_keep_awake(ctx.clone(), json!({"on": !awake}))
                    .await?;
                Ok(())
            }
            Some(row) => match row.strip_prefix("profile:") {
                Some(id) => self.one_profile(ctx, id).await,
                None => Ok(()),
            },
            None => Ok(()),
        }
    }

    async fn add_from_menu(&self, ctx: &Context) -> Result<(), RpcError> {
        let Some(name) = input(ctx, "Profile name", "").await? else {
            return Ok(());
        };
        let slug: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .collect();
        let asked = "Claude Code config folder (empty for the default one)";
        let Some(folder) = input(ctx, asked, &format!("~/.claude-{slug}")).await? else {
            return Ok(());
        };
        // Claude Code gets the folder as written, with no shell to expand `~` for it.
        let folder = match folder.trim().strip_prefix("~/") {
            Some(rest) => self.home().join(rest).display().to_string(),
            None => folder.trim().to_owned(),
        };
        self.profiles_add(ctx.clone(), json!({"name": name, "folder": folder}))
            .await?;
        Ok(())
    }

    async fn one_profile(&self, ctx: &Context, id: &str) -> Result<(), RpcError> {
        let Some(profile) = lock(&self.profiles).get(id).cloned() else {
            return Ok(());
        };
        let items = vec![
            json!({"id": "rename", "label": "Rename…"}),
            json!({"id": "remote", "label": on_off("Remote Control", profile.remote)}),
            json!({"id": "remove", "label": "Remove…"}),
        ];
        match pick(ctx, &profile.name, items).await?.as_deref() {
            Some("rename") => {
                if let Some(name) = input(ctx, "Profile name", &profile.name).await? {
                    self.profiles_update(ctx.clone(), json!({"id": id, "name": name}))
                        .await?;
                }
            }
            Some("remote") => {
                self.remote_set(
                    ctx.clone(),
                    json!({"profileId": id, "enabled": !profile.remote}),
                )
                .await?;
            }
            Some("remove") => {
                let asked = json!({
                    "title": format!("Remove {}?", profile.name),
                    "message": "Farmhand forgets this profile. Its folder and its chats are not touched.",
                    "confirmLabel": "Remove",
                    "destructive": true,
                });
                let answer: Value = ctx.client.call("ui.confirm", &asked).await?;
                if answer["confirmed"] == true {
                    self.profiles_remove(ctx.clone(), json!({"id": id})).await?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// "Name: on (turn off)".
fn on_off(name: &str, on: bool) -> String {
    let (now, then) = if on { ("on", "off") } else { ("off", "on") };
    format!("{name}: {now} (turn {then})")
}

async fn pick(
    ctx: &Context,
    placeholder: &str,
    items: Vec<Value>,
) -> Result<Option<String>, RpcError> {
    let answer: Value = ctx
        .client
        .call(
            "ui.quickPick",
            &json!({"items": items, "placeholder": placeholder}),
        )
        .await?;
    Ok(answer["ids"][0].as_str().map(str::to_owned))
}

async fn input(ctx: &Context, prompt: &str, value: &str) -> Result<Option<String>, RpcError> {
    let answer: Value = ctx
        .client
        .call("ui.input", &json!({"prompt": prompt, "value": value}))
        .await?;
    Ok(answer["value"].as_str().map(str::to_owned))
}
