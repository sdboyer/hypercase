// Ported from github.com/sdboyer/hypercase/internal/view/model.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{Changes, Matrix, Stage, Todo};
use crate::archive::{HypercaseId, TestId};
use crate::internal::json::{self, Empty, Encoder};

/// One revision of a corpus root.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Model {
    /// The revision: the name it was given by, and its commit, or the
    /// working tree, whose commit is empty.
    pub rev: Rev,
    /// The corpus root, as a slash path from the top of the repository.
    pub root: String,
    /// The newest format of the revision's registries.
    pub format: i64,
    /// The problems with the corpus that the report's loader found, in its
    /// order.
    pub problems: Vec<Problem>,
    /// The packages whose registries record the corpus root, by directory.
    pub packages: Vec<Package>,
    /// The cross-checks the registries list, by package, then by name, then
    /// those hypercase has built in, by name, each with what the committed
    /// hypercases say of it.
    pub cross_checks: Vec<CrossCheck>,
    /// By name.
    pub flaws: Vec<Flaw>,
    /// The nodes of the type graph, by depth, then ID.
    pub types: Vec<Type>,
    /// Every suite and morphism the registries list, and every test a hypercase
    /// or a gap names that none lists, by name.
    pub tests: Vec<Test>,
    /// The corpora the registries declare, by directory, each with its
    /// matrix.
    pub corpora: Vec<Corpus>,
    /// The archives of the corpora, by path, each with its sections, which
    /// hypercases' files, inputs and ranges name.
    pub archives: Vec<Archive>,
    /// The corpora's cases, derived from the rest of the model by
    /// [`new_matrix`](super::new_matrix). Go: a pointer, written `null`
    /// where it is nil.
    pub matrix: Option<Matrix>,
    /// What changed in the cases since a base revision, for a view
    /// asked to compare two, and `None` for one that isn't, which the JSON
    /// leaves out.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub changes: Option<Changes>,
    /// What a person has to do about the revision, or about the change
    /// since the base, which a page shows a switch away from its matrix,
    /// derived from the rest of the model by [`Model::add_todo`]. Go: a
    /// pointer, written `null` where it is nil.
    pub todo: Option<Todo>,
}

/// A revision: the name it was given by, and its commit and the commit's
/// subject, or empty for each for the working tree. A page names a
/// revision by its name and its subject, which say what it is, and gives
/// its commit only beside them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rev {
    pub name: String,
    pub commit: String,
    pub subject: String,
}

/// A problem the report's loader found: where, as a file, then the section
/// and line in it, from the top of the repository, or empty for the corpus
/// root as a whole; and what it is. `hypercase` is the address of the hypercase a
/// gap marks that ran nothing ([`Hypercase::misplaced`]), where that is
/// the problem, and otherwise empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Problem {
    pub r#where: String,
    pub msg: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub hypercase: String,
}

/// Text that may link to issues, through the project's link patterns: a
/// run of segments, each plain or linked. It is empty for no text, which
/// the JSON writes as `null`, as Go writes its nil Text: the report's
/// linker gives nil for no text and never an empty Text that isn't nil.
/// Where Go makes an empty Text that isn't nil, which it writes as `[]`,
/// the field is a `Vec<Segment>`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text(pub Vec<Segment>);

impl Text {
    /// Whether the text has no segment. Go: `len(t) == 0`, or `t == nil`.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Text {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0.is_empty() {
            return s.serialize_none();
        }
        self.0.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Text {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Text, D::Error> {
        Ok(Text(
            Option::<Vec<Segment>>::deserialize(d)?.unwrap_or_default(),
        ))
    }
}

impl Empty for Text {
    fn is_empty_value(&self) -> bool {
        self.0.is_empty()
    }
}

/// A piece of text, and the URL it links to, or empty.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Segment {
    pub text: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub url: String,
}

/// A harness with a registry under the corpus root. Go: Package.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Package {
    /// The package's directory, from the top of the repository.
    pub dir: String,
    /// The package's registry's path, from the top of the repository.
    pub registry: String,
    /// The registry's format.
    pub format: i64,
    /// The package runs the root-package check.
    pub root_package: bool,
    /// Its project supplies Codes.
    pub codes: bool,
    /// Its project supplies Positions.
    pub positions: bool,
    /// The corpus checks the registry lists, by name.
    pub checks: Vec<Check>,
}

