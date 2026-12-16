// Ported from github.com/sdboyer/hypercase/archive/variants.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, HashMap, HashSet};

use jenny::fs::valid_path;
use jenny::quote::{quote, quote_bytes};

use super::archive::{blank, check_in, check_out, check_via_name, cut, line_strings, problem};
use super::outcome::one_line;
use super::{
    Archive, CheckedArchive, FLAWS, GAPS, Gap, IN, NAME_RULE, OUT, PERTURBATION, PROPERTIES,
    Problem, Section, Statement, VARIANT, VIA, View, check_description, hand_written, holds,
    parse_flaws_in, parse_gaps_in, parse_properties_in, valid_name,
};

/// The sections of a variant below its name, beside in/ and out/: about
/// describes a hand-written variant, delete lists the base's paths a
/// variant removes, and declined says why a perturbation declines the base,
/// where it makes no variant of it.
pub const ABOUT: &str = "about";
pub const DELETE: &str = "delete";
pub const DECLINED: &str = "declined";

/// The kind of an input an archive has beside its base. Go: the strings
/// archive.Variant and archive.Perturbation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InputKind {
    /// A hand-written variant, under `variant/<name>/`.
    Variant,
    /// A perturbation's variant, under `perturbation/<name>/`.
    Perturbation,
}

impl InputKind {
    /// The kind's top-level name: [`VARIANT`](super::VARIANT) or
    /// [`PERTURBATION`](super::PERTURBATION).
    pub fn as_str(self) -> &'static str {
        match self {
            InputKind::Variant => super::VARIANT,
            InputKind::Perturbation => super::PERTURBATION,
        }
    }
}

/// An input an archive has beside its base: a hand-written variant, under
/// `variant/<name>/`, or a perturbation's, under `perturbation/<name>/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantInput {
    pub kind: InputKind,
    pub name: String,
    /// The variant's in/ files, by their paths in the input view.
    pub overlay: BTreeMap<String, Vec<u8>>,
    /// The base's paths the variant removes, in the order written. A line
    /// of the delete section that isn't UTF-8 reads with U+FFFD in place of
    /// each invalid sequence, so it names a path the base lacks, where Go's
    /// names no path.
    pub delete: Vec<String>,
    /// That [`CheckedArchive::variants`] read a delete section that lists
    /// no path. A VariantInput made otherwise has none.
    pub(crate) empty_delete: bool,
    /// That the archive holds the variant's in/ or delete. A perturbation's
    /// variant without them is one its perturbation doesn't make: the archive
    /// holds its declined section, which records why, or the outputs it
    /// left, or both.
    pub inputs: bool,
    /// A hand-written variant's own about, flaws, properties and gaps. A
    /// perturbation's variant has none of them.
    pub about: Vec<u8>,
    pub flaws: Vec<String>,
    pub properties: Vec<Statement>,
    pub gaps: Vec<Gap>,
}

impl VariantInput {
    /// A variant of the given kind and name with nothing in it. Go: the
    /// VariantInput literal of Variants.
    fn new(kind: InputKind, name: &str) -> VariantInput {
        VariantInput {
            kind,
            name: name.to_owned(),
            overlay: BTreeMap::new(),
            delete: Vec::new(),
            empty_delete: false,
            inputs: false,
            about: Vec::new(),
            flaws: Vec::new(),
            properties: Vec::new(),
            gaps: Vec::new(),
        }
    }

    /// The variant's name as the subtests and the report give it, after
    /// its archive's name: `variant/<name>` or `perturbation/<name>`.
    pub fn input(&self) -> String {
        format!("{}/{}", self.kind.as_str(), self.name)
    }

    /// The prefix of the variant's sections: `variant/<name>/` or
    /// `perturbation/<name>/`.
    pub fn prefix(&self) -> String {
        format!("{}/", self.input())
    }
}

