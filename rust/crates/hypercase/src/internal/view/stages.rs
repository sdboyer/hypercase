// Ported from github.com/sdboyer/hypercase/internal/view/stages.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::{
    Hypercase, Input, InputFile, MORPHISM, Model, Output, Range, Row, Section, Test, Text,
    hypercase_at, new_variant, row_key, rows_by_input, sections_of, variant_of, variant_rows,
};
use crate::archive::{HypercaseId, IN, InputId, TestId, VIA};
use crate::internal::{diff, json, registry};

#[cfg(test)]
pub(crate) mod stages_test;

/// The kind of an archive's input: its base's input view, its `in/`
/// sections. Go: StageInput.
pub const STAGE_INPUT: &str = "input";
/// The kind of a variant's input view: the base's with the variant's own
/// `in/` sections laid over it, less what it deletes. Go: StageVariant.
pub const STAGE_VARIANT: &str = "variant";
/// The kind of a morphism's hypercase: a file morphism's product, under
/// `via/<morphism>/`, which is the input view of the tests past it, then
/// what its hypercase wrote under `out/<morphism>/`, its declared
/// outputs, a value morphism's rendering of its product and its error
/// among them. One run writes both, so they are one stage. Go:
/// StageMorphism.
pub const STAGE_MORPHISM: &str = "morphism";
/// The kind of a suite's outputs, under `out/<suite>/`. Go:
/// StageTest.
pub const STAGE_TEST: &str = "test";

/// One place a hypercase's input passes through on its way to its test's
/// outputs: the archive's input, the variant's, each morphism's on the
/// test's path, and the test's outputs. A row's stages are those of its
/// hypercases' paths, each once, in the order the first path that passes each
/// reaches it: a morphism's stage is the same on every path through it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stage {
    /// Names the stage among its row's: `in` for the input, the variant's
    /// prefix less its slash (`variant/<name>` or
    /// `perturbation/<name>/<lang>`), and `out/<test>/<lang>` for a
    /// morphism's or a suite's hypercase.
    pub id: String,
    pub kind: String,
    /// The variant's name, or the test's, or empty for the input.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// The morphism or the suite whose hypercase the stage shows, or empty for
    /// the input and the variant.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub test: String,
    /// The stage's files, by path.
    pub files: Vec<StageFile>,
    /// Under the changes view, the files the stage had at the base and
    /// lacks at the head, each removed, by path: a page shows what the stage
    /// lost beside what it has. [`Model::add_since`] fills them.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: Vec<FileDiff>,
    /// The section of the test's error.txt, where its hypercase wrote one, or
    /// empty.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub error: String,
    /// A value morphism's stage whose hypercase wrote no file of its own: none
    /// but its error.txt, its stderr.txt or its failure. A value
    /// morphism's product is a value no archive commits, so its stage
    /// shows what its hypercase wrote with WriteFile, or, where it wrote
    /// nothing, the morphism alone. A file morphism's product is its
    /// stage's, so its stage is never opaque.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub opaque: bool,
    /// What a stage's files are laid out as: `input` for an input view, the
    /// archive's or a variant's, which share the corpus's layout; and
    /// otherwise `files:`, then a line for each file of its product's, where
    /// it has a product's, each as `via ` and its path, as the tests past
    /// the morphism read them, or else for each of its files, by its path,
    /// so no other stage's is an input view's. Stages with one layout can be
    /// diffed file by file, each file of either: a file morphism's hypercase's
    /// own files then differ as they may, as one that only one stage has is
    /// added or removed.
    pub layout: String,
    /// For each stage before this one on some path of the row with the same
    /// layout, by the order of the paths, how this stage's files differ
    /// from that one's, but where neither has files, which leaves nothing
    /// to diff.
    pub same: Vec<StageDiff>,
}

/// One file of a stage: its path in the stage, and the archive section that
/// commits it. `product` records a file of a file morphism's product, by
/// its path under `via/<morphism>/`, which the tests past the morphism
/// read; any other file of a morphism's stage is its hypercase's own, by its
/// path under `out/<morphism>/`. A file is one stage's by its
/// path and whether it is a product's, so a product's file and a hypercase's own
/// file of one path are two.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StageFile {
    pub path: String,
    pub section: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub product: bool,
    /// The description of the output declaration of the file's test that
    /// its path matches, a morphism's product declaration for a file of
    /// its product, or empty where the file is an input view's, or where no
    /// declaration, or more than one, matches it, as
    /// [`registry::one_match`](crate::internal::registry::one_match)
    /// decides.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub description: Text,
    /// For each stage before this one on a path of the row, by its ID, the
    /// files of it that this file comes from, as its inputs map says,
    /// composed through the stages between: a file that comes from lines of
    /// a file morphism's product comes from the lines of the input that
    /// the product's file comes from. An inputs map is a file's, not a
    /// line's, so through a stage, a file comes from the whole of the lines
    /// its source there comes from. A stage none of whose files this one
    /// comes from is absent. Go: nil, written `null`, for a file of a stage
    /// no path composes.
    pub from: Option<BTreeMap<String, Vec<Source>>>,
    /// Under the changes view, how the file differs from the file of its
    /// path in the same stage at the base, or `None` where the two have the
    /// same bytes. [`Model::add_since`] fills it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub since: Option<FileDiff>,
}

