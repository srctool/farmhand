// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Files written by tool uses (FR-18). Line counts come from Graft's `scm` (M2-2); until then `adds`
//! and `dels` stay unknown.

use serde_json::Value;

/// A file a chat changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub path: String,
    /// The file did not exist when the tool was asked to write it.
    pub created: bool,
}

/// Most files kept per chat; a chat that touches more keeps the first ones.
pub const MAX_FILES: usize = 500;

/// The files of one chat, in the order they were first written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Outputs {
    files: Vec<Output>,
}

impl Outputs {
    pub fn files(&self) -> &[Output] {
        &self.files
    }

    /// Notes a tool use. Only the tools that write a named file count (`Write`, `Edit`, `MultiEdit`,
    /// `NotebookEdit`); a Bash command's writes are not guessed. `exists` is asked once, before the
    /// tool runs, to tell a new file from a changed one.
    pub fn record(&mut self, tool: &str, input: &Value, exists: impl FnOnce(&str) -> bool) {
        let key = match tool {
            "Write" | "Edit" | "MultiEdit" => "file_path",
            "NotebookEdit" => "notebook_path",
            _ => return,
        };
        let Some(path) = input[key].as_str().filter(|p| p.starts_with('/')) else {
            return;
        };
        if self.files.len() >= MAX_FILES || self.files.iter().any(|f| f.path == path) {
            return;
        }
        let created = tool == "Write" && !exists(path);
        self.files.push(Output {
            path: path.to_owned(),
            created,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fr_18_written_files_are_listed_once_and_new_ones_are_marked() {
        let mut o = Outputs::default();
        o.record("Write", &json!({"file_path": "/a/new.rs"}), |_| false);
        o.record("Write", &json!({"file_path": "/a/old.rs"}), |_| true);
        o.record("Edit", &json!({"file_path": "/a/new.rs"}), |_| true);
        o.record("MultiEdit", &json!({"file_path": "/a/m.rs"}), |_| true);
        o.record(
            "NotebookEdit",
            &json!({"notebook_path": "/a/n.ipynb"}),
            |_| true,
        );
        let got: Vec<(&str, bool)> = o
            .files()
            .iter()
            .map(|f| (f.path.as_str(), f.created))
            .collect();
        assert_eq!(
            got,
            [
                ("/a/new.rs", true),
                ("/a/old.rs", false),
                ("/a/m.rs", false),
                ("/a/n.ipynb", false)
            ]
        );
    }

    #[test]
    fn fr_18_reads_bash_relative_paths_and_odd_input_add_nothing() {
        let mut o = Outputs::default();
        o.record("Read", &json!({"file_path": "/a"}), |_| true);
        o.record("Bash", &json!({"command": "echo x > /a"}), |_| true);
        o.record("Write", &json!({"file_path": "rel/path"}), |_| false);
        o.record("Write", &json!({"file_path": 5}), |_| false);
        o.record("Write", &json!(null), |_| false);
        assert!(o.files().is_empty());
    }
}