/// Splits a section's name into the input it belongs to, its kind and
/// name, and its name within the input's sections. For the base's
/// sections, the input is `None`.
pub fn split_input(section: &str) -> (Option<(InputKind, &str)>, &str) {
    let (top, r) = cut(section, "/");
    let kind = match top {
        VARIANT => InputKind::Variant,
        PERTURBATION => InputKind::Perturbation,
        _ => return (None, section),
    };
    let (name, rest) = cut(r, "/");
    (Some((kind, name)), rest)
}

/// The base's input view, as files by path. Go: Archive.baseFiles.
fn base_files(a: &Archive) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for s in &a.sections {
        if let (None, rest) = split_input(&s.name)
            && let Some(p) = rest.strip_prefix("in/")
        {
            files.insert(p.to_owned(), s.data.clone());
        }
    }
    files
}

/// The archive's variants: the hand-written ones in the order written,
/// then the perturbations' by name. Go: Archive.Variants. The report reads
/// an archive whose form it doesn't check, as Go's does, so the crate reads
/// any archive's variants here.
pub(crate) fn variants(a: &Archive) -> Vec<VariantInput> {
    let mut by_input: HashMap<(InputKind, &str), VariantInput> = HashMap::new();
    let mut order = Vec::new();
    for kind in [InputKind::Variant, InputKind::Perturbation] {
        let mut names = Vec::new();
        for s in &a.sections {
            if let (Some((k, name)), _) = split_input(&s.name)
                && k == kind
                && !by_input.contains_key(&(kind, name))
            {
                by_input.insert((kind, name), VariantInput::new(kind, name));
                names.push(name.to_owned());
            }
        }
        if kind == InputKind::Perturbation {
            names.sort();
        } else {
            names = variant_order(a);
        }
        for n in names {
            order.push((kind, n));
        }
    }
    for s in &a.sections {
        let (Some(input), rest) = split_input(&s.name) else {
            continue;
        };
        let Some(v) = by_input.get_mut(&input) else {
            continue;
        };
        let (top, _) = cut(rest, "/");
        if top == IN {
            let p = rest.strip_prefix("in/").unwrap_or(rest);
            v.overlay.insert(p.to_owned(), s.data.clone());
            v.inputs = true;
        } else if rest == DELETE {
            v.delete = line_strings(&s.data);
            v.empty_delete = v.delete.is_empty();
            v.inputs = true;
        } else if rest == ABOUT {
            v.about = s.data.clone();
        } else if rest == FLAWS {
            v.flaws = parse_flaws_in(&s.name, &s.data).0;
        } else if rest == PROPERTIES {
            v.properties = parse_properties_in(&s.name, &s.data).0;
        } else if rest == GAPS {
            v.gaps = parse_gaps_in(&s.name, &s.data).0;
        }
    }
    order
        .iter()
        .map(|(kind, name)| {
            by_input
                .remove(&(*kind, name.as_str()))
                .expect("a variant of each name the archive holds")
        })
        .collect()
}

impl CheckedArchive {
    /// The archive's variants: the hand-written ones in the order written,
    /// then the perturbations' by name. Go: Archive.Variants, meant for an
    /// archive Check passes.
    pub fn variants(&self) -> Vec<VariantInput> {
        variants(self.archive())
    }
}

/// The names of the hand-written variants: those with hand-written
/// sections in the order of their first, then any others, which hold only
/// update-written sections, by name. Go: Archive.variantOrder.
pub(super) fn variant_order(a: &Archive) -> Vec<String> {
    let mut names = Vec::new();
    let mut seen = HashSet::new();
    for s in &a.sections {
        if let (Some((InputKind::Variant, name)), _) = split_input(&s.name)
            && hand_written(&s.name)
            && seen.insert(name)
        {
            names.push(name.to_owned());
        }
    }
    let mut rest = Vec::new();
    for s in &a.sections {
        if let (Some((InputKind::Variant, name)), _) = split_input(&s.name)
            && seen.insert(name)
        {
            rest.push(name.to_owned());
        }
    }
    rest.sort();
    names.extend(rest);
    names
}

