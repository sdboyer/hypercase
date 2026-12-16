// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/sheet_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;
use std::io::{self, Write};

use jenny::fs::{
    DirEntry, FileInfo, FileMode, Fs, Invalid, MapFs, NotExist, PathError, Step, valid_path,
    walk_dir,
};
use jenny::quote::{quote, quote_bytes};
use sheet::{BoxError, Position, Values};

/// Renders an error as its code, its message and its positions, or as
/// "plain: <message>" when it is not a [`sheet::Error`]. Every error a test
/// describes is about the file system it names, fsys, and describe fails the
/// test on a position that names no lines of it. A project maps a position
/// to a range of a hypercase cell's input view, which the framework refuses
/// unless it names a file the view holds, never a directory or a missing
/// path, as a whole, line 0, or at a line the file has.
fn describe(fsys: &dyn Fs, err: Option<&BoxError>) -> String {
    let Some(err) = err else {
        return "<nil>".to_owned();
    };
    let Some(e) = sheet_error(&**err) else {
        return format!("plain: {err}");
    };
    let mut s = format!("{} {e}", e.code);
    for p in &e.positions {
        let why = outside(fsys, p);
        assert!(
            why.is_empty(),
            "{} has the position {}:{}, which {why}",
            quote(&err.to_string()),
            p.path,
            p.line
        );
        s += &format!(" @{} {}:{}", p.cell, p.path, p.line);
    }
    s
}

