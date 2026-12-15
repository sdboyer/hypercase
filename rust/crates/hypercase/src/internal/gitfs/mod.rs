// Ported from github.com/sdboyer/hypercase/internal/gitfs/gitfs.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A git repository's revisions, read from its object store, never from
//! its working tree. A revision's tree implements [`Fs`](jenny::fs::Fs), so
//! code that reads files on disk reads a revision the same way.
//!
//! It runs the git command: `git rev-parse` to find where it is and to
//! resolve revisions, `git ls-tree` to list a tree, and one `git cat-file
//! --batch` to read the files.

#[allow(clippy::module_inception)]
mod gitfs;

pub use gitfs::*;
