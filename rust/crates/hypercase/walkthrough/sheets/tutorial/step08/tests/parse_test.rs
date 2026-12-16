// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/step08/parse_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/tutorial/step08/tests/parse_test.rs

use std::marker::PhantomData;
use std::rc::Rc;

use hypercase::archive::{Name, View};
use hypercase::decl::{CorpusType, CorpusView, Inputs, Output, Type};
use hypercase::{FileLift, T};
use jenny::Files;

use crate::looped_test::looped;

// Wrapping the input view in distinct types lets hypercase wire converters
// to tests.
pub struct Sheet(CorpusView);
pub struct Cells(CorpusView);

impl CorpusType for Sheet {
    fn from_view(view: CorpusView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

impl CorpusType for Cells {
    fn from_view(view: CorpusView) -> Cells {
        Cells(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

// doc:begin type
pub fn sheet_type() -> Type<Sheet> {
    Type {
        dir: Name::new("sheet"),
        description: "A spreadsheet as a fixed-width ASCII table in in/sheet/table.txt.".to_owned(),
        perturbations: vec![looped()],
    }
}

// doc:end type

pub fn cells_type() -> Type<Cells> {
    Type {
        dir: Name::new("cells"),
        description: "Parsed spreadsheet cells, one file per cell under cells/.".to_owned(),
        perturbations: Vec::new(),
    }
}

pub fn parse() -> FileLift<Sheet, Cells> {
    let parser =
        jenny::r#for::<Sheet>([]).new("parse", |input: &Sheet| -> Result<Files, jenny::Error> {
            tutorial::files(sheet::parse_table_fs(input.view()))
        });
    FileLift {
        name: Name::new("parse"),
        description: "Parses the ASCII table into one file per non-empty cell.".to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "Why the sheet can't be parsed.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        // Product declares the files this converter passes to downstream
        // tests.
        product: vec![Output {
            pattern: "cells/*".to_owned(),
            description: "One file per non-empty cell.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Rc::new(move |t: &T, input: &Sheet| {
            let files = parser.generate_with(|c| t.calls(c), std::slice::from_ref(input));
            if let Err(err) = &files {
                t.error(format!("can't parse the sheet: {err}"));
            }
            Ok(files?)
        }),
        product_type: PhantomData,
    }
}