/// The first [`sheet::Error`] among err and the errors it wraps, which
/// `source` gives. Go: errors.As.
fn sheet_error<'a>(err: &'a (dyn Error + 'static)) -> Option<&'a sheet::Error> {
    let mut at = Some(err);
    while let Some(e) = at {
        if let Some(e) = e.downcast_ref() {
            return Some(e);
        }
        at = e.source();
    }
    None
}

/// Says how a position names no lines of fsys, or "" when it names some.
fn outside(fsys: &dyn Fs, p: &Position) -> String {
    if !valid_path(&p.path) {
        return "is no valid path".to_owned();
    }
    match fsys.stat(&p.path) {
        Err(_) => return "names no file".to_owned(),
        Ok(info) if info.is_dir() => return "names a directory".to_owned(),
        Ok(_) => {}
    }
    let data = match fsys.read_file(&p.path) {
        Ok(data) => data,
        Err(err) => return format!("names a file that can't be read: {err}"),
    };
    let mut n = data.iter().filter(|&&c| c == b'\n').count();
    if data.last().is_some_and(|&c| c != b'\n') {
        n += 1;
    }
    // Go checks for a line before the first as well, which a usize can't be.
    if p.line > n {
        return format!("is past the file's last line, {n}");
    }
    String::new()
}

/// A sheet's cells, by name, each with what its file holds. Go: the
/// map[string]string of a test's row.
type Cells = Vec<(String, String)>;

fn cells(pairs: &[(&str, &str)]) -> Cells {
    pairs
        .iter()
        .map(|&(name, data)| (name.to_owned(), data.to_owned()))
        .collect()
}

/// Lays cells out as a sheet's files. Go: sheetFS.
fn sheet_fs(cells: &[(String, String)]) -> MapFs {
    cells
        .iter()
        .map(|(name, data)| (format!("sheet/{name}"), data.as_bytes().to_vec()))
        .collect()
}

/// A file system of files, by path, each with what it holds. Go: an
/// fstest.MapFS literal, whose files have only Data.
fn map_fs(files: &[(&str, &str)]) -> MapFs {
    files
        .iter()
        .map(|&(path, data)| (path.to_owned(), data.as_bytes().to_vec()))
        .collect()
}

/// Go: sheet.EvalCells of a row's map.
fn eval_cells(cells: &Cells) -> Result<Values, BoxError> {
    sheet::eval_cells(cells.iter().map(|(name, data)| (name, data)))
}

/// A row of a table whose want is one string, made from its name and its
/// cells.
struct Row {
    name: &'static str,
    cells: Cells,
    want: String,
}

fn row(name: &'static str, pairs: &[(&str, &str)], want: &str) -> Row {
    Row {
        name,
        cells: cells(pairs),
        want: want.to_owned(),
    }
}

/// The largest float64, written out. Go: bigNumber.
fn big_number() -> String {
    format!("17976931348623157{}", "0".repeat(292))
}

/// Go: TestEval.
#[test]
fn test_eval() {
    let big = big_number();
    let tests = [
        row("empty", &[], ""),
        row("number", &[("A1", "3\n")], "A1 3\n"),
        row("no newline", &[("A1", "3")], "A1 3\n"),
        row("fraction", &[("A1", "2.50")], "A1 2.5\n"),
        row("leading zeros", &[("A1", "007")], "A1 7\n"),
        row(
            "spaces around",
            &[("A1", " \t3 \t"), ("B1", "  = A1 * 2 ")],
            "A1 3\nB1 6\n",
        ),
        row("twice", &[("A1", "=B1*2"), ("B1", "3")], "A1 6\nB1 3\n"),
        row(
            "prices",
            &[("A1", "4"), ("B1", "6"), ("C1", "=A1+B1")],
            "A1 4\nB1 6\nC1 10\n",
        ),
        row("precedence", &[("A1", "=2+3*4")], "A1 14\n"),
        row("parentheses", &[("A1", "=(2+3)*4")], "A1 20\n"),
        row(
            "left to right",
            &[("A1", "=10-4-3"), ("B1", "=24/4/2")],
            "A1 3\nB1 3\n",
        ),
        row("negative result", &[("A1", "=1-4")], "A1 -3\n"),
        row("negative zero", &[("A1", "=(0-1)*0")], "A1 0\n"),
        row(
            "inexact",
            &[("A1", "=0.1+0.2"), ("B1", "=1/3")],
            "A1 0.30000000000000004\nB1 0.3333333333333333\n",
        ),
        row(
            "large",
            &[("A1", "1000000000000000000000")],
            "A1 1000000000000000000000\n",
        ),
        row(
            "underflow rounds to zero",
            &[("A1", &format!("0.{}1", "0".repeat(400)))],
            "A1 0\n",
        ),
        row(
            "chain",
            &[("A1", "=B1+1"), ("B1", "=C1+1"), ("C1", "1")],
            "A1 3\nB1 2\nC1 1\n",
        ),
        row(
            "repeated reference",
            &[("A1", "=B1*B1"), ("B1", "3")],
            "A1 9\nB1 3\n",
        ),
        row(
            "cell order",
            &[
                ("B2", "1"),
                ("A10", "2"),
                ("A2", "3"),
                ("AA1", "4"),
                ("B1", "5"),
                ("A1", "6"),
            ],
            "A1 6\nB1 5\nAA1 4\nA2 3\nB2 1\nA10 2\n",
        ),
        row(
            "divide by zero",
            &[("A1", "1"), ("B1", "0"), ("C1", "=A1/B1")],
            "A1 1\nB1 0\nC1 #DIV/0!\n",
        ),
        row("zero over zero", &[("A1", "=0/0")], "A1 #DIV/0!\n"),
        row(
            "division by zero passes through",
            &[("A1", "=1/0"), ("B1", "=A1*0+1")],
            "A1 #DIV/0!\nB1 #DIV/0!\n",
        ),
        row("overflow", &[("A1", &format!("={big}*10"))], "A1 #NUM!\n"),
        row(
            "overflow passes through",
            &[("A1", &format!("={big}*10")), ("B1", "=A1-A1")],
            "A1 #NUM!\nB1 #NUM!\n",
        ),
        row(
            "left fault wins",
            &[
                ("A1", "=1/0"),
                ("B1", &format!("={big}*10")),
                ("C1", "=A1+B1"),
                ("D1", "=B1+A1"),
            ],
            "A1 #DIV/0!\nB1 #NUM!\nC1 #DIV/0!\nD1 #NUM!\n",
        ),
        row(
            "last cell",
            &[("XFD1048576", "1"), ("A1", "=XFD1048576+1")],
            "A1 2\nXFD1048576 1\n",
        ),
    ];
    for tt in &tests {
        let name = tt.name;
        let got = eval_cells(&tt.cells).unwrap_or_else(|err| panic!("{name}: EvalCells: {err}"));
        let s = String::from_utf8(got.format()).expect("UTF-8");
        assert_eq!(s, tt.want, "{name}: EvalCells");
        let got =
            sheet::eval(&sheet_fs(&tt.cells)).unwrap_or_else(|err| panic!("{name}: Eval: {err}"));
        let s = String::from_utf8(got.format()).expect("UTF-8");
        assert_eq!(s, tt.want, "{name}: Eval");
    }
}

/// Go: TestParseErrors.
#[test]
fn test_parse_errors() {
    let out_of_range = format!("1{}", "0".repeat(309));
    let tests = [
        row(
            "word",
            &[("A1", "4"), ("D1", "total\n")],
            r#"S101 D1: not a number or a formula: "total" @D1 sheet/D1:1"#,
        ),
        row(
            "empty file",
            &[("A1", "")],
            r#"S101 A1: not a number or a formula: "" @A1 sheet/A1:0"#,
        ),
        row(
            "blank line",
            &[("A1", " \n")],
            r#"S101 A1: not a number or a formula: "" @A1 sheet/A1:1"#,
        ),
        row(
            "reference without =",
            &[("A1", "B1")],
            r#"S101 A1: not a number or a formula: "B1" @A1 sheet/A1:1"#,
        ),
        row(
            "number then word",
            &[("A1", "3x")],
            r#"S101 A1: not a number or a formula: "3x" @A1 sheet/A1:1"#,
        ),
        row(
            "carriage return",
            &[("A1", "3\r\n")],
            r#"S101 A1: not a number or a formula: "3\r" @A1 sheet/A1:1"#,
        ),
        row(
            "negative number",
            &[("A1", "-3")],
            r#"S101 A1: unexpected "-" @A1 sheet/A1:1"#,
        ),
        row(
            "two numbers",
            &[("A1", "3 4")],
            r#"S101 A1: unexpected "4" @A1 sheet/A1:1"#,
        ),
        row(
            "two lines",
            &[("A1", "3\n4\n")],
            "S101 A1: more than one line @A1 sheet/A1:2",
        ),
        row(
            "trailing blank line",
            &[("A1", "3\n\n")],
            "S101 A1: more than one line @A1 sheet/A1:2",
        ),
        row(
            "number out of range",
            &[("A1", &out_of_range)],
            &format!(r#"S101 A1: number out of range: "{out_of_range}" @A1 sheet/A1:1"#),
        ),
        row(
            "leading dot",
            &[("A1", ".5")],
            r#"S101 A1: not a number or a formula: ".5" @A1 sheet/A1:1"#,
        ),
        row(
            "empty formula",
            &[("A1", "=")],
            "S101 A1: unexpected end of formula @A1 sheet/A1:1",
        ),
        row(
            "formula ends early",
            &[("A1", "=B1*")],
            "S101 A1: unexpected end of formula @A1 sheet/A1:1",
        ),
        row(
            "unclosed parenthesis",
            &[("A1", "=(B1")],
            "S101 A1: unexpected end of formula @A1 sheet/A1:1",
        ),
        row(
            "extra parenthesis",
            &[("A1", "=B1)")],
            r#"S101 A1: unexpected ")" @A1 sheet/A1:1"#,
        ),
        row(
            "unary minus",
            &[("A1", "=-B1")],
            r#"S101 A1: unexpected "-" @A1 sheet/A1:1"#,
        ),
        row(
            "two operands",
            &[("A1", "=B1 C1")],
            r#"S101 A1: unexpected "C1" @A1 sheet/A1:1"#,
        ),
        row(
            "word in formula",
            &[("A1", "=total")],
            r#"S101 A1: unexpected "total" @A1 sheet/A1:1"#,
        ),
        row(
            "lower-case reference",
            &[("A1", "=b1")],
            r#"S101 A1: unexpected "b1" @A1 sheet/A1:1"#,
        ),
        row(
            "reference past the last column",
            &[("A1", "=XFE1")],
            r#"S101 A1: unexpected "XFE1" @A1 sheet/A1:1"#,
        ),
        row(
            "reference past the last row",
            &[("A1", "=A1048577")],
            r#"S101 A1: unexpected "A1048577" @A1 sheet/A1:1"#,
        ),
        row(
            "number out of range in formula",
            &[("A1", &format!("={out_of_range}"))],
            &format!(r#"S101 A1: number out of range: "{out_of_range}" @A1 sheet/A1:1"#),
        ),
        row(
            "first in cell order",
            &[("B2", "x"), ("A10", "y"), ("C1", "z")],
            r#"S101 C1: not a number or a formula: "z" @C1 sheet/C1:1"#,
        ),
        row(
            "cells before other names",
            &[("A2", "x"), ("a1", "1")],
            r#"S101 A2: not a number or a formula: "x" @A2 sheet/A2:1"#,
        ),
        row(
            "lower-case name",
            &[("a1", "1")],
            "S101 a1: not a cell name @ sheet/a1:0",
        ),
        row(
            "leading zero in name",
            &[("A01", "1")],
            "S101 A01: not a cell name @ sheet/A01:0",
        ),
        row(
            "row zero",
            &[("A0", "1")],
            "S101 A0: not a cell name @ sheet/A0:0",
        ),
        row(
            "no row",
            &[("A", "1")],
            "S101 A: not a cell name @ sheet/A:0",
        ),
        row(
            "no column",
            &[("1", "1")],
            "S101 1: not a cell name @ sheet/1:0",
        ),
        row(
            "four letters",
            &[("AAAA1", "1")],
            "S101 AAAA1: not a cell name @ sheet/AAAA1:0",
        ),
        row(
            "past the last column",
            &[("XFE1", "1")],
            "S101 XFE1: not a cell name @ sheet/XFE1:0",
        ),
        row(
            "past the last row",
            &[("A1048577", "1")],
            "S101 A1048577: not a cell name @ sheet/A1048577:0",
        ),
    ];
    for tt in &tests {
        let fsys = sheet_fs(&tt.cells);
        let got = describe(&fsys, sheet::parse(&fsys).err().as_ref());
        assert_eq!(got, tt.want, "{}: Parse", tt.name);
        let got = describe(&fsys, eval_cells(&tt.cells).err().as_ref());
        assert_eq!(got, tt.want, "{}: EvalCells", tt.name);
    }
}

/// A file system holding the one directory sheet/A1, which is empty. Go:
/// fstest.MapFS{"sheet/A1": {Mode: fs.ModeDir}}, which jenny's MapFs, whose
/// files have only data, can't hold; this answers as Go's MapFS answers for
/// it. Its directory sheet/ is made up, as MapFS makes up a parent
/// directory, and sheet/A1 has the mode the map gives it.
struct EmptyCellDir;

impl EmptyCellDir {
    fn info(name: &str) -> Option<FileInfo> {
        match name {
            "." | "sheet" => Some(FileInfo::new(name, 0, FileMode::DIR | FileMode(0o555))),
            "sheet/A1" => Some(FileInfo::new("A1", 0, FileMode::DIR)),
            _ => None,
        }
    }

    fn not_exist(name: &str) -> jenny::Error {
        PathError::new("open", name, NotExist).into()
    }
}

impl Fs for EmptyCellDir {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        match EmptyCellDir::info(name) {
            Some(_) => Err(PathError::new("read", name, Invalid).into()),
            None => Err(EmptyCellDir::not_exist(name)),
        }
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        let child = match name {
            "." => "sheet",
            "sheet" => "sheet/A1",
            "sheet/A1" => return Ok(Vec::new()),
            _ => return Err(EmptyCellDir::not_exist(name)),
        };
        let info = EmptyCellDir::info(child).expect("a directory of the file system");
        Ok(vec![DirEntry::from(info)])
    }

    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        EmptyCellDir::info(name).ok_or_else(|| EmptyCellDir::not_exist(name))
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// Go: TestParseFS.
#[test]
fn test_parse_fs() {
    // Each wants describe, or the formulas when Parse succeeds.
    let tests: Vec<(&str, Box<dyn Fs>, &str)> = vec![
        ("no sheet", Box::new(map_fs(&[("other/A1", "1")])), ""),
        (
            "other trees ignored",
            Box::new(map_fs(&[("sheet/A1", "=1"), ("csv/x.csv", "")])),
            "A1",
        ),
        (
            "directory",
            Box::new(map_fs(&[("sheet/A1/x", "1")])),
            "S101 A1: a directory, not a cell @A1 sheet/A1/x:0",
        ),
        (
            "directory of files and directories",
            Box::new(map_fs(&[
                ("sheet/A1/y/z", ""),
                ("sheet/A1/x", ""),
                ("sheet/A1/w/v", ""),
            ])),
            "S101 A1: a directory, not a cell @A1 sheet/A1/w/v:0 @A1 sheet/A1/x:0 @A1 sheet/A1/y/z:0",
        ),
        (
            "empty directory",
            Box::new(EmptyCellDir),
            "S101 A1: a directory, not a cell",
        ),
        (
            "directory not named for a cell",
            Box::new(map_fs(&[("sheet/notes/x", "")])),
            "S101 notes: not a cell name @ sheet/notes/x:0",
        ),
        (
            "sheet is a file",
            Box::new(map_fs(&[("sheet", "1")])),
            "plain: readdir sheet: not implemented",
        ),
    ];
    for (name, fsys, want) in &tests {
        let got = match sheet::parse(fsys.as_ref()) {
            Ok(p) => p.formulas().join(" "),
            Err(err) => describe(fsys.as_ref(), Some(&err)),
        };
        assert_eq!(got, *want, "{name}");
    }
}

/// Go: TestRefs. Refs gives every cell, a number's with no references, and
/// each formula's references once, in the order they first appear, a
/// missing cell's included.
#[test]
fn test_refs() {
    let p = sheet::parse(&map_fs(&[
        ("sheet/A1", "=B1*B1+C1"),
        ("sheet/B1", "2"),
        ("sheet/C1", "=D1-A1"),
    ]))
    .unwrap_or_else(|err| panic!("{err}"));
    let want: BTreeMap<String, Vec<String>> = [
        ("A1", vec!["B1", "C1"]),
        ("B1", vec![]),
        ("C1", vec!["D1", "A1"]),
    ]
    .into_iter()
    .map(|(name, refs)| {
        (
            name.to_owned(),
            refs.into_iter().map(str::to_owned).collect(),
        )
    })
    .collect();
    assert_eq!(p.refs(), want);
}

/// Go: TestResolve.
#[test]
fn test_resolve() {
    // Each wants describe, or the order when Resolve succeeds.
    let tests = [
        row(
            "numbers keep cell order",
            &[("B1", "1"), ("A1", "2"), ("A2", "3")],
            "A1 B1 A2",
        ),
        row(
            "after what it refers to",
            &[("A1", "=B1*2"), ("B1", "3")],
            "B1 A1",
        ),
        row(
            "chain",
            &[("A1", "=B1"), ("B1", "=C1"), ("C1", "1")],
            "C1 B1 A1",
        ),
        row(
            "references in formula order",
            &[("A1", "=C1+B1"), ("B1", "1"), ("C1", "2")],
            "C1 B1 A1",
        ),
        row(
            "shared",
            &[("A1", "=C1"), ("B1", "=C1"), ("C1", "1")],
            "C1 A1 B1",
        ),
        row(
            "loop",
            &[("A1", "=B1"), ("B1", "=A1")],
            "S201 A1 -> B1 -> A1: cycle @A1 sheet/A1:1 @B1 sheet/B1:1",
        ),
        row(
            "self",
            &[("A1", "=A1")],
            "S201 A1 -> A1: cycle @A1 sheet/A1:1",
        ),
        row(
            "cycle past a cell",
            &[("A1", "=B1"), ("B1", "=C1"), ("C1", "=B1*2")],
            "S201 B1 -> C1 -> B1: cycle @B1 sheet/B1:1 @C1 sheet/C1:1",
        ),
        row(
            "cycle starts at its first cell",
            &[("A1", "=C1"), ("C1", "=B1"), ("B1", "=C1")],
            "S201 B1 -> C1 -> B1: cycle @B1 sheet/B1:1 @C1 sheet/C1:1",
        ),
        row(
            "cycle in row order",
            &[("B1", "=A2"), ("A2", "=B1")],
            "S201 B1 -> A2 -> B1: cycle @B1 sheet/B1:1 @A2 sheet/A2:1",
        ),
        row(
            "dangling",
            &[("A1", "=B1*2")],
            "S202 A1: B1 doesn't exist @A1 sheet/A1:1",
        ),
        row(
            "first dangling in cell order",
            &[("B1", "=D1"), ("A2", "=C1")],
            "S202 B1: D1 doesn't exist @B1 sheet/B1:1",
        ),
        row(
            "first dangling in formula order",
            &[("A1", "=D1+C1")],
            "S202 A1: D1 doesn't exist @A1 sheet/A1:1",
        ),
        row(
            "dangling before cycle",
            &[("A1", "=A1"), ("B1", "=C1")],
            "S202 B1: C1 doesn't exist @B1 sheet/B1:1",
        ),
    ];
    for tt in &tests {
        let name = tt.name;
        let fsys = sheet_fs(&tt.cells);
        let p = sheet::parse(&fsys).unwrap_or_else(|err| panic!("{name}: {err}"));
        let got = match sheet::resolve(&p) {
            Ok(g) => g.order().join(" "),
            Err(err) => describe(&fsys, Some(&err)),
        };
        assert_eq!(got, tt.want, "{name}");
        if let Err(err) = eval_cells(&tt.cells) {
            assert_eq!(describe(&fsys, Some(&err)), tt.want, "{name}: EvalCells");
        }
    }
}

/// Go: TestFormat.
#[test]
fn test_format() {
    let tests = [
        ("=B1*2", "=B1 * 2"),
        ("=A1+B1", "=A1 + B1"),
        ("=  A1   +B1 ", "=A1 + B1"),
        ("=2.50+007", "=2.5 + 7"),
        ("=1000000000000000000000", "=1000000000000000000000"),
        ("=((A1))", "=A1"),
        ("=(A1+B1)*C1", "=(A1 + B1) * C1"),
        ("=A1+(B1*C1)", "=A1 + B1 * C1"),
        ("=(A1-B1)-C1", "=A1 - B1 - C1"),
        ("=A1-(B1-C1)", "=A1 - (B1 - C1)"),
        ("=A1-(B1+C1)", "=A1 - (B1 + C1)"),
        ("=A1+(B1+C1)", "=A1 + (B1 + C1)"),
        ("=A1/(B1*C1)", "=A1 / (B1 * C1)"),
        ("=(A1/B1)*C1", "=A1 / B1 * C1"),
        ("=A1*(B1/C1)", "=A1 * (B1 / C1)"),
        ("=(A1*B1)+(C1/D1)", "=A1 * B1 + C1 / D1"),
    ];
    for (formula, canonical) in tests {
        let fsys = sheet_fs(&cells(&[("A2", formula), ("B2", "1")]));
        let p = sheet::parse(&fsys).unwrap_or_else(|err| panic!("{formula}: {err}"));
        let want = format!("A2 {canonical}\n");
        let got = String::from_utf8(sheet::format(&p)).expect("UTF-8");
        assert_eq!(got, want, "{formula}");
        // The canonical form parses to itself.
        let fsys = sheet_fs(&cells(&[("A2", canonical)]));
        let again = sheet::parse(&fsys).unwrap_or_else(|err| panic!("{formula}: {err}"));
        let got = String::from_utf8(sheet::format(&again)).expect("UTF-8");
        assert_eq!(got, want, "{formula}: formatted again");
    }
}

/// Go: TestFormatCells.
#[test]
fn test_format_cells() {
    let fsys = sheet_fs(&cells(&[
        ("B2", "=A1"),
        ("A1", "3"),
        ("C1", "=A1/2"),
        ("A2", "4"),
    ]));
    let p = sheet::parse(&fsys).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        String::from_utf8(sheet::format(&p)).expect("UTF-8"),
        "C1 =A1 / 2\nB2 =A1\n",
        "Format"
    );
    assert_eq!(p.formulas().join(" "), "C1 B2", "Formulas");
    assert_eq!(
        String::from_utf8(sheet::format_all(&p)).expect("UTF-8"),
        "A1 3\nC1 =A1 / 2\nA2 4\nB2 =A1\n",
        "FormatAll"
    );
    let p = sheet::parse(&sheet_fs(&cells(&[("A1", "3")]))).unwrap_or_else(|err| panic!("{err}"));
    let got = sheet::format(&p);
    assert!(
        got.is_empty(),
        "Format of a sheet with no formulas: got {}",
        quote_bytes(&got)
    );
    let got = p.formulas();
    assert!(
        got.is_empty(),
        "Formulas of a sheet with no formulas: got {got:?}"
    );
    // A number prints in canonical form, as a formula's numbers do.
    let p = sheet::parse(&sheet_fs(&cells(&[("A1", "007.50"), ("B1", "2.000")])))
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        String::from_utf8(sheet::format_all(&p)).expect("UTF-8"),
        "A1 7.5\nB1 2\n",
        "FormatAll of numbers"
    );
}

/// Go: TestValuesFormat.
#[test]
fn test_values_format() {
    let v = Values::from([
        ("B1", 2.0),
        ("A1", 1.0),
        ("not a cell", 4.0),
        ("a1", 3.0),
        ("A2", 5.0),
    ]);
    let want = "A1 1\nB1 2\nA2 5\na1 3\nnot a cell 4\n";
    assert_eq!(String::from_utf8(v.format()).expect("UTF-8"), want);
}

/// A number is written in its shortest decimal form, and of two such
/// decimals equally close to it, in the one whose last digit is even:
/// 1125899906842624.25 is as close to …624.2 as to …624.3. Each want is
/// what Go's sheet package writes.
#[test]
fn test_format_number_ties() {
    let tests = [
        ("=1125899906842624.25", "=1125899906842624.2"),
        ("=1125899906842624.75", "=1125899906842624.8"),
        // …0006 reads back as the same number, but …0007 is closer to it.
        ("=1.0000000000000007", "=1.0000000000000007"),
        ("=0.1+2161636471855163.25", "=0.1 + 2161636471855163.2"),
    ];
    for (formula, canonical) in tests {
        let fsys = sheet_fs(&cells(&[("A1", formula)]));
        let p = sheet::parse(&fsys).unwrap_or_else(|err| panic!("{formula}: {err}"));
        let got = String::from_utf8(sheet::format(&p)).expect("UTF-8");
        assert_eq!(got, format!("A1 {canonical}\n"), "{formula}");
    }
    let v = eval_cells(&cells(&[
        ("A1", "1125899906842624"),
        ("B1", "=A1+0.25"),
        ("C1", "=A1+0.75"),
        ("D1", "=0-B1"),
        ("E1", "=1.0000000000000007"),
    ]))
    .unwrap_or_else(|err| panic!("{err}"));
    let want = "A1 1125899906842624\nB1 1125899906842624.2\nC1 1125899906842624.8\nD1 -1125899906842624.2\nE1 1.0000000000000007\n";
    assert_eq!(String::from_utf8(v.format()).expect("UTF-8"), want);
}

/// Go: TestCalc.
#[test]
fn test_calc() {
    struct Case {
        name: &'static str,
        cells: Cells,
        stdout: &'static str,
        stderr: &'static str,
        /// describe
        err: &'static str,
    }
    let case = |name, pairs: &[(&str, &str)], stdout, stderr, err| Case {
        name,
        cells: cells(pairs),
        stdout,
        stderr,
        err,
    };
    let big = big_number();
    let tests = [
        case("empty", &[], "", "", "<nil>"),
        case(
            "twice",
            &[("A1", "=B1*2"), ("B1", "3")],
            "6,3\n",
            "",
            "<nil>",
        ),
        case(
            "prices",
            &[("A1", "4"), ("B1", "6"), ("C1", "=A1+B1")],
            "4,6,10\n",
            "",
            "<nil>",
        ),
        case(
            "gaps",
            &[("A1", "1"), ("C2", "=A1+1")],
            "1,,\n,,2\n",
            "",
            "<nil>",
        ),
        case("starts past A1", &[("B2", "1")], ",\n,1\n", "", "<nil>"),
        case(
            "divides by zero",
            &[
                ("A1", "1"),
                ("B1", "0"),
                ("C1", "=A1/B1"),
                ("A2", "=C1+1"),
                ("B2", "=1/0+1/0"),
            ],
            "1,0,#DIV/0!\n#DIV/0!,#DIV/0!,\n",
            "C1: divides by zero\nB2: divides by zero\n",
            "<nil>",
        ),
        case(
            "overflow",
            &[("A1", &format!("={big}*2"))],
            "#NUM!\n",
            "",
            "<nil>",
        ),
        case(
            "fault before a division",
            &[("A1", &format!("={big}*10")), ("B1", "=A1+1/0")],
            "#NUM!,#NUM!\n",
            "",
            "<nil>",
        ),
        case(
            "fault divided by zero",
            &[("A1", &format!("={big}*10")), ("B1", "=A1/0")],
            "#NUM!,#NUM!\n",
            "",
            "<nil>",
        ),
        case(
            "division before a fault",
            &[("A1", &format!("={big}*10")), ("B1", "=1/0+A1")],
            "#NUM!,#DIV/0!\n",
            "B1: divides by zero\n",
            "<nil>",
        ),
        case(
            "malformed",
            &[("A1", "4"), ("D1", "total")],
            "",
            "",
            r#"S101 D1: not a number or a formula: "total" @D1 sheet/D1:1"#,
        ),
        case(
            "cycle",
            &[("A1", "=B1*2"), ("B1", "=A1")],
            "",
            "",
            "S201 A1 -> B1 -> A1: cycle @A1 sheet/A1:1 @B1 sheet/B1:1",
        ),
        case(
            "dangling",
            &[("A1", "=B1*2")],
            "",
            "",
            "S202 A1: B1 doesn't exist @A1 sheet/A1:1",
        ),
    ];
    for tt in &tests {
        let name = tt.name;
        let fsys = sheet_fs(&tt.cells);
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let err = sheet::calc(&fsys, &mut stdout, &mut stderr).err();
        assert_eq!(describe(&fsys, err.as_ref()), tt.err, "{name}: error");
        assert_eq!(
            String::from_utf8(stdout).expect("UTF-8"),
            tt.stdout,
            "{name}: stdout"
        );
        assert_eq!(
            String::from_utf8(stderr).expect("UTF-8"),
            tt.stderr,
            "{name}: stderr"
        );
    }
}

/// Go: failWriter.
struct FailWriter;

impl Write for FailWriter {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("disk full"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Go: TestCalcWriteErrors.
#[test]
fn test_calc_write_errors() {
    let cells = sheet_fs(&cells(&[("A1", "=1/0")]));
    let err = sheet::calc(&cells, &mut FailWriter, &mut Vec::new()).err();
    assert_eq!(describe(&cells, err.as_ref()), "plain: disk full", "stdout");
    let err = sheet::calc(&cells, &mut Vec::new(), &mut FailWriter).err();
    assert_eq!(describe(&cells, err.as_ref()), "plain: disk full", "stderr");
}

/// Lists the files of a sheet in fsys, one per line: the cell's name, a
/// space, and the file's contents quoted. Go: cellsOf.
fn cells_of(fsys: &dyn Fs) -> String {
    let mut b = String::new();
    let r = walk_dir(fsys, ".", &mut |path, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if d.expect("an entry with no error").is_dir() {
            return Ok(Step::Continue);
        }
        let data = fsys.read_file(path)?;
        b += &format!("{path} {}\n", quote_bytes(&data));
        Ok(Step::Continue)
    });
    if let Err(err) = r {
        panic!("{err}");
    }
    b
}

/// Go: TestImportCSV.
#[test]
fn test_import_csv() {
    // Each wants cells_of, or describe.
    let tests: Vec<(&str, String, &str)> = vec![
        ("empty", String::new(), ""),
        (
            "prices",
            "4,6,=A1+B1\n".into(),
            "sheet/A1 \"4\\n\"\nsheet/B1 \"6\\n\"\nsheet/C1 \"=A1+B1\\n\"\n",
        ),
        (
            "no final newline",
            "4,6".into(),
            "sheet/A1 \"4\\n\"\nsheet/B1 \"6\\n\"\n",
        ),
        (
            "rows",
            "1\n2,3\n".into(),
            "sheet/A1 \"1\\n\"\nsheet/A2 \"2\\n\"\nsheet/B2 \"3\\n\"\n",
        ),
        (
            "crlf",
            "1,2\r\n3\r\n".into(),
            "sheet/A1 \"1\\n\"\nsheet/A2 \"3\\n\"\nsheet/B1 \"2\\n\"\n",
        ),
        (
            "lone carriage return",
            "1\r2\n".into(),
            "sheet/A1 \"1\\r2\\n\"\n",
        ),
        (
            "empty fields",
            ",2,,4,\n".into(),
            "sheet/B1 \"2\\n\"\nsheet/D1 \"4\\n\"\n",
        ),
        (
            "empty line is an empty row",
            "1\n\n3\n".into(),
            "sheet/A1 \"1\\n\"\nsheet/A3 \"3\\n\"\n",
        ),
        (
            "spaces kept",
            " 4 ,x\n".into(),
            "sheet/A1 \" 4 \\n\"\nsheet/B1 \"x\\n\"\n",
        ),
        (
            "quoted",
            "\"4\",\"a,b\",\"\"\n".into(),
            "sheet/A1 \"4\\n\"\nsheet/B1 \"a,b\\n\"\n",
        ),
        (
            "doubled quote",
            "\"say \"\"hi\"\"\"\n".into(),
            "sheet/A1 \"say \\\"hi\\\"\\n\"\n",
        ),
        (
            "newline in quotes",
            "\"1\n2\",3\n4\n".into(),
            "sheet/A1 \"1\\n2\\n\"\nsheet/A2 \"4\\n\"\nsheet/B1 \"3\\n\"\n",
        ),
        (
            "quoted then crlf",
            "\"1\"\r\n2".into(),
            "sheet/A1 \"1\\n\"\nsheet/A2 \"2\\n\"\n",
        ),
        (
            "last column",
            format!("{}1\n", ",".repeat(16383)),
            "sheet/XFD1 \"1\\n\"\n",
        ),
        (
            "empty past the last column",
            format!("{}\n", ",".repeat(16384)),
            "",
        ),
        (
            "last row",
            format!("{}1\n", "\n".repeat(1048575)),
            "sheet/A1048576 \"1\\n\"\n",
        ),
        ("empty rows past the last", "\n".repeat(1048580), ""),
        (
            "open quote",
            "4,\"six,=A1+B1\n".into(),
            "C101 line 1: quote never closes @ csv/in.csv:1",
        ),
        (
            "open quote on a later line",
            "1\n2,\"x\n\ny\n".into(),
            "C101 line 2: quote never closes @ csv/in.csv:2",
        ),
        (
            "quote in an unquoted field",
            "1\n2,ab\"c\n".into(),
            "C102 line 2: quote inside an unquoted field @ csv/in.csv:2",
        ),
        (
            "text after a closing quote",
            "\"a\nb\"c,1\n".into(),
            "C102 line 2: text after a closing quote @ csv/in.csv:2",
        ),
        (
            "carriage return after a closing quote",
            "\"a\"\r".into(),
            "C102 line 1: text after a closing quote @ csv/in.csv:1",
        ),
        (
            "past the last column",
            format!("{}1\n", ",".repeat(16384)),
            "C103 line 1: past the last column, XFD @ csv/in.csv:1",
        ),
        (
            "past the last row",
            format!("{}1\n", "\n".repeat(1048576)),
            "C103 line 1048577: past the last row, 1048576 @ csv/in.csv:1048577",
        ),
        (
            "row counts records, not lines",
            format!("\"a\nb\"\n{}1\n", "\n".repeat(1048575)),
            "C103 line 1048578: past the last row, 1048576 @ csv/in.csv:1048578",
        ),
    ];
    for (name, csv, want) in &tests {
        let input = map_fs(&[("csv/in.csv", csv)]);
        let got = match sheet::import_csv(&input, "csv/in.csv") {
            Ok(cells) => cells_of(cells.as_ref()),
            Err(err) => describe(&input, Some(&err)),
        };
        assert_eq!(got, *want, "{name}");
    }
}

/// Go: TestImportCSVEvaluates.
#[test]
fn test_import_csv_evaluates() {
    let input = map_fs(&[("csv/prices.csv", "4,6,=A1+B1\n")]);
    let cells = sheet::import_csv(&input, "csv/prices.csv").unwrap_or_else(|err| panic!("{err}"));
    let mut stdout = Vec::new();
    if let Err(err) = sheet::calc(cells.as_ref(), &mut stdout, &mut Vec::new()) {
        panic!("{err}");
    }
    assert_eq!(String::from_utf8(stdout).expect("UTF-8"), "4,6,10\n");
}

/// Go: TestImportCSVMissing.
#[test]
fn test_import_csv_missing() {
    let Err(err) = sheet::import_csv(&MapFs::default(), "csv/none.csv") else {
        panic!("got a sheet, want a not-exist error");
    };
    assert!(
        err.downcast_ref::<jenny::Error>()
            .is_some_and(|e| e.is_not_exist()),
        "got {err}, want a not-exist error"
    );
    let positions = sheet::positions(&*err);
    assert!(
        positions.is_none(),
        "a read error has positions: {positions:?}"
    );
}

/// Go: TestFieldLines.
#[test]
fn test_field_lines() {
    // Each wants first-last, or describe.
    let tests = [
        ("one line", "4,6,=A1+B1\n", "C1", "1-1"),
        ("a later record", "1\n2,3\n", "B2", "2-2"),
        ("crlf", "1,2\r\n3\r\n", "A2", "2-2"),
        ("newline in quotes", "\"1\n2\",3\n4\n", "A1", "1-2"),
        ("after a newline in quotes", "\"1\n2\",3\n4\n", "B1", "2-2"),
        (
            "the record after a newline in quotes",
            "\"1\n2\",3\n4\n",
            "A2",
            "3-3",
        ),
        (
            "closing quote alone on its line",
            "\"a\n\",1\n",
            "A1",
            "1-2",
        ),
        (
            "empty field",
            ",2\n",
            "A1",
            "plain: csv/in.csv has no field for the cell A1",
        ),
        (
            "no such field",
            "1\n",
            "B1",
            "plain: csv/in.csv has no field for the cell B1",
        ),
        (
            "open quote",
            "4,\"six\n",
            "A1",
            "C101 line 1: quote never closes @ csv/in.csv:1",
        ),
    ];
    for (name, csv, cell, want) in tests {
        let input = map_fs(&[("csv/in.csv", csv)]);
        let got = match sheet::field_lines(&input, "csv/in.csv", cell) {
            Ok((first, last)) => format!("{first}-{last}"),
            Err(err) => describe(&input, Some(&err)),
        };
        assert_eq!(got, want, "{name}");
    }
}

/// Lays every pair of records of two fields each, drawn from fields that
/// are empty, plain, quoted, and quoted around newlines, with either record
/// end, and checks each cell's lines against where its field was laid: its
/// first line is one past the newlines before it, and its last is that plus
/// the newlines it holds. A cell [`sheet::import_csv`] makes no file for has
/// none. Go: TestFieldLinesGrid.
#[test]
fn test_field_lines_grid() {
    let fields = [
        "",
        "\"\"",
        "4",
        "=A1",
        "\"a,b\"",
        "\"1\n2\"",
        "\"\n\n\"",
        "\"say \"\"hi\"\"\"",
    ];
    for eol in ["\n", "\r\n"] {
        for n in 0..fields.len().pow(4) {
            let mut grid = [[""; 2]; 2];
            let mut k = n;
            for i in 0..4 {
                grid[i / 2][i % 2] = fields[k % fields.len()];
                k /= fields.len();
            }
            let mut csv = String::new();
            let mut want = BTreeMap::new();
            for (row, rec) in grid.iter().enumerate() {
                for (col, f) in rec.iter().enumerate() {
                    if col > 0 {
                        csv.push(',');
                    }
                    let first = 1 + csv.matches('\n').count();
                    if !f.is_empty() && *f != "\"\"" {
                        let cell = format!("{}{}", char::from(b'A' + col as u8), row + 1);
                        want.insert(cell, format!("{first}-{}", first + f.matches('\n').count()));
                    }
                    csv.push_str(f);
                }
                csv.push_str(eol);
            }
            let input = map_fs(&[("csv/in.csv", &csv)]);
            let quoted = quote(&csv);
            let cells = sheet::import_csv(&input, "csv/in.csv")
                .unwrap_or_else(|err| panic!("{quoted}: {err}"));
            for cell in ["A1", "B1", "A2", "B2"] {
                let got = match sheet::field_lines(&input, "csv/in.csv", cell) {
                    Ok((first, last)) => format!("{first}-{last}"),
                    Err(_) => "none".to_owned(),
                };
                let w = want.get(cell).map_or("none", String::as_str);
                assert_eq!(got, w, "{quoted}, {cell}");
                let made = cells.stat(&format!("sheet/{cell}")).is_ok();
                assert_eq!(
                    made,
                    want.contains_key(cell),
                    "{quoted}, {cell}: ImportCSV makes a file"
                );
            }
        }
    }
}

/// Go: TestMoveDown.
#[test]
fn test_move_down() {
    // Each wants cells_of, or describe.
    let tests = [
        row("empty", &[], "plain: the sheet has no cells"),
        row(
            "twice",
            &[("A1", "=B1*2\n"), ("B1", "3\n")],
            "sheet/A2 \"=B2*2\\n\"\nsheet/B2 \"3\\n\"\n",
        ),
        row(
            "spacing kept",
            &[("A1", "  = B1 *(C9+ XFD7) \n")],
            "sheet/A2 \"  = B2 *(C10+ XFD8) \\n\"\n",
        ),
        row(
            "not a reference",
            &[("A1", "=b1+B1x+B1")],
            "sheet/A2 \"=b1+B1x+B2\"\n",
        ),
        row(
            "value cell unchanged",
            &[("A1", "B1\n")],
            "sheet/A2 \"B1\\n\"\n",
        ),
        row(
            "malformed kept",
            &[("A1", "=B1 +\n"), ("D1", "total\n")],
            "sheet/A2 \"=B2 +\\n\"\nsheet/D2 \"total\\n\"\n",
        ),
        row(
            "later lines kept",
            &[("A1", "=B1\n=B1\n")],
            "sheet/A2 \"=B2\\n=B1\\n\"\n",
        ),
        row("cycle kept", &[("A1", "=A1")], "sheet/A2 \"=A2\"\n"),
        row("dangling kept", &[("A1", "=Z9")], "sheet/A2 \"=Z10\"\n"),
        row(
            "cell on the last row",
            &[("A1048576", "1")],
            "plain: A1048576 is on the last row, so it can't move down",
        ),
        row(
            "reference to the last row",
            &[("A1", "=B1048576")],
            "plain: A1: B1048576 is on the last row, so it can't move down",
        ),
        row(
            "not a cell",
            &[("notes", "1")],
            "S101 notes: not a cell name @ sheet/notes:0",
        ),
        row(
            "not a cell, and a cell on the last row",
            &[("A1048576", "1"), ("notes", "1")],
            "S101 notes: not a cell name @ sheet/notes:0",
        ),
    ];
    for tt in &tests {
        let fsys = sheet_fs(&tt.cells);
        let got = match sheet::move_down(&fsys) {
            Ok(moved) => cells_of(moved.as_ref()),
            Err(err) => describe(&fsys, Some(&err)),
        };
        assert_eq!(got, tt.want, "{}", tt.name);
    }
}

/// A row of a table of a perturbation's probe: the probe's reason to decline,
/// or "" when it lets the sheet through, and whether the perturbation fails on
/// a sheet the probe lets through.
struct ProbeRow {
    name: &'static str,
    fsys: MapFs,
    why: &'static str,
    broken: bool,
}

fn probe_row(name: &'static str, fsys: MapFs, why: &'static str, broken: bool) -> ProbeRow {
    ProbeRow {
        name,
        fsys,
        why,
        broken,
    }
}

/// Checks that a probe declines exactly the sheets its perturbation can't
/// apply to, with the perturbation's reason, and leaves what's wrong with a
/// sheet for the perturbation to report: the shared body of Go's TestMovable
/// and TestLoopable.
fn check_probe<T>(
    tests: &[ProbeRow],
    probe: fn(&dyn Fs) -> (String, bool),
    perturbation: fn(&dyn Fs) -> Result<T, BoxError>,
) {
    for tt in tests {
        let name = tt.name;
        let (why, ok) = probe(&tt.fsys);
        assert!(
            why == tt.why && ok == tt.why.is_empty(),
            "{name}: got {why:?}, {ok}; want {:?}, {}",
            tt.why,
            tt.why.is_empty()
        );
        let err = perturbation(&tt.fsys).err();
        describe(&tt.fsys, err.as_ref()); // for its check of the positions
        if !ok {
            assert!(
                err.as_ref().is_some_and(|err| err.to_string() == why),
                "{name}: the probe declined with {why:?}, and the perturbation gave {:?}",
                err.map(|err| err.to_string())
            );
        } else {
            assert_eq!(
                err.is_some(),
                tt.broken,
                "{name}: the perturbation gave {:?}, on a sheet the probe let through",
                err.map(|err| err.to_string())
            );
        }
    }
}

/// Movable declines exactly the sheets MoveDown can't move, with MoveDown's
/// reason, and leaves what's wrong with a sheet for MoveDown to report. Go:
/// TestMovable.
#[test]
fn test_movable() {
    let tests = [
        probe_row(
            "twice",
            sheet_fs(&cells(&[("A1", "=B1*2"), ("B1", "3")])),
            "",
            false,
        ),
        probe_row("empty", sheet_fs(&[]), "the sheet has no cells", false),
        probe_row(
            "no sheet",
            MapFs::default(),
            "the sheet has no cells",
            false,
        ),
        probe_row(
            "cell on the last row",
            sheet_fs(&cells(&[("A1", "1"), ("B1048576", "2")])),
            "B1048576 is on the last row, so it can't move down",
            false,
        ),
        probe_row(
            "reference to the last row",
            sheet_fs(&cells(&[("A1", "=B1048576")])),
            "A1: B1048576 is on the last row, so it can't move down",
            false,
        ),
        probe_row(
            "not a cell",
            sheet_fs(&cells(&[("A1", "1"), ("notes", "1")])),
            "",
            true,
        ),
        probe_row(
            "not a cell, and a cell on the last row",
            sheet_fs(&cells(&[("A1048576", "1"), ("notes", "1")])),
            "",
            true,
        ),
        probe_row(
            "not a cell, and a reference to the last row",
            sheet_fs(&cells(&[("A1", "=B1048576"), ("notes", "1")])),
            "",
            true,
        ),
        probe_row("a directory", map_fs(&[("sheet/A1/x", "")]), "", true),
        probe_row("sheet is a file", map_fs(&[("sheet", "")]), "", true),
    ];
    check_probe(&tests, sheet::movable, sheet::move_down);
}

/// Moving a sheet down moves its values with it. Go: TestMoveDownEvaluates.
#[test]
fn test_move_down_evaluates() {
    let fsys = sheet_fs(&cells(&[("A1", "=B1*2"), ("B1", "3"), ("C1", "=A1+B1")]));
    let moved = sheet::move_down(&fsys).unwrap_or_else(|err| panic!("{err}"));
    let v = sheet::eval(moved.as_ref()).unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(
        String::from_utf8(v.format()).expect("UTF-8"),
        "A2 6\nB2 3\nC2 9\n"
    );
}

/// Go: TestLoop.
#[test]
fn test_loop() {
    // Each wants cells_of, or describe.
    let tests = [
        row(
            "twice",
            &[("A1", "=B1*2\n"), ("B1", "3\n")],
            "sheet/A1 \"=A1\\n\"\nsheet/B1 \"3\\n\"\n",
        ),
        row(
            "first by row, then column",
            &[("A2", "1"), ("B1", "2"), ("C1", "3")],
            "sheet/A2 \"1\"\nsheet/B1 \"=B1\\n\"\nsheet/C1 \"3\"\n",
        ),
        row(
            "malformed others kept",
            &[("A1", "4"), ("D1", "total")],
            "sheet/A1 \"=A1\\n\"\nsheet/D1 \"total\"\n",
        ),
        row(
            "already a cycle elsewhere",
            &[("A1", "=B1"), ("B1", "=A1")],
            "sheet/A1 \"=A1\\n\"\nsheet/B1 \"=A1\"\n",
        ),
        row("empty", &[], "plain: the sheet has no cells"),
        row(
            "already refers to itself",
            &[("A1", "=A1\n"), ("B1", "1")],
            "plain: A1 already refers to itself",
        ),
        row(
            "refers to itself, spelled otherwise",
            &[("A1", " = (A1) ")],
            "plain: A1 already refers to itself",
        ),
        row(
            "refers to itself, no newline",
            &[("A1", "=A1")],
            "plain: A1 already refers to itself",
        ),
        row(
            "refers to itself and more",
            &[("A1", "=A1+1")],
            "sheet/A1 \"=A1\\n\"\n",
        ),
        row(
            "malformed first cell",
            &[("A1", "=A1 +")],
            "sheet/A1 \"=A1\\n\"\n",
        ),
        row(
            "not a cell",
            &[("A1", "1"), ("notes", "1")],
            "S101 notes: not a cell name @ sheet/notes:0",
        ),
        row(
            "only not a cell",
            &[("notes", "=notes")],
            "S101 notes: not a cell name @ sheet/notes:0",
        ),
        row(
            "not a cell, and the first cell refers to itself",
            &[("A1", "=A1"), ("notes", "1")],
            "S101 notes: not a cell name @ sheet/notes:0",
        ),
    ];
    for tt in &tests {
        let fsys = sheet_fs(&tt.cells);
        let got = match sheet::r#loop(&fsys) {
            Ok(looped) => cells_of(looped.as_ref()),
            Err(err) => describe(&fsys, Some(&err)),
        };
        assert_eq!(got, tt.want, "{}", tt.name);
    }
}

/// Loopable declines exactly the sheets Loop would leave unchanged, with
/// Loop's reason, and leaves what's wrong with a sheet for Loop to report.
/// Go: TestLoopable.
#[test]
fn test_loopable() {
    let tests = [
        probe_row(
            "twice",
            sheet_fs(&cells(&[("A1", "=B1*2"), ("B1", "3")])),
            "",
            false,
        ),
        probe_row("empty", sheet_fs(&[]), "the sheet has no cells", false),
        probe_row(
            "refers to itself",
            sheet_fs(&cells(&[("A1", "= (A1)\n"), ("B1", "1")])),
            "A1 already refers to itself",
            false,
        ),
        probe_row(
            "later cell refers to itself",
            sheet_fs(&cells(&[("A1", "1"), ("B1", "=B1")])),
            "",
            false,
        ),
        probe_row(
            "not a cell",
            sheet_fs(&cells(&[("A1", "1"), ("notes", "1")])),
            "",
            true,
        ),
        probe_row(
            "not a cell, and the first cell refers to itself",
            sheet_fs(&cells(&[("A1", "=A1"), ("notes", "1")])),
            "",
            true,
        ),
        probe_row("a directory", map_fs(&[("sheet/A1/x", "")]), "", true),
        probe_row("sheet is a file", map_fs(&[("sheet", "")]), "", true),
    ];
    check_probe(&tests, sheet::loopable, sheet::r#loop);
}

/// A looped sheet fails to resolve, on a cycle through its first cell. Go:
/// TestLoopResolves.
#[test]
fn test_loop_resolves() {
    let fsys = sheet_fs(&cells(&[("A1", "=B1*2"), ("B1", "3")]));
    let looped = sheet::r#loop(&fsys).unwrap_or_else(|err| panic!("{err}"));
    let p = sheet::parse(looped.as_ref()).unwrap_or_else(|err| panic!("{err}"));
    let err = sheet::resolve(&p).err();
    assert_eq!(
        describe(looped.as_ref(), err.as_ref()),
        "S201 A1 -> A1: cycle @A1 sheet/A1:1"
    );
}

/// Go: TestHasFormula.
#[test]
fn test_has_formula() {
    let tests = [
        ("no sheet", MapFs::default(), false),
        (
            "numbers",
            sheet_fs(&cells(&[("A1", "1"), ("B1", "2")])),
            false,
        ),
        (
            "formula",
            sheet_fs(&cells(&[("A1", "1"), ("B1", "=A1")])),
            true,
        ),
        (
            "indented formula",
            sheet_fs(&cells(&[("A1", " \t=1")])),
            true,
        ),
        ("malformed formula", sheet_fs(&cells(&[("A1", "=+")])), true),
        (
            "= on a later line",
            sheet_fs(&cells(&[("A1", "1\n=2")])),
            false,
        ),
        ("= after text", sheet_fs(&cells(&[("A1", "x=1")])), false),
        ("unreadable", map_fs(&[("sheet/A1/x", "")]), true),
        ("sheet is a file", map_fs(&[("sheet", "")]), true),
    ];
    for (name, fsys, want) in &tests {
        assert_eq!(sheet::has_formula(fsys), *want, "{name}");
    }
}

/// An error that wraps another, which its `source` gives. Go: the error
/// fmt.Errorf("evaluating: %w", err) makes.
#[derive(Debug)]
struct Evaluating(BoxError);

impl fmt::Display for Evaluating {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "evaluating: {}", self.0)
    }
}

