// Ported from github.com/sdboyer/hypercase/archive/archive.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use jenny::fs::valid_path;
use jenny::quote::{quote, quote_bytes};

use super::sections::{line_string, lines, parse_flaws_in, parse_gaps_in, parse_properties_in};
use super::variants::{check_variant, variant_order};
use super::{DECLINED, DELETE, InputKind, View, split_input};
use crate::internal::{txtar, utf8};

/// A parsed archive: its comment, which describes the base, and its
/// sections in file order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    pub comment: Vec<u8>,
    pub sections: Vec<Section>,
}

/// One file of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    pub data: Vec<u8>,
}

/// An archive whose form [`Archive::check`] found no problem in. The
/// runner and strip take only a CheckedArchive, so the readers that are
/// meant for an archive of a sound form, [`CheckedArchive::flaws`],
/// [`CheckedArchive::properties`], [`CheckedArchive::gaps`] and
/// [`CheckedArchive::variants`], read no other. Its field is private, and
/// `check` is the only way to make one.
#[derive(Clone, Debug)]
pub struct CheckedArchive {
    archive: Archive,
}

impl CheckedArchive {
    /// The archive that passed the check.
    pub fn archive(&self) -> &Archive {
        &self.archive
    }
}

/// Parses an archive. txtar has no syntax errors, so parse always
/// succeeds; [`Archive::check`] reports problems of the archive's form.
/// Go: Parse, whose comment and sections share the bytes parsed; here each
/// owns a copy.
pub fn parse(data: &[u8]) -> Archive {
    let ta = txtar::parse(data);
    Archive {
        comment: ta.comment,
        sections: ta
            .files
            .into_iter()
            .map(|f| Section {
                // A section's name is a Rust string, so invalid UTF-8 in
                // a file's name reads as U+FFFD, as txtar parses it.
                name: f.name,
                data: f.data,
            })
            .collect(),
    }
}

impl Archive {
    /// The archive's bytes.
    pub fn format(&self) -> Vec<u8> {
        txtar::format(&txtar::Archive {
            comment: self.comment.clone(),
            files: self
                .sections
                .iter()
                .map(|s| txtar::File {
                    name: s.name.clone(),
                    data: s.data.clone(),
                })
                .collect(),
        })
    }

    /// The named section's data, if the archive has it.
    pub fn section(&self, name: &str) -> Option<&[u8]> {
        self.sections
            .iter()
            .find(|s| s.name == name)
            .map(|s| s.data.as_slice())
    }

    // Go's Archive.Clone, a copy that shares no slices, is the derived
    // Clone.

    /// Checks the archive's form. An archive with no problem of form comes
    /// back as a [`CheckedArchive`]; otherwise its problems come back, in
    /// section order. An archive with a problem of form runs no cases, and
    /// no update writes it. Go: Check, which returns the problems alone.
    pub fn check(&self) -> Result<CheckedArchive, Vec<Problem>> {
        let ps = self.problems();
        if ps.is_empty() {
            return Ok(CheckedArchive {
                archive: self.clone(),
            });
        }
        Err(ps)
    }

    /// The problems of the archive's form, in section order. Go: Check.
    fn problems(&self) -> Vec<Problem> {
        let mut ps = Vec::new();
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for s in &self.sections {
            if !seen.insert(s.name.as_str()) {
                ps.push(problem(&s.name, "the section appears twice".to_owned()));
                continue;
            }
            if !valid_path(&s.name) || s.name == "." {
                ps.push(problem(
                    &s.name,
                    "the name is not a valid slash path".to_owned(),
                ));
                continue;
            }
            names.push(s.name.clone());
            let (top, rest) = cut(&s.name, "/");
            if !TOP_LEVEL.contains(&top) {
                ps.push(problem(
                    &s.name,
                    format!(
                        "{top} is not one of the framework's top-level names ({})",
                        top_level_list()
                    ),
                ));
                continue;
            }
            match top {
                IN => ps.extend(check_in(&s.name, rest)),
                OUT => ps.extend(check_out(&s.name, rest)),
                VIA => ps.extend(check_via_name(&s.name, rest)),
                FLAWS | PROPERTIES | GAPS => {
                    if !rest.is_empty() {
                        ps.push(problem(
                            &s.name,
                            format!("{top} is one section, with nothing below it"),
                        ));
                        continue;
                    }
                    match top {
                        FLAWS => ps.extend(parse_flaws_in(&s.name, &s.data).1),
                        PROPERTIES => ps.extend(parse_properties_in(&s.name, &s.data).1),
                        _ => ps.extend(parse_gaps_in(&s.name, &s.data).1),
                    }
                }
                _ => {
                    // VARIANT or PERTURBATION.
                    let (input, vrest) = split_input(&s.name);
                    let (kind, name) = input.expect("a section under variant/ or perturbation/");
                    ps.extend(check_variant(s, kind, name, vrest));
                }
            }
        }
        ps.extend(conflicts(&names));
        if ps.is_empty() {
            ps = self.check_variants();
        }
        ps
    }
}

