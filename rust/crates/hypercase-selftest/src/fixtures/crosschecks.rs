// Ported from github.com/sdboyer/hypercase/fixtures_crosschecks_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The cross-checks' declarations, over the fixtures `cross-checks` and
//! `cross-checks-shared`.

use hypercase::archive::Name;
use hypercase::{CrossCheck, Registration, Suite, root_package};

use super::outcomes::steered_check;
use super::{Registered, Script, echo, project, script_format, shout, steered};
use crate::{own, register};

fn strings(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// A suite that follows the input's do/ tree, as echo does, so its hypercase of
/// an input commits the files echo's does. Go: again.
pub fn again() -> Suite<Script> {
    steered("again", "do")
}

/// Compares one file of echo's and shout's hypercases, which an input steers
/// apart. Go: sameValues.
pub fn same_values() -> CrossCheck {
    CrossCheck {
        name: Name::new("same-values"),
        description: "echo and shout print the same values.".to_owned(),
        tests: strings(&["echo", "shout"]),
        files: strings(&["values.txt"]),
    }
}

/// Compares every file of echo's and again's hypercases, which are the same on
/// every input. Go: sameFiles.
pub fn same_files() -> CrossCheck {
    CrossCheck {
        name: Name::new("same-files"),
        description: "echo and again commit the same files.".to_owned(),
        tests: strings(&["echo", "again"]),
        files: Vec::new(),
    }
}

/// Registers echo, shout and again, with [`same_files`] and the cross-check
/// given. Go: crossChecked.
fn cross_checked(c: CrossCheck) -> Registration {
    register![
        project(),
        root_package(),
        script_format(),
        own![echo(), shout(), again(), same_files()],
        c
    ]
}

/// The tests a cross-check by pattern pairs. echo-again follows the
/// input's do/ tree, as echo does, and shout-again its shout/ tree, as
/// shout does, so each commits its twin's files; [`shout_again_do`]
/// follows do/, so it differs from shout where echo does. lone-again has
/// no twin. Go: echoAgain, shoutAgain, shoutAgainDo and loneAgain.
pub fn echo_again() -> Suite<Script> {
    steered("echo-again", "do")
}

pub fn shout_again() -> Suite<Script> {
    steered("shout-again", "shout")
}

pub fn shout_again_do() -> Suite<Script> {
    steered("shout-again", "do")
}

pub fn lone_again() -> Suite<Script> {
    steered("lone-again", "do")
}

/// Pairs each test whose name ends in -again with its twin, over one file.
/// Go: twins.
pub fn twins() -> CrossCheck {
    CrossCheck {
        name: Name::new("twins"),
        description: "Each test whose name ends in -again prints its twin's values.".to_owned(),
        tests: strings(&["*-again", "*"]),
        files: strings(&["values.txt"]),
    }
}

/// [`same_values`] after `f` changes it. Go: changed.
fn changed(f: impl FnOnce(&mut CrossCheck)) -> CrossCheck {
    let mut c = same_values();
    f(&mut c);
    c
}

/// The cross-checks' declaration sets, by name. Go:
/// crossCheckRegistrations.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("cross-checks", || cross_checked(same_values())),
    // same-values over every file of echo's and shout's hypercases, whose
    // inputs files differ on every input.
    ("cross-check-every-file", || {
        cross_checked(changed(|c| c.files = Vec::new()))
    }),
    // same-values over a test no package registers.
    ("cross-check-unknown-test", || {
        cross_checked(changed(|c| c.tests = strings(&["echo", "nosuch"])))
    }),
    // same-values over two tests no package registers.
    ("cross-check-no-hypercases", || {
        cross_checked(changed(|c| c.tests = strings(&["nosuch", "nothing"])))
    }),
    // same-values in ., which registers echo, where ./b registers shout.
    ("cross-checks-a", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo()],
            same_values()
        ]
    }),
    ("cross-checks-b", || {
        register![project(), script_format(), own![shout()]]
    }),
    // twins, over echo-again and echo, and shout-again and shout; again
    // is no test *-again matches.
    ("cross-check-patterns", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout(), again(), echo_again(), shout_again()],
            twins()
        ]
    }),
    // twins, where shout-again prints echo's values.
    ("cross-check-patterns-differ", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout(), echo_again(), shout_again_do()],
            twins()
        ]
    }),
    // twins, where lone-again has no twin.
    ("cross-check-pattern-no-partner", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), echo_again(), lone_again()],
            twins()
        ]
    }),
    // A first pattern that matches no test.
    ("cross-check-pattern-no-match", || {
        let c = CrossCheck {
            tests: strings(&["*-twice", "*"]),
            ..twins()
        };
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout()],
            c
        ]
    }),
    // Cross-checks that break a rule.
    ("cross-check-bad-name", || {
        cross_checked(changed(|c| c.name = Name::new("Same")))
    }),
    ("cross-check-one-test", || {
        cross_checked(changed(|c| c.tests = strings(&["echo"])))
    }),
    ("cross-check-bad-test", || {
        cross_checked(changed(|c| c.tests = strings(&["echo", "Shout"])))
    }),
    ("cross-check-bad-pattern", || {
        cross_checked(changed(|c| c.tests = strings(&["ech*", "*"])))
    }),
    ("cross-check-name-and-pattern", || {
        cross_checked(changed(|c| c.tests = strings(&["*-again", "echo"])))
    }),
    ("cross-check-star-first", || {
        cross_checked(changed(|c| c.tests = strings(&["*", "*-again"])))
    }),
    ("cross-check-test-twice", || {
        cross_checked(changed(|c| c.tests = strings(&["echo", "shout", "echo"])))
    }),
    ("cross-check-empty-file", || {
        cross_checked(changed(|c| c.files = strings(&["values.txt", ""])))
    }),
    ("cross-check-file-twice", || {
        cross_checked(changed(|c| {
            c.files = strings(&["values.txt", "values.txt"])
        }))
    }),
    ("cross-check-twice", || cross_checked(same_files())),
    ("cross-check-no-description", || {
        cross_checked(changed(|c| c.description = " ".to_owned()))
    }),
    // A corpus check and a cross-check of one name, in each order.
    ("cross-check-and-check", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout()],
            steered_check("same-values", Vec::new(), None),
            same_values()
        ]
    }),
    ("check-and-cross-check", || {
        register![
            project(),
            root_package(),
            script_format(),
            own![echo(), shout()],
            same_values(),
            steered_check("same-values", Vec::new(), None)
        ]
    }),
];
