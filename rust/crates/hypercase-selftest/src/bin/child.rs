// Ported from github.com/sdboyer/hypercase/harness_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The self-tests' child: a corpus test target over a fixture, which
//! [`hypercase_selftest::sandbox`] runs in the fixture's package. It runs
//! the registration that [`FIXTURE_ENV`] names, as hypercase's main, and
//! logs what the fixtures' functions ran once the run is over.
//!
//! Go's child is the package's own test binary, whose init registers the
//! fixture's declarations and whose TestCorpus runs hypercase.Test; here it
//! is a binary of its own, whose registration is the value main takes.
//! Go's duringTest, which registers once a test started, has no
//! counterpart: a registration is built before main runs anything. As Go's
//! init does, it has the fixtures' project record the views its positions
//! receive when [`HOOKS_ENV`] names a file.
//!
//! Before anything else it has itself end once it has run for the bound
//! [`BOUND_ENV`](hypercase_selftest::sandbox::BOUND_ENV) gives
//! ([`end_at_bound`]), so it outlives no test by more than that. Go's child
//! has no bound.

use hypercase_selftest::fixtures::{self, converters, inputs};
use hypercase_selftest::sandbox::{FIXTURE_ENV, HOOKS_ENV, end_at_bound};

fn main() {
    end_at_bound();
    let name = std::env::var(FIXTURE_ENV).unwrap_or_default();
    let Some(registration) = fixtures::registration(&name) else {
        panic!("selftest: no registration named {name}");
    };
    let hooks = std::env::var(HOOKS_ENV).unwrap_or_default();
    if !hooks.is_empty() {
        inputs::record_views_to(hooks);
    }
    hypercase::main_then(registration, converters::what_ran)
}