/// The framework's top-level names. The top level of an archive is a
/// closed set: any other name is a problem of the archive's form.
pub const IN: &str = "in";
pub const OUT: &str = "out";
pub const VIA: &str = "via";
pub const FLAWS: &str = "flaws";
pub const PROPERTIES: &str = "properties";
pub const GAPS: &str = "gaps";
pub const VARIANT: &str = "variant";
pub const PERTURBATION: &str = "perturbation";

/// The input tree name reserved for parameters, which no archive carries:
/// in/params/ is a problem of the archive's form.
pub const PARAMS_TREE: &str = "params";

/// The directory name reserved for corpus checks' findings,
/// testdata/checks/ in the package that owns the checks, so no corpus
/// directory has it.
pub const CHECKS_DIR: &str = "checks";

/// The closed set. Go: topLevel.
const TOP_LEVEL: [&str; 8] = [IN, OUT, VIA, FLAWS, PROPERTIES, GAPS, VARIANT, PERTURBATION];

/// Go: strings.Cut, of which the found flag is dropped.
pub(super) fn cut<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    s.split_once(sep).unwrap_or((s, ""))
}

/// Go: strings.TrimSuffix.
fn trim_suffix<'a>(s: &'a str, suffix: &str) -> &'a str {
    s.strip_suffix(suffix).unwrap_or(s)
}

/// Whether a section of the given name is written by a person and never
/// touched by an update. The answer depends on the name alone.
pub fn hand_written(name: &str) -> bool {
    let (input, rest) = split_input(name);
    if let Some((InputKind::Perturbation, _)) = input {
        return false;
    }
    let (top, _) = cut(rest, "/");
    !matches!(top, OUT | VIA)
}

/// A problem of an archive's form, or of its description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The section the problem is in, or "" for the comment or the archive
    /// as a whole.
    pub section: String,
    /// The 1-based line within the section, or 0.
    pub line: usize,
    pub msg: String,
}

/// Go: Problem.String.
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.section.is_empty() {
            f.write_str(&self.msg)
        } else if self.line > 0 {
            write!(f, "{}, line {}: {}", self.section, self.line, self.msg)
        } else {
            write!(f, "{}: {}", self.section, self.msg)
        }
    }
}

/// A problem of the named section as a whole.
pub(super) fn problem(section: &str, msg: String) -> Problem {
    Problem {
        section: section.to_owned(),
        line: 0,
        msg,
    }
}

/// The problems of an input's name: `section` is the whole name, and `rest`
/// its part below in/. Go: checkIn.
pub(super) fn check_in(section: &str, rest: &str) -> Vec<Problem> {
    let (tree, file) = cut(rest, "/");
    let prefix = trim_suffix(section, rest);
    if file.is_empty() {
        return vec![problem(
            section,
            format!("an input belongs in a tree, as {prefix}<tree>/<file>"),
        )];
    }
    if tree == PARAMS_TREE {
        return vec![problem(
            section,
            "the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none".to_owned(),
        )];
    }
    Vec::new()
}

/// The problems of an output's name: `section` is the whole name, and
/// `rest` its part below out/. Go: checkOut.
pub(super) fn check_out(section: &str, rest: &str) -> Vec<Problem> {
    let (test, file) = cut(rest, "/");
    if test.is_empty() || file.is_empty() {
        return vec![problem(
            section,
            format!(
                "an output belongs under its test, as {}<test>/<file>",
                trim_suffix(section, rest)
            ),
        )];
    }
    Vec::new()
}

/// The problems of the name of one file of a file converter's product:
/// `section` is the whole name, and `rest` its part below via/, empty for a
/// section named via itself. The product is an input view, laid out as an
/// archive's in/ is. Go: checkVia.
pub(super) fn check_via_name(section: &str, rest: &str) -> Vec<Problem> {
    let mut prefix = trim_suffix(section, rest).to_owned();
    if !prefix.ends_with('/') {
        prefix.push('/');
    }
    let (converter, file) = cut(rest, "/");
    let (tree, below) = cut(file, "/");
    if converter.is_empty() || file.is_empty() {
        return vec![problem(
            section,
            format!("a product belongs under its converter, as {prefix}<converter>/<tree>/<file>"),
        )];
    }
    if below.is_empty() {
        return vec![problem(
            section,
            format!("a product's file belongs in a tree, as {prefix}{converter}/<tree>/<file>"),
        )];
    }
    if tree == PARAMS_TREE {
        return vec![problem(
            section,
            "the tree name params is reserved in every input view, a product's included".to_owned(),
        )];
    }
    Vec::new()
}

