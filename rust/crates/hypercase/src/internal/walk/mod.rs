// Ported from github.com/sdboyer/hypercase/internal/walk/walk.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A corpus root's `testdata/`, walked as the root-package check, `hypercase
//! strip` and an update read it. The check and strip find the same files
//! and refuse the same symbolic links, an update refuses those and any in
//! the directories they pass over, and a run those in the corpora it reads,
//! all in the same words. It lists a corpus's directory ([`inputs`]) for every
//! reader of a corpus's inputs, and tells by its path which file is an
//! archive of the corpus root, so the check and strip agree on which
//! archives strip strips. Nothing here is harness-related.

#[allow(clippy::module_inception)]
mod walk;

pub use walk::*;
