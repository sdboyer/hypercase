// Ported from github.com/sdboyer/hypercase/internal/dirs/dirs.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The directories that a set of file paths implies, for the read-only
//! file systems that hold a known set of files: an archive's input view,
//! and a revision's tree.

#[allow(clippy::module_inception)]
mod dirs;

pub use dirs::*;