/// The problems of form that the sections of a file converter's product
/// would have: the product's files are at paths in its input view, and its
/// sections are `via/<converter>/<path>`, after the prefix of the input's
/// sections. It reports a file outside any tree or in the tree params, and
/// one that is also the directory of another. Go: CheckVia.
pub fn check_via(prefix: &str, converter: &str, paths: &[String]) -> Vec<Problem> {
    let mut ps = Vec::new();
    let mut names = Vec::new();
    for p in paths {
        let name = format!("{prefix}{VIA}/{converter}/{p}");
        ps.extend(check_via_name(&name, &format!("{converter}/{p}")));
        names.push(name);
    }
    ps.extend(conflicts(&names));
    ps
}

fn top_level_list() -> String {
    let names: BTreeSet<&str> = TOP_LEVEL.into_iter().collect();
    names.into_iter().collect::<Vec<_>>().join(", ")
}

/// Each section name that is also a directory of another, which no file
/// tree can hold.
pub fn conflicts(names: &[String]) -> Vec<Problem> {
    let set: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut ps = Vec::new();
    for n in names {
        // Go: path.Dir, which is filepath.Dir on unix.
        let mut d = jenny::fs::dir(n);
        while d != "." {
            if set.contains(d.as_str()) {
                ps.push(problem(
                    &d,
                    format!("the section is also the directory of {n}"),
                ));
                break;
            }
            d = jenny::fs::dir(&d);
        }
    }
    ps
}

impl Archive {
    /// Checks the archive's comment, which describes its base. It is
    /// required, and is prose only.
    pub fn description(&self) -> Vec<Problem> {
        check_description(&self.comment)
    }
}

/// Whether the text is empty once the white space at its ends is trimmed.
/// Go: `len(bytes.TrimSpace(text)) == 0`, whose white space is Unicode's,
/// and of which a byte that is no UTF-8 is none.
pub(super) fn blank(mut text: &[u8]) -> bool {
    while !text.is_empty() {
        let (r, n) = utf8::first_char(text);
        if !r.is_whitespace() {
            return false;
        }
        text = &text[n..];
    }
    true
}

/// Checks a description written in an archive: it is required, and holds
/// no key: value lines.
pub fn check_description(text: &[u8]) -> Vec<Problem> {
    if blank(text) {
        return vec![Problem {
            section: String::new(),
            line: 0,
            msg: "the archive has no description: its comment, the text before the first section, is empty".to_owned(),
        }];
    }
    let mut ps = Vec::new();
    let text = text.strip_suffix(b"\n").unwrap_or(text);
    for (i, line) in text.split(|&c| c == b'\n').enumerate() {
        if key_value(line) {
            ps.push(Problem {
                section: String::new(),
                line: 0,
                msg: format!(
                    "line {} of the comment is a key: value line, and the comment is prose: {}",
                    i + 1,
                    quote_bytes(line)
                ),
            });
        }
    }
    ps
}

/// Whether a line reads as a key: value line, a lowercase key and a colon
/// at its start. A rune of the key that isn't ASCII is none of the bytes
/// it allows, so the bytes are read in place of Go's runes.
fn key_value(line: &[u8]) -> bool {
    let Some(colon) = line.iter().position(|&c| c == b':') else {
        return false;
    };
    let key = &line[..colon];
    if key.is_empty() {
        return false;
    }
    let rest = &line[colon + 1..];
    if !rest.is_empty() && rest[0] != b' ' {
        return false;
    }
    key.iter().enumerate().all(|(i, &c)| {
        c.is_ascii_lowercase() || i > 0 && (c.is_ascii_digit() || c == b'-' || c == b'_')
    })
}

impl Archive {
    /// The base's input view: every section under in/, with the prefix
    /// removed. It reads the base, as [`Archive::base`] does; read the
    /// [`Base`](super::Base) once to make the views of the base and its
    /// variants.
    pub fn view(&self) -> View {
        self.base().view()
    }

    /// The archive's hand-written sections, in the order the file holds
    /// them.
    pub fn hand_written_sections(&self) -> Vec<Section> {
        self.sections
            .iter()
            .filter(|s| hand_written(&s.name))
            .cloned()
            .collect()
    }