/// A file of an earlier stage that a file comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    /// The file's index among its stage's files.
    pub file: usize,
    /// Its lines the file comes from, as runs `[first, last]` from 1, in
    /// order, or none where it comes from the whole file.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub lines: Vec<[usize; 2]>,
    /// For a file of a value morphism's stage, which no later file's
    /// inputs map names, the stage at which the two meet: the morphism's
    /// input view, some of whose lines both come from. The file is then a
    /// source as a whole. It is empty for a source an inputs map names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub at: String,
}

/// How a stage's files differ from an earlier stage's of the same layout:
/// each path either has whose bytes differ, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StageDiff {
    pub stage: String,
    pub files: Vec<FileDiff>,
}

/// One file's diff between two stages, by its path and whether it is a
/// product's, as a [`StageFile`] is: `how` is added, for a file only the
/// later stage has, removed, for one only the earlier has, or changed.
/// `diff` is the later file's lines' diff from the earlier's, where both
/// are text, and empty where either isn't, as no line diff shows such a
/// file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub product: bool,
    pub how: String,
    pub diff: LineDiff,
}

/// How a file's lines differ from an earlier file's, as a page marks it on
/// the later one: the runs of its lines the earlier lacks, and the runs of
/// the earlier's it lacks, each with its text and where it sits in the
/// later file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LineDiff {
    /// The later file's lines the earlier lacks, as runs `[first, last]`
    /// from 1.
    pub added: Vec<[usize; 2]>,
    /// The earlier file's lines the later lacks, by run.
    pub removed: Vec<Removed>,
}

/// A run of lines of an earlier file that a later one lacks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Removed {
    /// The later file's line the run comes just before, from 1, or one past
    /// its last line for a run at its end.
    pub at: usize,
    /// The run's first line in the earlier file.
    pub from: usize,
    /// The run's lines, as a diff shows them: without their newlines,
    /// quoted where they have a control character.
    pub lines: Vec<String>,
}

/// How `b`'s lines differ from `a`'s. Go: NewLineDiff.
pub fn new_line_diff(a: &[u8], b: &[u8]) -> LineDiff {
    let mut d = LineDiff::default();
    let lines = diff::split_lines(a);
    for r in diff::changed(a, b) {
        if r.kind == b'+' {
            d.added.push([r.b, r.b + r.n - 1]);
            continue;
        }
        d.removed.push(Removed {
            at: r.b,
            from: r.a,
            lines: (0..r.n)
                .map(|k| diff::display_bytes(lines[r.a - 1 + k]))
                .collect(),
        });
    }
    d
}

/// Files a morphism's hypercase can have though it wrote none itself: inputs is
/// among a hypercase's files where the run doesn't run it, as one committed
/// beside it is a file the run fails. Go: framework.
const FRAMEWORK: [&str; 4] = ["error.txt", "stderr.txt", "failure", "inputs"];

/// The section a model lacks: Go's zero Section, which a lookup of a name
/// its map lacks gives.
static NO_SECTION: Section = Section {
    name: String::new(),
    data: String::new(),
    base64: false,
    dropped: false,
};

/// The section of an archive's by name, or [`NO_SECTION`] where the
/// archive, or the section, is missing. Go: `secs[name]`.
fn section<'s>(secs: Option<&BTreeMap<&str, &'s Section>>, name: &str) -> &'s Section {
    secs.and_then(|s| s.get(name).copied())
        .unwrap_or(&NO_SECTION)
}

/// Each archive's sections by name, by the archive's path.
type Sections<'m> = BTreeMap<&'m str, BTreeMap<&'m str, &'m Section>>;

/// Each archive's sections by name, as [`sections_of`] gives them, with
/// those the loader dropped among them, as a hypercase lists an inputs file it
/// drops. Go: allSections, in changes.go.
fn all_sections(m: &Model) -> Sections<'_> {
    let mut secs = BTreeMap::new();
    for a in &m.archives {
        let s = a
            .sections
            .iter()
            .map(|sec| (sec.name.as_str(), sec))
            .collect();
        secs.insert(a.path.as_str(), s);
    }
    secs
}

impl Model {
    /// Gives each row its stages, and each of its hypercases its paths and its
    /// address, from the rows, the tests and the archives' sections. Go:
    /// Model.AddStages.
    pub fn add_stages(&mut self) {
        // Each row's stages, and each of its hypercases' paths, which the rows
        // are given after: a row's stager reads the model.
        let built: Vec<Vec<(Vec<Stage>, Vec<Vec<Vec<String>>>)>> = {
            let none = Test::default();
            let decls: BTreeMap<&str, &Test> =
                self.tests.iter().map(|c| (c.name.as_str(), c)).collect();
            let (secs, all) = (sections_of(self), all_sections(self));
            let stager = |r| Stager {
                row: r,
                input: r.id.input(),
                decls: &decls,
                none: &none,
                secs: secs.get(r.archive.as_str()),
                all: all.get(r.archive.as_str()),
                stages: Vec::new(),
                at: BTreeMap::new(),
            };
            self.corpora
                .iter()
                .map(|c| c.rows.iter().map(|r| stager(r).build(&c.name)).collect())
                .collect()
        };
        for (c, rows) in self.corpora.iter_mut().zip(built) {
            for (r, (stages, paths)) in c.rows.iter_mut().zip(rows) {
                let id = &r.id;
                for (hc, p) in r.hypercases.iter_mut().zip(paths) {
                    hc.address =
                        HypercaseId::new(id.corpus(), id.archive(), id.input(), &hc.test_id)
                            .to_string();
                    hc.paths = p;
                }
                r.stages = stages;
            }
        }
    }

