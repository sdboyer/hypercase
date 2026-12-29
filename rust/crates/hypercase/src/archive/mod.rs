// Ported from github.com/sdboyer/hypercase/archive/archive.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's archives, read and written. An archive is one txtar file
//! of an input, its base: its description, its in/ files, its variants,
//! and the goldens of every case of them.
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
mod portable;
mod sections;
mod tree;
mod variants;
mod write;

pub use archive::*;
pub use fs::*;
pub use lock::*;
pub use names::*;
pub use outcome::*;
pub use portable::*;
pub use sections::*;
pub use tree::*;
pub use variants::*;
pub use write::*;
