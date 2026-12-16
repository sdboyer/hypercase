// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/sheet.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Evaluates spreadsheets kept as files.
//!
//! A sheet is a directory, sheet/, with one file per cell, named for the
//! cell: A1, B1, … up to column XFD and row 1048576. A cell file holds one
//! line: a number, such as 3 or 2.5, or a formula, such as =B1*2. A formula
//! combines numbers and references to other cells with + - * / and
//! parentheses.
//!
//! [`parse`] reads the cells, [`resolve()`] orders them so that each comes
//! after the cells it refers to, and [`Graph::evaluate`] computes their
//! values. [`eval()`] does all three, and [`calc()`] prints the values as CSV.
//! [`format()`] prints formulas back in canonical form, [`import_csv`] makes a
//! sheet from a CSV file, and [`move_down`] moves a sheet one row down.
//!
//! Functions that read a sheet take a file system holding it at sheet/, and
//! errors name files by their paths in it. They return their errors boxed,
//! as a [`BoxError`]. Every error about a sheet's contents is an [`Error`],
//! with a code from [`CODES`] or [`CSV_CODES`].
//!
//! The crate is a port of the Go package of the same name. Its names are
//! Go's, snake_cased, so Go's Loop is `r#loop`.

mod calc;
mod csv;
mod error;
mod eval;
mod formula;
mod iterative;
mod r#loop;
mod r#move;
mod name;
mod resolve;
mod table;

use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::fs::{Fs, Step, walk_dir};
use jenny::quote::quote_bytes;

pub use calc::calc;
pub use csv::{field_lines, import_csv};
pub use error::{CODES, CSV_CODES, Error, Position, positions};
pub use eval::Values;
pub use iterative::eval_cells_iterative_fs;
pub use r#loop::{r#loop, loopable};
pub use r#move::{movable, move_down};
pub use resolve::{Graph, resolve};
pub use table::{
    eval_cells_fs, eval_table, eval_table_fs, loop_table, loopable_table, parse_table_fs,
};

use error::{CODE_MALFORMED, new_error};
use eval::append_value;
use formula::{Expr, Parser, TokenKind, append_expr, lex, parse_formula, parse_number, refs_of};
use name::{Pos, compare_names, parse_name};

/// An error a function here returns: an [`Error`] about the sheet's
/// contents, or the error of the file system it read or the writer it
/// wrote to. Go: error.
pub type BoxError = Box<dyn std::error::Error + Send + Sync>;

/// A sheet whose cells have each been parsed.
#[derive(Clone, Debug)]
pub struct Parsed {
    /// In cell order.
    cells: Vec<Rc<Cell>>,
}

#[derive(Debug)]
struct Cell {
    pos: Pos,
    name: String,
    path: String,
    /// None when the cell holds a number.
    formula: Option<Expr>,
    /// The number, when formula is None.
    value: f64,
    refs: Vec<String>,
}

impl Cell {
    fn at(&self) -> Vec<Position> {
        vec![Position {
            cell: self.name.clone(),
            path: self.path.clone(),
            line: 1,
        }]
    }
}

impl Parsed {
    /// The names of the cells that hold a formula, in cell order.
    pub fn formulas(&self) -> Vec<String> {
        self.cells
            .iter()
            .filter(|c| c.formula.is_some())
            .map(|c| c.name.clone())
            .collect()
    }

    /// For every cell, by its name, the cells its formula refers to, each
    /// once, in the order they first appear: none for a number. Go returns
    /// a map; this one is ordered by name.
    pub fn refs(&self) -> BTreeMap<String, Vec<String>> {
        self.cells
            .iter()
            .map(|c| (c.name.clone(), c.refs.clone()))
            .collect()
    }
}

/// Prints each formula cell and its formula in canonical form, one per
/// line, in cell order: A1 =B1 * 2.
pub fn format(p: &Parsed) -> Vec<u8> {
    let mut b = Vec::new();
    for c in &p.cells {
        let Some(formula) = &c.formula else {
            continue;
        };
        b.extend_from_slice(c.name.as_bytes());
        b.extend_from_slice(b" =");
        append_expr(&mut b, formula);
        b.push(b'\n');
    }
    b
}

/// Prints every cell, one per line, in cell order: a formula cell as
/// [`format`] prints it, and a number cell as its number in canonical form:
/// A2 4.
pub fn format_all(p: &Parsed) -> Vec<u8> {
    let mut b = Vec::new();
    for c in &p.cells {
        b.extend_from_slice(c.name.as_bytes());
        b.push(b' ');
        match &c.formula {
            None => append_value(&mut b, c.value),
            Some(formula) => {
                b.push(b'=');
                append_expr(&mut b, formula);
            }
        }
        b.push(b'\n');
    }
    b
}

