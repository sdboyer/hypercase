// Ported from github.com/sdboyer/hypercase/doc.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase organizes tests as a matrix of inputs × tests, from a table
//! test up to claims about groups of cases.
//!
//! An input is an archive: one txtar file under `testdata/<corpus>/` holding
//! the input's description, its in/ files, and the goldens of each of its cases
//! under `out/<test>/<lang>/` ([`archive`]). A test is a [`Suite`], which runs
//! the code under test on an input, or a converter ([`Converter`],
//! [`FileConverter`]), which turns one type into the next.
//! A case is one input through one test, which judges it through its [`T`].
//! A corpus test target registers what it declares in a [`Registration`]
//! and passes it to [`main`], which runs one Rust test per case and
//! compares each case's files with its goldens, or, with the project's
//! update variable set to 1, writes them. With [`records::ENV`] set, a run
//! also writes what it did as [`records`].
//!
//! The declarations themselves are in [`decl`], and use nothing of the test
//! harness, as do [`archive`], [`root`](mod@root), [`snapshot`] and
//! [`strip`], so a project's commands use them too. [`toolchain`] holds the facts of Go's
//! toolchain that hypercase's Go implementation is built on, and what
//! stands for each on Cargo's.
//!
//! This crate is a port of the Go module github.com/sdboyer/hypercase at
//! 38d7609. The root package's files are modules of the crate root, and
//! hypercase's other packages are modules of the same names; its names are
//! Go's, snake_cased. Its specification is hypercase's WALKTHROUGH.md.

mod checks;
mod classify;
mod closing;
mod converter;
mod crosschecks;
mod harness;
mod hypotheses;
mod inputs;
mod perturbations;
mod regfile;
mod register;
mod rootcheck;
mod run;
mod stages;
mod subtree;
mod suite;
mod t;

#[cfg(doctest)]
mod choke_points;
#[cfg(doctest)]
mod shapes;

pub use checks::*;
pub use classify::*;
// Public only so that choke_points' compile-fail checks can name it: no
// public function takes or returns one.
#[doc(hidden)]
pub use closing::CaseFailure;
pub use converter::*;
pub use crosschecks::CrossCheck;
pub use decl::Error;
pub use hypotheses::*;
pub use register::*;
pub use run::*;
pub use suite::*;
pub use t::T;

pub mod archive;
pub mod decl;
pub mod internal;
pub mod records;
pub mod root;
pub mod snapshot;
pub mod strip;
#[cfg(feature = "testkit")]
pub mod testkit;
pub mod toolchain;
