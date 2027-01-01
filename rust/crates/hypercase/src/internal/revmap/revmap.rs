// Ported from github.com/sdboyer/hypercase/internal/revmap/revmap.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashSet;
use std::fmt;

use jenny::quote::{quote_bytes, unquote_char};

use crate::archive::{InputId, InputKind, Member, PERTURBATION, TestId, VARIANT, VIA, split_input};
use crate::internal::utf8;

/// The inputs file's name in its hypercase's test's directory, as in
/// `out/<test>/<lang>/inputs`. Go: Name.
pub const NAME: &str = "inputs";

/// The range line of a file that depends on all inputs. Go: allLine.
pub(crate) const ALL_LINE: &str = "all inputs";

/// The reverse map of one output file. Its path and its ranges' sections
/// are bytes, as Go's strings are: an inputs file may quote a name of any
/// bytes, and reads back as it was written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// The output file: its path under its test's directory, or, for a
    /// file morphism's product file, `via/<morphism>/<path>`, as
    /// [`product`] writes it of the base.
    pub path: Vec<u8>,
    /// The file depends on all of the hypercase's inputs, as its declaration's
    /// AllInputs states. Such a file has no ranges.
    pub all: bool,
    /// The lines it comes from.
    pub ranges: Vec<Range>,
}

/// Lines of one archive section.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Range {
    /// The section's whole name, as `in/sheet/A1`, or, for a file of a
    /// file morphism's product, its name as [`product`] writes it, as
    /// `via/parse/cells/A1`.
    pub section: Vec<u8>,
    /// The first line, counted from 1; 0 with `end` 0 is the whole
    /// section.
    pub start: usize,
    /// The last line, included.
    pub end: usize,
}

impl Range {
    /// Whether the range is its whole section. Go: Range.whole.
    fn whole(&self) -> bool {
        self.start == 0 && self.end == 0
    }
}

/// The range as the inputs file writes it, less its indent: its section
/// alone for the whole section, as `in/sheet/A1`, or the section and its
/// lines, as `in/sheet/A1:1-3`, with a section that isn't plain quoted. Go:
/// Range.String.
impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.whole() {
            return f.write_str(&name(&self.section));
        }
        write!(f, "{}:{}-{}", name(&self.section), self.start, self.end)
    }
}

impl File {
    /// The file's range lines as the inputs file writes them, less their
    /// indent, in their order: the one line `all inputs` for a file that
    /// depends on all inputs, and each range's string otherwise.
    /// [`format`](fn@format) writes them, so two canonical maps of one file
    /// are equal exactly when their lines are.
    pub fn lines(&self) -> Vec<String> {
        if self.all {
            return vec![ALL_LINE.to_owned()];
        }
        self.ranges.iter().map(Range::to_string).collect()
    }

    /// The reverse map, of a file of a hypercase of `test`, with each name the
    /// inputs file writes as [`written`] does resolved to the name of the
    /// section it names, in `test`'s language: its path, where `product`
    /// says that `test` is a file morphism and the path is a file of its
    /// product, `via/<test>/<p>`; and each range's section, the language of
    /// a perturbation's variant after `perturbation/<name>/`, and that of a
    /// file morphism's hypercase after `via/<morphism>/` in an input. Any
    /// other name is left as it is, and so is one that isn't UTF-8, as no
    /// section's name is. A name of a section the archive doesn't commit in
    /// that language resolves to a section the archive doesn't have. A name
    /// an inputs file wrote with the languages in it resolves with them
    /// twice, which no section's name has but where a product has a
    /// top-level directory of a language's name. It takes no two paths to
    /// one. Go: File.Resolve.
    pub fn resolve(&self, test: &TestId, product: bool) -> File {
        let mut out = File {
            path: self.path.clone(),
            all: self.all,
            ranges: Vec::new(),
        };
        let own = self::product(&InputId::BASE, test.name(), "");
        if let Some(p) = std::str::from_utf8(&self.path)
            .ok()
            .filter(|_| product)
            .and_then(|s| s.strip_prefix(own.as_str()))
            .filter(|p| !p.is_empty())
        {
            out.path = InputId::BASE.via(test, p).to_string().into_bytes();
        }
        for r in &self.ranges {
            out.ranges.push(Range {
                section: section(&r.section, test.lang()),
                ..r.clone()
            });
        }
        out
    }
}

