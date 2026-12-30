// Ported from github.com/sdboyer/hypercase/internal/rootlock/rootlock.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Takes a corpus root's lock, the file [`lock_in`](crate::internal::root::lock_in)
//! names, around the writes and reads of harness directories. An update
//! takes it exclusively around each archive's write in its harness
//! directory and around its stale step's deletions, and strip around its
//! removals. A run that reads another package's harness directory takes it
//! shared around each archive's read, so it reads the archive's members as
//! one update left them. An update's write of an archive is its packed
//! file, replaced with one rename, as an archive's own file is, so a reader
//! gets all of it; but an update's stale step and strip change many files
//! at once, and a reader that came between those changes would read some
//! old and some new, or fail to open a file it listed that the change then
//! removed.
//!
//! The lock is an OS advisory lock on a file of its own, the one
//! [`archive::modify`](crate::archive::modify) takes, which Go and Rust
//! both take: [`std::fs::File::lock`] takes flock(2) on Linux and macOS, as
//! Go's lockedfile does. Two takers in one process conflict as two
//! processes do, since each opens the file anew, so the threads of a run
//! that runs its inputs at once take it as separate processes would. Code
//! that has the lock never takes it again before it releases it: a thread
//! with the shared lock that waited for the exclusive one would wait for
//! itself.

#[allow(clippy::module_inception)]
mod rootlock;

pub use rootlock::*;