    /// Gives each stage of each row, under the changes view, how each of its
    /// files differs from the file of its path in the same stage of the
    /// input's row at `base`, the base's model, and the files that stage has
    /// and this one lacks: a stage's files are compared as the stage shows
    /// them, an input view's as its variant lays them out. Where the base has
    /// no such row, or the row no such stage, every file of the stage is one
    /// the base lacks. Go: Model.AddSince.
    pub fn add_since(&mut self, base: &Model) {
        // Each stage's diffs, by row, which the stages are given after: the
        // diffs read the model.
        let found: Vec<Vec<Vec<Since>>> = {
            let rows = rows_by_input(base);
            let (bsecs, hsecs) = (all_sections(base), all_sections(self));
            self.corpora
                .iter()
                .map(|c| {
                    c.rows
                        .iter()
                        .map(|r| {
                            let br = rows.get(r.input.as_str()).copied();
                            let stage = |s| since(s, r, br, &bsecs, &hsecs);
                            r.stages.iter().map(stage).collect()
                        })
                        .collect()
                })
                .collect()
        };
        for (c, rows) in self.corpora.iter_mut().zip(found) {
            for (r, stages) in c.rows.iter_mut().zip(rows) {
                for (s, (since, gone)) in r.stages.iter_mut().zip(stages) {
                    for (f, fd) in s.files.iter_mut().zip(since) {
                        if fd.is_some() {
                            f.since = fd;
                        }
                    }
                    s.gone.extend(gone);
                }
            }
        }
    }
}

/// How a stage's files differ from the base's: each file's diff, or `None`
/// where it has none, and the files the stage lost.
type Since = (Vec<Option<FileDiff>>, Vec<FileDiff>);

/// How the stage `s` of the row `r` differs from the stage with the same ID
/// in `br`, the input's row at the base, where the base has one. `bsecs` and
/// `hsecs` are the base's and the head's sections, as [`all_sections`]
/// gives them. Go: the body of AddSince's loop.
fn since(s: &Stage, r: &Row, br: Option<&Row>, bsecs: &Sections, hsecs: &Sections) -> Since {
    let mut was: BTreeMap<FileKey, &Section> = BTreeMap::new();
    let mut before: &[StageFile] = &[];
    if let Some(br) = br {
        if let Some(bs) = br.stages.iter().find(|x| x.id == s.id) {
            before = &bs.files;
            let secs = bsecs.get(br.archive.as_str());
            for f in before {
                was.insert(key_of(f), section(secs, &f.section));
            }
        }
    }
    let mut now = BTreeSet::new();
    let secs = hsecs.get(r.archive.as_str());
    let mut diffs = Vec::new();
    for f in &s.files {
        now.insert(key_of(f));
        let a = was.get(&key_of(f)).copied();
        let c = section(secs, &f.section);
        diffs.push(diff_file(
            key_of(f),
            a.unwrap_or(&NO_SECTION),
            a.is_some(),
            c,
            true,
        ));
    }
    let mut gone = Vec::new();
    for f in before {
        if !now.contains(&key_of(f)) {
            let fd = diff_file(key_of(f), was[&key_of(f)], true, &NO_SECTION, false);
            gone.push(fd.expect("a file one stage lacks differs"));
        }
    }
    (diffs, gone)
}

/// What makes a file one stage's: its path, and whether it is a file
/// morphism's product's. Its order is by path, then a hypercase's own file
/// before a product's. Go: fileKey.
type FileKey<'f> = (&'f str, bool);

/// Go: keyOf.
fn key_of(f: &StageFile) -> FileKey<'_> {
    (&f.path, f.product)
}

/// How a file differs between two stages, from `a`, the earlier's section,
/// to `c`, the later's, where `in_a` and `in_c` say each stage has the
/// file; or `None` where both have it with the same bytes. Go: diffFile,
/// which gives false for `None`.
fn diff_file(
    (path, product): FileKey,
    a: &Section,
    in_a: bool,
    c: &Section,
    in_c: bool,
) -> Option<FileDiff> {
    let mut fd = FileDiff {
        path: path.to_owned(),
        product,
        how: "changed".to_owned(),
        diff: LineDiff::default(),
    };
    if !in_a {
        fd.how = "added".to_owned();
    } else if !in_c {
        fd.how = "removed".to_owned();
    } else if a.base64 == c.base64 && a.data == c.data {
        return None;
    }
    if in_a && a.base64 || in_c && c.base64 {
        return Some(fd);
    }
    fd.diff = new_line_diff(a.data.as_bytes(), c.data.as_bytes());
    Some(fd)
}