/// An archive's base input view, read once, from which the views of its
/// variants and the sections that record them are made.
#[derive(Clone, Debug, Default)]
pub struct Base {
    files: BTreeMap<String, Vec<u8>>,
}

impl Archive {
    /// Reads the archive's base input view.
    pub fn base(&self) -> Base {
        Base {
            files: base_files(self),
        }
    }
}

impl Base {
    /// The base's input view.
    pub fn view(&self) -> View {
        View::new(self.files.clone())
    }

    /// A variant's input view: the base's, with the overlay laid over it
    /// path by path and the deleted paths removed.
    pub fn variant_view(&self, v: &VariantInput) -> View {
        View::new(variant_files(&self.files, v))
    }

    /// The sections that record a variant of the base whose input view is
    /// `view`: its in/ sections, for each path whose bytes differ from the
    /// base's or that the base lacks, sorted, then its delete section, for
    /// the base's paths the view lacks. Equal views give no sections.
    pub fn variant_sections(
        &self,
        kind: InputKind,
        name: &str,
        view: &BTreeMap<String, Vec<u8>>,
    ) -> Vec<Section> {
        let prefix = format!("{}/{name}/", kind.as_str());
        let mut ss = Vec::new();
        for (p, data) in view {
            if self.files.get(p) != Some(data) {
                ss.push(Section {
                    name: format!("{prefix}{IN}/{p}"),
                    data: data.clone(),
                });
            }
        }
        let gone: Vec<&str> = self
            .files
            .keys()
            .filter(|p| !view.contains_key(*p))
            .map(String::as_str)
            .collect();
        if !gone.is_empty() {
            ss.push(Section {
                name: format!("{prefix}{DELETE}"),
                data: format!("{}\n", gone.join("\n")).into_bytes(),
            });
        }
        ss
    }

    /// The input view the committed inputs of a perturbation's variant, `v`,
    /// make: the base's, with the inputs laid over it and the deleted paths
    /// removed. If they make none, it returns what leaves them none: a
    /// delete section that is empty, or that holds a line that is no path
    /// of the view or a path twice, and a view that no file tree holds. A
    /// delete line naming a path the base lacks, or one the inputs lay
    /// over, still leaves a view, which the package that owns the perturbation
    /// judges against what the perturbation makes.
    pub fn input_view(&self, v: &VariantInput) -> (Option<View>, Vec<Problem>) {
        let ps = check_delete(v, &self.files);
        if !ps.is_empty() {
            return (None, ps);
        }
        let files = variant_files(&self.files, v);
        let ps = check_nested(v, &files);
        if !ps.is_empty() {
            return (None, ps);
        }
        (Some(View::new(files)), Vec::new())
    }
}

/// The base's files with the variant's laid over them and its deleted
/// paths removed. Go: variantFiles.
fn variant_files(base: &BTreeMap<String, Vec<u8>>, v: &VariantInput) -> BTreeMap<String, Vec<u8>> {
    let mut files = base.clone();
    for (p, data) in &v.overlay {
        files.insert(p.clone(), data.clone());
    }
    for p in &v.delete {
        files.remove(p);
    }
    files
}

/// What makes a reason one that a perturbation's declined section can't hold
/// as its one line: a reason is one line, not empty, with no space at
/// either end, and is kept as written, so no line shaped like a section
/// marker. The reason is bytes, as a Go string
/// is, so one that isn't UTF-8 is judged as Go judges it.
pub fn check_declined(reason: impl AsRef<[u8]>) -> Result<(), jenny::Error> {
    let reason = reason.as_ref();
    if !one_line(reason) {
        return Err(jenny::Error::new(format!(
            "{} can't be held in a declined section: a reason is one line, not empty, with no space at either end",
            quote_bytes(reason)
        )));
    }
    if let Err(err) = holds(&[reason, b"\n"].concat()) {
        return Err(jenny::Error::new(format!(
            "{} can't be held in a declined section: {}",
            quote_bytes(reason),
            err
        )));
    }
    Ok(())
}

