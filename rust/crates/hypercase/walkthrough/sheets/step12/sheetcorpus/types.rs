// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus/types.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/sheetcorpus/types.rs

use std::fmt;
use std::marker::PhantomData;
use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{FormatType, FormatView, Flaw, Inputs, Output, Perturbation, Format};
use hypercase::{FileMorphism, Morphism, T};
use jenny::fs::{Fs, Step, base, dir, walk_dir};
use jenny::quote::quote;
use jenny::{Files, Jenny};

use crate::inputs::{cells, field};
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

/// Gives a sheet's every file as a jenny returns them, by its path in the
/// sheet's input view.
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

/// The error of a sheet's jenny as it returns it: a [`jenny::Error`] as it
/// is, and any other error as one of a type of its own, which keeps the
/// error as its source.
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
        outputs: vec![
            Output {
                pattern: "error.txt".to_owned(),
                description: "The cell that is neither a number nor a formula.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
            Output {
                pattern: "parsed.txt".to_owned(),
                description: "Every cell as parsed, one per line, in cell order: a number, or a formula in canonical form.".to_owned(),
                inputs: Some(cells()),
            },
        ],
        run: Arc::new(|t: &T, input: &Sheet| {
            let p = sheet::parse(input.view());
            match &p {
                Err(err) if !t.has(&[malformed()]) => {
                    t.error(format!("can't parse the sheet: {err}"));
                }
                Ok(_) if t.has(&[malformed()]) => t.error("parsed a malformed sheet"),
                _ => {}
            }
            if let Ok(p) = &p {
                t.write_file("parsed.txt", sheet::format_all(p));
            }
            p
        }),
    }
}

pub fn resolve() -> Morphism<sheet::Parsed, sheet::Graph> {
    Morphism {
        name: Name::new("resolve"),
        description: "Orders the cells so that each comes after the cells it refers to.".to_owned(),
        outputs: vec![
            Output {
                pattern: "error.txt".to_owned(),
                description: "The cycle, or the reference to a missing cell.".to_owned(),
                inputs: Some(Inputs::FromPositions),
            },
            Output {
                pattern: "order.txt".to_owned(),
                description: "The cells in the order evaluate computes them, one per line."
                    .to_owned(),
                inputs: Some(cells()),
            },
        ],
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
            if let Ok(g) = &g {
                let mut b = Vec::new();
                for name in g.order() {
                    b.extend_from_slice(name.as_bytes());
                    b.push(b'\n');
                }
                t.write_file("order.txt", b);
            }
            g
        }),
    }
}

// doc:begin import
pub struct Csv(FormatView); // in/csv/<name>.csv