/// The morphisms of a test's paths from a corpus, nearest the test first:
/// one with no morphisms where the test records none from it, as a test no
/// registry lists doesn't. Go: pathsOf.
fn paths_of<'t>(decl: &'t Test, corpus: &str) -> Vec<&'t [String]> {
    let mut out: Vec<&[String]> = decl
        .paths
        .iter()
        .flatten()
        .filter(|p| p.corpus == corpus)
        .map(|p| p.morphisms.as_slice())
        .collect();
    if out.is_empty() {
        out.push(&[]);
    }
    out
}

/// The ID of an input's stage. A variant's stage's is its input's name in
/// the archive. Go: inputStage.
const INPUT_STAGE: &str = IN;

/// The ID of a test's hypercase's stage: `out/<test>/<lang>`. Go: ownStage.
pub(super) fn own_stage(test: &TestId) -> String {
    InputId::BASE.out_dir(test).trim_end_matches('/').to_owned()
}

/// Builds one row's stages. Go: stager.
struct Stager<'a> {
    row: &'a Row,
    /// The row's input.
    input: &'a InputId,
    decls: &'a BTreeMap<&'a str, &'a Test>,
    /// The declaration of a test `decls` lacks. Go: the zero Test.
    none: &'a Test,
    secs: Option<&'a BTreeMap<&'a str, &'a Section>>,
    /// `secs`, with the sections the loader dropped.
    all: Option<&'a BTreeMap<&'a str, &'a Section>>,
    stages: Vec<Stage>,
    /// A stage's index in `stages`, by ID.
    at: BTreeMap<String, usize>,
}

