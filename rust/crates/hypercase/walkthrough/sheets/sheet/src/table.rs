// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/table.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, HashSet};

use jenny::fs::{Fs, MapFs};
use jenny::quote::quote_bytes;

use crate::error::{CODE_MALFORMED, Position, new_error};
use crate::eval::append_value;
use crate::r#loop::loop_refusal;
use crate::r#move::{check_files, probe, refusal};
use crate::{BoxError, CellFile, Parsed, Values, eval_parsed, parse_files, sort_files};

const TABLE_COLS: usize = 2;
const TABLE_ROWS: usize = 2;
const TABLE_CELL_WIDTH: usize = 7;

const TABLE_COL_NAMES: [&str; TABLE_COLS] = ["A", "B"];
const TABLE_ROW_NAMES: [&str; TABLE_ROWS] = ["1", "2"];

/// Parses a fixed-width ASCII table sheet, evaluates its formulas, and
/// returns the evaluated sheet in the same fixed-width table format.
///
/// Go takes the table as a string, which may be any bytes; this takes the
/// bytes as they are, text or not.
pub fn eval_table(table: impl AsRef<[u8]>) -> Result<String, BoxError> {
    let files = read_table_cells("sheet/table.txt", table.as_ref())?;
    let p = parse_files(&files)?;
    let vals = eval_parsed(&p)?;
    Ok(String::from_utf8(vals.format_table()).expect("a table of values is ASCII"))
}

/// Reads sheet/table.txt from fsys, evaluates it, and returns the evaluated
/// ASCII table.
pub fn eval_table_fs(fsys: &dyn Fs) -> Result<Vec<u8>, BoxError> {
    let data = fsys.read_file("sheet/table.txt")?;
    Ok(eval_table(data)?.into_bytes())
}

/// Reads sheet/table.txt from fsys, parses and validates every non-empty
/// cell, and returns a file system with one file per cell under cells/
/// (for example cells/A1).
pub fn parse_table_fs(fsys: &dyn Fs) -> Result<Box<dyn Fs>, BoxError> {
    let data = fsys.read_file("sheet/table.txt")?;
    let files = read_table_cells("sheet/table.txt", &data)?;
    parse_files(&files)?;
    let out: MapFs = files
        .into_iter()
        .map(|f| (format!("cells/{}", f.name), f.data))
        .collect();
    Ok(Box::new(out))
}

/// Reads discrete cell files under cells/ in fsys, evaluates them, and
/// returns the evaluated ASCII table.
pub fn eval_cells_fs(fsys: &dyn Fs) -> Result<Vec<u8>, BoxError> {
    eval_cells_fs_with(fsys, eval_parsed)
}

/// Reads and parses the cell files under cells/ in fsys, computes their
/// values with eval, and returns the evaluated ASCII table. Go: evalCellsFS,
/// beside EvalCellsFS.
pub(crate) fn eval_cells_fs_with(
    fsys: &dyn Fs,
    eval: fn(&Parsed) -> Result<Values, BoxError>,
) -> Result<Vec<u8>, BoxError> {
    let entries = match fsys.read_dir("cells") {
        Err(err) if err.is_not_exist() => return Ok(Values::default().format_table()),
        Err(err) => return Err(err.into()),
        Ok(entries) => entries,
    };
    let mut files = Vec::with_capacity(entries.len());
    for e in &entries {
        let path = format!("cells/{}", e.name());
        if e.is_dir() {
            files.push(CellFile {
                name: e.name().to_owned(),
                path,
                dir: true,
                ..CellFile::default()
            });
            continue;
        }
        let data = fsys.read_file(&path)?;
        files.push(CellFile {
            name: e.name().to_owned(),
            path,
            data,
            ..CellFile::default()
        });
    }
    sort_files(&mut files);
    let p = parse_files(&files)?;
    let vals = eval(&p)?;
    Ok(vals.format_table())
}

/// Reports whether [`loop_table`] would change sheet/table.txt in fsys, and
/// why not when it wouldn't.
pub fn loopable_table(fsys: &dyn Fs) -> (String, bool) {
    probe(loop_table(fsys).err().as_ref())
}

