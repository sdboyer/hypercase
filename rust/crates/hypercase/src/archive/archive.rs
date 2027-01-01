// Ported from github.com/sdboyer/hypercase/archive/archive.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;

use jenny::quote::{quote, quote_bytes};

use super::sections::{line_string, lines, parse_flaws_in, parse_gaps_in, parse_properties_in};
use super::variants::variant_order;
use super::{
    DECLINED, DELETE, InputId, InputKind, NameError, TestId, View, parse_member, split_input,
    valid_name,
};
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
/// succeeds; [`Archive::check`] reports problems of the archive's form. An
/// archive's file has only what people write, so the Archive parse returns
/// has no hypercase's out/ or via/ files, and
/// [`CheckedArchive::variants`] lists none of the perturbations' variants:
/// [`snapshot::read_merged`](crate::snapshot::read_merged) reads the
/// archive with them. Go: Parse, whose comment and sections share the bytes
/// parsed; here each owns a copy.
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
    /// section order. An archive with a problem of form runs no hypercases, and
    /// no update writes its hypercases' files. It takes each section's name
    /// apart with [`parse_member`], whose refusal is the section's problem,
    /// and refuses a section an update writes, which is a member of a packed
    /// file in a harness directory, under `testdata/hypercase/`, since an
    /// archive is what people write. Go: Check, which returns the problems
    /// alone.
    pub fn check(&self) -> Result<CheckedArchive, Vec<Problem>> {
        self.checked(false)
    }

    /// Checks the form of an archive in memory that has sections an update
    /// writes, as [`Archive::check`] does, but refuses none of those: a
    /// perturbation's variant as a run makes it, or an archive merged with
    /// the members of packed files. It refuses a perturbation's declined
    /// section that isn't UTF-8, since a reason, which
    /// [`check_declined`](super::check_declined) judges, is text. Go:
    /// CheckWithWritten, which returns the problems alone.
    pub fn check_with_written(&self) -> Result<CheckedArchive, Vec<Problem>> {
        self.checked(true)
    }

    /// The archive, checked, or its problems of form, as [`Archive::problems`]
    /// gives them.
    fn checked(&self, written: bool) -> Result<CheckedArchive, Vec<Problem>> {
        let ps = self.problems(written);
        if ps.is_empty() {
            return Ok(CheckedArchive {
                archive: self.clone(),
            });
        }
        Err(ps)
    }

    /// The problems of the archive's form, in section order, a section an
    /// update writes among them unless `written` says the archive may have
    /// those. Go: check.
    fn problems(&self, written: bool) -> Vec<Problem> {
        let mut ps = Vec::new();
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for s in &self.sections {
            if !seen.insert(s.name.as_str()) {
                ps.push(problem(&s.name, "the section appears twice".to_owned()));
                continue;
            }
            let m = parse_member(&s.name);
            if !matches!(m, Err(NameError::NotPath)) {
                names.push(s.name.clone());
            }
            let m = match m {
                Ok(m) => m,
                Err(err) => {
                    ps.push(problem(&s.name, err.to_string()));
                    continue;
                }
            };
            if !written && !m.hand_written() {
                ps.push(problem(
                    &s.name,
                    "it goes in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write".to_owned(),
                ));
                continue;
            }
            match m.top() {
                FLAWS => ps.extend(parse_flaws_in(&s.name, &s.data).1),
                PROPERTIES => ps.extend(parse_properties_in(&s.name, &s.data).1),
                GAPS => ps.extend(parse_gaps_in(&s.name, &s.data).1),
                DECLINED if std::str::from_utf8(&s.data).is_err() => ps.push(problem(
                    &s.name,
                    "the section isn't UTF-8: a declined section is a reason, which is text"
                        .to_owned(),
                )),
                _ => {}
            }
        }
        ps.extend(conflicts(&names));
        ps.extend(unpackable(&names));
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

/// The directory name reserved for corpus checks' findings, checks/ in the
/// harness directory of the package that owns the checks, beside its corpus
/// directories, so no corpus directory has it.
pub const CHECKS_DIR: &str = "checks";

/// The directory name reserved for a repository's registries,
/// testdata/hypercase/ at its top, which may be a corpus root, so no corpus
/// directory has it, and the archive walk of every corpus root passes over
/// its testdata/hypercase/. Go: RegistriesDir.
pub const REGISTRIES_DIR: &str = "hypercase";

/// Whether `s` is a name a corpus's directory may have: one the naming
/// rule accepts, other than [`CHECKS_DIR`] and [`REGISTRIES_DIR`].
/// Registration refuses any other directory of a corpus type or of a
/// suite's corpus. Go: ValidCorpusDir.
pub fn valid_corpus_dir(s: &str) -> bool {
    valid_name(s) && s != CHECKS_DIR && s != REGISTRIES_DIR
}

/// What a reserved directory name, [`CHECKS_DIR`] or [`REGISTRIES_DIR`],
/// is reserved for, in a refusal of a corpus's directory of that name. Go:
/// ReservedFor.
pub fn reserved_for(dir: &str) -> &'static str {
    if dir == REGISTRIES_DIR {
        return "the repository's registries";
    }
    "corpus checks' findings"
}

