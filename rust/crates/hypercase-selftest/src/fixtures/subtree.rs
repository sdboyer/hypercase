// Ported from github.com/sdboyer/hypercase/subtree_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declaration sets of the tests of where an update writes: one
//! package at three revisions of its code, and the fixture strip's
//! packages with a test, a check or an owner changed, or running their
//! inputs at once.

use hypercase::{Item, Owned, Used, concurrent_inputs, root_package, r#use};

use super::chain::{
    chain, chain_flaws, export_check, export_format, import_morphism, list, louder,
};
use super::morphisms::{evaluate, parse, resolve};
use super::outcomes::hypercases_check;
use super::strip::strip_b;
use super::{Registered, Script, echo, project, script_format, steered};

/// The declaration sets of the tests of where an update writes, by name.
/// Go: subtreeRegistrations.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    // merge-do, merge-alt and merge-other are one package at three
    // revisions of its code: echo follows the input's do/, alt/ or other/
    // tree, so the same input gives each its own outputs.
    ("merge-do", || {
        crate::register![
            project(),
            root_package(),
            script_format(),
            crate::own![echo()]
        ]
    }),
    ("merge-alt", || {
        crate::register![
            project(),
            root_package(),
            script_format(),
            crate::own![steered::<Script>("echo", "alt")],
        ]
    }),
    ("merge-other", || {
        crate::register![
            project(),
            root_package(),
            script_format(),
            crate::own![steered::<Script>("echo", "other")],
        ]
    }),
    // type-only registers the format of testdata/script/, as echo
    // does, and no test over it.
    ("type-only", || {
        crate::register![project(), root_package(), script_format()]
    }),
    // The fixture strip's packages, with a test, a check or an owner
    // changed.
    ("strip-b-nolist", || {
        strip_b(
            export_format(),
            crate::own![evaluate(), louder(), export_check()],
        )
    }),
    ("strip-b-nocheck", || {
        strip_b(export_format(), crate::own![evaluate(), list(), louder()])
    }),
    ("strip-a-list", || {
        chain(
            project(),
            [
                export_format().into(),
                crate::own![
                    import_morphism(),
                    parse(),
                    resolve(),
                    hypercases_check(),
                    list()
                ]
                .into(),
            ],
        )
    }),
    // The fixture strip's packages, each running its inputs at once.
    ("strip-a-concurrent", || {
        chain(
            project(),
            [
                concurrent_inputs().into(),
                export_format().into(),
                crate::own![import_morphism(), parse(), resolve(), hypercases_check()].into(),
            ],
        )
    }),
    ("strip-b-concurrent", || {
        let mut r = hypercase::Registration::new();
        r.register(
            [
                Item::from(project()),
                concurrent_inputs().into(),
                script_format().into(),
                export_format().into(),
                r#use([
                    Used::from(import_morphism()),
                    parse().into(),
                    resolve().into(),
                ])
                .into(),
                hypercase::own([
                    Owned::from(evaluate()),
                    list().into(),
                    louder().into(),
                    export_check().into(),
                ])
                .into(),
            ]
            .into_iter()
            .chain(chain_flaws().into_iter().map(Item::from)),
        );
        r
    }),
];
