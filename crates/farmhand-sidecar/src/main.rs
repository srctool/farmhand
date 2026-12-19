// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Farmhand's sidecar. M0 ships only a stub; the JSON-RPC loop arrives with M1.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!("{}: not implemented before M1", farmhand_sidecar::NAME);
    ExitCode::FAILURE
}