/// A corpus check, with its committed findings, or `None` where the loader
/// can't read them, which the model's problems say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub description: Text,
    pub findings: Option<Vec<String>>,
    pub read: bool,
}

/// A cross-check: one a registry lists, two or more tests, by name or by
/// pattern, whose hypercases of each input commit the same files; or one
/// hypercase has built in, for each test name that two or more languages
/// run over a corpus, since a test of one name is one test, so on each variant
/// its hypercases in every language that runs it commit the same files. Its groups'
/// standings are computed from the committed files, as the run computes
/// them, and not read from the cross-check's findings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CrossCheck {
    /// A registered cross-check's name, and a built-in one's its tests'
    /// name. `description` is a registered one's, and empty for a built-in
    /// one. Go: Description, nil for a built-in one.
    pub name: String,
    pub description: Text,
    /// The directory of the package that owns it, or empty for a built-in
    /// one, which no package owns.
    pub package: String,
    /// That hypercase has it built in, as
    /// [`langs::compare`](crate::internal::crosscheck::langs::compare)
    /// compares, which the root-package check enforces.
    pub built_in: bool,
    /// Its tests as it gives them, by name or by pattern, in the order it
    /// declares them, and a built-in one's, in each language that runs
    /// them, in the order of their owners' registries.
    pub tests: Vec<String>,
    /// The files it compares, by path under `out/<test>/`, sorted.
    /// It compares every file of a hypercase where it lists none, as a built-in
    /// one does, a file morphism's product among them.
    pub files: Vec<String>,
    /// The groups of tests it pairs, as
    /// [`crosscheck::pairs`](crate::internal::crosscheck::pairs) gives
    /// them, each with the standings of its inputs; a built-in one has one,
    /// of its tests.
    pub groups: Vec<CrossCheckGroup>,
}

/// One group of tests a cross-check pairs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CrossCheckGroup {
    /// The group's tests, in the order of the cross-check's.
    pub tests: Vec<String>,
    /// The inputs that some test of the group has a hypercase of, in the order
    /// of the corpora's rows, by the first test's input, each with its
    /// standing.
    pub inputs: Vec<CrossCheckInput>,
}

/// One input's standing under a cross-check: the standing of the group's
/// tests' hypercases of the input, or, for a built-in cross-check over a
/// perturbation's variants, of each test's hypercase of the variant its
/// language's perturbation of one name makes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CrossCheckInput {
    /// The input of each test's hypercase, as [`Row::input`] gives it, in the
    /// order of the group's tests: the same input for every test but for a
    /// built-in cross-check over a perturbation's variants, whose inputs are
    /// each language's variant.
    pub inputs: Vec<String>,
    /// `agrees`, where every test of the group has a hypercase of the input and
    /// the hypercases commit the same files; `differs`, where every test has a
    /// hypercase and some file is not the same in all of them, or, for a
    /// built-in cross-check, where some file is not the same in all the
    /// hypercases there are; `unpaired`, where some tests have a hypercase and others
    /// have none, and, for a built-in cross-check, the hypercases there are
    /// commit the same files; or, for a built-in cross-check, `exempt`,
    /// where gaps leave fewer than two hypercases to compare. A built-in
    /// cross-check leaves out each hypercase a gap marks, or whose variant a gap
    /// marks, which says that language's files are wrong, and gives the
    /// standing of the hypercases no gap marks.
    pub standing: String,
    /// The files that differ, by path under `out/<test>/`, for an
    /// input that differs; the tests with no hypercase, for one that is
    /// unpaired; and the tests whose hypercase a gap marks, or whose hypercase's
    /// variant, for one that is exempt. It is empty for one that agrees.
    pub detail: Vec<String>,
    /// The files of a file morphism's product that differ, by path under
    /// `via/<test>/`, for an input of a built-in cross-check that
    /// differs, and empty otherwise.
    pub product: Vec<String>,
    /// The tests with no hypercase, whose language's update hasn't written one,
    /// for an input of a built-in cross-check that differs among the hypercases
    /// there are, and empty otherwise.
    pub unwritten: Vec<String>,
    /// The tests whose hypercase a gap marks, or whose hypercase's variant, which the
    /// comparison leaves out, for an input of a built-in cross-check that
    /// isn't exempt, and empty otherwise.
    pub marked: Vec<String>,
    /// The tests, of those a gap marks, in `detail` or `marked`, whose
    /// hypercase's variant a gap marks, a perturbation's variant, and no gap
    /// marks the hypercase.
    pub by_variant: Vec<String>,
}