impl Error for Evaluating {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.0)
    }
}

/// Go: TestPositions. Go's case of a nil error has no counterpart: a nil
/// error is no error here.
#[test]
fn test_positions() {
    let err = eval_cells(&cells(&[("A1", "=B1"), ("B1", "=A1")])).expect_err("a cycle");
    let wrapped = Evaluating(err);
    let at = |cell: &str| Position {
        cell: cell.to_owned(),
        path: format!("sheet/{cell}"),
        line: 1,
    };
    let want = vec![at("A1"), at("B1")];
    let mut got = sheet::positions(&wrapped).expect("positions");
    assert_eq!(got, want);
    got[0].line = 9;
    let again = sheet::positions(&*wrapped.0).expect("positions");
    assert_eq!(
        again[0].line, 1,
        "positions shares its result with the error"
    );
    let got = sheet::positions(&*BoxError::from("plain"));
    assert!(got.is_none(), "a plain error: got {got:?}");
    // A jenny's error joins the errors of its inputs, which no source
    // gives, and positions reads them, as Go's errors.As reads a joined
    // error's errors. Go's test has no such case.
    let err = eval_cells(&cells(&[("A1", "=B1"), ("B1", "=A1")])).expect_err("a cycle");
    let joined = jenny::Error::join([jenny::Error::wrap(
        "a jenny: evaluating",
        jenny::Error::typed(Evaluating(err)),
    )])
    .expect("one error");
    let got = sheet::positions(&joined).expect("positions");
    assert_eq!(got, want, "positions of a jenny's joined error");
}

