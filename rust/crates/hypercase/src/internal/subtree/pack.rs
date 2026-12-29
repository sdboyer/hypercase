// Ported from github.com/sdboyer/hypercase/internal/subtree/pack.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::fmt;

use crate::internal::conflict;

/// The extension of a packed file: the file of a harness directory that has
/// every member an update writes for one archive,
/// `<corpus>/<archive>.hypercase`. Go: Ext.
pub const EXT: &str = ".hypercase";

/// One member of a packed file: its name, its bytes, and, as [`unpack`]
/// gives it, the offset of its header in the file, which [`pack`] doesn't
/// read. Go: Member.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Member {
    /// The member's name.
    pub name: String,
    /// The member's bytes.
    pub data: Vec<u8>,
    /// The offset of the member's header in the file, in bytes.
    pub off: usize,
}

// A packed file is its members, sorted by name, each a header line, then
// its bytes, then a newline:
//
//	== out/evaluate/outcome 7 ==
//	passed
//
// A header is the marker and a space, the member's name, a space, the
// length of its bytes in decimal, and a space and the marker, on a line of
// its own. Exactly that many bytes follow, then a newline, then the next
// header or the end of the file. A reader goes by the length, so a
// member's bytes may have lines shaped like headers, no final newline,
// carriage returns, or bytes that aren't text. A file with no members is
// empty. The marker differs from txtar's, --, so that txtar's reader takes
// no header of a packed file for a section. A change to it changes the
// format.
const MARKER: &str = "==";

/// What a header starts with: the marker and a space.
fn header_start() -> String {
    format!("{MARKER} ")
}

/// What a header ends with: a space and the marker.
fn header_end() -> String {
    format!(" {MARKER}")
}

/// A header's form, in a message.
fn header_form() -> String {
    format!("a header is {MARKER} <name> <length in bytes> {MARKER}")
}

/// A packed file that [`unpack`] can't read, and why. Go: FormatError.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError {
    /// The packed file's slash path, where the reader knows it.
    pub path: String,
    /// The offset in the file, in bytes, where reading failed.
    pub offset: usize,
    /// Why.
    pub msg: String,
}

/// Go: `*FormatError`'s Error method.
impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            return write!(f, "at byte {}: {}", self.offset, self.msg);
        }
        write!(f, "{}, at byte {}: {}", self.path, self.offset, self.msg)
    }
}

impl StdError for FormatError {}

impl From<FormatError> for jenny::Error {
    fn from(e: FormatError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// Why [`unpack`] refuses a packed file: a [`FormatError`], or git's
/// conflict markers, as a [`conflict::Error`]. Go: the `*FormatError` or
/// the `*conflict.Error` Unpack gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnpackError {
    /// The file is no packed file.
    Format(FormatError),
    /// The file has git's conflict markers.
    Conflict(conflict::Error),
}

impl UnpackError {
    /// The error, naming the packed file at the slash path `path`. Go:
    /// named.
    pub fn named(self, path: &str) -> UnpackError {
        match self {
            UnpackError::Format(fe) => UnpackError::Format(FormatError {
                path: path.to_owned(),
                ..fe
            }),
            UnpackError::Conflict(ce) => UnpackError::Conflict(conflict::Error {
                path: path.to_owned(),
                ..ce
            }),
        }
    }
}

impl fmt::Display for UnpackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            UnpackError::Format(fe) => fe.fmt(f),
            UnpackError::Conflict(ce) => ce.fmt(f),
        }
    }
}

impl StdError for UnpackError {}

impl From<UnpackError> for jenny::Error {
    fn from(e: UnpackError) -> jenny::Error {
        match e {
            UnpackError::Format(fe) => fe.into(),
            UnpackError::Conflict(ce) => ce.into(),
        }
    }
}

/// The packed file of the given members, by name. It refuses a name that
/// is empty or has a newline, and one whose header would read back as
/// another name, so that every packed file it writes reads back, by
/// [`unpack`], as the members it was given. A name is a `String`, so it is
/// UTF-8, which Go's twin checks. Pack of no members is empty. Go: Pack.
pub fn pack(members: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, jenny::Error> {
    let size: usize = members.iter().map(|(n, d)| n.len() + d.len() + 32).sum();
    let mut b = Vec::with_capacity(size);
    for (n, data) in members {
        if let Some(why) = bad_name(n) {
            return Err(jenny::Error::new(format!(
                "a packed file can't have the member {}: {why}",
                jenny::quote::quote(n)
            )));
        }
        let header = format!("{}{n} {}{}", header_start(), data.len(), header_end());
        match parse_header(header.as_bytes()) {
            Ok((back, length)) if back == *n && length == data.len() => {}
            _ => {
                return Err(jenny::Error::new(format!(
                    "a packed file can't have the member {}: its header, {}, reads back as another",
                    jenny::quote::quote(n),
                    jenny::quote::quote(&header)
                )));
            }
        }
        b.extend_from_slice(header.as_bytes());
        b.push(b'\n');
        b.extend_from_slice(data);
        b.push(b'\n');
    }
    Ok(b)
}

/// Why a packed file can't have a member of the given name, or `None`
/// where it can. Go: badName.
fn bad_name(name: &str) -> Option<&'static str> {
    if name.is_empty() {
        return Some("the name is empty");
    }
    if name.contains('\n') {
        return Some("the name has a newline, which ends a header");
    }
    None
}