/// A registered flaw, and the packages that register it. No package owns a
/// flaw.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Flaw {
    pub name: String,
    pub description: Text,
    pub packages: Vec<String>,
}

/// A node of the type graph: a corpus type, a stage some morphism reaches
/// or some test consumes, or the raw input view of a suite's corpus, with
/// its type in each language that names the project gives relate to it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Type {
    /// Names the node: `raw:<corpus>` for a raw input view, `raw` for the
    /// raw input view of other than one corpus, and otherwise the language
    /// and the full path of its type in the first of its languages, by
    /// name, as `go:example.com/sheet.Sheet`.
    pub id: String,
    /// Its type in each language, by language.
    pub types: Vec<LangType>,
    /// The corpus directory of a corpus type or a raw input view, or empty
    /// for a stage.
    pub corpus: String,
    pub raw: bool,
    /// A corpus type's description.
    pub description: Text,
    /// The most morphisms any chain of morphisms takes to reach the node
    /// from a node no morphism reaches, which orders tests by where they
    /// sit. A chain that comes back to a node it passed through stops
    /// there, so on a cycle of morphisms, which a run refuses but a
    /// registry can record, depths are those of a walk from each node in
    /// turn, by ID, and a morphism on the cycle can go to a lesser depth.
    pub depth: usize,
    /// The packages that register a corpus type, by directory. No package
    /// owns a type.
    pub packages: Vec<String>,
}

/// A type node's type in one language: the type as the language writes it,
/// and its full path. Go: LangType.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LangType {
    pub lang: String,
    pub spelling: String,
    pub path: String,
}

/// The kind of a morphism. Go: Morphism.
pub const MORPHISM: &str = "morphism";
/// The kind of a suite. Go: Suite.
pub const SUITE: &str = "suite";

/// A suite or a morphism, as the registries declare it, with what its
/// hypercases reach. Wherever the model names a test, a morphism among them, it
/// writes the test's `name`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Test {
    /// The test as an archive and an address write it: its name, then `/`
    /// and the language of the hypercase that runs it, as `evaluate/rust`.
    /// `id` is the test as the loader built it, which the view builds
    /// sections' names and addresses from.
    pub name: String,
    #[serde(skip)]
    pub id: TestId,
    /// The language of the hypercase that runs it, which a page names a
    /// morphism of the test's language with.
    pub lang: String,
    /// [`MORPHISM`] or [`SUITE`], or empty for a test no registry lists,
    /// which a hypercase or a gap names.
    pub kind: String,
    pub description: Text,
    /// The directory of the package that owns the test, or empty where none
    /// does: a morphism that packages only use, or a test no registry
    /// lists.
    pub owner: String,
    /// The packages that only use a morphism, in their order. A morphism
    /// they only use runs over every user's corpora, with every user's
    /// paths, and the rest of its declaration is the first user's
    /// registry's.
    pub users: Vec<String>,
    /// The owner's registry, or none.
    pub registries: Vec<String>,
    /// The type node a suite consumes, a [`Type`]'s ID.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub consumes: String,
    /// The type node a morphism goes from, a [`Type`]'s ID.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub from: String,
    /// The type node a morphism goes to, a [`Type`]'s ID.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub to: String,
    /// A file morphism, whose product is committed under `product_dir`,
    /// `via/<morphism>/`.
    pub file: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub product_dir: String,
    /// The corpus directories the test runs over, or, for a test no
    /// registry lists, which runs over none, those its hypercases and gaps
    /// name.
    pub corpora: Vec<String>,
    /// The morphisms the test's input passes through from each of its
    /// corpora, nearest the test first, or `None` for a test no registry
    /// lists.
    pub paths: Option<Vec<Path>>,
    /// Whether a suite has a probe, or `None` where no registry says: for a
    /// morphism, which has none, and for a test no registry lists.
    pub probe: Option<bool>,
    /// The test's output declarations.
    pub outputs: Vec<Output>,
    /// A file morphism's product's output declarations, each by its path
    /// under `via/<morphism>/`.
    pub product_files: Vec<Output>,
    pub classifier: Option<Classifier>,
    /// Every outcome the test's hypercases could reach, and every one they do
    /// reach, each with how many hypercases reach it.
    pub end_states: Vec<EndState>,
}

