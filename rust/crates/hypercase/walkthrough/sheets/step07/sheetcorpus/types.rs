// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step07/sheetcorpus/types.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step07/sheetcorpus/types.rs

use std::fmt;
use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{FormatType, FormatView, Inputs, Output, Perturbation, Format};
use hypercase::{Morphism, T};
use jenny::Files;
use jenny::fs::{Fs, Step, walk_dir};

use crate::project::{circular, dangling, malformed};

pub struct Sheet(FormatView); // in/sheet/A1, in/sheet/B1, …

impl FormatType for Sheet {
    fn from_view(view: FormatView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

// doc:begin perturbations
pub fn looped() -> Perturbation<Sheet> {
    Perturbation {
        name: Name::new("looped"),
        description: "The first cell in cell order, row by row then column by column, replaced by a reference to itself, so the sheet has a cycle.".to_owned(),
        gives: vec![circular()],
        keeps: Vec::new(),
        probe: Some(Arc::new(|base: &Sheet| match sheet::loopable(base.view()) {
            (_, true) => Ok(()),
            (why, false) => Err(why),
        })),
        jenny: jenny::r#for::<Sheet>([]).new(
            "looped",
            |base: &Sheet| -> Result<Files, jenny::Error> { view(sheet::r#loop(base.view())) },
        ),
    }
}

pub fn renamed() -> Perturbation<Sheet> {
    Perturbation {
        name: Name::new("renamed"),
        description: "Every cell moved one row down, A1 to A2, with every reference rewritten to the moved cell.".to_owned(),
        gives: Vec::new(),
        keeps: vec![circular(), dangling()],
        probe: Some(Arc::new(|base: &Sheet| match sheet::movable(base.view()) {
            (_, true) => Ok(()),
            (why, false) => Err(why),
        })),
        jenny: jenny::r#for::<Sheet>([]).new(
            "renamed",
            |base: &Sheet| -> Result<Files, jenny::Error> { view(sheet::move_down(base.view())) },
        ),
    }
}

pub fn sheet_format() -> Format<Sheet> {
    Format {
        dir: Name::new("sheet"),
        description:
            "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula."
                .to_owned(),
        perturbations: vec![looped(), renamed()],
    }
}

/// Gives a sheet's every file as a perturbation's jenny returns them, by its
/// path in the sheet's input view.
fn view(fsys: Result<Box<dyn Fs>, sheet::BoxError>) -> Result<Files, jenny::Error> {
    let fsys = fsys.map_err(jenny_error)?;
    let mut files = Files::default();
    walk_dir(&*fsys, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if d.is_some_and(|d| d.is_dir()) {
            return Ok(Step::Continue);
        }
        let data = fsys.read_file(p)?;
        files.push(jenny::new_file(p, data, &[]).into());
        Ok(Step::Continue)
    })?;
    Ok(files)
}

// doc:end perturbations

/// The error of a sheet's perturbation as its jenny returns it: a
/// [`jenny::Error`] as it is, and any other error as one of a type of its
/// own, which keeps the error as its source.
fn jenny_error(err: sheet::BoxError) -> jenny::Error {
    match err.downcast::<jenny::Error>() {
        Ok(err) => *err,
        Err(err) => jenny::Error::typed(SheetError(err)),
    }
}

/// An error of the sheet package that isn't a [`jenny::Error`]. Its text is
/// the error's, and its source is the error itself, so that
/// [`jenny::Error::find`] finds a [`sheet::Error`] in it.
#[derive(Debug)]
struct SheetError(sheet::BoxError);

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl std::error::Error for SheetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.0)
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