/// The problems of one section of a variant: `rest` is its name below
/// `variant/<name>/` or `perturbation/<name>/`. Go: checkVariant.
pub(super) fn check_variant(s: &Section, kind: InputKind, name: &str, rest: &str) -> Vec<Problem> {
    if !valid_name(name) {
        return vec![problem(
            &s.name,
            format!(
                "the variant's name, {}, breaks the naming rule: {NAME_RULE}",
                quote(name)
            ),
        )];
    }
    let (top, below) = cut(rest, "/");
    let variant = kind == InputKind::Variant;
    if rest.is_empty() {
        return vec![problem(
            &s.name,
            format!(
                "a variant's section belongs under its name, as {}/<name>/<section>",
                kind.as_str()
            ),
        )];
    }
    match () {
        _ if top == IN => check_in(&s.name, below),
        _ if top == OUT => check_out(&s.name, below),
        _ if top == VIA => check_via_name(&s.name, below),
        // Checked against the base, with the variant's in/.
        _ if rest == DELETE => Vec::new(),
        // Compared with what the perturbation says, as an outcome is.
        _ if !variant && rest == DECLINED => Vec::new(),
        _ if variant && rest == ABOUT => Vec::new(),
        _ if variant && rest == FLAWS => parse_flaws_in(&s.name, &s.data).1,
        _ if variant && rest == PROPERTIES => parse_properties_in(&s.name, &s.data).1,
        _ if variant && rest == GAPS => parse_gaps_in(&s.name, &s.data).1,
        _ if variant && matches!(top, ABOUT | FLAWS | PROPERTIES | GAPS | DELETE) => vec![problem(
            &s.name,
            format!("{top} is one section, with nothing below it"),
        )],
        _ if variant => vec![problem(
            &s.name,
            format!(
                "{top} is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out"
            ),
        )],
        _ if matches!(top, DELETE | DECLINED) => vec![problem(
            &s.name,
            format!("{top} is one section, with nothing below it"),
        )],
        _ => vec![problem(
            &s.name,
            format!(
                "{top} is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written"
            ),
        )],
    }
}

impl Archive {
    /// The problems of the variants as wholes: a hand-written variant's
    /// delete line the base can't satisfy, and its view equal to the base's
    /// or one no file tree holds; and hand-written sections that don't sit
    /// with their input's. A perturbation's in/ and delete are update-written:
    /// how they differ from what the base now gives, and whether they make
    /// an input view at all, is for the runs to judge and the update of the
    /// module that owns the perturbation to rewrite, never a problem of form,
    /// which no update repairs. See [`Base::input_view`]. Go:
    /// Archive.checkVariants.
    pub(super) fn check_variants(&self) -> Vec<Problem> {
        let mut ps = Vec::new();
        let base = base_files(self);
        for v in variants(self) {
            if !valid_name(&v.name) || v.kind == InputKind::Perturbation {
                continue;
            }
            let dps = check_delete(&v, &base);
            if !dps.is_empty() {
                // A delete it can't satisfy.
                ps.extend(dps);
                continue;
            }
            let view = variant_files(&base, &v);
            if view == base {
                ps.push(problem(
                    &v.input(),
                    "the variant's input view equals the base's; a variant changes a file or two of the base".to_owned(),
                ));
            }
            ps.extend(check_nested(&v, &view));
        }

        // Each input's hand-written sections sit together, the base's first,
        // so an update never moves one.
        let mut seen = HashSet::new();
        let mut last = String::new();
        for s in &self.sections {
            if !hand_written(&s.name) {
                continue;
            }
            let c = match split_input(&s.name).0 {
                Some((kind, name)) => format!("{}/{name}", kind.as_str()),
                None => String::new(),
            };
            if c == last {
            } else if seen.contains(&c) && c.is_empty() {
                ps.push(problem(
                    &s.name,
                    "the base's hand-written section sits after a variant's; the base's hand-written sections come first".to_owned(),
                ));
            } else if seen.contains(&c) {
                ps.push(problem(
                    &s.name,
                    format!(
                        "the section sits apart from {c}'s other hand-written sections; each input's hand-written sections sit together"
                    ),
                ));
            }
            seen.insert(c.clone());
            last = c;
        }
        ps
    }
}

