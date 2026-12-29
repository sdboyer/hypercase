// Ported from github.com/sdboyer/hypercase/inputs_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::marker::PhantomData;
use std::sync::Arc;

use jenny::Files;

use super::{Statement, stated};
use crate::archive::{Name, View};
use crate::FileConverter;
use crate::decl::{Inputs, Output, Range};
use crate::register::register_test::{Grid, Sheet};

/// TestStated: what an Inputs states is told by its value alone, never by
/// comparing functions: none states nothing, a function a map, and each
/// constant itself. Go's nil InputsFunc, which states nothing, and its
/// values of the constants' kind that are neither, as arithmetic on them
/// makes, have no counterpart: decl::Inputs has no such value.
#[test]
fn test_stated() {
    let cases: [(&str, Option<Inputs>, Statement); 4] = [
        ("none", None, Statement::None),
        (
            "an InputsFunc",
            Some(Inputs::Func(Arc::new(|_: &View, _: &str| Ok(Vec::new())))),
            Statement::Func,
        ),
        ("AllInputs", Some(Inputs::All), Statement::All),
        (
            "FromPositions",
            Some(Inputs::FromPositions),
            Statement::Positions,
        ),
    ];
    for (name, i, want) in cases {
        assert_eq!(stated(i.as_ref()), want, "{name}");
    }
}

fn output(pattern: &str, description: &str, inputs: Option<Inputs>) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs,
    }
}

/// TestConverterInputsRoundTrip: a file converter's output and product
/// declarations reach the framework through its registered form, and each
/// keeps its Inputs: a function that the framework calls as the converter
/// declared it, AllInputs, FromPositions, and none.
#[test]
fn test_converter_inputs_round_trip() {
    let mapped = Inputs::Func(Arc::new(|_: &View, p: &str| {
        Ok(vec![Range {
            path: format!("src/{p}"),
            start: 1,
            end: 2,
        }])
    }));
    let l: FileConverter<Sheet, Grid> = FileConverter {
        name: Name::new("l"),
        description: String::new(),
        outputs: vec![
            output("error.txt", "Why.", Some(Inputs::FromPositions)),
            output("stderr.txt", "Noise.", Some(Inputs::All)),
            output("*.txt", "Neither.", None),
        ],
        product: vec![
            output("t/*", "Mapped.", Some(mapped)),
            output("u/*", "Whole.", Some(Inputs::All)),
            output("v/*", "Neither.", None),
        ],
        run: Arc::new(|_, _| Ok(Files::default())),
        product_type: PhantomData,
    };
    for owned in [true, false] {
        // Go: l.converter(owned), of the FileConverter value, which it
        // copies.
        let mut got = FileConverter::<Sheet, Grid> {
            name: l.name.clone(),
            description: l.description.clone(),
            outputs: l.outputs.clone(),
            product: l.product.clone(),
            run: l.run.clone(),
            product_type: PhantomData,
        }
        .converter();
        got.owned = owned;
        let check = |what: &str, got: &[Output], want: &[Output]| {
            assert_eq!(
                got.len(),
                want.len(),
                "owned {owned}: {what}: the number of declarations"
            );
            for (i, (g, w)) in got.iter().zip(want).enumerate() {
                assert_eq!(
                    (
                        g.pattern.as_str(),
                        g.description.as_str(),
                        stated(g.inputs.as_ref())
                    ),
                    (
                        w.pattern.as_str(),
                        w.description.as_str(),
                        stated(w.inputs.as_ref())
                    ),
                    "owned {owned}: {what} {i}"
                );
            }
        };
        check("output", &got.outputs, &l.outputs);
        check("product file", &got.product, &l.product);
        let Some(Inputs::Func(f)) = &got.product[0].inputs else {
            panic!("owned {owned}: the mapped product file's Inputs is no function");
        };
        let rs = f(&View::default(), "t/a").expect("the mapped product file's ranges");
        assert_eq!(
            rs,
            [Range {
                path: "src/t/a".to_owned(),
                start: 1,
                end: 2
            }],
            "owned {owned}"
        );
    }
}
