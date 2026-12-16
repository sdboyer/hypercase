// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/sheet/error.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fmt;

use crate::BoxError;

/// The codes of the errors [`parse`](fn@crate::parse) and
/// [`resolve`](fn@crate::resolve) return. Go: Codes.
///
///   - S101: a cell holds neither a number nor a formula, or the sheet holds
///     something that is not a cell.
///   - S201: a cycle, some cell's formula referring back to itself, directly
///     or through other cells.
///   - S202: a formula refers to a cell the sheet doesn't have.
pub const CODES: &[&str] = &[CODE_MALFORMED, CODE_CYCLE, CODE_DANGLING];

/// The codes of the errors [`import_csv`](crate::import_csv) returns. Go:
/// CSVCodes.
///
///   - C101: a quoted field never closes.
///   - C102: a quote inside an unquoted field, or text after a closing quote.
///   - C103: a field past the last column, XFD, or the last row, 1048576.
pub const CSV_CODES: &[&str] = &[CODE_UNTERMINATED, CODE_STRAY_QUOTE, CODE_TOO_LARGE];

pub(crate) const CODE_MALFORMED: &str = "S101";
pub(crate) const CODE_CYCLE: &str = "S201";
pub(crate) const CODE_DANGLING: &str = "S202";
pub(crate) const CODE_UNTERMINATED: &str = "C101";
pub(crate) const CODE_STRAY_QUOTE: &str = "C102";
pub(crate) const CODE_TOO_LARGE: &str = "C103";

/// A problem with a sheet or a CSV file. Its message names the cell, or the
/// line of the CSV file, and its positions give each line it is about. It
/// reaches callers boxed, as a [`BoxError`], and `downcast_ref` finds it
/// there.
#[derive(Debug)]
pub struct Error {
    /// One of [`CODES`] or [`CSV_CODES`].
    pub code: String,
    /// In the order the message names them.
    pub positions: Vec<Position>,
    msg: String,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.msg)
    }
}

impl std::error::Error for Error {}

/// A line of a file that an error is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Position {
    /// The cell whose file `path` is, or "" for a line of a CSV file.
    pub cell: String,
    /// The file, as the file system the sheet was read from names it:
    /// sheet/A1.
    pub path: String,
    /// Counted from 1; 0 when the error is about the file as a whole.
    pub line: usize,
}

/// The positions of the first [`Error`] among err and the errors it wraps,
/// which `source` gives, and, in a [`jenny::Error`], the errors it joins,
/// or `None` (Go's nil) if it has none. An [`Error`] with no positions
/// gives `Some` of none. Go: Positions, which searches err's tree with
/// errors.As.
pub fn positions(err: &(dyn std::error::Error + 'static)) -> Option<Vec<Position>> {
    find::<Error>(err).map(|e| e.positions.clone())
}

/// The first error of type `E` among err and the errors it wraps, which
/// `source` gives, and, in a [`jenny::Error`], the errors it joins, which
/// [`jenny::Error::find`] reads and `source` doesn't give. Go: errors.As,
/// which reads a joined error's errors too.
pub(crate) fn find<'a, E: std::error::Error + 'static>(
    err: &'a (dyn std::error::Error + 'static),
) -> Option<&'a E> {
    std::iter::successors(Some(err), |e| e.source()).find_map(|e| {
        match e.downcast_ref::<jenny::Error>() {
            Some(j) => j.find::<E>(),
            None => e.downcast_ref::<E>(),
        }
    })
}

/// Go: newError, which formats the message itself; callers format it here.
pub(crate) fn new_error(code: &str, at: Vec<Position>, msg: String) -> BoxError {
    Box::new(Error {
        code: code.to_owned(),
        positions: at,
        msg,
    })
}