    /// The archive with every update-written section in its place. The base
    /// comes first: its hand-written sections in the order written, then
    /// via/ and out/, each sorted by name. Each hand-written variant
    /// follows, in the order written, laid out the same way. Each
    /// perturbation's variant comes last, by the perturbation's name: in/
    /// sorted by name, then delete, then declined, then via/ and out/, each
    /// sorted by name. Where a section goes depends only on names and on
    /// the hand-written sections, never on where it sat.
    pub fn place(&self) -> Archive {
        #[derive(Default)]
        struct Group {
            hand: Vec<Section>,
            r#in: Vec<Section>,
            del: Vec<Section>,
            declined: Vec<Section>,
            via: Vec<Section>,
            out: Vec<Section>,
        }
        let mut groups: HashMap<String, Group> = HashMap::new();
        let mut perturbations = Vec::new();
        for s in &self.sections {
            let (input, rest) = split_input(&s.name);
            let c = match input {
                Some((kind, name)) => format!("{}/{name}", kind.as_str()),
                None => String::new(),
            };
            let g = groups.entry(c.clone()).or_insert_with(|| {
                if let Some((InputKind::Perturbation, _)) = input {
                    perturbations.push(c);
                }
                Group::default()
            });
            let (top, _) = cut(rest, "/");
            let to = if hand_written(&s.name) {
                &mut g.hand
            } else if top == IN {
                &mut g.r#in
            } else if rest == DELETE {
                &mut g.del
            } else if matches!(input, Some((InputKind::Perturbation, _))) && rest == DECLINED {
                &mut g.declined
            } else if top == VIA {
                &mut g.via
            } else {
                &mut g.out
            };
            to.push(s.clone());
        }
        let mut order = vec![String::new()];
        for n in variant_order(self) {
            order.push(format!("{VARIANT}/{n}"));
        }
        perturbations.sort();
        order.extend(perturbations);

        let mut p = Archive {
            comment: self.comment.clone(),
            sections: Vec::new(),
        };
        for c in &order {
            let Some(mut g) = groups.remove(c) else {
                continue;
            };
            for ss in [&mut g.r#in, &mut g.via, &mut g.out] {
                ss.sort_by(|a, b| a.name.cmp(&b.name));
            }
            for ss in [g.hand, g.r#in, g.del, g.declined, g.via, g.out] {
                p.sections.extend(ss);
            }
        }
        p
    }
}

/// Whether the archive's bytes are what an update writes: its
/// update-written sections in their place, in txtar's canonical form.
pub fn placed(data: &[u8]) -> bool {
    parse(data).place().format() == data
}

/// Whether two archives have the same comment and the same hand-written
/// sections, in the same order, byte for byte.
pub fn hand_written_equal(a: &Archive, b: &Archive) -> bool {
    a.comment == b.comment && a.hand_written_sections() == b.hand_written_sections()
}

/// The archive of one section, named `name` and holding `data`, as txtar
/// writes it.
fn one_section(name: &str, data: &[u8]) -> Vec<u8> {
    txtar::format(&txtar::Archive {
        comment: Vec::new(),
        files: vec![txtar::File {
            name: name.to_owned(),
            data: data.to_vec(),
        }],
    })
}

/// Why a section's data can't be held in an archive, if it can't: what an
/// archive holds reads back byte for byte.
pub fn holds(data: &[u8]) -> Result<(), jenny::Error> {
    const NAME: &str = "x";
    let got = parse(&one_section(NAME, data));
    if got.sections.len() == 1 && got.sections[0].name == NAME && got.sections[0].data == data {
        return Ok(());
    }
    if data.last().is_some_and(|&c| c != b'\n') {
        return Err(jenny::Error::new(
            "it has no final newline, which an archive adds",
        ));
    }
    for (i, line) in data.split_inclusive(|&c| c == b'\n').enumerate() {
        let mut marked = b"\n".to_vec();
        marked.extend_from_slice(line);
        if !parse(&marked).sections.is_empty() {
            return Err(jenny::Error::new(format!(
                "its line {} is shaped like a section marker, which starts another section when the archive is read",
                i + 1
            )));
        }
    }
    Err(jenny::Error::new("it doesn't read back as written"))
}

/// Why a section of the given name can't be held in an archive, if it
/// can't: what an archive holds reads back as written, and a name ends at
/// its marker line's end, less the spaces around it.
pub fn holds_name(name: &str) -> Result<(), jenny::Error> {
    let got = parse(&one_section(name, b"x\n"));
    if got.sections.len() == 1 && got.sections[0].name == name {
        return Ok(());
    }
    if name.contains('\n') {
        return Err(jenny::Error::new(
            "its name holds a newline, which ends a section's marker line",
        ));
    }
    if got.sections.len() == 1 {
        return Err(jenny::Error::new(format!(
            "its name reads back as {}, since an archive trims the spaces around a section's name",
            quote(&got.sections[0].name)
        )));
    }
    Err(jenny::Error::new("its name doesn't read back as written"))
}

/// The lines of a section, as Rust strings. Go: lines.
pub(super) fn line_strings(data: &[u8]) -> Vec<String> {
    lines(data).into_iter().map(line_string).collect()
}

#[cfg(test)]
mod archive_test;
