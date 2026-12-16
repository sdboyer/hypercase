// Ported from github.com/sdboyer/hypercase/internal/hooks/hooks.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The points at which hypercase's tests watch its writes and make them
//! fail, so a module's tests can reach those of the modules it calls. Only
//! tests set them. Each is a thread-local cell, so a hook a test sets is
//! seen only by the code that runs on that test's thread; a test unsets it
//! before it returns.

#[allow(clippy::module_inception)]
mod hooks;

pub use hooks::*;
