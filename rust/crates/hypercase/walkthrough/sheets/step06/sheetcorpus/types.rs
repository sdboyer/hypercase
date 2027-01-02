// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step06/sheetcorpus/types.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step06/sheetcorpus/types.rs

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{FormatType, FormatView, Inputs, Output, Format};
use hypercase::{Morphism, T};

use crate::project::{circular, dangling, malformed};

// doc:begin types
pub struct Sheet(FormatView); // in/sheet/A1, in/sheet/B1, …

impl FormatType for Sheet {
    fn from_view(view: FormatView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

pub fn sheet_format() -> Format<Sheet> {
    Format {
        dir: Name::new("sheet"), // testdata/sheet/*.txtar
        description:
            "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula."
                .to_owned(),
        perturbations: Vec::new(),
    }
}

pub fn parse() -> Morphism<Sheet, sheet::Parsed> {
    Morphism {
        name: Name::new("parse"),
        description: "Parses every cell.".to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "The cell that is neither a number nor a formula.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        }],
        run: Arc::new(|t: &T, input: &Sheet| {
            let p = sheet::parse(input.view());
            match &p {
                Err(err) if !t.has(&[malformed()]) => {
                    t.error(format!("can't parse the sheet: {err}"));
                }
                Ok(_) if t.has(&[malformed()]) => t.error("parsed a malformed sheet"),
                _ => {}
            }
            p
        }),
    }
}

pub fn resolve() -> Morphism<sheet::Parsed, sheet::Graph> {
    Morphism {
        name: Name::new("resolve"),
        description: "Orders the cells so that each comes after the cells it refers to.".to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "The cycle, or the reference to a missing cell.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        }],
        run: Arc::new(|t: &T, p: &sheet::Parsed| {
            let g = sheet::resolve(p);
            match &g {
                Err(err) if !t.has(&[circular(), dangling()]) => {
                    t.error(format!("can't resolve the sheet: {err}"));
                }
                Ok(_) if t.has(&[circular(), dangling()]) => {
                    t.error("resolved a circular or dangling sheet");
                }
                _ => {}
            }
            g
        }),
    }
}

// doc:end types
