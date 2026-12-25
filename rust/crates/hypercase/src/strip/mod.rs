// Ported from github.com/sdboyer/hypercase/strip/strip.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Removes update-written sections from archives: what an update writes,
//! and never what a person writes. The command `hypercase strip` is built
//! on it, and a project's own command can call it as that command does. A
//! person runs it; no update does, and no package's tests run it as
//! [`main`](crate::main) runs them.
//!
//! It tells the sections apart by name alone, as
//! [`hand_written`](crate::archive::hand_written) does: it reads no
//! registry and runs no code of the project. The sections of a case a gaps
//! line marks, and the in/, delete and declined sections of a
//! perturbation's variant a gaps line marks, are left in place unless the
//! selection says to strip them too. Whether a `via/<test>/<lang>/…` section is part of a case turns on
//! whether the test is a file converter, which no name tells, so the caller
//! says what it knows in [`Selection::file_converters`].
//!
//! The module uses nothing of the test harness, and the runner uses
//! nothing of it. Go: `github.com/sdboyer/hypercase/strip`.

#[allow(clippy::module_inception)]
mod strip;

pub use strip::*;