/// The tests of the models, by name. Go: testIDs.
pub(super) fn test_ids(models: &[&Model]) -> BTreeMap<String, TestId> {
    let mut ids = BTreeMap::new();
    for m in models {
        for c in &m.tests {
            ids.insert(c.name.clone(), c.id.clone());
        }
    }
    ids
}

impl Test {
    /// Whether a registry declares the test and says it has no probe: a
    /// morphism, or a suite whose registry records none. No hypercase of such a
    /// test is skipped, so the run runs it on a hypercase whose outcome says
    /// skipped, and fails that outcome. Go: Test.NoProbe.
    pub fn no_probe(&self) -> bool {
        self.kind == MORPHISM || self.kind == SUITE && self.probe == Some(false)
    }
}

/// The morphisms a test's input passes through from one corpus, nearest
/// the test first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Path {
    pub corpus: String,
    pub morphisms: Vec<String>,
}

/// An output declaration: its pattern, its description, and what its
/// inputs states, one of the registry's func, positions, all and none.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Output {
    pub pattern: String,
    pub description: Text,
    pub inputs: String,
}

/// A suite's classifier.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Classifier {
    pub name: String,
    pub description: Text,
}

/// The basis of an end state the registries say a hypercase can reach: passed,
/// failed and panicked always; stopped at each morphism on its paths;
/// skipped for a suite whose registry records a probe. Go: Possible.
pub const POSSIBLE: &str = "possible";
/// The basis of an end state known only because some hypercase reaches it: the
/// codes of an error a hypercase wrote, since no registry lists the codes a
/// test's errors can have. Go: Reached.
pub const REACHED: &str = "reached";
/// The basis of an end state some hypercase reaches though the registries say
/// none can: codes where the test declares no error.txt, or where the
/// project supplies no Codes; stopped at a morphism on none of its paths;
/// skipped in a morphism's test or in a suite's whose registry records
/// that it has no probe. Go: Unpredicted.
pub const UNPREDICTED: &str = "unpredicted";

/// One outcome a test's hypercases can reach.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EndState {
    /// An outcome's state, the test's verdict. Each hypercase reaches one end
    /// state.
    pub state: String,
    /// The codes of the error a passed or a failed hypercase wrote, where the
    /// state is that set of codes'.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub codes: Vec<String>,
    /// A stopped hypercase's morphism.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub morphism: String,
    /// [`POSSIBLE`], [`REACHED`] or [`UNPREDICTED`].
    pub basis: String,
    /// How many of the test's hypercases reach the state.
    pub hypercases: usize,
}

/// One corpus directory, with its matrix.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Corpus {
    pub name: String,
    /// Its type node's ID.
    pub r#type: String,
    pub description: Text,
    /// Its corpus type's, by name, then language.
    pub perturbations: Vec<Perturbation>,
    /// How the variants of each of its archives' bases, that a perturbation
    /// of one name makes in each language that lists it for the corpus's
    /// type, compare, by archive, then perturbation name.
    pub variant_pairs: Vec<VariantPair>,
    /// Its matrix's tests: its morphisms, then its suites, each by the
    /// depth of the type it consumes, then by name; then the tests no
    /// registry lists, by name.
    pub tests: Vec<String>,
    /// Its inputs: by archive, then the base, then its hand-written variants
    /// by name, then its perturbations' variants by perturbation name, then
    /// language.
    pub rows: Vec<Row>,
}

