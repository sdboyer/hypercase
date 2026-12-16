// Ported from github.com/sdboyer/hypercase/internal/gitfs/gitfs.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A git repository's revisions, read from its object store, never from
//! its working tree, and the working tree, read as a revision is, following
//! no symbolic link. Each implements [`Fs`](jenny::fs::Fs), so code that
//! reads files on disk reads a revision the same way.
//!
//! It runs the git command: `git rev-parse` to find where it is and to
//! resolve revisions, `git ls-tree` to list a tree, and one `git cat-file
//! --batch` to read the files.

#[allow(clippy::module_inception)]
mod gitfs;

pub use gitfs::*;
