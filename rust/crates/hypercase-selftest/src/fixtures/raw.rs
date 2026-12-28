// Ported from github.com/sdboyer/hypercase/fixtures_raw_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The fixtures in the form of steps 3 to 5: suites over the raw input
//! view that name their corpus, with no corpus type, given to the
//! registration bare. Go's are `Suite[fs.FS]`s that name their Corpus; here
//! each is a [`RawSuite`].

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::{RawSuite, Suite, root, root_package};

use super::{
    Other, Registered, circular, dangling, malformed, narrow_outputs, other_type, project,
    run_steered, script_type, steered, steered_outputs, steered_probe, with_judge, with_outputs,
};
use crate::{own, register};

/// A steered suite over the raw input views of testdata/script/, as a
/// suite over the raw input view before its corpus is named. Go:
/// rawSteered, whose Corpus is script; here [`raw_steered`] names it.
pub fn raw_suite(name: &'static str, tree: &'static str) -> Suite<View> {
    Suite {
        name: Name::new(name),
        description: format!("Does what the input's {tree}/ tree says."),
        probe: None,
        outputs: steered_outputs(tree),
        run: Arc::new(move |t, input: &View| {
            super::as_test(name, || run_steered(t, tree, input));
        }),
        classifier: None,
    }
}

/// A steered suite in that form, over testdata/script/. Go: rawSteered.
pub fn raw_steered(name: &'static str, tree: &'static str) -> RawSuite {
    raw_suite(name, tree).raw(Name::new("script"))
}

/// Go: rawEcho.
pub fn raw_echo() -> RawSuite {
    raw_steered("echo", "do")
}

/// Go: rawShout.
pub fn raw_shout() -> RawSuite {
    raw_steered("shout", "shout")
}

/// with_probe in that form. Go: rawProbe.
pub fn raw_probe(mut s: RawSuite) -> RawSuite {
    s.suite.probe = Some(Arc::new(|input: &View| steered_probe(input, "do")));
    s
}

/// A raw suite, its suite changed by `f`.
fn raw_with(s: RawSuite, f: impl FnOnce(Suite<View>) -> Suite<View>) -> RawSuite {
    RawSuite {
        corpus: s.corpus,
        suite: f(s.suite),
    }
}

/// For each registration of the fixtures of steps 3 to 5, the registration
/// that declares the same tests in the form of those steps. Go:
/// rawForms.
pub const RAW_FORMS: &[(&str, &str)] = &[
    ("echo", "raw-echo"),
    ("judged", "raw-judged"),
    ("echo-shout", "raw-echo-shout"),
    ("two-corpora", "raw-two-corpora"),
    ("probe", "raw-probe"),
    ("narrow", "raw-narrow"),
    ("pkg-a", "raw-pkg-a"),
    ("pkg-b", "raw-pkg-b"),
];

/// The raw form of a registration, if it has one.
pub fn raw_form(registration: &str) -> Option<&'static str> {
    RAW_FORMS
        .iter()
        .find(|(r, _)| *r == registration)
        .map(|(_, raw)| *raw)
}

/// Go: rawRegistrations.
///
/// Go's raw-of-type-calls registers scriptType in a second Register call;
/// here the one registration takes it after the suite, as Go's second call
/// does.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("raw-echo", || {
        register![project(), root_package(), raw_echo()]
    }),
    ("raw-judged", || {
        register![
            project(),
            root_package(),
            circular(),
            dangling(),
            malformed(),
            raw_with(raw_echo(), |s| with_judge(
                s,
                vec![circular(), dangling()]
            )),
        ]
    }),
    ("raw-echo-shout", || {
        register![project(), root_package(), raw_echo(), raw_shout()]
    }),
    ("raw-two-corpora", || {
        register![
            project(),
            root_package(),
            raw_echo(),
            raw_shout().suite.raw(Name::new("other")),
        ]
    }),
    ("raw-probe", || {
        register![
            project(),
            root_package(),
            circular(),
            raw_with(raw_probe(raw_echo()), |s| with_judge(s, vec![circular()])),
        ]
    }),
    ("raw-narrow", || {
        register![
            project(),
            root_package(),
            raw_with(raw_echo(), |s| with_outputs(s, narrow_outputs())),
        ]
    }),
    ("raw-pkg-a", || {
        register![project(), root_package(), raw_echo()]
    }),
    // The Rust harness of the fixture langs-apart, in rust/, over the
    // corpus root above it. Go: apart-go, the Go harness, in go/.
    ("apart-rust", || {
        register![project(), root(".."), root_package(), raw_echo()]
    }),
    ("raw-pkg-b", || register![project(), raw_shout()]),
    // A suite over the raw input view beside a corpus type of another
    // directory, and a suite over a corpus type given to the registration
    // bare.
    ("raw-mixed", || {
        register![
            project(),
            root_package(),
            raw_echo(),
            other_type(),
            own![steered::<Other>("shout", "shout")],
        ]
    }),
    ("bare-echo", || {
        register![project(), root_package(), script_type(), super::echo()]
    }),
    ("bare-calc", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            super::converters::calc()
        ]
    }),
    // Refusals. Go's raw-no-corpus names the Corpus "": here the suite over
    // the raw input view is registered as it is, naming none.
    ("raw-no-corpus", || {
        register![project(), raw_suite("echo", "do")]
    }),
    ("raw-bad-corpus", || {
        register![project(), raw_suite("echo", "do").raw(Name::new("Script"))]
    }),
    ("raw-checks", || {
        register![project(), raw_suite("echo", "do").raw(Name::new("checks"))]
    }),
    ("raw-hypercase", || {
        register![
            project(),
            raw_suite("echo", "do").raw(Name::new("hypercase"))
        ]
    }),
    ("raw-of-type", || {
        register![project(), script_type(), raw_echo()]
    }),
    ("raw-of-type-calls", || {
        let mut r = register![project(), raw_echo()];
        r.register([script_type().into()]);
        r
    }),
    ("raw-two-names", || {
        register![project(), raw_echo(), own![raw_echo()]]
    }),
];