/// How the variants that a perturbation of one name makes of one archive's
/// base, in each language that lists it for the corpus's type, compare:
/// their in/ trees and their delete and declined sections, which
/// hypercase's built-in cross-check compares, as [`langs::compare`] does,
/// since a perturbation of one name makes the same variant in every
/// language. The root-package check fails a normal run where they differ.
/// A pair of no variant written is none.
///
/// [`langs::compare`]: crate::internal::crosscheck::langs::compare
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct VariantPair {
    /// Each language's variant, as `Variant::input` gives it, in the order
    /// of the registries that list its perturbation.
    pub inputs: Vec<String>,
    /// `agrees`, where every language's update has written its variant and
    /// the variants are alike; `differs`, where some section is not the
    /// same in all the variants written; `unpaired`, where some are written
    /// and others aren't, and those written are alike; or `exempt`, where
    /// gaps leave fewer than two variants to compare. A pair leaves out each
    /// variant a gap marks, which says that language's variant is wrong, and
    /// gives the standing of the variants no gap marks.
    pub standing: String,
    /// The sections that differ, by name under
    /// `perturbation/<name>/<lang>/`, `in/<path>`, `delete` or `declined`,
    /// for a pair that differs; the variants not written, for one that is
    /// unpaired; and the variants a gap marks, for one that is exempt. It is
    /// empty for one that agrees.
    pub detail: Vec<String>,
    /// The variants not written, for a pair that differs among those
    /// written, and empty otherwise.
    pub unwritten: Vec<String>,
    /// The variants a gap marks, which the pair leaves out, for a pair that
    /// isn't exempt, and empty otherwise.
    pub marked: Vec<String>,
}

/// One of a corpus type's perturbations, as the registries of one language
/// list it. `lang` is that language, the hypercase's that makes its
/// variants, `perturbation/<name>/<lang>/`. The page finds the
/// perturbation of a variant by its name and language.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Perturbation {
    pub name: String,
    pub lang: String,
    pub description: Text,
    pub gives: Vec<String>,
    pub keeps: Vec<String>,
    pub probe: bool,
    /// The directory of the package that owns it, or empty.
    pub owner: String,
}

/// The kind of an archive's base input. Go: Base.
pub const BASE: &str = "base";
/// The kind of a hand-written variant. Go: HandVariant.
pub const HAND_VARIANT: &str = "variant";
/// The kind of a perturbation's variant. Go: PerturbationVariant.
pub const PERTURBATION_VARIANT: &str = "perturbation";

/// One input.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Row {
    /// Its name, as subtests and the report give it.
    pub input: String,
    /// The address its name writes out, as the loader built it, which the
    /// view reads the input's corpus, archive and variant from.
    #[serde(skip)]
    pub id: HypercaseId,
    /// Its archive's path.
    pub archive: String,
    /// The prefix of its sections in its archive: empty for the base,
    /// `variant/<name>/` or `perturbation/<name>/<lang>/`.
    pub prefix: String,
    /// [`BASE`], [`HAND_VARIANT`] or [`PERTURBATION_VARIANT`].
    pub kind: String,
    /// A variant's name.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub name: String,
    pub description: Text,
    pub flaws: Vec<Stated>,
    /// The text of the gap that marks a perturbation's variant itself, and
    /// empty for an input no gap marks. `gap_closed` records that the
    /// perturbation's variants in the other languages that commit sections
    /// and that no gap marks, of one at least, are the same as it: a gap
    /// that is closed, which the root-package check fails until the gap is
    /// removed. `gap_unrecorded` records that the archive has none of the
    /// variant's in/, delete and declined sections, so the update writes the
    /// variant as though no gap marked it. A gap that is neither is a known
    /// gap.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gap: Text,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gap_closed: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub gap_unrecorded: bool,
    /// In the corpus's order of tests.
    pub hypercases: Vec<Hypercase>,
    /// The stages of its hypercases' paths, as [`Model::add_stages`] makes them.
    pub stages: Vec<Stage>,
}

/// A flaw an input states: by its own flaws section, where `how` is empty,
/// or, for a perturbation's variant, given or kept.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Stated {
    pub name: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub how: String,
}

