// Ported from github.com/sdboyer/hypercase/internal/gittest/gittest.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! git repositories for tests, each in a temp dir, with commits whose
//! hashes depend only on what the test writes. git runs with none of the
//! user's or the system's configuration, so no hook, signing key or default
//! branch name of the machine changes what it does.

#[allow(clippy::module_inception)]
mod gittest;

pub use gittest::*;
