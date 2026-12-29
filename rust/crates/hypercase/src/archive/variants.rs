// Ported from github.com/sdboyer/hypercase/archive/variants.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, HashMap, HashSet};

use jenny::fs::valid_path;
use jenny::quote::{quote, quote_bytes};

use super::archive::{blank, line_strings, problem};
use super::outcome::one_line;
use super::{
    Archive, CheckedArchive, DIFFERENCES, Difference, FLAWS, GAPS, Gap, IN, InputId, InputKind,
    PROPERTIES, Problem, Section, Statement, View, check_description, hand_written, holds,
    parse_differences_in, parse_flaws_in, parse_gaps_in, parse_member, parse_properties_in,
    split_input, valid_name,
};

/// The sections of a variant below its name, beside in/ and out/: about
/// describes a hand-written variant, delete lists the base's paths a
/// variant removes, and declined says why a perturbation declines the base,
/// where it makes no variant of it.
pub const ABOUT: &str = "about";
pub const DELETE: &str = "delete";
pub const DECLINED: &str = "declined";

/// An input an archive has beside its base: a hand-written variant, under
/// `variant/<name>/`, or a perturbation's, under
/// `perturbation/<name>/<lang>/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VariantInput {
    pub id: InputId,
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
    /// A hand-written variant's own about, flaws, properties, gaps and
    /// differences. A perturbation's variant has none of them.
    pub about: Vec<u8>,
    pub flaws: Vec<String>,
    pub properties: Vec<Statement>,
    pub gaps: Vec<Gap>,
    pub differences: Vec<Difference>,
}

impl VariantInput {
    /// The variant `id` with nothing in it. Go: the VariantInput literal
    /// of Variants.
    fn new(id: InputId) -> VariantInput {
        VariantInput {
            id,
            overlay: BTreeMap::new(),
            delete: Vec::new(),
            empty_delete: false,
            inputs: false,
            about: Vec::new(),
            flaws: Vec::new(),
            properties: Vec::new(),
            gaps: Vec::new(),
            differences: Vec::new(),
        }
    }
}

/// The base's input view, as files by path. Go: Archive.baseFiles.
fn base_files(a: &Archive) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    for s in &a.sections {
        if let Ok(m) = parse_member(&s.name)
            && m.input().is_base()
            && m.top() == IN
        {
            files.insert(m.path().to_owned(), s.data.clone());
        }
    }
    files
}

/// The archive's variants: the hand-written ones in the order written,
/// then the perturbations' by name. Go: Archive.Variants. The report reads
/// an archive whose form it doesn't check, as Go's does, so the crate reads
/// any archive's variants here.
pub(crate) fn variants(a: &Archive) -> Vec<VariantInput> {
    let mut by_input: HashMap<InputId, VariantInput> = HashMap::new();
    let mut perturbations = Vec::new();
    for s in &a.sections {
        let (id, _) = split_input(&s.name);
        if id.is_base() {
            continue;
        }
        let v = by_input.entry(id.clone()).or_insert_with(|| {
            if id.kind() == Some(InputKind::Perturbation) {
                perturbations.push(id.clone());
            }
            VariantInput::new(id.clone())
        });
        let Ok(m) = parse_member(&s.name) else {
            continue;
        };
        match m.top() {
            IN => {
                v.overlay.insert(m.path().to_owned(), s.data.clone());
                v.inputs = true;
            }
            DELETE => {
                v.delete = line_strings(&s.data);
                v.empty_delete = v.delete.is_empty();
                v.inputs = true;
            }
            ABOUT => v.about = s.data.clone(),
            FLAWS => v.flaws = parse_flaws_in(&s.name, &s.data).0,
            PROPERTIES => v.properties = parse_properties_in(&s.name, &s.data).0,
            GAPS => v.gaps = parse_gaps_in(&s.name, &s.data).0,
            DIFFERENCES => v.differences = parse_differences_in(&s.name, &s.data).0,
            _ => {}
        }
    }
    let mut vs = Vec::with_capacity(by_input.len());
    for n in variant_order(a) {
        vs.push(
            by_input
                .remove(&InputId::variant(&n))
                .expect("a variant of each name the archive has"),
        );
    }
    perturbations.sort();
    for id in perturbations {
        vs.push(
            by_input
                .remove(&id)
                .expect("a variant of each perturbation the archive has"),
        );
    }
    vs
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
        let (id, _) = split_input(&s.name);
        if id.kind() == Some(InputKind::Variant)
            && hand_written(&s.name)
            && seen.insert(id.name().to_owned())
        {
            names.push(id.name().to_owned());
        }
    }
    let mut rest = Vec::new();
    for s in &a.sections {
        let (id, _) = split_input(&s.name);
        if id.kind() == Some(InputKind::Variant) && seen.insert(id.name().to_owned()) {
            rest.push(id.name().to_owned());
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
    pub fn variant_sections(&self, id: &InputId, view: &BTreeMap<String, Vec<u8>>) -> Vec<Section> {
        let mut ss = Vec::new();
        for (p, data) in view {
            if self.files.get(p) != Some(data) {
                ss.push(Section {
                    name: id.r#in(p).to_string(),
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
                name: id.section(DELETE).to_string(),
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

/// What makes a reason unfit for a perturbation's declined section, whose one
/// line it is: a reason is UTF-8 text, one line, not empty, with no space at
/// either end, and is kept as written, so no line shaped like a section marker.
/// The reason is bytes, as a Go string is, so one that isn't UTF-8 reaches the
/// check, which refuses it, as Go's does. Go: CheckDeclined.
pub fn check_declined(reason: impl AsRef<[u8]>) -> Result<(), jenny::Error> {
    let reason = reason.as_ref();
    if std::str::from_utf8(reason).is_err() {
        return Err(jenny::Error::new(format!(
            "{} can't be a declined section's reason: it isn't UTF-8",
            quote_bytes(reason)
        )));
    }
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
            if !valid_name(v.id.name()) || v.id.kind() == Some(InputKind::Perturbation) {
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
                    &v.id.to_string(),
                    "the variant's input view equals the base's; a variant changes a file or two of the base".to_owned(),
                ));
            }
            ps.extend(check_nested(&v, &view));
        }

        // Each input's hand-written sections sit together, the base's first,
        // so an update never moves one.
        let mut seen = HashSet::new();
        let mut last = InputId::BASE;
        for s in &self.sections {
            if !hand_written(&s.name) {
                continue;
            }
            let (c, _) = split_input(&s.name);
            if c == last {
            } else if seen.contains(&c) && c.is_base() {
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
    let section = v.id.section(DELETE).to_string();
    let mut seen: HashMap<&str, usize> = HashMap::new();
    if v.empty_delete {
        ps.push(problem(
            &section,
            "the section is empty; a variant that removes nothing has no delete section".to_owned(),
        ));
    }
    let variant = v.id.kind() == Some(InputKind::Variant);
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
        .map(|n| {
            problem(
                &v.id.to_string(),
                format!("the variant's input view holds {n}"),
            )
        })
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
            if v.id.kind() != Some(InputKind::Variant) {
                continue;
            }
            let section = v.id.section(ABOUT).to_string();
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
