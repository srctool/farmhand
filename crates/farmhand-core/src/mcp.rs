// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! What every chat is started with so Claude Code can use Croft (FR-13, FR-6): an MCP config that
//! adds the `croft` server, the permission-prompt tool's name, and a short instruction about Tend.
//!
//! `--mcp-config` **adds** to the servers of the profile's own settings; it only replaces them
//! together with `--strict-mcp-config`, which Farmhand never passes (M0-2).

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::claude::ChatCommand;

/// The server's name in the config; tools appear to Claude Code as `mcp__croft__<tool>`.
pub const SERVER_NAME: &str = "croft";
/// Claude Code's `--permission-prompt-tool` value for the bridge (FH-2, confirmed in M0-2).
pub const PERMISSION_TOOL: &str = "mcp__croft__farmhand_permission";
/// Appended to Claude Code's system prompt (Croft ADR-59, Architecture › Running Claude Code).
pub const TEND_PROMPT: &str = "If tend_* tools are available: when you build, run, serve or test something, or \
need logs, use them, so the run is visible to the user in Tend, instead of running it in a hidden shell.";

/// The `--mcp-config` file's content for a chat in `field`. `croft` is the CLI to run.
pub fn config(croft: &Path, field: &str) -> Value {
    json!({
        "mcpServers": {
            SERVER_NAME: {
                "command": croft.display().to_string(),
                "args": ["mcp", "--field", field],
            }
        }
    })
}

/// Where a chat's config goes: inside the sprout's own storage (never a Claude Code folder).
pub fn config_path(storage: &Path, chat_key: &str) -> PathBuf {
    let safe: String = chat_key
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    storage.join("mcp").join(format!("{safe}.json"))
}

/// Why the config could not be written.
#[derive(Debug)]
pub enum McpError {
    /// The storage folder is inside a Claude Code profile folder, where Farmhand never writes.
    InsideProfile(PathBuf),
    Io(std::io::Error),
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            McpError::InsideProfile(p) => {
                write!(f, "{} is inside a Claude Code profile folder", p.display())
            }
            McpError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for McpError {}

/// Writes the config and returns its path. `profile_folders` are refused as destinations (NFR-5).
pub fn write_config(
    storage: &Path,
    chat_key: &str,
    croft: &Path,
    field: &str,
    profile_folders: &[&Path],
) -> Result<PathBuf, McpError> {
    let path = config_path(storage, chat_key);
    if let Some(p) = profile_folders.iter().find(|p| path.starts_with(p)) {
        return Err(McpError::InsideProfile(p.to_path_buf()));
    }
    std::fs::create_dir_all(path.parent().unwrap_or(storage)).map_err(McpError::Io)?;
    std::fs::write(&path, config(croft, field).to_string()).map_err(McpError::Io)?;
    Ok(path)
}

/// Adds Croft to a chat's command: the MCP config, the permission tool and the Tend instruction.
/// Anything the caller already set for the system prompt is kept, with Tend's text after it.
pub fn apply(command: &mut ChatCommand, mcp_config: PathBuf) {
    command.mcp_config = Some(mcp_config);
    command.permission_tool = Some(PERMISSION_TOOL.to_owned());
    command.append_system_prompt = Some(match command.append_system_prompt.take() {
        Some(existing) if !existing.is_empty() => format!("{existing}\n\n{TEND_PROMPT}"),
        _ => TEND_PROMPT.to_owned(),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::Session;

    fn command() -> ChatCommand {
        ChatCommand::new(
            PathBuf::from("claude"),
            PathBuf::from("/p"),
            Session::New("s".into()),
        )
    }

    fn pair(args: &[String], flag: &str) -> Option<String> {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    #[test]
    fn fr_13_the_config_runs_croft_mcp_for_the_chats_field() {
        let v = config(Path::new("/usr/bin/croft"), "software");
        assert_eq!(v["mcpServers"][SERVER_NAME]["command"], "/usr/bin/croft");
        assert_eq!(
            v["mcpServers"][SERVER_NAME]["args"],
            json!(["mcp", "--field", "software"])
        );
        assert_eq!(
            v["mcpServers"].as_object().unwrap().len(),
            1,
            "only croft; the profile's own servers stay"
        );
    }

    #[test]
    fn fr_13_argv_contains_the_croft_server_and_never_replaces_the_profiles_servers() {
        let mut c = command();
        apply(&mut c, PathBuf::from("/s/mcp/chat-1.json"));
        let args = c.args();
        assert_eq!(
            pair(&args, "--mcp-config").as_deref(),
            Some("/s/mcp/chat-1.json")
        );
        assert!(
            !args.iter().any(|a| a == "--strict-mcp-config"),
            "strict would drop the profile's servers"
        );
    }

    #[test]
    fn fr_6_the_permission_tool_is_the_croft_one() {
        let mut c = command();
        apply(&mut c, PathBuf::from("/m.json"));
        assert_eq!(
            pair(&c.args(), "--permission-prompt-tool").as_deref(),
            Some("mcp__croft__farmhand_permission")
        );
    }

    #[test]
    fn fr_13_tend_instruction_is_appended_after_an_existing_prompt() {
        let mut c = command();
        c.append_system_prompt = Some("Be brief.".into());
        apply(&mut c, PathBuf::from("/m.json"));
        let prompt = pair(&c.args(), "--append-system-prompt").unwrap();
        assert!(
            prompt.starts_with("Be brief.") && prompt.contains("tend_"),
            "{prompt}"
        );
        let mut plain = command();
        apply(&mut plain, PathBuf::from("/m.json"));
        assert_eq!(
            pair(&plain.args(), "--append-system-prompt").as_deref(),
            Some(TEND_PROMPT)
        );
    }

    #[test]
    fn fr_13_the_config_is_written_per_chat_in_the_sprouts_storage() {
        let dir = std::env::temp_dir().join(format!("farmhand-mcp-test-{}", std::process::id()));
        let path = write_config(&dir, "chat 1/../x", Path::new("croft"), "software", &[]).unwrap();
        assert!(path.starts_with(dir.join("mcp")), "{path:?}");
        assert_eq!(
            path.file_name().unwrap(),
            "chat_1____x.json",
            "chat keys cannot escape the folder"
        );
        let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back, config(Path::new("croft"), "software"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn nfr_5_the_config_is_never_written_inside_a_claude_code_profile_folder() {
        let dir = std::env::temp_dir().join(format!("farmhand-mcp-profile-{}", std::process::id()));
        let err =
            write_config(&dir.join("storage"), "c", Path::new("croft"), "f", &[&dir]).unwrap_err();
        assert!(matches!(err, McpError::InsideProfile(_)));
        assert!(!dir.exists(), "nothing was created");
    }
}
