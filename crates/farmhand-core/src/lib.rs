// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

//! Farmhand's domain logic. A plain library: no protocol, no async runtime (Repository Template).
//!
//! The modules are the units named in `docs/design/02 - Architecture.md`. They are empty until
//! M1 (work items M1-1, M1-2, M1-4, M1-8); M0 only settles the facts they depend on.

pub mod archive;
pub mod claude;
pub mod commands;
pub mod helper;
pub mod image;
pub mod mcp;
pub mod options;
pub mod outputs;
pub mod process;
pub mod profiles;
pub mod remote;
pub mod store;
pub mod stream;
pub mod transcript;