/// The problems of a variant's delete section, if it has one: an empty
/// section, and each line that is no path of the input view or that
/// repeats one. For a hand-written variant, also each line the base can't
/// satisfy: a path the base lacks, or one the variant lays over it. Go:
/// checkDelete.
fn check_delete(v: &VariantInput, base: &BTreeMap<String, Vec<u8>>) -> Vec<Problem> {
    let mut ps = Vec::new();
    let section = format!("{}{DELETE}", v.prefix());
    let mut seen: HashMap<&str, usize> = HashMap::new();
    if v.empty_delete {
        ps.push(problem(
            &section,
            "the section is empty; a variant that removes nothing has no delete section".to_owned(),
        ));
    }
    let variant = v.kind == InputKind::Variant;
    for (i, p) in v.delete.iter().enumerate() {
        let n = i + 1;
        let overlaid = v.overlay.contains_key(p);
        let in_base = base.contains_key(p);
        let msg = if !valid_path(p) || p == "." {
            Some(format!("{} is not a path in the input view", quote(p)))
        } else if let Some(first) = seen.get(p.as_str()) {
            Some(format!("{p} is listed twice, on lines {first} and {n}"))
        } else if variant && !in_base {
            Some(format!("the base has no {p} to remove"))
        } else if variant && overlaid {
            Some(format!(
                "the variant both lays {p} over the base and removes it"
            ))
        } else {
            None
        };
        if let Some(msg) = msg {
            ps.push(Problem {
                section: section.clone(),
                line: n,
                msg,
            });
        }
        seen.insert(p, n);
    }
    ps
}

/// Each path of a variant's input view that is the directory of another.
/// Go: checkNested.
fn check_nested(v: &VariantInput, view: &BTreeMap<String, Vec<u8>>) -> Vec<Problem> {
    nested(view)
        .into_iter()
        .map(|n| problem(&v.input(), format!("the variant's input view holds {n}")))
        .collect()
}

/// Each path of an input view that is the directory of another, as
/// "`<path>`, and `<other>` below it", by the other's path. No file tree holds
/// such a view.
pub fn nested(view: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let mut ns = Vec::new();
    for p in view.keys() {
        // Go: path.Dir, which is filepath.Dir on unix.
        let mut d = jenny::fs::dir(p);
        while d != "." {
            if view.contains_key(&d) {
                ns.push(format!("{d}, and {p} below it"));
                break;
            }
            d = jenny::fs::dir(&d);
        }
    }
    ns
}

impl Archive {
    /// Checks each hand-written variant's about, which describes it.
    pub fn variant_descriptions(&self) -> Vec<Problem> {
        let mut ps = Vec::new();
        for v in variants(self) {
            if v.kind != InputKind::Variant {
                continue;
            }
            let section = format!("{}{ABOUT}", v.prefix());
            if blank(&v.about) {
                ps.push(problem(
                    &section,
                    "the variant has no description: its about section is missing or empty"
                        .to_owned(),
                ));
                continue;
            }
            for mut p in check_description(&v.about) {
                p.section = section.clone();
                p.msg = p
                    .msg
                    .replacen("of the comment", "of the about section", 1)
                    .replacen("the comment is prose", "a description is prose", 1);
                ps.push(p);
            }
        }
        ps
    }
}

#[cfg(test)]
mod variants_test;
