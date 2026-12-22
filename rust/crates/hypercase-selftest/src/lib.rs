// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's self-tests: hypercase run on fixtures of its own, each a
//! registration and a corpus, in a sandbox, with each run compared with
//! the transcript of Go's hypercase on the same fixture. The transcripts
//! and the fixtures are read from the Go tree, the repository's root.
//!
//! A run is compared by its records: its messages, in order, the result of
//! each test and of each node above one, and its refusal. [`transcript`]
//! reads Go's runs' records from a transcript, [`records`] reads the Rust
//! run's from the record stream it writes ([`hypercase::records`]), and
//! [`records::compare`] says how the two differ.
//!
//! Where the Rust stack words a message otherwise than Go's, or a case of
//! Go's can't arise in Rust, the difference is a rule of the [`rewrite`]
//! table, which says why, and which a test checks fires as often as it
//! says. The rules rewrite a transcript's text before it is read, and a
//! fixture's as it is copied. Nothing else rewrites what Go's transcripts
//! and fixtures hold.
//!
//! The [`fixtures`] are the registrations a run registers, and the
//! [`sandbox`] the copy of a fixture each self-test runs the child,
//! `src/bin/child.rs`, in.

pub mod claim_checks;
pub mod closings;
pub mod fixtures;
pub mod records;
pub mod rewrite;
pub mod sandbox;
pub mod transcript;

use std::path::{Path, PathBuf};

/// The Go tree, the repository's root, whose fixtures, transcripts and
/// walkthrough goldens the self-tests read.
pub fn go_tree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}
