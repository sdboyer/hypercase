// Ported from github.com/sdboyer/hypercase/internal/root/root.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Where hypercase's files are in a Cargo workspace: which directory is a
//! workspace root, which directories hypercase reads registries in, what a
//! corpus root is, and the paths of the files under a package's directory
//! and under a corpus root. Each is defined here once, and every reader
//! and writer of those files uses it. A path it gives is a slash path from
//! the workspace root, which a caller joins to its base: the workspace
//! root's directory on disk, or its path in a revision's tree. Nothing
//! here is harness-related, so a command finds them the same way a test
//! does.

#[allow(clippy::module_inception)]
mod root;

pub use root::*;
