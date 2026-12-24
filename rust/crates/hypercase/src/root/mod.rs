// Ported from github.com/sdboyer/hypercase/root/root.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The corpus root a package's tests read their inputs under, and the
//! workspace root it is relative to. The module uses nothing of the test
//! harness, so a command finds them the same way a test does. Go:
//! `github.com/sdboyer/hypercase/root`.

#[allow(clippy::module_inception)]
mod root;

pub use root::*;