/// The members of the packed file `data`, in the file's order, which is
/// their names'. It refuses a line that is no header, a name [`pack`]
/// refuses or that isn't UTF-8, a length that runs past the end of the
/// file, a member's bytes followed by anything but a newline, a name given
/// twice, and names out of order, each as a [`FormatError`] at the offset
/// where reading failed, so every file it reads is the one [`pack`] writes
/// of its members. A file it refuses that has git's conflict markers, as
/// [`conflict::find`] finds them, is a [`conflict::Error`] at the first
/// marker instead, which says how to end the conflict. The marker line
/// `=======` is no header, since a header has a space after its marker.
/// Go: Unpack.
pub fn unpack(data: &[u8]) -> Result<Vec<Member>, UnpackError> {
    unpack_members(data).map_err(|fe| match conflict::find(data) {
        Some(offset) => UnpackError::Conflict(conflict::Error {
            path: String::new(),
            offset,
        }),
        None => UnpackError::Format(fe),
    })
}

/// [`unpack`], but for its finding of conflict markers. Go: unpack.
fn unpack_members(data: &[u8]) -> Result<Vec<Member>, FormatError> {
    let fail = |offset: usize, msg: String| FormatError {
        path: String::new(),
        offset,
        msg,
    };
    let mut ms: Vec<Member> = Vec::new();
    let mut off = 0;
    while off < data.len() {
        let Some(nl) = data[off..].iter().position(|&b| b == b'\n') else {
            return Err(fail(
                off,
                format!(
                    "the file ends in bytes that are no header: {}, on a line of its own",
                    header_form()
                ),
            ));
        };
        let (name, length) = parse_header(&data[off..off + nl]).map_err(|why| fail(off, why))?;
        if let Some(prev) = ms.last().map(|m| m.name.as_str()) {
            if name == prev {
                return Err(fail(off, format!("the member {name} is given twice")));
            }
            if name.as_str() < prev {
                return Err(fail(
                    off,
                    format!(
                        "the member {name} comes after {prev}, and a packed file's members are sorted by name"
                    ),
                ));
            }
        }
        let start = off + nl + 1;
        if length > data.len() - start {
            return Err(fail(
                off,
                format!(
                    "the member {name} has {} by its header, which run past the end of the file, {} on",
                    byte_count(length),
                    byte_count(data.len() - start)
                ),
            ));
        }
        let end = start + length;
        if end == data.len() || data[end] != b'\n' {
            return Err(fail(
                end,
                format!(
                    "the {} of the member {name} are followed by no newline",
                    byte_count(length)
                ),
            ));
        }
        ms.push(Member {
            name,
            data: data[start..end].to_vec(),
            off,
        });
        off = end + 1;
    }
    Ok(ms)
}

/// The name and the length of the header line `h`, with no newline, or why
/// it is no header. Go: parseHeader.
fn parse_header(h: &[u8]) -> Result<(String, usize), String> {
    let no_header = || format!("the line is no header: {}", header_form());
    let inner = h
        .strip_prefix(header_start().as_bytes())
        .and_then(|i| i.strip_suffix(header_end().as_bytes()))
        .ok_or_else(no_header)?;
    let i = inner
        .iter()
        .rposition(|&b| b == b' ')
        .ok_or_else(no_header)?;
    let (name, digits) = (&inner[..i], &inner[i + 1..]);
    let Ok(name) = std::str::from_utf8(name) else {
        return Err(
            "the header names no member a packed file can have: the name isn't UTF-8".to_owned(),
        );
    };
    if let Some(why) = bad_name(name) {
        return Err(format!(
            "the header names no member a packed file can have: {why}"
        ));
    }
    let n = std::str::from_utf8(digits)
        .ok()
        .and_then(|d| d.parse::<usize>().ok().filter(|n| d == n.to_string()));
    let Some(n) = n else {
        return Err("the header's length is no length: a length is a number of bytes, in decimal, with no sign and no leading zero".to_owned());
    };
    Ok((name.to_owned(), n))
}

/// `n` bytes, in words. Go: byteCount.
fn byte_count(n: usize) -> String {
    if n == 1 {
        return "1 byte".to_owned();
    }
    format!("{n} bytes")
}

#[cfg(test)]
mod pack_test;