/// How an inputs file names the file at `p`, a path in the product of the
/// file morphism named `morphism`, in the input `input`:
/// `via/<morphism>/<p>`, after the input's prefix as [`written`] writes
/// it. It is the name of the section that commits the file, less the
/// languages [`written`] leaves out. Go: Product.
pub fn product(input: &InputId, morphism: &str, p: &str) -> String {
    format!("{}{VIA}/{morphism}/{p}", prefix(input))
}

/// How an inputs file names the section `m`: `m`'s name, less the language
/// of a file morphism's hypercase, `via/<morphism>/<p>` for
/// `via/<morphism>/<lang>/<p>`, and less the language of a perturbation's
/// variant, `perturbation/<name>/` for the prefix
/// `perturbation/<name>/<lang>/`. Each is the language of a hypercase that reads
/// the section. Go: Written.
pub fn written(m: &Member) -> String {
    if m.top() == VIA {
        return product(m.input(), m.test().name(), m.path());
    }
    let name = m.to_string();
    let (_, rest) = split_input(&name);
    format!("{}{rest}", prefix(m.input()))
}

/// How an inputs file writes the prefix of the input `input`'s sections:
/// its prefix, less the language of a perturbation's variant. Go: prefix.
fn prefix(input: &InputId) -> String {
    if input.kind() == Some(InputKind::Perturbation) {
        return format!("{PERTURBATION}/{}/", input.name());
    }
    input.prefix()
}

/// The name of the section that a range's section, as an inputs file of a
/// hypercase of the language `lang` writes it, names: `lang` after
/// `perturbation/<name>/`, and, after the input's prefix, `lang` after
/// `via/<morphism>/` where a path follows. Any other name is the section
/// of that name. Go: section.
fn section(name: &[u8], lang: &str) -> Vec<u8> {
    let Ok(s) = std::str::from_utf8(name) else {
        return name.to_vec();
    };
    let (mut pre, mut rest) = (String::new(), s);
    if let Some((top, r)) = s.split_once('/') {
        if top == VARIANT {
            if let Some((n, below)) = r.split_once('/') {
                (pre, rest) = (format!("{top}/{n}/"), below);
            }
        } else if top == PERTURBATION {
            if let Some((n, below)) = r.split_once('/').filter(|(n, _)| !n.is_empty()) {
                (pre, rest) = (format!("{top}/{n}/{lang}/"), below);
            }
        }
    }
    let rest = match rest
        .strip_prefix(VIA)
        .and_then(|r| r.strip_prefix('/'))
        .and_then(|below| below.split_once('/'))
        .filter(|(morphism, p)| !morphism.is_empty() && !p.is_empty())
    {
        Some((morphism, p)) => format!("{VIA}/{morphism}/{lang}/{p}"),
        None => rest.to_owned(),
    };
    format!("{pre}{rest}").into_bytes()
}

