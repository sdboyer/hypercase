// Ported from github.com/sdboyer/hypercase/internal/walk/walk.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A corpus root's `testdata/`, walked as the root-package check, `hypercase
//! strip` and an update read it. The check and strip find the same files
//! and refuse the same symbolic links, and an update refuses those and any
//! under another corpus root, all in the same words. It tells by its path
//! which file is an archive of the corpus root, so the check and strip
//! agree on which archives strip strips. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod walk;

pub use walk::*;
