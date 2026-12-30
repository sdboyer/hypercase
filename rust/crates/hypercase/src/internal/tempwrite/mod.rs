// Ported from github.com/sdboyer/hypercase/internal/tempwrite/tempwrite.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Writes a file through a temp file in the same directory, renamed over
//! it, so a reader sees the old file or the new one, never part of one.

#[allow(clippy::module_inception)]
mod tempwrite;

pub use tempwrite::*;
