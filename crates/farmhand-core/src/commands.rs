// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The `/` list (FR-12). A running Claude Code reports its own list in `system/init`; before a chat
//! has a process, the list is read from the folders Claude Code reads commands and skills from:
//! the profile's (`CLAUDE_CONFIG_DIR`, else `~/.claude`) and the project's `.claude`. Names only:
//! the files stay where they are and nothing is copied.

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Without the slash. A command in a sub-folder is `folder:name`, as Claude Code names it.
    pub name: String,
    /// `"command"` or `"skill"`.
    pub kind: &'static str,
    /// `"profile"` or `"project"`: where it was found.
    pub source: &'static str,
}

/// What `.claude/commands` and `.claude/skills` under `base` hold.
fn scan_dir(base: &Path, source: &'static str, out: &mut Vec<Command>) {
    commands_in(&base.join("commands"), "", source, 0, out);
    if let Ok(entries) = fs::read_dir(base.join("skills")) {
        for e in entries.flatten() {
            if e.path().join("SKILL.md").is_file()
                && let Some(name) = e.file_name().to_str()
            {
                out.push(Command {
                    name: name.to_owned(),
                    kind: "skill",
                    source,
                });
            }
        }
    }
}

fn commands_in(dir: &Path, prefix: &str, source: &'static str, depth: u32, out: &mut Vec<Command>) {
    // Two levels are plenty; a symlink loop or a huge tree must not stall the prompt box.
    if depth > 2 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let path = e.path();
        let Some(file) = e.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if path.is_dir() {
            commands_in(&path, &format!("{prefix}{file}:"), source, depth + 1, out);
        } else if let Some(stem) = file.strip_suffix(".md") {
            out.push(Command {
                name: format!("{prefix}{stem}"),
                kind: "command",
                source,
            });
        }
    }
}

/// The commands and skills of a profile folder and a project, sorted by name, each name once (the
/// project's wins, as in Claude Code).
pub fn scan(profile_dir: &Path, project: &Path) -> Vec<Command> {
    let mut all = Vec::new();
    scan_dir(profile_dir, "profile", &mut all);
    scan_dir(&project.join(".claude"), "project", &mut all);
    all.sort_by(|a, b| a.name.cmp(&b.name).then(b.source.cmp(a.source)));
    all.dedup_by(|b, a| a.name == b.name);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("farmhand-cmds-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("dir");
        d
    }

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(path, "x").expect("file");
    }

    #[test]
    fn fr_12_the_list_holds_profile_and_project_commands_and_skills_sorted_once_each() {
        let root = tree("scan");
        let profile = root.join("profile");
        let project = root.join("project");
        touch(&profile.join("commands/review.md"));
        touch(&profile.join("commands/team/deploy.md"));
        touch(&profile.join("skills/pdf/SKILL.md"));
        touch(&profile.join("skills/empty/notes.txt"));
        touch(&project.join(".claude/commands/review.md"));
        touch(&project.join(".claude/commands/build.md"));
        touch(&project.join(".claude/commands/readme.txt"));
        let got: Vec<(String, &str, &str)> = scan(&profile, &project)
            .into_iter()
            .map(|c| (c.name, c.kind, c.source))
            .collect();
        assert_eq!(
            got,
            vec![
                ("build".into(), "command", "project"),
                ("pdf".into(), "skill", "profile"),
                ("review".into(), "command", "project"),
                ("team:deploy".into(), "command", "profile"),
            ]
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn fr_12_a_missing_folder_is_an_empty_list() {
        let root = tree("none");
        assert!(scan(&root.join("a"), &root.join("b")).is_empty());
        let _ = fs::remove_dir_all(root);
    }
}
