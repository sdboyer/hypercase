// Ported from github.com/sdboyer/hypercase/fate_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use jenny::Files;

use super::{FATE_RUNS, FATE_VERBS, fate_words};
use crate::FileConverter;
use crate::archive::Name;
use crate::register::register_test::{Grid, Sheet};
use crate::stages::{Stoppage, UpdateFate};

/// TestFateWords: fate_words words a fate as its kind, and only the run's
/// fate as a run. Each kind's words open with its verb, in the order
/// FATE_VERBS gives them. Go's refusals, of a fate whose fields no one kind
/// gives, have no counterpart: UpdateFate is one kind, and has no value
/// that sets the fields of two.
#[test]
fn test_fate_words() {
    assert_eq!(
        fate_words(&UpdateFate::default()),
        FATE_RUNS,
        "the default fate"
    );
    let l: FileConverter<Sheet, Grid> = FileConverter {
        name: Name::new("l"),
        description: String::new(),
        outputs: Vec::new(),
        product: Vec::new(),
        run: Arc::new(|_, _| Ok(Files::default())),
        product_type: PhantomData,
    };
    let mut l = l.converter();
    l.owned = true;
    let l = Arc::new(l);
    let fates = [
        (
            "a broken stoppage",
            UpdateFate::Stopped(Rc::new(Stoppage {
                broken: true,
                ..Stoppage::at(&l)
            })),
            "broken l",
        ),
        (
            "a stoppage",
            UpdateFate::Stopped(Rc::new(Stoppage {
                failed: "x".to_owned(),
                ..Stoppage::at(&l)
            })),
            "stopped x",
        ),
        ("a skip", UpdateFate::Skipped("x".to_owned()), "skipped x"),
        (
            "a panic",
            UpdateFate::Fault {
                fault: "x".to_owned(),
                panicked: true,
            },
            "panicked x",
        ),
        (
            "a fault",
            UpdateFate::Fault {
                fault: "x".to_owned(),
                panicked: false,
            },
            "fault x",
        ),
        ("a run", UpdateFate::Runs, "runs"),
    ];
    assert_eq!(fates.len(), FATE_VERBS.len(), "a fate of each verb");
    for ((what, f, want), verb) in fates.iter().zip(FATE_VERBS) {
        let got = fate_words(f);
        assert_eq!(got, *want, "{what}");
        assert!(
            got.starts_with(verb),
            "{what} is worded {got:?}, not with {verb}"
        );
        if !matches!(f, UpdateFate::Runs) {
            assert_ne!(got, FATE_RUNS, "{what} is worded as a run");
        }
    }
}