/// The reverse maps as [`format`](fn@format) writes them: the files by path,
/// bytewise, and each file's ranges sorted by section, then by first line,
/// then by last, with repeats dropped, and the line ranges of one section
/// that overlap or touch merged into one. A whole-section range absorbs that
/// section's line ranges, and a range of every line of a section stays a
/// line range: it doesn't read the sections. A file that depends on all
/// inputs keeps no range.
///
/// It panics on two maps of one file, an empty path or section, and a
/// range that is neither a whole section nor lines from 1 with its last at
/// or after its first: the framework writes none, and checks every range
/// before it maps it.
pub fn canonical(files: &[File]) -> Vec<File> {
    let mut out = Vec::with_capacity(files.len());
    for f in files {
        if f.path.is_empty() {
            panic!("revmap: a reverse map of a file with no path");
        }
        out.push(File {
            path: f.path.clone(),
            all: f.all,
            ranges: if f.all {
                Vec::new()
            } else {
                canonical_ranges(&f.ranges)
            },
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    for w in out.windows(2) {
        if w[0].path == w[1].path {
            panic!("revmap: two reverse maps of {}", quote_bytes(&w[1].path));
        }
    }
    out
}

/// Go: canonicalRanges.
fn canonical_ranges(rs: &[Range]) -> Vec<Range> {
    for r in rs {
        if r.section.is_empty() {
            panic!("revmap: a range of no section");
        }
        if !r.whole() && (r.start < 1 || r.end < r.start) {
            panic!(
                "revmap: the range {}-{} of {}",
                r.start,
                r.end,
                quote_bytes(&r.section)
            );
        }
    }
    let mut sorted = rs.to_vec();
    sorted.sort_by(|a, b| {
        a.section
            .cmp(&b.section)
            .then(a.start.cmp(&b.start))
            .then(a.end.cmp(&b.end))
    });
    let mut out = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        // One section's ranges: its whole, if it has one, absorbs the rest.
        let mut j = i;
        while j < sorted.len() && sorted[j].section == sorted[i].section {
            j += 1;
        }
        let section = &sorted[i..j];
        if section[0].whole() {
            out.push(section[0].clone());
            i = j;
            continue;
        }
        let mut cur = section[0].clone();
        for r in &section[1..] {
            if r.start <= cur.end + 1 {
                cur.end = cur.end.max(r.end);
                continue;
            }
            out.push(std::mem::replace(&mut cur, r.clone()));
        }
        out.push(cur);
        i = j;
    }
    out
}

/// The bytes of the inputs file that holds the reverse maps: those of
/// [`canonical`], every line ending with a newline. No maps give an empty
/// file.
pub fn format(files: &[File]) -> Vec<u8> {
    let mut b = String::new();
    for f in canonical(files) {
        b.push_str(&name(&f.path));
        b.push('\n');
        for l in f.lines() {
            b.push_str("  ");
            b.push_str(&l);
            b.push('\n');
        }
    }
    b.into_bytes()
}

/// A path or a section as the file writes it: as it is when it is plain,
/// and quoted otherwise.
fn name(s: &[u8]) -> String {
    if plain(s) {
        return String::from_utf8(s.to_vec()).expect("a plain name is ASCII");
    }
    quote_bytes(s)
}

/// Whether a path or a section is written as it is.
fn plain(s: &[u8]) -> bool {
    if s.is_empty()
        || s == ALL_LINE.as_bytes()
        || s[0] == b' '
        || s[0] == b'-'
        || s[s.len() - 1] == b' '
    {
        return false;
    }
    s.iter()
        .all(|&c| (b' '..=b'~').contains(&c) && c != b'"' && c != b'\\' && c != b':')
}

/// Reads an inputs file. It refuses any bytes [`format`](fn@format) doesn't
/// write, so a file it reads is canonical: no line out of order, no range
/// two ranges would merge into, and no name quoted that needn't be.
pub fn parse(data: &[u8]) -> Result<Vec<File>, jenny::Error> {
    if data.last().is_some_and(|&c| c != b'\n') {
        return Err(jenny::Error::new("it has no final newline"));
    }
    let mut files: Vec<File> = Vec::new();
    let mut text = data;
    let mut n = 1;
    while !text.is_empty() {
        let (line, rest) = match text.iter().position(|&c| c == b'\n') {
            Some(i) => (&text[..i], &text[i + 1..]),
            None => (text, &[][..]),
        };
        text = rest;
        if let Some(r) = line.strip_prefix(b"  ") {
            let Some(f) = files.last_mut() else {
                return Err(jenny::Error::new(format!(
                    "line {n} is a range, and no file's path comes before it"
                )));
            };
            if r == ALL_LINE.as_bytes() {
                f.all = true;
            } else {
                let rg = parse_range(r)
                    .map_err(|err| jenny::Error::new(format!("line {n}: {}", err)))?;
                f.ranges.push(rg);
            }
            n += 1;
            continue;
        }
        let (p, rest) =
            parse_name(line).map_err(|err| jenny::Error::new(format!("line {n}: {}", err)))?;
        if !rest.is_empty() {
            return Err(jenny::Error::new(format!(
                "line {n}: the path is followed by {}",
                quote_bytes(rest)
            )));
        }
        files.push(File {
            path: p,
            ..File::default()
        });
        n += 1;
    }
    check_canonical(&files)?;
    if format(&files) != data {
        return Err(jenny::Error::new(
            "it isn't as Format writes it: its files, or a file's ranges, are out of order, or two of a file's ranges are one",
        ));
    }
    Ok(canonical(&files))
}

/// What keeps [`canonical`] from taking the maps a file holds, which it
/// would panic on: two maps of one file, and a file both with ranges and
/// depending on all inputs. Go: canonical.
fn check_canonical(files: &[File]) -> Result<(), jenny::Error> {
    let mut seen = HashSet::new();
    for f in files {
        if !seen.insert(f.path.as_slice()) {
            return Err(jenny::Error::new(format!(
                "it maps {} twice",
                quote_bytes(&f.path)
            )));
        }
        if f.all && !f.ranges.is_empty() {
            return Err(jenny::Error::new(format!(
                "{} depends on all inputs, and has ranges",
                quote_bytes(&f.path)
            )));
        }
    }
    Ok(())
}

/// Reads a range line, less its indent. Go: parseRange.
fn parse_range(s: &[u8]) -> Result<Range, jenny::Error> {
    let (section, rest) = parse_name(s)?;
    let mut r = Range {
        section,
        ..Range::default()
    };
    if rest.is_empty() {
        return Ok(r);
    }
    let lines = rest.strip_prefix(b":");
    let dash = lines.and_then(|l| l.iter().position(|&c| c == b'-'));
    let (Some(lines), Some(dash)) = (lines, dash) else {
        return Err(jenny::Error::new(format!(
            "the section is followed by {}, not :<first>-<last>",
            quote_bytes(rest)
        )));
    };
    r.start = number(&lines[..dash])?;
    r.end = number(&lines[dash + 1..])?;
    if r.end < r.start {
        return Err(jenny::Error::new(format!(
            "its last line, {}, is before its first, {}",
            r.end, r.start
        )));
    }
    Ok(r)
}

/// Reads a line number: decimal, from 1, with no sign and no leading zero.
/// Go: number, by strconv.Atoi, and the check that strconv.Itoa gives the
/// text back.
fn number(s: &[u8]) -> Result<usize, jenny::Error> {
    let n = std::str::from_utf8(s)
        .ok()
        .and_then(|t| t.parse::<i64>().ok().filter(|n| n.to_string() == t));
    match n {
        Some(n) if n >= 1 => Ok(n as usize),
        _ => Err(jenny::Error::new(format!(
            "{} is no line number",
            quote_bytes(s)
        ))),
    }
}

/// Reads a name at the start of `s`, quoted or plain, and returns what
/// follows it. A plain name runs to the first colon. Go: parseName.
fn parse_name(s: &[u8]) -> Result<(Vec<u8>, &[u8]), jenny::Error> {
    if s.starts_with(b"\"") {
        let Some((n, len)) = unquote_prefix(s) else {
            return Err(jenny::Error::new(format!(
                "{} opens a quote it doesn't close",
                quote_bytes(s)
            )));
        };
        if n.is_empty() {
            return Err(jenny::Error::new(
                "\"\" names nothing, and a path or a section is never empty",
            ));
        }
        return Ok((n, &s[len..]));
    }
    let (n, rest) = match s.iter().position(|&c| c == b':') {
        Some(i) => (&s[..i], &s[i..]),
        None => (s, &[][..]),
    };
    if !plain(n) {
        return Err(jenny::Error::new(format!(
            "{} is neither a plain name nor a quoted one",
            quote_bytes(n)
        )));
    }
    Ok((n.to_vec(), rest))
}

/// The Go string literal at the start of `s`, a double-quoted one: its
/// value and its length, or `None` when `s` starts with none. Go:
/// strconv.QuotedPrefix, whose prefix strconv.Unquote reads, both by
/// strconv.unquote, of which this ports the double-quoted case.
fn unquote_prefix(s: &[u8]) -> Option<(Vec<u8>, usize)> {
    if s.len() < 2 || s[0] != b'"' {
        return None;
    }
    // The position after the terminating quote, which may be wrong if
    // escape sequences are present.
    let end = s[1..].iter().position(|&c| c == b'"')? + 2;
    // Handle quoted strings without any escape sequences.
    let body = &s[1..end - 1];
    if !body.contains(&b'\\') && !body.contains(&b'\n') && std::str::from_utf8(body).is_ok() {
        return Some((body.to_vec(), end));
    }
    // Handle quoted strings with escape sequences.
    let mut buf = Vec::new();
    let mut rest = &s[1..];
    while !rest.is_empty() && rest[0] != b'"' {
        // Process the next character, rejecting any unescaped newline
        // characters which are invalid.
        if rest[0] == b'\n' {
            return None;
        }
        let (r, multibyte, rem) = unquote_char(rest, b'"').ok()?;
        rest = rem;
        if r < 0x80 || !multibyte {
            buf.push(r as u8);
        } else {
            utf8::push_char(&mut buf, r);
        }
    }
    // Verify that the string ends with a terminating quote.
    if rest.is_empty() {
        return None;
    }
    Some((buf, s.len() - rest.len() + 1))
}

#[cfg(test)]
mod revmap_test;