/// A hypercase that exists, or that a gap marks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Hypercase {
    /// Its test's name, and `test_id` the test as the loader built it.
    pub test: String,
    #[serde(skip)]
    pub test_id: TestId,
    /// The hypercase exists: its outcome file does.
    pub present: bool,
    /// Its outcome file on one line, its lines joined by `; `.
    pub outcome: String,
    /// The test's verdict, as the outcome's parser gives it.
    pub state: String,
    /// The codes of the error the hypercase wrote.
    pub codes: Vec<String>,
    /// The flaws its input states that its test read.
    pub reads: Vec<String>,
    /// The state's detail.
    pub detail: String,
    /// The text of the gap that marks the hypercase.
    pub gap: Text,
    /// The gap marks one that exists and ran, which the run doesn't fail as
    /// committed: a known gap.
    pub known_gap: bool,
    /// The gap marks one that ran nothing: one the probe skipped, or where
    /// the input stopped. A gap marks a hypercase whose test fails, so the run
    /// refuses such a gap, and it is a problem with the archive, not a
    /// known gap, which [`Model::problems`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub misplaced: bool,
    /// The gap is a `variant/*` gap of the base's, which marks the hypercase of
    /// a hand-written variant whose committed failure file is the base's
    /// hypercase's.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub shared: bool,
    /// A gap marks a hypercase whose test passed: a gap that is closed,
    /// which the run fails until the gap is removed.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub closed: bool,
    /// The run fails the hypercase as it is committed: its outcome says failed or
    /// panicked, the test's own verdict, and no gap marks it; it says skipped
    /// under a test with no probe ([`Test::no_probe`]), which the run runs,
    /// whether or not a gap marks it; or a gap marks it and it says passed, a
    /// gap that is closed, until the gap is removed.
    pub fails: bool,
    /// Its files under `out/<test>/`, by path, less outcome and, for
    /// a hypercase that ran, inputs, which a hypercase that didn't run has none of. A
    /// known gap's failure file, its test's failure text, is among them.
    pub files: Vec<String>,
    /// A file morphism's product's files under `via/<test>/`, by path.
    pub product: Vec<String>,
    /// Its inputs file, where it has one that parses: the reverse map of
    /// each of its files, by path.
    pub inputs: Option<Vec<Map>>,
    /// Names the hypercase as a page's link does: its row's input, then `#`,
    /// then its test, as `sheet/twice/variant/cycle#resolve/rust`.
    pub address: String,
    /// Its paths, each the IDs of its row's stages its input passes on the
    /// way to its test's outputs: the input, the variant, each morphism's,
    /// the test's. A test has one path from a corpus, but for a test that
    /// records none, which has one with no morphisms.
    pub paths: Vec<Vec<String>>,
    /// The addresses of the nearest hypercases a page opens above it, below it,
    /// before it and after it in the matrix, or, given changes, the nearest
    /// that changed, as [`Model::navigate`] finds them, each empty where
    /// there is none; `None` where it didn't find them.
    pub neighbours: Option<Vec<String>>,
}

/// One file's reverse map: the input lines it comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Map {
    /// The file's path under `out/<test>/`, or a product's file as
    /// `via/<test>/<path>`, as the inputs file names it.
    pub path: String,
    /// It depends on all of its hypercase's inputs.
    pub all: bool,
    pub ranges: Vec<Range>,
}

/// Lines of one section of the hypercase's archive: `start` and `end`, from 1,
/// `end` included, or both 0 for the whole section. `bad` says why the view
/// shows no lines of it, where it names a section the archive doesn't
/// have, or lines its section doesn't, as a problem says too.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Range {
    pub section: String,
    pub start: usize,
    pub end: usize,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub bad: String,
}

/// One archive, by its path from the top of the repository, with its
/// corpus, its name and its sections, in their order.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Archive {
    pub path: String,
    pub corpus: String,
    pub name: String,
    pub sections: Vec<Section>,
}

/// One section of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Section {
    pub name: String,
    /// Its bytes, or, where they aren't UTF-8, which a JSON string can't
    /// carry, their base64.
    pub data: String,
    /// `data` is base64.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub base64: bool,
    /// The loader leaves the section out of every input and hypercase, as a
    /// problem says.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub dropped: bool,
}

impl Model {
    /// The model as indented JSON, ending with a newline, with no character
    /// escaped for HTML: what `hypercase view --json` writes. Go:
    /// Model.JSON.
    pub fn json(&self) -> Vec<u8> {
        let mut enc = Encoder::new();
        enc.set_escape_html(false);
        enc.set_indent("  ");
        enc.encode(self).expect("a model always encodes")
    }
}