/// Go: TestCodes.
#[test]
fn test_codes() {
    assert_eq!(sheet::CODES.join(" "), "S101 S201 S202", "Codes");
    assert_eq!(sheet::CSV_CODES.join(" "), "C101 C102 C103", "CSVCodes");
}

// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/iterative_test.go
// (95db1046), which shares this file's helpers.

/// Go: TestEvalCellsIterative. The two evaluators give the same table for
/// every sheet, and the same error: eval_cells_fs orders the cells and then
/// computes them, and eval_cells_iterative_fs computes them in passes.
#[test]
fn test_eval_cells_iterative() {
    let table = |a1: &str, b1: &str, a2: &str, b2: &str| {
        let row = |name: &str, a: &str, b: &str| format!("{name} | {a:<7} | {b:<7} |\n");
        format!(
            "  |    A    |    B    |\n--+---------+---------+\n{}{}",
            row("1", a1, b1),
            row("2", a2, b2)
        )
    };
    let big = big_number();
    let big_times_ten = format!("={big}*10");
    // Each wants the table, or describe when the sheet has no values.
    let tests = [
        row("empty", &[], &table("", "", "", "")),
        row(
            "numbers",
            &[("A1", "4"), ("B2", "2.50")],
            &table("4", "", "", "2.5"),
        ),
        row(
            "twice",
            &[("A1", "=B1*2"), ("B1", "3")],
            &table("6", "3", "", ""),
        ),
        row(
            "a pass per cell",
            &[
                ("A1", "=B1+1"),
                ("B1", "=A2+1"),
                ("A2", "=B2+1"),
                ("B2", "1"),
            ],
            &table("4", "3", "2", "1"),
        ),
        row(
            "one pass",
            &[
                ("A1", "1"),
                ("B1", "=A1+1"),
                ("A2", "=B1+1"),
                ("B2", "=A2+1"),
            ],
            &table("1", "2", "3", "4"),
        ),
        row(
            "shared",
            &[("A1", "=B2"), ("B1", "=B2"), ("A2", "=A1+B1"), ("B2", "1")],
            &table("1", "1", "2", "1"),
        ),
        row(
            "repeated reference",
            &[("A1", "=B1*B1"), ("B1", "3")],
            &table("9", "3", "", ""),
        ),
        row(
            "a cell off the table",
            &[("A1", "=C1+1"), ("C1", "=D1*2"), ("D1", "5")],
            &table("11", "", "", ""),
        ),
        row(
            "division by zero passes through",
            &[("A1", "=1/0"), ("B1", "=A1*0+1")],
            &table("#DIV/0!", "#DIV/0!", "", ""),
        ),
        row(
            "left fault wins",
            &[
                ("A1", "=1/0"),
                ("B1", &big_times_ten),
                ("A2", "=A1+B1"),
                ("B2", "=B1+A1"),
            ],
            &table("#DIV/0!", "#NUM!", "#DIV/0!", "#NUM!"),
        ),
        row(
            "negative zero",
            &[("A1", "=(0-1)*0")],
            &table("0", "", "", ""),
        ),
        row(
            "loop",
            &[("A1", "=B1"), ("B1", "=A1")],
            "S201 A1 -> B1 -> A1: cycle @A1 cells/A1:1 @B1 cells/B1:1",
        ),
        row(
            "self",
            &[("A1", "=A1")],
            "S201 A1 -> A1: cycle @A1 cells/A1:1",
        ),
        row(
            "cycle past a cell",
            &[("A1", "=B1"), ("B1", "=A2"), ("A2", "=B1*2")],
            "S201 B1 -> A2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1",
        ),
        row(
            "cycle starts at its first cell",
            &[("A1", "=A2"), ("A2", "=B1"), ("B1", "=A2")],
            "S201 B1 -> A2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1",
        ),
        row(
            "the first of two cycles",
            &[("A1", "=B1"), ("B1", "=A1"), ("A2", "=B2"), ("B2", "=A2")],
            "S201 A1 -> B1 -> A1: cycle @A1 cells/A1:1 @B1 cells/B1:1",
        ),
        row(
            "cycle past a reference with a value",
            &[("A1", "=B2+B1"), ("B1", "=B1"), ("B2", "1")],
            "S201 B1 -> B1: cycle @B1 cells/B1:1",
        ),
        row(
            "the cycle of the first reference",
            &[("A1", "=A2+B1"), ("B1", "=B1"), ("A2", "=A2")],
            "S201 A2 -> A2: cycle @A2 cells/A2:1",
        ),
        row(
            "cycle with cells that have values",
            &[("A1", "1"), ("B1", "=A1+A2"), ("A2", "=B2"), ("B2", "=B1")],
            "S201 B1 -> A2 -> B2 -> B1: cycle @B1 cells/B1:1 @A2 cells/A2:1 @B2 cells/B2:1",
        ),
        row(
            "dangling",
            &[("A1", "=B1*2")],
            "S202 A1: B1 doesn't exist @A1 cells/A1:1",
        ),
        row(
            "dangling before cycle",
            &[("A1", "=A1"), ("B1", "=A2")],
            "S202 B1: A2 doesn't exist @B1 cells/B1:1",
        ),
        row(
            "malformed",
            &[("A1", "=B1 +")],
            "S101 A1: unexpected end of formula @A1 cells/A1:1",
        ),
    ];
    type Eval = fn(&dyn Fs) -> Result<Vec<u8>, BoxError>;
    let evaluators: [(&str, Eval); 2] = [
        ("EvalCellsFS", sheet::eval_cells_fs),
        ("EvalCellsIterativeFS", sheet::eval_cells_iterative_fs),
    ];
    for tt in &tests {
        let fsys: MapFs = tt
            .cells
            .iter()
            .map(|(name, data)| (format!("cells/{name}"), data.as_bytes().to_vec()))
            .collect();
        for (name, eval) in evaluators {
            let got = match eval(&fsys) {
                Ok(out) => String::from_utf8(out).expect("UTF-8"),
                Err(err) => describe(&fsys, Some(&err)),
            };
            assert_eq!(got, tt.want, "{}: {name}", tt.name);
        }
    }
}
