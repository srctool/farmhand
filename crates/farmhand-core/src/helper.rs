// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! The background helper's keep-awake part (FR-32; FH-12). While the helper runs and keep-awake is
//! wanted, the Mac is kept from sleeping. This module only builds the command: the sidecar does not
//! start it yet, because `caffeinate` is not in the manifest's `process` permission (see
//! `plans/M2.md`, M2-8).

/// The program and arguments that keep the machine awake for as long as process `pid` lives, or
/// `None` where keep-awake is not built (only macOS for now, NFR-6).
///
/// `-i` stops idle sleep; `-w <pid>` ends the assertion when that process exits, so it can never
/// outlive the sidecar that asked for it.
pub fn keep_awake(pid: u32) -> Option<(&'static str, Vec<String>)> {
    if cfg!(target_os = "macos") {
        Some((
            "caffeinate",
            vec!["-i".to_owned(), "-w".to_owned(), pid.to_string()],
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fr_32_keep_awake_is_a_macos_caffeinate_bound_to_the_sidecar_process() {
        let got = keep_awake(4242);
        if cfg!(target_os = "macos") {
            assert_eq!(
                got,
                Some((
                    "caffeinate",
                    vec!["-i".to_owned(), "-w".to_owned(), "4242".to_owned()]
                ))
            );
        } else {
            assert_eq!(got, None, "keep-awake is not built on this system");
        }
    }
}