/// Reads and parses every cell of the sheet in fsys. A file system with no
/// sheet/ holds an empty sheet. It reads everything under sheet/ before it
/// parses a cell, so an error reading a file or a directory comes before any
/// cell's problem. Then it fails with S101 on the first problem it meets,
/// taking the cells in cell order, then whatever under sheet/ is not named
/// for a cell, by name.
pub fn parse(fsys: &dyn Fs) -> Result<Parsed, BoxError> {
    let files = read_cells(fsys)?;
    parse_files(&files)
}

/// Evaluates the sheet whose cells are given by name, each with what its
/// file holds. Errors name each cell's file as `sheet/<name>`.
///
/// Go takes a map; a name given here more than once holds what it is given
/// last.
pub fn eval_cells<K: AsRef<str>, V: AsRef<str>>(
    cells: impl IntoIterator<Item = (K, V)>,
) -> Result<Values, BoxError> {
    let cells: BTreeMap<String, String> = cells
        .into_iter()
        .map(|(name, data)| (name.as_ref().to_owned(), data.as_ref().to_owned()))
        .collect();
    let mut files: Vec<CellFile> = cells
        .into_iter()
        .map(|(name, data)| CellFile {
            path: format!("sheet/{name}"),
            name,
            data: data.into_bytes(),
            ..CellFile::default()
        })
        .collect();
    sort_files(&mut files);
    let p = parse_files(&files)?;
    eval_parsed(&p)
}

/// Parses, resolves and evaluates the sheet in fsys.
pub fn eval(fsys: &dyn Fs) -> Result<Values, BoxError> {
    let p = parse(fsys)?;
    eval_parsed(&p)
}

fn eval_parsed(p: &Parsed) -> Result<Values, BoxError> {
    let g = resolve(p)?;
    Ok(g.evaluate())
}

/// Reports whether some cell of the sheet in fsys holds a formula, without
/// parsing the sheet. A sheet it can't read counts as having one, so that
/// whatever reads the sheet next reports the error.
pub fn has_formula(fsys: &dyn Fs) -> bool {
    let entries = match fsys.read_dir("sheet") {
        Err(err) if err.is_not_exist() => return false,
        Err(_) => return true,
        Ok(entries) => entries,
    };
    for e in &entries {
        let Ok(data) = fsys.read_file(&format!("sheet/{}", e.name())) else {
            return true;
        };
        let (line, _) = cut_line(&data);
        if trim_left(line, b" \t").starts_with(b"=") {
            return true;
        }
    }
    false
}

#[derive(Debug, Default)]
struct CellFile {
    name: String,
    path: String,
    data: Vec<u8>,
    dir: bool,
    /// A directory's files, by path, in fs.WalkDir's order: each directory's
    /// entries sorted by name, with a subdirectory's files where its name
    /// falls, so sheet/A1/a/b comes before sheet/A1/a-b.
    files: Vec<String>,
}

/// Reads every entry under sheet/, in cell order.
fn read_cells(fsys: &dyn Fs) -> Result<Vec<CellFile>, BoxError> {
    let entries = match fsys.read_dir("sheet") {
        Err(err) if err.is_not_exist() => return Ok(Vec::new()),
        Err(err) => return Err(err.into()),
        Ok(entries) => entries,
    };
    let mut files = Vec::with_capacity(entries.len());
    for e in &entries {
        let mut f = CellFile {
            name: e.name().to_owned(),
            path: format!("sheet/{}", e.name()),
            dir: e.is_dir(),
            ..CellFile::default()
        };
        if f.dir {
            let mut paths = Vec::new();
            walk_dir(fsys, &f.path, &mut |p, d, err| {
                if let Some(err) = err {
                    return Err(err);
                }
                if !d.expect("an entry with no error").is_dir() {
                    paths.push(p.to_owned());
                }
                Ok(Step::Continue)
            })?;
            f.files = paths;
        } else {
            f.data = fsys.read_file(&f.path)?;
        }
        files.push(f);
    }
    sort_files(&mut files);
    Ok(files)
}

/// Sorts files in cell order. Their names differ, and [`compare_names`]
/// orders distinct names strictly, so the order is total.
fn sort_files(files: &mut [CellFile]) {
    files.sort_by(|a, b| compare_names(&a.name, &b.name));
}