/// The closed set. Go: topLevel.
pub(super) const TOP_LEVEL: [&str; 8] =
    [IN, OUT, VIA, FLAWS, PROPERTIES, GAPS, VARIANT, PERTURBATION];

/// Go: strings.Cut, of which the found flag is dropped.
pub(super) fn cut<'a>(s: &'a str, sep: &str) -> (&'a str, &'a str) {
    s.split_once(sep).unwrap_or((s, ""))
}

/// Whether a section of the given name is written by a person and never
/// touched by an update, as [`Member::hand_written`](super::Member::hand_written)
/// says. The answer depends on the name alone. A name [`parse_member`]
/// refuses is no section's of an archive the check passes, so it is
/// neither.
pub fn hand_written(name: &str) -> bool {
    parse_member(name).is_ok_and(|m| m.hand_written())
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

/// The problems of form that the sections of a file morphism's product
/// would have: the product's files are at paths in its input view, and its
/// sections are `via/<morphism>/<lang>/<path>`, in the input `id`. It
/// reports a file outside any tree or in the tree params, one that is also
/// the directory of another, and one [`unpackable`] reports. Go: CheckVia.
pub fn check_via(id: &InputId, morphism: &TestId, paths: &[String]) -> Vec<Problem> {
    let mut ps = Vec::new();
    let mut names = Vec::new();
    for p in paths {
        let name = id.via(morphism, p).to_string();
        if let Err(err) = parse_member(&name) {
            ps.push(problem(&name, err.to_string()));
        }
        names.push(name);
    }
    ps.extend(conflicts(&names));
    ps.extend(unpackable(&names));
    ps
}

pub(super) fn top_level_list() -> String {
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
                ps.push(problem(&d, format!("it is also the directory of {n}")));
                break;
            }
            d = jenny::fs::dir(&d);
        }
    }
    ps
}

/// Each of `names`, section names, that a packed file can't have the member
/// of, quoted: a name with a newline, which would end the member's header.
/// A name that isn't UTF-8, which Go's twin reports too, is no `String`.
/// Go: Unpackable.
pub fn unpackable(names: &[String]) -> Vec<Problem> {
    names
        .iter()
        .filter(|n| n.contains('\n'))
        .map(|n| {
            problem(
                &quote(n),
                "a packed file can't have a member of that name: it has a newline, which would end the member's header".to_owned(),
            )
        })
        .collect()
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

    /// The archive with every update-written section in its place, as an
    /// archive merged with the members of packed files orders them.
    /// The base comes first: its hand-written sections in the order
    /// written, then via/ and out/, each sorted by name. Each hand-written variant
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
        let mut groups: HashMap<InputId, Group> = HashMap::new();
        let mut perturbations = Vec::new();
        for s in &self.sections {
            // A name the grammar refuses, which only an archive the check
            // refuses has, sits with the hand-written sections of the input
            // its first elements name.
            let (id, _) = split_input(&s.name);
            let g = groups.entry(id.clone()).or_insert_with(|| {
                if id.kind() == Some(InputKind::Perturbation) {
                    perturbations.push(id.clone());
                }
                Group::default()
            });
            let to = match parse_member(&s.name) {
                Err(_) => &mut g.hand,
                Ok(m) if m.hand_written() => &mut g.hand,
                Ok(m) => match m.top() {
                    IN => &mut g.r#in,
                    DELETE => &mut g.del,
                    DECLINED => &mut g.declined,
                    VIA => &mut g.via,
                    _ => &mut g.out,
                },
            };
            to.push(s.clone());
        }
        let mut order = vec![InputId::BASE];
        for n in variant_order(self) {
            order.push(InputId::variant(&n));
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
