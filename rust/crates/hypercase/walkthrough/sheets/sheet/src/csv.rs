// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/csv.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use jenny::fs::{Fs, MapFs};

use crate::BoxError;
use crate::error::{CODE_STRAY_QUOTE, CODE_TOO_LARGE, CODE_UNTERMINATED, Position, new_error};
use crate::name::{LAST_COL, LAST_ROW, Pos};

/// Reads the CSV file at path in fsys and returns a sheet holding one cell
/// per field that is not empty: record 1's field 2 is B1. Each cell's file
/// holds the field and a newline. A field may be quoted, "like this", to
/// hold a comma, a newline or a doubled quote; records end with \n or \r\n.
/// The sheet is at sheet/ in the returned file system. Its cells are not
/// parsed, so a field that is neither a number nor a formula is a malformed
/// cell, and fails whatever parses the sheet.
///
/// An error about the file's contents is an [`Error`](crate::Error) with a
/// code from [`CSV_CODES`](crate::CSV_CODES), whose message and position
/// give the line of the file it is on.
pub fn import_csv(fsys: &dyn Fs, path: &str) -> Result<Box<dyn Fs>, BoxError> {
    let fields = read_csv(fsys, path)?;
    let out: MapFs = fields
        .into_iter()
        .map(|(name, f)| (format!("sheet/{name}"), f.data))
        .collect();
    Ok(Box::new(out))
}

/// Reads the CSV file at path in fsys, as [`import_csv`] does, and returns
/// the lines of the file, counted from 1, that the field of the named cell
/// spans: one line, or more for a quoted field that holds a newline. It
/// returns the error [`import_csv`] returns for the file, and an error for a
/// cell [`import_csv`] makes no file for.
pub fn field_lines(fsys: &dyn Fs, path: &str, cell: &str) -> Result<(usize, usize), BoxError> {
    let fields = read_csv(fsys, path)?;
    let Some(f) = fields.get(cell) else {
        return Err(format!("{path} has no field for the cell {cell}").into());
    };
    Ok((f.first, f.last))
}

/// A field of a CSV file that is not empty: its cell's file, and the lines
/// of the CSV file it spans.
struct CsvField {
    data: Vec<u8>,
    first: usize,
    last: usize,
}

/// Reads the CSV file at path in fsys into its fields that are not empty,
/// by the name of each one's cell.
fn read_csv(fsys: &dyn Fs, path: &str) -> Result<BTreeMap<String, CsvField>, BoxError> {
    let data = fsys.read_file(path)?;
    let mut out = BTreeMap::new();
    let (mut line, mut row, mut col) = (1, 1, 1);
    let fail = |code: &str, line: usize, msg: &str| {
        Err(new_error(
            code,
            vec![Position {
                path: path.to_owned(),
                line,
                ..Position::default()
            }],
            format!("line {line}: {msg}"),
        ))
    };
    let mut i = 0;
    loop {
        let start = line;
        let mut field = Vec::new();
        if i < data.len() && data[i] == b'"' {
            i += 1;
            loop {
                if i == data.len() {
                    return fail(CODE_UNTERMINATED, start, "quote never closes");
                }
                if data[i] == b'"' {
                    if i + 1 < data.len() && data[i + 1] == b'"' {
                        i += 1;
                    } else {
                        i += 1;
                        break;
                    }
                } else if data[i] == b'\n' {
                    line += 1;
                }
                field.push(data[i]);
                i += 1;
            }
            if i < data.len() && data[i] != b',' && !ends_record(&data, i) {
                return fail(CODE_STRAY_QUOTE, line, "text after a closing quote");
            }
        } else {
            while i < data.len() && data[i] != b',' && !ends_record(&data, i) {
                if data[i] == b'"' {
                    return fail(CODE_STRAY_QUOTE, line, "quote inside an unquoted field");
                }
                field.push(data[i]);
                i += 1;
            }
        }

        if !field.is_empty() {
            if col > LAST_COL {
                return fail(CODE_TOO_LARGE, start, "past the last column, XFD");
            }
            if row > LAST_ROW {
                return fail(CODE_TOO_LARGE, start, "past the last row, 1048576");
            }
            field.push(b'\n');
            out.insert(
                Pos { col, row }.to_string(),
                CsvField {
                    data: field,
                    first: start,
                    last: line,
                },
            );
        }

        if i == data.len() {
            return Ok(out);
        }
        if data[i] == b',' {
            i += 1;
            col += 1;
            continue;
        }
        if data[i] == b'\r' {
            i += 1;
        }
        i += 1; // the \n
        line += 1;
        row += 1;
        col = 1;
        if i == data.len() {
            return Ok(out);
        }
    }
}

/// Reports whether data[i..] starts with \n or \r\n.
fn ends_record(data: &[u8], i: usize) -> bool {
    data[i] == b'\n' || data[i] == b'\r' && i + 1 < data.len() && data[i + 1] == b'\n'
}