/// Reports a file that can't be a cell: one whose name is not a cell name,
/// or a directory.
fn check_file(f: &CellFile) -> Result<Pos, BoxError> {
    let Some(p) = parse_name(f.name.as_bytes()) else {
        return Err(new_error(
            CODE_MALFORMED,
            f.whole(""),
            format!("{}: not a cell name", f.name),
        ));
    };
    if f.dir {
        return Err(new_error(
            CODE_MALFORMED,
            f.whole(&f.name),
            format!("{}: a directory, not a cell", f.name),
        ));
    }
    Ok(p)
}

impl CellFile {
    /// The positions of an error about the file as a whole, for the named
    /// cell, or "": the file, or, since a position is a file's, each file of
    /// a directory.
    fn whole(&self, cell: &str) -> Vec<Position> {
        if !self.dir {
            return vec![Position {
                cell: cell.to_owned(),
                path: self.path.clone(),
                line: 0,
            }];
        }
        self.files
            .iter()
            .map(|p| Position {
                cell: cell.to_owned(),
                path: p.clone(),
                line: 0,
            })
            .collect()
    }
}

fn parse_files(files: &[CellFile]) -> Result<Parsed, BoxError> {
    let cells = files
        .iter()
        .map(|f| parse_cell(f).map(Rc::new))
        .collect::<Result<_, _>>()?;
    Ok(Parsed { cells })
}

fn parse_cell(f: &CellFile) -> Result<Cell, BoxError> {
    let p = check_file(f)?;
    let mut c = Cell {
        pos: p,
        name: f.name.clone(),
        path: f.path.clone(),
        formula: None,
        value: 0.0,
        refs: Vec::new(),
    };
    let (line, rest) = cut_line(&f.data);
    if !rest.is_empty() {
        return Err(new_error(
            CODE_MALFORMED,
            vec![Position {
                cell: c.name.clone(),
                path: c.path.clone(),
                line: 2,
            }],
            format!("{}: more than one line", c.name),
        ));
    }
    let text = trim(line, b" \t");
    if let Some(src) = text.strip_prefix(b"=") {
        let e = parse_formula(src)
            .map_err(|err| new_error(CODE_MALFORMED, c.at(), format!("{}: {err}", c.name)))?;
        c.refs = refs_of(&e);
        c.formula = Some(e);
        return Ok(c);
    }
    let toks = lex(text);
    let not_a_number = || {
        format!(
            "{}: not a number or a formula: {}",
            c.name,
            quote_bytes(text)
        )
    };
    let bad = if f.data.is_empty() {
        // An empty file has no line to point at.
        let at = vec![Position {
            cell: c.name.clone(),
            path: c.path.clone(),
            line: 0,
        }];
        return Err(new_error(CODE_MALFORMED, at, not_a_number()));
    } else if toks.is_empty() || toks[0].kind == TokenKind::Word || toks[0].kind == TokenKind::Ref {
        return Err(new_error(CODE_MALFORMED, c.at(), not_a_number()));
    } else if toks[0].kind != TokenKind::Number {
        Parser { toks, i: 0 }.unexpected()
    } else if toks.len() > 1 {
        Parser { toks, i: 1 }.unexpected()
    } else {
        match parse_number(toks[0].text) {
            Ok(v) => {
                c.value = v;
                return Ok(c);
            }
            Err(bad) => bad,
        }
    };
    Err(new_error(
        CODE_MALFORMED,
        c.at(),
        format!("{}: {bad}", c.name),
    ))
}

/// Splits data around its first newline. Go: bytes.Cut(data, "\n"), of
/// which the callers here take the parts before and after.
fn cut_line(data: &[u8]) -> (&[u8], &[u8]) {
    match data.iter().position(|&c| c == b'\n') {
        Some(nl) => (&data[..nl], &data[nl + 1..]),
        None => (data, &[]),
    }
}

/// Go: strings.TrimLeft, with a cutset of ASCII bytes.
fn trim_left<'a>(s: &'a [u8], cutset: &[u8]) -> &'a [u8] {
    let start = s
        .iter()
        .position(|c| !cutset.contains(c))
        .unwrap_or(s.len());
    &s[start..]
}

/// Go: strings.Trim, with a cutset of ASCII bytes.
fn trim<'a>(s: &'a [u8], cutset: &[u8]) -> &'a [u8] {
    let s = trim_left(s, cutset);
    let end = s
        .iter()
        .rposition(|c| !cutset.contains(c))
        .map_or(0, |i| i + 1);
    &s[..end]
}