/// Returns a file system with sheet/table.txt copied from fsys and its
/// first non-empty cell, in cell order, replaced by a self-reference (=A1).
pub fn loop_table(fsys: &dyn Fs) -> Result<Box<dyn Fs>, BoxError> {
    let data = fsys.read_file("sheet/table.txt")?;
    let files = read_table_cells("sheet/table.txt", &data)?;
    check_files(&files)?;
    let why = loop_refusal(&files);
    if !why.is_empty() {
        return Err(refusal(why));
    }
    let cells: BTreeMap<String, Vec<u8>> = files
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let text = if i == 0 {
                format!("={}", f.name).into_bytes()
            } else {
                f.data.strip_suffix(b"\n").unwrap_or(&f.data).to_vec()
            };
            (f.name.clone(), text)
        })
        .collect();
    let out: MapFs = [("sheet/table.txt".to_owned(), format_raw_table(&cells))]
        .into_iter()
        .collect();
    Ok(Box::new(out))
}

impl Values {
    /// Formats the values as a fixed-width 2x2 ASCII table, headed A and B
    /// across the top, centered, and 1 and 2 down the side.
    pub fn format_table(&self) -> Vec<u8> {
        let cells = self
            .0
            .iter()
            .map(|(name, &v)| {
                let mut b = Vec::new();
                append_value(&mut b, v);
                (name.clone(), b)
            })
            .collect();
        format_raw_table(&cells)
    }
}

fn format_raw_table(cells: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(b"  |    A    |    B    |\n");
    b.extend_from_slice(b"--+---------+---------+\n");
    for row in TABLE_ROW_NAMES {
        b.extend_from_slice(row.as_bytes());
        b.extend_from_slice(b" |");
        for col in TABLE_COL_NAMES {
            let val = cells
                .get(&format!("{col}{row}"))
                .map_or(&[][..], Vec::as_slice);
            // Go: fmt's " %-*s |", whose width counts runes.
            b.push(b' ');
            b.extend_from_slice(val);
            b.resize(
                b.len() + TABLE_CELL_WIDTH.saturating_sub(rune_count(val)),
                b' ',
            );
            b.extend_from_slice(b" |");
        }
        b.push(b'\n');
    }
    b
}

/// The table's non-empty cells, in cell order, each a file named for the
/// cell at `path`, with its text and a newline.
///
/// A cell's name is the header above it followed by its row's label, and
/// Go's is their bytes. A name that isn't UTF-8 here has each byte that
/// isn't part of UTF-8 replaced by U+FFFD. No such name is a cell's, so
/// only the message of the error that says so differs from Go's.
fn read_table_cells(path: &str, table: &[u8]) -> Result<Vec<CellFile>, BoxError> {
    let table = replace_crlf(table);
    let table = table.strip_prefix(b"\n").unwrap_or(&table);
    let table = table.strip_suffix(b"\n").unwrap_or(table);
    let lines: Vec<&[u8]> = table.split(|&c| c == b'\n').collect();
    if lines.len() < 3 {
        return Err(malformed(path, 1, format!("{path}: incomplete table")));
    }
    let cols = parse_table_header(path, lines[0])?;
    if !is_table_separator(lines[1]) {
        return Err(malformed(
            path,
            2,
            format!("{path}: line 2: expected table separator"),
        ));
    }
    let mut seen_rows = HashSet::new();
    let mut files = Vec::new();
    for (i, line) in lines[2..].iter().enumerate() {
        let line_no = i + 3;
        let parts = split_table_row(line);
        if parts.len() != cols.len() + 1 {
            return Err(malformed(
                path,
                line_no,
                format!(
                    "{path}: line {line_no}: expected {} columns, got {}",
                    cols.len(),
                    parts.len() - 1
                ),
            ));
        }
        let row = trim_space(parts[0]);
        if row.is_empty() {
            return Err(malformed(
                path,
                line_no,
                format!("{path}: line {line_no}: missing row label"),
            ));
        }
        if !seen_rows.insert(row) {
            return Err(malformed(
                path,
                line_no,
                format!("{path}: line {line_no}: duplicate row {}", quote_bytes(row)),
            ));
        }
        for (c, raw) in parts[1..].iter().enumerate() {
            let text = trim_space(raw);
            if text.is_empty() {
                continue;
            }
            files.push(CellFile {
                name: String::from_utf8_lossy(&[cols[c], row].concat()).into_owned(),
                path: path.to_owned(),
                data: [text, b"\n"].concat(),
                ..CellFile::default()
            });
        }
    }
    sort_files(&mut files);
    Ok(files)
}