impl FormatType for Csv {
    fn from_view(view: FormatView) -> Csv {
        Csv(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

pub fn csv_format() -> Format<Csv> {
    Format {
        dir: Name::new("csv"),
        description: "A CSV export: one file, in/csv/<name>.csv, with a name holding a character that is neither white space nor a format character; one row of the sheet per record, where a quoted field may hold a newline.".to_owned(),
        perturbations: Vec::new(),
    }
}

pub fn unterminated() -> Flaw {
    Flaw {
        name: Name::new("unterminated"),
        description: "Some quoted field is never closed.".to_owned(),
    }
}

pub fn stray_quote() -> Flaw {
    Flaw {
        name: Name::new("stray-quote"),
        description: "Some unquoted field holds a quote, or some quoted field has text after its closing quote.".to_owned(),
    }
}

pub fn out_of_range() -> Flaw {
    Flaw {
        name: Name::new("out-of-range"),
        description: "Some field that is not empty lies past the sheet's last column, XFD, or its last row, 1048576.".to_owned(),
    }
}

/// The jenny that makes a sheet of a CSV export, from the export's input
/// view: a [`Csv`]'s, as import gives it, or any other file system's. Go:
/// Importer, a jenny of CSV, a type whose values a test can make, where
/// only hypercase makes a [`Csv`].
pub fn importer<F: Fs + 'static>() -> Jenny<'static, F> {
    jenny::r#for::<F>([]).new("import", |input: &F| -> Result<Files, jenny::Error> {
        let mut paths = Vec::new();
        walk_dir(input, ".", &mut |p, d, err| {
            if let Some(err) = err {
                return Err(err);
            }
            if d.is_some_and(|d| !d.is_dir()) {
                paths.push(p.to_owned());
            }
            Ok(Step::Continue)
        })?;
        let mut name = "";
        let mut ok = paths.len() == 1 && dir(&paths[0]) == "csv";
        if ok {
            match base(&paths[0]).strip_suffix(".csv") {
                Some(n) => name = n,
                None => ok = false,
            }
        }
        ok = ok && name.chars().any(|c| !c.is_whitespace() && !is_format(c));
        if !ok {
            return Err(jenny::Error::new(format!(
                "the input holds {}, and a CSV export is one file, csv/<name>.csv, with a name holding a character that is neither white space nor a format character",
                quote_all(&paths)
            )));
        }
        view(sheet::import_csv(input, &paths[0]))
    })
}

pub fn import() -> FileMorphism<Csv, Sheet> {
    let importer = importer::<View>();
    FileMorphism {
        name: Name::new("import"),
        description: "Turns each CSV field into a cell: row 1, field 2 is B1.".to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "The line the importer can't read, and why.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        }],
        product: vec![Output {
            pattern: "sheet/*".to_owned(),
            description: "One file per cell, as a sheet's in/sheet/ holds them.".to_owned(),
            inputs: Some(field()),
        }],
        run: Arc::new(move |t: &T, input: &Csv| {
            let files = importer.generate_with(|c| t.calls(c), std::slice::from_ref(input.view()));
            let bad = || t.has(&[unterminated(), stray_quote(), out_of_range()]);
            match &files {
                Err(err) if err.find::<sheet::Error>().is_none() => {
                    // Only the importer's own error has a code: any other
                    // means the input is no CSV export the importer can
                    // read.
                    t.fatal(format!("can't read the export: {err}"));
                }
                Err(err) if !bad() => t.error(format!("can't import the export: {err}")),
                Ok(_) if bad() => t.error("imported an export the importer can't read"),
                _ => {}
            }
            Ok(files?)
        }),
        product_type: PhantomData,
    }
}

// doc:end import

/// Whether c is a format character, of Unicode's general category Cf, such
/// as a zero-width space. Go: unicode.Cf, which Rust's standard library has
/// no counterpart of. White space is Unicode's White_Space, which
/// [`char::is_whitespace`] says.
fn is_format(c: char) -> bool {
    FORMAT_CHARACTERS.iter().any(|&(lo, hi)| lo <= c && c <= hi)
}

/// The characters of Unicode's general category Cf, by their ranges, first
/// and last, in order: those of Unicode 17.0.0, as Go 1.27.3's unicode.Cf
/// lists them.
#[rustfmt::skip]
pub const FORMAT_CHARACTERS: &[(char, char)] = &[
    ('\u{ad}', '\u{ad}'), ('\u{600}', '\u{605}'), ('\u{61c}', '\u{61c}'), ('\u{6dd}', '\u{6dd}'),
    ('\u{70f}', '\u{70f}'), ('\u{890}', '\u{891}'), ('\u{8e2}', '\u{8e2}'), ('\u{180e}', '\u{180e}'),
    ('\u{200b}', '\u{200f}'), ('\u{202a}', '\u{202e}'), ('\u{2060}', '\u{2064}'), ('\u{2066}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'), ('\u{fff9}', '\u{fffb}'), ('\u{110bd}', '\u{110bd}'), ('\u{110cd}', '\u{110cd}'),
    ('\u{13430}', '\u{1343f}'), ('\u{1bca0}', '\u{1bca3}'), ('\u{1d173}', '\u{1d17a}'), ('\u{e0001}', '\u{e0001}'),
    ('\u{e0020}', '\u{e007f}'),
];

/// The paths, each quoted, in brackets, one space apart. Go: %q of a
/// []string.
pub(crate) fn quote_all(paths: &[String]) -> String {
    let quoted: Vec<String> = paths.iter().map(|p| quote(p)).collect();
    format!("[{}]", quoted.join(" "))
}
