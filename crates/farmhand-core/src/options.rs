// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The prompt box's menus (FR-12, FR-34): model, effort and mode, and how they become Claude
//! Code's flags. A chat runs one process per turn (FH-5), so a change made in a menu applies from
//! the next message, with no process to reconfigure.

use crate::claude::ChatCommand;

/// How hard Claude Code thinks (`--effort`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effort {
    Low,
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    pub const ALL: [Effort; 5] = [
        Effort::Low,
        Effort::Medium,
        Effort::High,
        Effort::XHigh,
        Effort::Max,
    ];

    pub fn flag(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
            Effort::High => "high",
            Effort::XHigh => "xhigh",
            Effort::Max => "max",
        }
    }

    pub fn parse(s: &str) -> Option<Effort> {
        Effort::ALL.into_iter().find(|e| e.flag() == s)
    }
}

/// What Claude Code may do without asking. Only modes that keep the permission bridge in charge
/// are offered: no `bypassPermissions`, `auto` or `dontAsk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Ask for every tool that is not already allowed (Claude Code's `manual`).
    #[default]
    Ask,
    /// Plan first: read-only until the user accepts the plan (FR-34).
    Plan,
    /// Edits are allowed without asking, other tools still ask.
    AcceptEdits,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Ask, Mode::Plan, Mode::AcceptEdits];

    pub fn flag(self) -> &'static str {
        match self {
            Mode::Ask => "manual",
            Mode::Plan => "plan",
            Mode::AcceptEdits => "acceptEdits",
        }
    }

    pub fn parse(s: &str) -> Option<Mode> {
        Mode::ALL
            .into_iter()
            .find(|m| m.flag() == s || (s == "ask" && *m == Mode::Ask))
    }
}

/// A model name as `--model` takes it: an alias (`opus`, `sonnet`, `haiku`, `fable`) or a full id.
/// Only the characters such names use are accepted, so a menu value can never become another flag.
pub fn valid_model(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('-')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '[' | ']'))
}

/// The menu choices of one chat. `None` leaves Claude Code's own default.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    pub model: Option<String>,
    pub effort: Option<Effort>,
    pub mode: Mode,
}

/// A menu value Farmhand will not pass on.
#[derive(Debug, PartialEq, Eq)]
pub struct InvalidModel(pub String);

impl std::fmt::Display for InvalidModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not a model name: {:?}", self.0)
    }
}

impl std::error::Error for InvalidModel {}

impl Options {
    /// Sets the flags on a chat's command. Always sets the mode: the permission bridge needs
    /// `manual` (M0-2), so "ask" is passed explicitly rather than left to a user setting.
    pub fn apply(&self, command: &mut ChatCommand) -> Result<(), InvalidModel> {
        if let Some(m) = &self.model
            && !valid_model(m)
        {
            return Err(InvalidModel(m.clone()));
        }
        command.model = self.model.clone();
        command.effort = self.effort.map(|e| e.flag().to_owned());
        command.permission_mode = Some(self.mode.flag().to_owned());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::Session;
    use std::path::PathBuf;

    fn command() -> ChatCommand {
        ChatCommand::new(
            PathBuf::from("claude"),
            PathBuf::from("/p"),
            Session::New("s".into()),
        )
    }

    fn flag(c: &ChatCommand, name: &str) -> Option<String> {
        let a = c.args();
        a.iter()
            .position(|x| x == name)
            .and_then(|i| a.get(i + 1))
            .cloned()
    }

    #[test]
    fn fr_34_plan_mode_model_and_effort_map_to_flags() {
        let mut c = command();
        Options {
            model: Some("opus".into()),
            effort: Some(Effort::High),
            mode: Mode::Plan,
        }
        .apply(&mut c)
        .unwrap();
        assert_eq!(flag(&c, "--model").as_deref(), Some("opus"));
        assert_eq!(flag(&c, "--effort").as_deref(), Some("high"));
        assert_eq!(flag(&c, "--permission-mode").as_deref(), Some("plan"));
    }

    #[test]
    fn fr_12_the_default_choice_asks_for_permission_and_leaves_model_and_effort_alone() {
        let mut c = command();
        Options::default().apply(&mut c).unwrap();
        assert_eq!(flag(&c, "--permission-mode").as_deref(), Some("manual"));
        assert_eq!(flag(&c, "--model"), None);
        assert_eq!(flag(&c, "--effort"), None);
    }

    #[test]
    fn fr_12_every_effort_and_mode_survives_a_round_trip_through_its_flag_text() {
        for e in Effort::ALL {
            assert_eq!(Effort::parse(e.flag()), Some(e));
        }
        for m in Mode::ALL {
            assert_eq!(Mode::parse(m.flag()), Some(m));
        }
        assert_eq!(Mode::parse("ask"), Some(Mode::Ask));
        assert_eq!(Effort::parse("ultra"), None);
    }

    #[test]
    fn fr_34_a_change_in_a_menu_applies_from_the_next_message() {
        let mut first = command();
        Options {
            mode: Mode::Plan,
            ..Options::default()
        }
        .apply(&mut first)
        .unwrap();
        let mut next = command();
        Options {
            mode: Mode::Ask,
            ..Options::default()
        }
        .apply(&mut next)
        .unwrap();
        assert_eq!(flag(&first, "--permission-mode").as_deref(), Some("plan"));
        assert_eq!(flag(&next, "--permission-mode").as_deref(), Some("manual"));
    }

    #[test]
    fn nfr_5_modes_that_skip_the_permission_bridge_are_not_offered() {
        let offered: Vec<&str> = Mode::ALL.iter().map(|m| m.flag()).collect();
        for risky in ["bypassPermissions", "auto", "dontAsk"] {
            assert!(!offered.contains(&risky), "{risky}");
            assert_eq!(Mode::parse(risky), None);
        }
    }

    #[test]
    fn model_names_cannot_smuggle_flags_or_spaces() {
        for ok in [
            "opus",
            "sonnet",
            "haiku",
            "claude-sonnet-5-5",
            "opus[1m]",
            "us.anthropic.x:0",
        ] {
            assert!(valid_model(ok), "{ok}");
        }
        for bad in [
            "",
            "--dangerously-skip-permissions",
            "-x",
            "a b",
            "a;b",
            "a\nb",
            &"x".repeat(101),
        ] {
            assert!(!valid_model(bad), "{bad:?}");
        }
        let mut c = command();
        let err = Options {
            model: Some("--x".into()),
            ..Options::default()
        }
        .apply(&mut c)
        .unwrap_err();
        assert_eq!(err, InvalidModel("--x".into()));
    }
}
