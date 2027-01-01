// Ported from github.com/sdboyer/hypercase/archive/archive.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's archives, read and written. An archive is one txtar file
//! of an input, its base, as people write it: its description, its in/
//! files, what it states and its hand-written variants. What updates write
//! for it, the goldens of every hypercase and each perturbation's variant, is in
//! its packed files, in harness directories under `testdata/hypercase/`, so
//! an archive read alone has none of it.
//! [`snapshot::read_merged`](crate::snapshot::read_merged) reads an archive
//! merged with its packed files, as a run reads it.
//!
//! The module uses nothing of the test harness, so commands and a
//! project's own code read and write archives the way a test does.
//! Go: `github.com/sdboyer/hypercase/archive`.

#[allow(clippy::module_inception)]
mod archive;
mod fs;
mod lock;
mod names;
mod outcome;
mod sections;
mod tree;
mod variants;
mod write;

pub use archive::*;
pub use fs::*;
pub use lock::*;
pub use names::*;
pub use outcome::*;
pub use sections::*;
pub use tree::*;
pub use variants::*;
pub use write::*;
