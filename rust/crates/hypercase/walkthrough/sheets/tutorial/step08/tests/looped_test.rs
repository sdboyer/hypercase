// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step08/looped_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step08/tests/looped_test.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::{CorpusType, Perturbation};
use jenny::Files;

use crate::circular;
use crate::parse_test::Sheet;

pub fn looped() -> Perturbation<Sheet> {
    Perturbation {
        name: Name::new("looped"),
        description: "The first cell, in cell order, replaced by a reference to itself, so the sheet has a cycle.".to_owned(),
        // Flaws that the perturbation introduces on every generated variant.
        gives: vec![circular()],
        keeps: Vec::new(),
        // Reports whether the perturbation is applicable to this input.
        probe: Some(Arc::new(
            |base: &Sheet| match sheet::loopable_table(base.view()) {
                (_, true) => Ok(()),
                (why, false) => Err(why),
            },
        )),
        // Generates the variant's modified input files.
        jenny: jenny::r#for::<Sheet>([]).new(
            "looped",
            |base: &Sheet| -> Result<Files, jenny::Error> {
                tutorial::files(sheet::loop_table(base.view()))
            },
        ),
    }
}
