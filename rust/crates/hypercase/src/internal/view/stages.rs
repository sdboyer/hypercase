// Ported from github.com/sdboyer/hypercase/internal/view/stages.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// The types and constants of Go's stages.go. AddStages, AddSince,
// NewLineDiff, Navigate and their helpers are not ported yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::Text;
use crate::internal::json;

/// The kind of an archive's input: its base's input view, its `in/`
/// sections. Go: StageInput.
pub const STAGE_INPUT: &str = "input";
/// The kind of a variant's input view: the base's with the variant's own
/// `in/` sections laid over it, less what it deletes. Go: StageVariant.
pub const STAGE_VARIANT: &str = "variant";
/// The kind of a file lift's product, under `via/<lift>/`. Go:
/// StageProduct.
pub const STAGE_PRODUCT: &str = "product";
/// The kind of a lift's own files, under `out/<lift>/`: what its case
/// wrote, a value lift's rendering of its product among them, and its
/// error. Go: StageLift.
pub const STAGE_LIFT: &str = "lift";
/// The kind of a suite's outputs, under `out/<suite>/`. Go: StageTest.
pub const STAGE_TEST: &str = "test";

/// One place a case's input passes through on its way to its test's
/// outputs: the archive's input, the variant's, each lift's on the test's
/// path, and the test's outputs. A row's stages are those of its cases'
/// paths, each once, in the order the first path that passes each reaches
/// it: a lift's stage is the same on every path through it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stage {
    /// Names the stage among its row's: `in` for the input, the variant's
    /// prefix less its slash (`variant/<name>` or `perturbation/<name>`),
    /// `via/<lift>` for a file lift's product, and `out/<test>` for a
    /// test's own files.
    pub id: String,
    pub kind: String,
    /// The variant's name, or the test's, or empty for the input.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    /// The lift or the suite whose case the stage shows, or empty for the
    /// input and the variant.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub test: String,
    /// The stage's files, by path.
    pub files: Vec<StageFile>,
    /// Under the changes view, the files the stage had at the base and
    /// lacks at the head, each removed, by path: a page shows what the stage
    /// lost beside what it has. Go's AddSince fills them.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gone: Vec<FileDiff>,
    /// The section of the test's error.txt, where its case wrote one, or
    /// empty.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub error: String,
    /// A value lift's stage whose case wrote no file of its own: none but
    /// its error.txt, its stderr.txt or its failure. A value lift's product
    /// is a value no archive commits, so its stage shows what its case
    /// wrote with WriteFile, or, where it wrote nothing, the lift alone. A
    /// file lift's product is its own stage's, so the stage of its own
    /// files is never opaque.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub opaque: bool,
    /// What a stage's files are laid out as: `input` for an input view, the
    /// archive's or a variant's, which share the corpus's layout; and
    /// otherwise `files:`, then the stage's paths, a line each, so no other
    /// stage's is an input view's. Stages with one layout can be diffed
    /// file by file.
    pub layout: String,
    /// For each stage before this one on some path of the row with the same
    /// layout, by the order of the paths, how this stage's files differ
    /// from that one's, but where neither has files, which leaves nothing
    /// to diff.
    pub same: Vec<StageDiff>,
}

/// One file of a stage: its path in the stage, and the archive section that
/// commits it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StageFile {
    pub path: String,
    pub section: String,
    /// The description of the output declaration of the file's test that
    /// its path matches, a lift's product declaration for a file of its
    /// product, or empty where the file is an input view's, or where no
    /// declaration, or more than one, matches it, as
    /// [`registry::one_match`](crate::internal::registry::one_match)
    /// decides.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub description: Text,
    /// For each stage before this one on a path of the row, by its ID, the
    /// files of it that this file comes from, as its inputs map says,
    /// composed through the stages between: a file that comes from lines of
    /// a file lift's product comes from the lines of the input that the
    /// product's file comes from. An inputs map is a file's, not a line's,
    /// so through a stage, a file comes from the whole of the lines its
    /// source there comes from. A stage none of whose files this one comes
    /// from is absent. Go: nil, written `null`, for a file of a stage no
    /// path composes.
    pub from: Option<BTreeMap<String, Vec<Source>>>,
    /// Under the changes view, how the file differs from the file of its
    /// path in the same stage at the base, or `None` where the two have the
    /// same bytes. Go's AddSince fills it.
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
    /// For a file of a value lift's stage, which no later file's inputs map
    /// names, the stage at which the two meet: the lift's input view, some
    /// of whose lines both come from. The file is then a source as a whole.
    /// It is empty for a source an inputs map names.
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

/// One path's diff between two stages: `how` is added, for a path only the
/// later stage has, removed, for one only the earlier has, or changed.
/// `diff` is the later file's lines' diff from the earlier's, where both
/// are text, and empty where either isn't, as no line diff shows such a
/// file.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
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
