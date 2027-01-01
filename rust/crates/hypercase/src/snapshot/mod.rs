// Ported from github.com/sdboyer/hypercase/snapshot/snapshot.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The primitives a project's own command uses to make an input from real
//! files, and to work on an input's files: serialize trees of files as an
//! archive's in/ sections, write a new archive, load its input back through
//! its corpus type, extract an input view to a directory, rewrite an
//! archive's in/ sections, and read an archive merged with what updates
//! wrote for it, as the run reads it, with the hypercases its gaps mark. What it
//! writes reads back as the runner reads it.
//!
//! Which real files make a good input is the project's to say, so the
//! command that takes them is the project's, and so is the update command
//! it prints, which fills a new archive's outputs. The command finds the
//! corpus root it passes them with [`root::find`](crate::root::find), as a
//! run finds it.
//!
//! [`create`] and [`rewrite_inputs`] write in/ sections, which no update
//! writes, so each refuses while the project's update variable is set.
//! [`serialize`], [`load`], [`extract`], [`read_merged`] and [`marks`]
//! write no archive.
//!
//! The module uses nothing of the test harness, so a project's command can
//! use it. Go: `github.com/sdboyer/hypercase/snapshot`.

#[allow(clippy::module_inception)]
mod snapshot;

pub use snapshot::*;