fn parse_table_header<'a>(path: &str, line: &'a [u8]) -> Result<Vec<&'a [u8]>, BoxError> {
    let parts = split_table_row(line);
    if parts.len() < 2 {
        return Err(malformed(path, 1, format!("{path}: malformed header")));
    }
    let mut seen = HashSet::new();
    let mut cols = Vec::with_capacity(parts.len() - 1);
    for p in &parts[1..] {
        let col = trim_space(p);
        if col.is_empty() {
            return Err(malformed(path, 1, format!("{path}: empty column header")));
        }
        if !seen.insert(col) {
            return Err(malformed(
                path,
                1,
                format!("{path}: duplicate column {}", quote_bytes(col)),
            ));
        }
        cols.push(col);
    }
    Ok(cols)
}

fn is_table_separator(line: &[u8]) -> bool {
    let s = trim_space(line);
    if s.is_empty() || !s.contains(&b'-') {
        return false;
    }
    s.iter().all(|&c| c == b'-' || c == b'+')
}

fn split_table_row(line: &[u8]) -> Vec<&[u8]> {
    let end = line
        .iter()
        .rposition(|c| !b" \t\r".contains(c))
        .map_or(0, |i| i + 1);
    let line = &line[..end];
    let line = line.strip_suffix(b"|").unwrap_or(line);
    line.split(|&c| c == b'|').collect()
}

/// An S101 error about a line of the table at `path`.
fn malformed(path: &str, line: usize, msg: String) -> BoxError {
    new_error(
        CODE_MALFORMED,
        vec![Position {
            cell: String::new(),
            path: path.to_owned(),
            line,
        }],
        msg,
    )
}

/// `table` with each CRLF, left to right, made a LF. Go:
/// strings.ReplaceAll(table, "\r\n", "\n").
fn replace_crlf(table: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(table.len());
    let mut i = 0;
    while i < table.len() {
        if table[i..].starts_with(b"\r\n") {
            out.push(b'\n');
            i += 2;
        } else {
            out.push(table[i]);
            i += 1;
        }
    }
    out
}

/// `s` without its leading and trailing white space, as Unicode defines
/// it, which is what Go's unicode.IsSpace and Rust's char::is_whitespace
/// both read. A byte that isn't part of UTF-8 is no space, as it isn't in
/// Go's strings.TrimSpace, which this is.
fn trim_space(s: &[u8]) -> &[u8] {
    let mut start = 0;
    'lead: for chunk in s.utf8_chunks() {
        for c in chunk.valid().chars() {
            if !c.is_whitespace() {
                break 'lead;
            }
            start += c.len_utf8();
        }
        if !chunk.invalid().is_empty() {
            break;
        }
    }
    let s = &s[start..];
    // Trailing space is valid UTF-8, so it is all in the last chunk, which
    // ends with no invalid bytes.
    let trail = match s.utf8_chunks().last() {
        Some(chunk) if chunk.invalid().is_empty() => {
            let valid = chunk.valid();
            valid.len() - valid.trim_end_matches(char::is_whitespace).len()
        }
        _ => 0,
    };
    &s[..s.len() - trail]
}

/// The number of runes in `s`, as Go counts them: each character of its
/// UTF-8 is one, and so is each byte that isn't part of UTF-8.
fn rune_count(s: &[u8]) -> usize {
    s.utf8_chunks()
        .map(|chunk| chunk.valid().chars().count() + chunk.invalid().len())
        .sum()
}

#[cfg(test)]
mod table_test;