impl<'a> Stager<'a> {
    /// A test's declaration, or the zero one. Go: `b.decls[name]`.
    fn decl(&self, name: &str) -> &'a Test {
        self.decls.get(name).copied().unwrap_or(self.none)
    }

    /// The row's stages, and each of its hypercases' paths, from the corpus
    /// `corpus`. Go: the body of AddStages' loop.
    fn build(mut self, corpus: &str) -> (Vec<Stage>, Vec<Vec<Vec<String>>>) {
        // A row's input view is its stages' first, whether or not a hypercase's
        // path passes it, as a row with no hypercases has none.
        self.input();
        if !self.input.is_base() {
            self.variant();
        }
        let mut paths = Vec::new();
        for hc in &self.row.hypercases {
            let mut kp = Vec::new();
            for morphisms in paths_of(self.decl(&hc.test), corpus) {
                let p = self.path(morphisms, &hc.test);
                self.compose(&p);
                kp.push(p);
            }
            paths.push(kp);
        }
        (self.stages, paths)
    }

    /// The stages of a path of morphisms to a test, by ID, making each the
    /// row doesn't have yet. Go: stager.path.
    fn path(&mut self, morphisms: &[String], test: &str) -> Vec<String> {
        let mut ids = vec![self.input()];
        if !self.input.is_base() {
            ids.push(self.variant());
        }
        for morphism in morphisms.iter().rev() {
            ids.push(self.own(morphism));
        }
        ids.push(self.own(test));
        ids
    }

    /// A stage's ID, adding the stage first where the row lacks it. Go:
    /// stager.add.
    fn add(&mut self, id: String, new_stage: impl FnOnce(&Self) -> Stage) -> String {
        if !self.at.contains_key(&id) {
            let mut s = new_stage(self);
            s.id = id.clone();
            s.same = Vec::new();
            if s.layout.is_empty() {
                s.layout = "files:".to_owned();
                let product = s.files.iter().any(|f| f.product);
                for f in &s.files {
                    if f.product {
                        s.layout.push_str("\nvia ");
                    } else if !product {
                        s.layout.push('\n');
                    } else {
                        continue;
                    }
                    s.layout.push_str(&f.path);
                }
            }
            self.at.insert(id.clone(), self.stages.len());
            self.stages.push(s);
        }
        id
    }

    /// Go: stager.stage.
    fn stage(&self, id: &str) -> &Stage {
        &self.stages[self.at[id]]
    }

    /// The archive's input's stage. Go: stager.input.
    fn input(&mut self) -> String {
        self.add(INPUT_STAGE.to_owned(), |b| Stage {
            kind: STAGE_INPUT.to_owned(),
            layout: "input".to_owned(),
            files: view_files(&new_variant(&Row::default(), b.secs).files),
            ..Stage::default()
        })
    }

    /// The row's variant's stage. Go: stager.variant.
    fn variant(&mut self) -> String {
        self.add(self.input.to_string(), |b| Stage {
            kind: STAGE_VARIANT.to_owned(),
            name: b.row.name.clone(),
            layout: "input".to_owned(),
            files: view_files(&new_variant(b.row, b.secs).files),
            ..Stage::default()
        })
    }

    /// A test's hypercase's stage: a morphism's or a suite's, a file
    /// morphism's product's files first. Go: stager.own.
    fn own(&mut self, test: &str) -> String {
        let id = self.decl(test).id.clone();
        self.add(own_stage(&id), |b| {
            let mut s = Stage {
                kind: STAGE_TEST.to_owned(),
                name: test.to_owned(),
                test: test.to_owned(),
                ..Stage::default()
            };
            let decl = b.decl(test);
            if decl.kind == MORPHISM {
                s.kind = STAGE_MORPHISM.to_owned();
                s.opaque = !decl.file;
            }
            let hc = hypercase_at(b.row, test);
            if decl.file {
                for p in hc.iter().flat_map(|k| &k.product) {
                    s.files.push(StageFile {
                        path: p.clone(),
                        section: b.input.via(&id, p).to_string(),
                        product: true,
                        description: describe(&decl.product_files, p),
                        ..StageFile::default()
                    });
                }
            }
            for p in hc.iter().flat_map(|k| &k.files) {
                s.files.push(StageFile {
                    path: p.clone(),
                    section: b.input.out(&id, p).to_string(),
                    description: describe(&decl.outputs, p),
                    ..StageFile::default()
                });
                if !FRAMEWORK.contains(&p.as_str()) {
                    s.opaque = false;
                }
            }
            if hc.is_some_and(|k| k.files.iter().any(|f| f == "error.txt")) {
                s.error = b.input.out(&id, "error.txt").to_string();
            }
            s
        })
    }

    /// Whether a stage has an input view a test reads: an input's, a
    /// variant's or a file morphism's, its product. Go: stager.onDisk.
    fn on_disk(&self, s: &Stage) -> bool {
        s.kind == STAGE_INPUT
            || s.kind == STAGE_VARIANT
            || s.kind == STAGE_MORPHISM && self.decl(&s.test).file
    }

    /// The index on a path of the stage whose input view the test of the
    /// stage at `k` reads, or `None` for the input, which reads none: the
    /// nearest stage on disk before it. Go: stager.inputOf, which gives -1
    /// for `None`.
    fn input_of(&self, p: &[String], k: usize) -> Option<usize> {
        (0..k).rev().find(|&i| self.on_disk(self.stage(&p[i])))
    }

    /// Fills the `from` of each file of each stage on a path, to each stage
    /// before it there. Go: stager.compose.
    fn compose(&mut self, p: &[String]) {
        for k in 0..p.len() {
            let sk = self.at[&p[k]];
            let input = self.input_of(p, k);
            for fi in 0..self.stages[sk].files.len() {
                self.stages[sk].files[fi]
                    .from
                    .get_or_insert_with(BTreeMap::new);
                let (ranges, all) = self.map_of(&self.stages[sk], &self.stages[sk].files[fi]);
                for e in 0..k {
                    let mut src = self.sources(p, e, k, input, &ranges, all);
                    // A file pairs with a morphism's own files by meeting
                    // them, where it comes from none of them, whichever of
                    // the morphism's product's files it comes from.
                    let es = self.stage(&p[e]);
                    if es.kind == STAGE_MORPHISM && src.iter().all(|s| es.files[s.file].product) {
                        src.extend(self.meet(p, e, &self.stages[sk].files[fi]));
                    }
                    if !src.is_empty() {
                        let from = self.stages[sk].files[fi]
                            .from
                            .get_or_insert_with(BTreeMap::new);
                        let had = from.entry(p[e].clone()).or_default();
                        let mut merged = std::mem::take(had);
                        merged.extend(src);
                        *had = merge(merged);
                    }
                }
            }
            self.same(p, k);
        }
    }

    /// The ranges a stage's file comes from, as its hypercase's inputs map gives
    /// them, and whether it comes from all of its hypercase's input view. A
    /// variant's file comes from the archive's input's file of its path, as
    /// a whole. Go: stager.mapOf.
    fn map_of(&self, s: &Stage, f: &StageFile) -> (Vec<Range>, bool) {
        match s.kind.as_str() {
            STAGE_INPUT => return (Vec::new(), false),
            STAGE_VARIANT => {
                let found = self
                    .stage(INPUT_STAGE)
                    .files
                    .iter()
                    .find(|g| g.path == f.path);
                return match found {
                    Some(g) => (
                        vec![Range {
                            section: g.section.clone(),
                            ..Range::default()
                        }],
                        false,
                    ),
                    None => (Vec::new(), false),
                };
            }
            _ => {}
        }
        let key = if f.product {
            // An inputs file maps a product's files under
            // via/<morphism>/.
            format!("{VIA}/{}/{}", self.decl(&s.test).id.name(), f.path)
        } else {
            f.path.clone()
        };
        let maps = hypercase_at(self.row, &s.test).and_then(|k| k.inputs.as_deref());
        match maps.into_iter().flatten().find(|m| m.path == key) {
            Some(m) => (m.ranges.clone(), m.all),
            None => (Vec::new(), false),
        }
    }

    /// The files of the stage at `e` on a path that a file of the stage at
    /// `k` comes from, by `ranges` or, with `all`, from all of the input view
    /// at `input`. Go: stager.sources.
    fn sources(
        &self,
        p: &[String],
        e: usize,
        k: usize,
        input: Option<usize>,
        ranges: &[Range],
        all: bool,
    ) -> Vec<Source> {
        let es = self.stage(&p[e]);
        let mut out = Vec::new();
        for r in ranges {
            if !r.bad.is_empty() {
                continue;
            }
            if let Some(i) = file_index(es, &r.section) {
                out.push(Source {
                    file: i,
                    lines: lines(r),
                    ..Source::default()
                });
                continue;
            }
            for x in (e + 1..k).rev() {
                let xs = self.stage(&p[x]);
                if let Some(i) = file_index(xs, &r.section) {
                    out.extend_from_slice(from_at(&xs.files[i], &p[e]));
                    break;
                }
            }
        }
        if all {
            match input {
                Some(i) if i == e => {
                    for file in view(es) {
                        out.push(Source {
                            file,
                            ..Source::default()
                        });
                    }
                }
                Some(i) if i > e => {
                    let is = self.stage(&p[i]);
                    for g in view(is) {
                        out.extend_from_slice(from_at(&is.files[g], &p[e]));
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The files of the morphism's stage at `e` on a path that a later
    /// file meets, but its product's: whose sources at the morphism's input
    /// view overlap the later file's there. No inputs map names a
    /// morphism's own files, so this is how a later file pairs with them.
    /// Go: stager.meet.
    fn meet(&self, p: &[String], e: usize, f: &StageFile) -> Vec<Source> {
        let Some(input) = self.input_of(p, e) else {
            return Vec::new();
        };
        let at = &p[input];
        let mut out = Vec::new();
        for (i, v) in self.stage(&p[e]).files.iter().enumerate() {
            if !v.product && overlap(from_at(v, at), from_at(f, at)) {
                out.push(Source {
                    file: i,
                    at: at.clone(),
                    ..Source::default()
                });
            }
        }
        out
    }

    /// Records, on the stage at `k` of a path, how its files differ from
    /// each earlier stage's on the path of its layout, but where neither has
    /// files. Go: stager.same.
    fn same(&mut self, p: &[String], k: usize) {
        let sk = self.at[&p[k]];
        for e in 0..k {
            let s = &self.stages[sk];
            let es = self.stage(&p[e]);
            if es.layout != s.layout
                || es.files.len() + s.files.len() == 0
                || s.same.iter().any(|d| d.stage == es.id)
            {
                continue;
            }
            let mut d = StageDiff {
                stage: es.id.clone(),
                files: Vec::new(),
            };
            let was: BTreeMap<FileKey, &str> = es
                .files
                .iter()
                .map(|f| (key_of(f), f.section.as_str()))
                .collect();
            let now: BTreeMap<FileKey, &str> = s
                .files
                .iter()
                .map(|f| (key_of(f), f.section.as_str()))
                .collect();
            let keys: BTreeSet<FileKey> = was.keys().chain(now.keys()).copied().collect();
            for k in keys {
                let (a, c) = (was.get(&k).copied(), now.get(&k).copied());
                // Go looks up the section "" for a file a stage lacks.
                let (sa, sc) = (
                    section(self.all, a.unwrap_or("")),
                    section(self.all, c.unwrap_or("")),
                );
                if let Some(fd) = diff_file(k, sa, a.is_some(), sc, c.is_some()) {
                    d.files.push(fd);
                }
            }
            self.stages[sk].same.push(d);
        }
    }
}

/// The description of the one declaration among `outs` whose pattern
/// matches a file's path, or none where none does or more than one does.
/// Go: describe.
fn describe(outs: &[Output], p: &str) -> Text {
    let patterns: Vec<&str> = outs.iter().map(|o| o.pattern.as_str()).collect();
    match registry::one_match(&patterns, p) {
        Some(i) => outs[i].description.clone(),
        None => Text::default(),
    }
}

/// An input view's files as a stage's. Go: viewFiles.
fn view_files(files: &[InputFile]) -> Vec<StageFile> {
    files
        .iter()
        .map(|f| StageFile {
            path: f.path.clone(),
            section: f.section.clone(),
            ..StageFile::default()
        })
        .collect()
}

/// The indexes of a stage's files of the input view a test past it reads:
/// each of an input's or a variant's, and a file morphism's product's. Go:
/// view.
fn view(s: &Stage) -> Vec<usize> {
    (0..s.files.len())
        .filter(|&i| s.kind != STAGE_MORPHISM || s.files[i].product)
        .collect()
}

/// A file's sources at the stage of an ID, or none. Go: `f.From[id]`.
fn from_at<'f>(f: &'f StageFile, id: &str) -> &'f [Source] {
    f.from
        .as_ref()
        .and_then(|m| m.get(id))
        .map_or(&[], Vec::as_slice)
}

/// Whether two files' sources at one stage share a line. Go: overlap.
fn overlap(a: &[Source], b: &[Source]) -> bool {
    for x in a {
        for y in b {
            if x.file != y.file {
                continue;
            }
            if x.lines.is_empty() || y.lines.is_empty() {
                return true;
            }
            for u in &x.lines {
                for v in &y.lines {
                    if u[0] <= v[1] && v[0] <= u[1] {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// The index of a stage's file that a section commits, or `None`. Go:
/// fileIndex, which gives -1 for `None`.
fn file_index(s: &Stage, section: &str) -> Option<usize> {
    s.files.iter().position(|f| f.section == section)
}

/// A range's lines, or none for a whole section. Go: lines.
fn lines(r: &Range) -> Vec<[usize; 2]> {
    if r.start == 0 && r.end == 0 {
        return Vec::new();
    }
    vec![[r.start, r.end]]
}

/// Sources with one for each file and meeting stage, by file, each with its
/// runs of lines in order and joined where they touch, or none where some
/// source is the whole file. Go: merge.
fn merge(mut src: Vec<Source>) -> Vec<Source> {
    // Go: slices.SortStableFunc.
    src.sort_by(|a, b| a.file.cmp(&b.file).then_with(|| a.at.cmp(&b.at)));
    let mut out: Vec<Source> = Vec::new();
    for s in src {
        match out.last_mut() {
            Some(last) if last.file == s.file && last.at == s.at => {
                if last.lines.is_empty() {
                    continue; // already the whole file
                }
                if s.lines.is_empty() {
                    last.lines = Vec::new();
                    continue;
                }
                last.lines.extend(s.lines);
            }
            _ => out.push(s),
        }
    }
    for s in &mut out {
        s.lines = join_runs(std::mem::take(&mut s.lines));
    }
    out
}

/// Runs of lines sorted, with those that overlap or touch joined. Go:
/// joinRuns.
fn join_runs(mut runs: Vec<[usize; 2]>) -> Vec<[usize; 2]> {
    if runs.is_empty() {
        return Vec::new();
    }
    runs.sort();
    let mut out = vec![runs[0]];
    for r in &runs[1..] {
        let last = out.last_mut().expect("out has a run");
        if r[0] <= last[1] + 1 {
            last[1] = last[1].max(r[1]);
            continue;
        }
        out.push(*r);
    }
    out
}

/// The first of two addresses that isn't empty, or empty. Go: cmp.Or.
fn or<'s>(a: &'s str, b: &'s str) -> &'s str {
    if a.is_empty() { b } else { a }
}

/// A hypercase of the model, by its corpus's index, its row's and its own.
type HypercaseIndex = (usize, usize, usize);

impl Model {
    /// Gives each hypercase a page opens its neighbours: the nearest hypercases a page
    /// opens above it, below it, before it and after it, in the matrix with
    /// every axis open, a row for each row of each input's variants, as
    /// [`row_key`](super::row_key) groups them, and a place across for each
    /// test, as a page lays them out: a test's hypercase in the row of a
    /// perturbation's variants is its language's variant's. Given changes,
    /// that is the inputs, the rows with a variant that changed and the
    /// tests that changed first, as the changes order them, then the rest, a
    /// row placed by its first variant that changed, one only the base has
    /// included; otherwise the matrix's order. A
    /// page opens a member's hypercase where [`Member::opens`](super::Member::opens)
    /// says it does, or, given changes, where its change is recorded and the
    /// head has its hypercase. Given changes, the neighbours are only hypercases that
    /// changed, the page's first purpose then: a hypercase that didn't change has
    /// them too, but is none of them, and where no hypercase changed, no hypercase has
    /// any. A variant or a test only the base has is in no row and no place
    /// across. Go: Model.Navigate.
    pub fn navigate(&mut self) {
        // The hypercase a page opens at each row and test, or `None`, and the
        // addresses of those a neighbour reaches, or "": given changes,
        // only the hypercases that changed. The hypercases are given their
        // neighbours after: these read the model.
        let (opened, reached) = {
            let Some(mx) = &self.matrix else {
                return;
            };
            let mut inputs: BTreeMap<&str, &Input> = BTreeMap::new();
            for g in &mx.rows {
                for input in &g.inputs {
                    inputs.insert(&input.archive, input);
                }
            }
            let test_at: BTreeMap<&str, usize> = mx
                .tests
                .iter()
                .enumerate()
                .map(|(i, t)| (t.as_str(), i))
                .collect();
            // A row is an input and one of its rows of variants, by their
            // indexes.
            let mut rows: Vec<(&Input, Vec<usize>)> = Vec::new();
            let mut tests: Vec<&str> = Vec::new();
            let mut changed: BTreeSet<(&str, &str, &str)> = BTreeSet::new();
            if let Some(ch) = &self.changes {
                for h in &ch.cases {
                    for mc in &h.members {
                        changed.insert((h.archive.as_str(), h.test.as_str(), mc.input.as_str()));
                    }
                }
                // A variant only the base has places its row as the head's
                // do.
                let gone: BTreeMap<(&str, &str), String> = ch
                    .gone
                    .iter()
                    .map(|v| {
                        (
                            (v.archive.as_str(), v.input.as_str()),
                            row_key(&v.kind, &v.name),
                        )
                    })
                    .collect();
                for ro in &ch.rows {
                    for io in &ro.inputs {
                        let Some(&input) = inputs.get(io.archive.as_str()) else {
                            continue;
                        };
                        let vrs = variant_rows(input);
                        let row_at: BTreeMap<String, usize> = vrs
                            .iter()
                            .enumerate()
                            .map(|(r, vs)| {
                                let v = &input.variants[vs[0]];
                                (row_key(&v.kind, &v.name), r)
                            })
                            .collect();
                        let mut first = BTreeSet::new();
                        for c in &io.variants {
                            let key = match variant_of(input, c) {
                                Some(v) => {
                                    Some(row_key(&input.variants[v].kind, &input.variants[v].name))
                                }
                                None => gone.get(&(io.archive.as_str(), c.as_str())).cloned(),
                            };
                            if let Some(&r) = key.and_then(|k| row_at.get(&k))
                                && first.insert(r)
                            {
                                rows.push((input, vrs[r].clone()));
                            }
                        }
                        for (r, vs) in vrs.iter().enumerate() {
                            if !first.contains(&r) {
                                rows.push((input, vs.clone()));
                            }
                        }
                    }
                }
                for tg in &ch.test_groups {
                    for to in &tg.tests {
                        for l in &to.langs {
                            if test_at.contains_key(l.test_lang.test.as_str()) && !l.gone {
                                tests.push(&l.test_lang.test);
                            }
                        }
                    }
                }
            } else {
                for g in &mx.rows {
                    for input in &g.inputs {
                        for vs in variant_rows(input) {
                            rows.push((input, vs));
                        }
                    }
                }
                tests = mx.tests.iter().map(String::as_str).collect();
            }
            let mut hypercases: BTreeMap<(&str, &str), HypercaseIndex> = BTreeMap::new();
            for (ci, c) in self.corpora.iter().enumerate() {
                for (ri, r) in c.rows.iter().enumerate() {
                    for (k, hc) in r.hypercases.iter().enumerate() {
                        hypercases.insert((r.input.as_str(), hc.test.as_str()), (ci, ri, k));
                    }
                }
            }
            // The hypercase a page opens at a row and a test, or `None`, and
            // whether its change is recorded: the hypercase of the row's one
            // variant that has a hypercase of the test, as only its language's
            // perturbation's variant does in a row of a perturbation's
            // variants.
            let at = |i: usize, j: usize| -> Option<(HypercaseIndex, bool)> {
                let ((input, vs), t) = (&rows[i], tests[j]);
                let (v, c, &hc) = vs.iter().find_map(|&v| {
                    let c = input.variants[v].input.as_str();
                    hypercases.get(&(c, t)).map(|hc| (v, c, hc))
                })?;
                let ch = changed.contains(&(input.archive.as_str(), t, c));
                let opens = input.cases[test_at[t]].members[v]
                    .as_ref()
                    .expect("a member of a variant with a hypercase")
                    .opens;
                (opens || ch).then_some((hc, ch))
            };
            let mut opened = vec![vec![None; tests.len()]; rows.len()];
            let mut reached = vec![vec![String::new(); tests.len()]; rows.len()];
            for i in 0..rows.len() {
                for j in 0..tests.len() {
                    let Some((hc, ch)) = at(i, j) else {
                        continue;
                    };
                    opened[i][j] = Some(hc);
                    if self.changes.is_none() || ch {
                        reached[i][j] = self.hypercase(hc).address.clone();
                    }
                }
            }
            (opened, reached)
        };
        for row in &opened {
            for hc in row.iter().flatten() {
                self.hypercase_mut(*hc).neighbours = Some(vec![String::new(); 4]);
            }
        }
        // One pass each way along each test and each row: each hypercase's
        // neighbour that way is the last hypercase reached before it.
        let (nrows, ntests) = (opened.len(), opened.first().map_or(0, Vec::len));
        let mut set = |i: usize, j: usize, way: usize, last: &str| {
            if let Some(hc) = opened[i][j] {
                let neighbours = self.hypercase_mut(hc).neighbours.as_mut();
                neighbours.expect("an opened hypercase has neighbours")[way] = last.to_owned();
            }
        };
        for j in 0..ntests {
            let mut last = String::new();
            for i in 0..nrows {
                set(i, j, 0, &last);
                last = or(&reached[i][j], &last).to_owned();
            }
            last = String::new();
            for i in (0..nrows).rev() {
                set(i, j, 1, &last);
                last = or(&reached[i][j], &last).to_owned();
            }
        }
        for i in 0..nrows {
            let mut last = String::new();
            for j in 0..ntests {
                set(i, j, 2, &last);
                last = or(&reached[i][j], &last).to_owned();
            }
            last = String::new();
            for j in (0..ntests).rev() {
                set(i, j, 3, &last);
                last = or(&reached[i][j], &last).to_owned();
            }
        }
    }

    /// A hypercase of the model.
    fn hypercase(&self, (c, r, k): HypercaseIndex) -> &Hypercase {
        &self.corpora[c].rows[r].hypercases[k]
    }

    /// A hypercase of the model, to change.
    fn hypercase_mut(&mut self, (c, r, k): HypercaseIndex) -> &mut Hypercase {
        &mut self.corpora[c].rows[r].hypercases[k]
    }
}
