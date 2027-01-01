// Ported from github.com/sdboyer/hypercase/internal/view/hypercase_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::super::changes::changes_test::member_of;
use super::super::changes::rows_by_input;
use super::super::{
    AXIS_PATHS, AXIS_TEST_VARIANTS, AXIS_VARIANTS, Archive, BASE, BY_TYPE, Case, Changes, Corpus,
    Declined, FileChange, GoneInput, GoneTest, GoneVariant, HAND_VARIANT, Hypercase,
    HypercaseChange, Input, InputFile, KIND_APPEARED, KIND_BYTES, KIND_DISAPPEARED, KIND_GAP,
    KIND_OUTCOME, KIND_RANGES, KIND_STANDING, LINE_ADD, LINE_DEL, Line, MARK_FAILED, MARK_GAP,
    MARK_PASSED, MORPHISM, Matrix, Member, MemberChange, Model, NOT_RUN, PERTURBATION_VARIANT,
    Package, Path, Perturbation, Reach, Row, STAND_DECLINED, STAND_HYPERCASE, STAND_MISSING,
    STAND_NA, STAND_NO_OUTCOME, STAND_NONE, STAND_STOPPED, STAND_UNREACHED, STAND_UNRECORDED,
    SUITE, Section, Segment, Stated, TODO_NO_OUTCOME, Test, TestLang, Text, Type, Variant, compare,
    new_matrix, plain_text,
};
use super::merge_key;
use crate::archive::{HypercaseId, InputId, TestId, parse_hypercase_id};
use crate::internal::registry::{RAW_INPUT, raw_id};
use crate::internal::{base64, json};
use crate::toolchain::LANG;

/// The archives of the sheets model.
pub(crate) const PRICES_A: &str = "testdata/csv/prices.txtar";
pub(crate) const DIVIDE_A: &str = "testdata/sheet/divide.txtar";
pub(crate) const LOOP_A: &str = "testdata/sheet/loop.txtar";
pub(crate) const EMPTY_A: &str = "testdata/sheet/empty.txtar";
pub(crate) const WIDE_A: &str = "testdata/grid/wide.txtar";

/// The address an input's name writes out, as a row's id gives it in a
/// model the loader builds, for a model a test writes by hand. Go: address.
pub(crate) fn address(input: &str) -> HypercaseId {
    parse_hypercase_id(input).unwrap_or_else(|err| panic!("{input}: {err}"))
}

/// Strings, as a list.
pub(crate) fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// The id the loader gives a test of the Go registries' name. Go: goID.
pub(crate) fn go_id(name: &str) -> TestId {
    TestId::new(name, LANG.go)
}

/// The name of a test of the Go registries' name, its id written out. Go:
/// goName.
pub(crate) fn go_name(name: &str) -> String {
    go_id(name).to_string()
}

/// The names of tests of the Go registries' names. Go: goNames.
pub(crate) fn go_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| go_name(n)).collect()
}

/// A test a test writes by hand, by its name, as the loader builds it
/// from the Go registries: by its name and id, and with its paths'
/// morphisms by theirs. Go: goTest.
pub(crate) fn go_test(mut c: Test) -> Test {
    c.id = go_id(&c.name);
    c.name = go_name(&c.name);
    for p in c.paths.iter_mut().flatten() {
        p.morphisms = p.morphisms.iter().map(|c| go_name(c)).collect();
    }
    c
}

/// A hypercase a test writes by hand, by its test's name, as the loader builds
/// it for a test of the Go registries. Go: goHypercase.
pub(crate) fn go_hypercase(mut c: Hypercase) -> Hypercase {
    c.test_id = go_id(&c.test);
    c.test = go_name(&c.test);
    c
}

/// Plain text of one segment.
pub(crate) fn text(s: &str) -> Text {
    Text(vec![Segment {
        text: s.to_owned(),
        url: String::new(),
    }])
}

/// A path from a corpus through morphisms.
pub(crate) fn path(corpus: &str, morphisms: &[&str]) -> Path {
    Path {
        corpus: corpus.to_owned(),
        morphisms: strs(morphisms),
    }
}

/// A hypercase of a test of the Go registries' name that exists, of a state and
/// its detail, with no files, as the loader builds it.
pub(crate) fn hypercase(test: &str, state: &str, detail: &str) -> Hypercase {
    let mut outcome = state.to_owned();
    if !detail.is_empty() {
        outcome += " ";
        outcome += detail;
    }
    go_hypercase(Hypercase {
        test: test.to_owned(),
        present: true,
        outcome,
        state: state.to_owned(),
        detail: detail.to_owned(),
        ..Hypercase::default()
    })
}

/// The hypercase, which the run fails.
fn fails(mut c: Hypercase) -> Hypercase {
    c.fails = true;
    c
}

/// The hypercase, a known gap the gap of the text marks.
fn known(mut c: Hypercase, gap: &str) -> Hypercase {
    c.known_gap = true;
    c.gap = text(gap);
    c
}

/// The hypercase, with files.
fn with_files(mut c: Hypercase, files: &[&str]) -> Hypercase {
    c.files = strs(files);
    c
}

/// A test of the Go registries' name, of a kind, over corpora, with paths,
/// as the loader builds it: by its name and id, and with its paths'
/// morphisms by theirs. Go: goTest.
fn test(name: &str, kind: &str, corpora: &[&str], paths: Vec<Path>) -> Test {
    go_test(Test {
        name: name.to_owned(),
        kind: kind.to_owned(),
        corpora: strs(corpora),
        paths: Some(paths),
        ..Test::default()
    })
}

/// A suite that consumes a type.
pub(crate) fn suite(name: &str, consumes: &str, corpora: &[&str], paths: Vec<Path>) -> Test {
    Test {
        consumes: consumes.to_owned(),
        ..test(name, SUITE, corpora, paths)
    }
}

/// A morphism between two types.
fn morphism(name: &str, from: &str, to: &str, corpora: &[&str], paths: Vec<Path>) -> Test {
    Test {
        from: from.to_owned(),
        to: to.to_owned(),
        ..test(name, MORPHISM, corpora, paths)
    }
}

/// A row of an archive.
pub(crate) fn row(
    input: &str,
    archive: &str,
    prefix: &str,
    kind: &str,
    name: &str,
    flaws: Vec<Stated>,
    hypercases: Vec<Hypercase>,
) -> Row {
    Row {
        input: input.to_owned(),
        id: address(input),
        archive: archive.to_owned(),
        prefix: prefix.to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        flaws,
        hypercases,
        ..Row::default()
    }
}

/// A flaw an input states, and how.
fn stated(name: &str, how: &str) -> Stated {
    Stated {
        name: name.to_owned(),
        how: how.to_owned(),
    }
}

/// A perturbation that gives and keeps flaws, owned by a package or none.
fn perturbation(
    name: &str,
    gives: &[&str],
    keeps: &[&str],
    probe: bool,
    owner: &str,
) -> Perturbation {
    Perturbation {
        name: name.to_owned(),
        gives: strs(gives),
        keeps: strs(keeps),
        probe,
        owner: owner.to_owned(),
        lang: LANG.go.to_owned(),
        ..Perturbation::default()
    }
}

/// A section of text.
pub(crate) fn section(name: &str, data: &str) -> Section {
    Section {
        name: name.to_owned(),
        data: data.to_owned(),
        ..Section::default()
    }
}

/// A type node.
pub(crate) fn type_node(id: &str, corpus: &str, raw: bool) -> Type {
    Type {
        id: id.to_owned(),
        corpus: corpus.to_owned(),
        raw,
        ..Type::default()
    }
}

/// A corpus of a type, with its tests, of the Go registries' names, and
/// rows.
pub(crate) fn corpus(name: &str, r#type: &str, tests: &[&str], rows: Vec<Row>) -> Corpus {
    Corpus {
        name: name.to_owned(),
        r#type: r#type.to_owned(),
        tests: go_names(tests),
        rows,
        ..Corpus::default()
    }
}

/// A model of a small sheets project. Its morphisms go from CSV to Sheet
/// (import), Sheet to Parsed (parse), Parsed to Graph (resolve), and Grid
/// to Graph (gridparse); calc consumes Sheet, format Parsed, evaluate Graph,
/// and count the raw input view of the grid corpus. The csv corpus runs
/// import, calc and parse alone. The sheet corpus's type has three
/// perturbations: looped, which gives circular and keeps nothing; renamed,
/// which keeps circular; and spill, which keeps dangling. divide has a
/// hand-written variant, broken, and looped's variant; renamed declined it,
/// as its declined section says, and spill's variant is missing: neither it
/// nor a declined section is there. loop has only its base, and looped
/// declined it. empty's base is malformed, so the input stops at parse, and
/// looped and renamed declined it for one reason. The grid corpus's wide
/// has a gap on an evaluate hypercase that doesn't exist. One package,
/// sheets, owns the perturbations. Go: sheets.
pub(crate) fn sheets() -> Model {
    Model {
        format: 12,
        packages: vec![Package {
            dir: "sheets".to_owned(),
            format: 12,
            ..Package::default()
        }],
        types: vec![
            type_node("CSV", "csv", false),
            type_node("Grid", "grid", false),
            type_node("Sheet", "sheet", false),
            type_node("Graph", "", false),
            type_node("Parsed", "", false),
            type_node("raw:grid", "grid", true),
        ],
        tests: vec![
            suite(
                "calc",
                "Sheet",
                &["csv", "sheet"],
                vec![path("csv", &["import"]), path("sheet", &[])],
            ),
            suite("count", "raw:grid", &["grid"], vec![path("grid", &[])]),
            suite(
                "evaluate",
                "Graph",
                &["grid", "sheet"],
                vec![
                    path("grid", &["gridparse"]),
                    path("sheet", &["resolve", "parse"]),
                ],
            ),
            suite(
                "format",
                "Parsed",
                &["sheet"],
                vec![path("sheet", &["parse"])],
            ),
            morphism(
                "gridparse",
                "Grid",
                "Graph",
                &["grid"],
                vec![path("grid", &[])],
            ),
            morphism("import", "CSV", "Sheet", &["csv"], vec![path("csv", &[])]),
            morphism(
                "parse",
                "Sheet",
                "Parsed",
                &["csv", "sheet"],
                vec![path("csv", &["import"]), path("sheet", &[])],
            ),
            morphism(
                "resolve",
                "Parsed",
                "Graph",
                &["sheet"],
                vec![path("sheet", &["parse"])],
            ),
        ],
        corpora: vec![
            corpus(
                "csv",
                "CSV",
                &["import", "parse", "calc"],
                vec![row(
                    "csv/prices",
                    PRICES_A,
                    "",
                    BASE,
                    "",
                    vec![],
                    vec![
                        hypercase("import", "passed", ""),
                        hypercase("parse", "passed", ""),
                        hypercase("calc", "passed", ""),
                    ],
                )],
            ),
            corpus(
                "grid",
                "Grid",
                &["gridparse", "count", "evaluate"],
                vec![row(
                    "grid/wide",
                    WIDE_A,
                    "",
                    BASE,
                    "",
                    vec![],
                    vec![
                        hypercase("gridparse", "passed", ""),
                        hypercase("count", "passed", ""),
                        go_hypercase(Hypercase {
                            test: "evaluate".to_owned(),
                            gap: text("evaluate should run on wide (#4)"),
                            ..Hypercase::default()
                        }),
                    ],
                )],
            ),
            Corpus {
                perturbations: vec![
                    perturbation("looped", &["circular"], &[], false, "sheets"),
                    perturbation("renamed", &[], &["circular"], true, "sheets"),
                    perturbation("spill", &[], &["dangling"], false, "sheets"),
                ],
                ..corpus(
                    "sheet",
                    "Sheet",
                    &["parse", "resolve", "calc", "format", "evaluate"],
                    vec![
                        row(
                            "sheet/divide",
                            DIVIDE_A,
                            "",
                            BASE,
                            "",
                            vec![],
                            vec![
                                hypercase("parse", "passed", ""),
                                hypercase("resolve", "passed", ""),
                                hypercase("calc", "passed", ""),
                                hypercase("format", "skipped", "no formulas"),
                                hypercase("evaluate", "passed", ""),
                            ],
                        ),
                        row(
                            "sheet/divide/variant/broken",
                            DIVIDE_A,
                            "variant/broken/",
                            HAND_VARIANT,
                            "broken",
                            vec![stated("malformed", "")],
                            vec![
                                hypercase("parse", "passed", ""),
                                hypercase("resolve", "stopped", "parse"),
                                hypercase("calc", "passed", ""),
                                hypercase("format", "stopped", "parse"),
                                hypercase("evaluate", "stopped", "parse"),
                            ],
                        ),
                        row(
                            "sheet/divide/perturbation/looped/go",
                            DIVIDE_A,
                            "perturbation/looped/go/",
                            PERTURBATION_VARIANT,
                            "looped",
                            vec![stated("circular", "given")],
                            vec![
                                hypercase("parse", "passed", ""),
                                known(
                                    hypercase("resolve", "passed", ""),
                                    "resolve misses the cycle (#9)",
                                ),
                                hypercase("calc", "passed", ""),
                                with_files(hypercase("format", "passed", ""), &["formulas.txt"]),
                                hypercase("evaluate", "passed", ""),
                            ],
                        ),
                        row(
                            "sheet/loop",
                            LOOP_A,
                            "",
                            BASE,
                            "",
                            vec![stated("circular", ""), stated("dangling", "")],
                            vec![
                                hypercase("parse", "passed", ""),
                                hypercase("resolve", "passed", ""),
                                fails(hypercase("calc", "failed", "")),
                                fails(hypercase("format", "panicked", "")),
                                hypercase("evaluate", "stopped", "resolve"),
                            ],
                        ),
                        row(
                            "sheet/empty",
                            EMPTY_A,
                            "",
                            BASE,
                            "",
                            vec![stated("malformed", "")],
                            vec![
                                hypercase("parse", "passed", ""),
                                hypercase("resolve", "stopped", "parse"),
                                hypercase("calc", "passed", ""),
                                hypercase("format", "stopped", "parse"),
                                hypercase("evaluate", "stopped", "parse"),
                            ],
                        ),
                    ],
                )
            },
        ],
        archives: vec![
            Archive {
                path: DIVIDE_A.to_owned(),
                sections: vec![
                    section("in/sheet/A1", "=B1/C1\n"),
                    section("in/sheet/B1", "4\n"),
                    section("variant/broken/in/sheet/C1", "=\n"),
                    section("perturbation/looped/go/in/sheet/A1", "=A1\n"),
                    section("perturbation/looped/go/delete", "sheet/B1\n"),
                    section(
                        "perturbation/looped/go/out/format/go/formulas.txt",
                        "A1 =A1\n",
                    ),
                    section(
                        "perturbation/renamed/go/declined",
                        "A1048576 is on the last row, so it can't move down\n",
                    ),
                ],
                ..Archive::default()
            },
            Archive {
                path: LOOP_A.to_owned(),
                sections: vec![
                    section("in/sheet/A1", "=A1\n"),
                    section(
                        "perturbation/looped/go/declined",
                        "the base states dangling, which looped neither gives nor keeps\n",
                    ),
                ],
                ..Archive::default()
            },
            Archive {
                path: EMPTY_A.to_owned(),
                sections: vec![
                    section(
                        "perturbation/looped/go/declined",
                        "the sheet has no cells\n",
                    ),
                    section(
                        "perturbation/renamed/go/declined",
                        "the sheet has no cells\n",
                    ),
                ],
                ..Archive::default()
            },
        ],
        ..Model::default()
    }
}

/// The matrix's input of an archive. Go: input.
pub(crate) fn input(m: &Matrix, archive: &str) -> Input {
    for g in &m.rows {
        for input in &g.inputs {
            if input.archive == archive {
                return input.clone();
            }
        }
    }
    panic!("no input of {archive}");
}

/// An input's case under a test. Go: kase.
pub(crate) fn kase(m: &Matrix, archive: &str, test: &str) -> Case {
    let input = input(m, archive);
    let i = m.tests.iter().position(|t| t == test);
    match i {
        Some(i) if input.cases.len() == m.tests.len() => input.cases[i].clone(),
        _ => panic!(
            "{archive} has {} cases, and the matrix {} tests, {test} among them at {i:?}",
            input.cases.len(),
            m.tests.len()
        ),
    }
}

/// The model's test of the Go registries' name.
fn test_of<'a>(m: &'a mut Model, name: &str) -> &'a mut Test {
    m.tests
        .iter_mut()
        .find(|c| c.id == go_id(name))
        .unwrap_or_else(|| panic!("no test {name}"))
}

/// The row's hypercase under a test of the Go registries' name.
fn hypercase_of<'a>(r: &'a mut Row, test: &str) -> &'a mut Hypercase {
    r.hypercases
        .iter_mut()
        .find(|c| c.test_id == go_id(test))
        .unwrap_or_else(|| panic!("no hypercase of {test} in {}", r.input))
}

/// The archive's section of the name.
fn section_of<'a>(a: &'a mut Archive, name: &str) -> &'a mut Section {
    a.sections
        .iter_mut()
        .find(|s| s.name == name)
        .unwrap_or_else(|| panic!("no section {name} in {}", a.path))
}

/// Go: TestNewMatrixOrder. Rows grouped by corpus type and tests by the
/// type each test consumes, both in morphism order, a staircase: depth
/// first from each type no morphism reaches, by ID, so the chain CSV,
/// Sheet, Parsed stays together, the grid corpus's raw input view comes
/// just before its type, and Graph, which both chains reach, comes after
/// both; in a test group, suites, then morphisms; each test with one
/// variant, itself.
#[test]
fn test_new_matrix_order() {
    let m = new_matrix(&sheets());
    assert_eq!(
        m.order,
        strs(&["CSV", "Sheet", "Parsed", "raw:grid", "Grid", "Graph"]),
        "morphism order"
    );
    let mut groups = Vec::new();
    for cg in &m.test_groups {
        let mut g = vec![cg.r#type.clone()];
        for tt in &cg.tests {
            g.push(tt.name.clone());
            assert_eq!(
                tt.variants,
                vec![tt.name.clone()],
                "{}'s variants, want only itself",
                tt.name
            );
            assert_eq!(
                tt.langs,
                vec![TestLang {
                    lang: LANG.go.to_owned(),
                    test: go_name(&tt.name),
                }],
                "{}'s languages",
                tt.name
            );
        }
        groups.push(g);
    }
    let want = vec![
        strs(&["CSV", "import"]),
        strs(&["Sheet", "calc", "parse"]),
        strs(&["Parsed", "format", "resolve"]),
        strs(&["raw:grid", "count"]),
        strs(&["Grid", "gridparse"]),
        strs(&["Graph", "evaluate"]),
    ];
    assert_eq!(groups, want, "test groups");
    assert_eq!(
        m.tests,
        strs(&[
            "import/go",
            "calc/go",
            "parse/go",
            "format/go",
            "resolve/go",
            "count/go",
            "gridparse/go",
            "evaluate/go"
        ]),
        "tests"
    );
    let mut rows = Vec::new();
    for g in &m.rows {
        rows.push(g.r#type.clone());
        for input in &g.inputs {
            rows.push(input.name.clone());
        }
    }
    assert_eq!(
        rows,
        strs(&[
            "CSV", "prices", "Sheet", "divide", "loop", "empty", "Grid", "wide"
        ]),
        "row groups and inputs"
    );
}

/// Go: TestNewMatrixOrderCycle. On a cycle of morphisms, which a run
/// refuses but a registry can record, the types no walk from a root reaches
/// come after the rest, and every type is in the order once.
#[test]
fn test_new_matrix_order_cycle() {
    let m = Model {
        types: vec![
            type_node("A", "", false),
            type_node("B", "", false),
            type_node("R", "", false),
            type_node("S", "", false),
        ],
        tests: vec![
            go_test(Test {
                name: "ab".to_owned(),
                kind: MORPHISM.to_owned(),
                from: "A".to_owned(),
                to: "B".to_owned(),
                ..Test::default()
            }),
            go_test(Test {
                name: "ba".to_owned(),
                kind: MORPHISM.to_owned(),
                from: "B".to_owned(),
                to: "A".to_owned(),
                ..Test::default()
            }),
            go_test(Test {
                name: "rs".to_owned(),
                kind: MORPHISM.to_owned(),
                from: "R".to_owned(),
                to: "S".to_owned(),
                ..Test::default()
            }),
        ],
        ..Model::default()
    };
    assert_eq!(
        new_matrix(&m).order,
        strs(&["R", "S", "B", "A"]),
        "morphism order"
    );
}

/// Go: TestNewMatrixReach. Each row group's reach of each test group, the
/// path axis of its cases: whether its type reaches the group's, and
/// the distinct paths the group's tests record from its corpora, none where
/// no test runs over them.
#[test]
fn test_new_matrix_reach() {
    let m = new_matrix(&sheets());
    let reaches: BTreeMap<String, Vec<Reach>> = m
        .rows
        .iter()
        .map(|g| (g.r#type.clone(), g.reach.clone()))
        .collect();
    let r = |by_type: bool, paths: &[&[&str]]| Reach {
        by_type,
        paths: Some(paths.iter().map(|p| strs(p)).collect()),
    };
    let none: &[&[&str]] = &[];
    let want = BTreeMap::from([
        (
            "CSV".to_owned(),
            vec![
                r(true, &[&[]]),
                r(true, &[&["import"]]),
                r(true, none),
                r(false, none),
                r(false, none),
                r(true, none),
            ],
        ),
        (
            "Sheet".to_owned(),
            vec![
                r(false, none),
                r(true, &[&[]]),
                r(true, &[&["parse"]]),
                r(false, none),
                r(false, none),
                r(true, &[&["resolve", "parse"]]),
            ],
        ),
        (
            "Grid".to_owned(),
            vec![
                r(false, none),
                r(false, none),
                r(false, none),
                r(true, &[&[]]),
                r(true, &[&[]]),
                r(true, &[&["gridparse"]]),
            ],
        ),
    ]);
    assert_eq!(reaches, want, "reaches");
}

/// Gives a model a Rust test of each name, as the loader builds it from the
/// Rust registries: Go's test of the name, over the corpus sheet alone, its
/// path from there through the Rust morphisms of the names Go's goes
/// through, with a hypercase of each of the corpus's inputs, Go's hypercase of it,
/// but those of the variants a Go perturbation makes, as a Rust test runs
/// none. Go: inRust.
pub(crate) fn in_rust(m: &mut Model, names: &[&str]) {
    let rust_id = |id: &TestId| TestId::new(id.name(), LANG.rust);
    let by_name: BTreeMap<String, TestId> = m
        .tests
        .iter()
        .map(|c| (c.name.clone(), c.id.clone()))
        .collect();
    let sheet = m
        .corpora
        .iter()
        .position(|c| c.name == "sheet")
        .expect("a corpus sheet");
    for name in names {
        let go = m
            .tests
            .iter()
            .find(|c| c.id == go_id(name))
            .unwrap_or_else(|| panic!("no test {name}"));
        let mut c = go.clone();
        c.id = rust_id(&go.id);
        c.name = c.id.to_string();
        c.corpora = strs(&["sheet"]);
        c.paths = Some(
            go.paths
                .iter()
                .flatten()
                .filter(|p| p.corpus == "sheet")
                .map(|p| Path {
                    corpus: "sheet".to_owned(),
                    morphisms: p
                        .morphisms
                        .iter()
                        .map(|l| rust_id(&by_name[l]).to_string())
                        .collect(),
                })
                .collect(),
        );
        let cp = &mut m.corpora[sheet];
        cp.tests.push(c.name.clone());
        for r in &mut cp.rows {
            if r.kind == PERTURBATION_VARIANT {
                continue;
            }
            let mut k = r
                .hypercases
                .iter()
                .find(|k| k.test_id == go_id(name))
                .unwrap_or_else(|| panic!("no hypercase of {name} in {}", r.input))
                .clone();
            k.test = c.name.clone();
            k.test_id = c.id.clone();
            r.hypercases.push(k);
        }
        m.tests.push(c);
    }
}

/// Gives the sheets model `m` a test of count's name in each of `languages`,
/// with a hypercase on each base and hand-written variant of the grid corpus, a
/// suite over the raw input view of the grid corpus, as Go's count is:
/// registries in which suites of one name run over the raw input views of
/// different corpora are refused. Go: rawViews.
pub(crate) fn raw_views(m: &mut Model, languages: &[&str]) {
    for l in languages {
        let id = TestId::new("count", l);
        m.tests.push(Test {
            name: id.to_string(),
            id: id.clone(),
            kind: SUITE.to_owned(),
            consumes: raw_id("grid"),
            corpora: strs(&["grid"]),
            paths: Some(vec![path("grid", &[])]),
            ..Test::default()
        });
        let cp = m
            .corpora
            .iter_mut()
            .find(|c| c.name == "grid")
            .expect("a corpus grid");
        cp.tests.push(id.to_string());
        for r in &mut cp.rows {
            if r.kind != PERTURBATION_VARIANT {
                r.hypercases.push(Hypercase {
                    test: id.to_string(),
                    test_id: id.clone(),
                    present: true,
                    outcome: "passed".to_owned(),
                    state: "passed".to_owned(),
                    ..Hypercase::default()
                });
            }
        }
    }
}

/// Makes `m`'s test of a name in a language one no registry lists, whose type
/// the model doesn't know. Go: unlisted.
pub(crate) fn unlisted(m: &mut Model, name: &str, l: &str) {
    let id = TestId::new(name, l);
    let c = m
        .tests
        .iter_mut()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("no test {id}"));
    c.kind.clear();
    c.consumes.clear();
    c.from.clear();
    c.to.clear();
    c.paths = None;
}

/// Each test group of a matrix, its type, then each of its tests, with its test
/// in each language. Go: groupsOf.
fn groups_of(mx: &Matrix) -> Vec<Vec<String>> {
    mx.test_groups
        .iter()
        .map(|g| {
            let mut group = vec![g.r#type.clone()];
            for mt in &g.tests {
                let langs: Vec<String> = mt
                    .langs
                    .iter()
                    .map(|l| format!("{} {}", l.lang, l.test))
                    .collect();
                group.push(format!("{}: {}", mt.name, langs.join(", ")));
            }
            group
        })
        .collect()
}

/// Go: TestNewMatrixRawViews. A test's name relates no raw input views, and
/// registries in which suites of one name run over the raw input views of
/// different corpora are refused, as the view refuses them in
/// test_registries_disagree_raw_views, so every language's suite of one name
/// over raw input views is over those of the same corpora, in one group: Go's,
/// Rust's and zig's count over the raw input view of the grid corpus are one
/// test of the matrix. A test no registry lists, which only archives have,
/// stands as the listed tests of its name do, in their group, as zig's count
/// does; and the tests of a name no registry lists in any language are one test
/// of the matrix in the last group, as Go's and Rust's count are where only
/// archives have them.
#[test]
fn test_new_matrix_raw_views() {
    let head = vec![
        strs(&["CSV", "import: go import/go"]),
        strs(&["Sheet", "calc: go calc/go", "parse: go parse/go"]),
        strs(&["Parsed", "format: go format/go", "resolve: go resolve/go"]),
    ];
    let tail = vec![
        strs(&["Grid", "gridparse: go gridparse/go"]),
        strs(&["Graph", "evaluate: go evaluate/go"]),
    ];
    let count = "count: go count/go, rust count/rust, zig count/zig";
    for (what, unlisted_in, want) in [
        (
            "zig's count only archives have",
            &["zig"][..],
            [head.clone(), vec![strs(&["raw:grid", count])], tail.clone()].concat(),
        ),
        (
            "every count only archives have",
            &[LANG.go, LANG.rust, "zig"],
            [head.clone(), tail.clone(), vec![strs(&["", count])]].concat(),
        ),
    ] {
        let mut m = sheets();
        raw_views(&mut m, &[LANG.rust, "zig"]);
        for l in unlisted_in {
            unlisted(&mut m, "count", l);
        }
        assert_eq!(
            groups_of(&new_matrix(&m)),
            want,
            "with {what}, the test groups"
        );
    }
}

/// Go: TestNewMatrixLanguages. A test group's tests of one name, one in
/// each language, are one test of the matrix, which names its test in each,
/// by language; the matrix's tests are each language's, those of one test
/// of the matrix next to each other, and each input has a hypercase of
/// each. The paths of a test's languages through morphisms of the same
/// names are one path, each morphism by its name, as Rust's format goes
/// from sheet through parse/rust and Go's through parse/go.
/// A test no registry lists, whose type the model doesn't know, is the
/// language of the test of its name a registry lists in another language,
/// in that test's group, as Rust's format, which only archives have, is Go's
/// format's in Rust. One whose name no registry lists in any language is in
/// the last group, whose type is empty, as lint is. Go:
/// TestNewMatrixUnlisted.
#[test]
fn test_new_matrix_unlisted() {
    let mut m = sheets();
    in_rust(&mut m, &["format", "resolve"]);
    let resolve = TestId::new("resolve", LANG.rust);
    let lint = TestId::new("lint", LANG.rust);
    let rename = |name: &mut String, id: &mut TestId| {
        if *id == resolve {
            *name = lint.to_string();
            *id = lint.clone();
        }
    };
    for c in &mut m.tests {
        if c.id.lang() != LANG.rust {
            continue;
        }
        c.kind.clear();
        c.consumes.clear();
        c.from.clear();
        c.to.clear();
        c.paths = None;
        rename(&mut c.name, &mut c.id);
    }
    for cp in &mut m.corpora {
        for name in &mut cp.tests {
            if name == "resolve/rust" {
                *name = lint.to_string();
            }
        }
        for r in &mut cp.rows {
            for k in &mut r.hypercases {
                rename(&mut k.test, &mut k.test_id);
            }
        }
    }
    let mx = new_matrix(&m);
    let groups: Vec<Vec<String>> = mx
        .test_groups
        .iter()
        .map(|g| {
            let mut group = vec![g.r#type.clone()];
            for mt in &g.tests {
                let langs: Vec<String> = mt
                    .langs
                    .iter()
                    .map(|l| format!("{} {}", l.lang, l.test))
                    .collect();
                group.push(format!("{}: {}", mt.name, langs.join(", ")));
            }
            group
        })
        .collect();
    let want = vec![
        strs(&["CSV", "import: go import/go"]),
        strs(&["Sheet", "calc: go calc/go", "parse: go parse/go"]),
        strs(&[
            "Parsed",
            "format: go format/go, rust format/rust",
            "resolve: go resolve/go",
        ]),
        strs(&["raw:grid", "count: go count/go"]),
        strs(&["Grid", "gridparse: go gridparse/go"]),
        strs(&["Graph", "evaluate: go evaluate/go"]),
        strs(&["", "lint: rust lint/rust"]),
    ];
    assert_eq!(groups, want, "test groups");
    assert_eq!(
        mx.tests,
        strs(&[
            "import/go",
            "calc/go",
            "parse/go",
            "format/go",
            "format/rust",
            "resolve/go",
            "count/go",
            "gridparse/go",
            "evaluate/go",
            "lint/rust"
        ]),
        "tests"
    );
}

#[test]
fn test_new_matrix_languages() {
    let mut m = sheets();
    in_rust(&mut m, &["format", "parse"]);
    let mx = new_matrix(&m);
    let groups: Vec<Vec<String>> = mx
        .test_groups
        .iter()
        .map(|g| {
            let mut group = vec![g.r#type.clone()];
            for mt in &g.tests {
                let langs: Vec<String> = mt
                    .langs
                    .iter()
                    .map(|l| format!("{} {}", l.lang, l.test))
                    .collect();
                group.push(format!("{}: {}", mt.name, langs.join(", ")));
            }
            group
        })
        .collect();
    let want = vec![
        strs(&["CSV", "import: go import/go"]),
        strs(&[
            "Sheet",
            "calc: go calc/go",
            "parse: go parse/go, rust parse/rust",
        ]),
        strs(&[
            "Parsed",
            "format: go format/go, rust format/rust",
            "resolve: go resolve/go",
        ]),
        strs(&["raw:grid", "count: go count/go"]),
        strs(&["Grid", "gridparse: go gridparse/go"]),
        strs(&["Graph", "evaluate: go evaluate/go"]),
    ];
    assert_eq!(groups, want, "test groups");
    assert_eq!(
        mx.tests,
        strs(&[
            "import/go",
            "calc/go",
            "parse/go",
            "parse/rust",
            "format/go",
            "format/rust",
            "resolve/go",
            "count/go",
            "gridparse/go",
            "evaluate/go"
        ]),
        "tests"
    );
    let h = kase(&mx, DIVIDE_A, "format/rust");
    assert!(
        h.unreached.is_empty() && h.na == 1 && nth_member(&h, 1).standing == STAND_STOPPED,
        "divide × format/rust: {h:?}, want reached, the base skipped and the hand-written variant stopped, as Go's"
    );
    let g = mx
        .rows
        .iter()
        .find(|g| g.r#type == "Sheet")
        .expect("a Sheet row group");
    let paths: Vec<Option<Vec<Vec<String>>>> = g.reach.iter().map(|r| r.paths.clone()).collect();
    let none = Some(vec![]);
    assert_eq!(
        paths,
        vec![
            none.clone(),
            Some(vec![vec![]]),
            Some(vec![strs(&["parse"])]),
            none.clone(),
            none,
            Some(vec![strs(&["resolve", "parse"])]),
        ],
        "Sheet's paths to each test group"
    );
}

/// Go: TestNewMatrixOwnVariants. A test has no member on a variant another
/// language's perturbation makes, or would make, as its language runs no
/// hypercase of it: Rust's format has none on divide's looped, renamed and spill
/// variants, Go's. So its hypercase's standing, key and axes are of its own
/// members alone: divide's under Rust's format, whose base and broken
/// variant stopped at parse, stopped there, and empty's, of one member,
/// expands nothing. The to-do lists list no Rust test with no outcome on a
/// Go variant, and where Go's looped makes a variant it declined at the
/// base, Rust's tests changed nowhere.
#[test]
fn test_new_matrix_own_variants() {
    let mut m = sheets();
    m.corpora[2].rows[0].hypercases[3] = hypercase("format", "stopped", "parse");
    in_rust(&mut m, &["format", "parse"]);
    let mx = new_matrix(&m);
    let stopped = |archive: &str| {
        member(
            STAND_STOPPED,
            "parse",
            merge_key(&[STAND_STOPPED, "parse", archive]),
        )
    };
    let want = |archive: &str, expands: &[&str], members: Vec<Option<Member>>| Case {
        test: "format/rust".to_owned(),
        expands: strs(expands),
        paths: Some(vec![path("sheet", &["parse/rust"])]),
        members,
        standing: STAND_STOPPED.to_owned(),
        reason: "parse".to_owned(),
        key: merge_key(&[STAND_STOPPED, "parse", archive]),
        ..Case::default()
    };
    for (archive, want) in [
        (
            DIVIDE_A,
            want(
                DIVIDE_A,
                &[AXIS_VARIANTS],
                vec![stopped(DIVIDE_A), stopped(DIVIDE_A), None, None, None],
            ),
        ),
        (
            EMPTY_A,
            want(EMPTY_A, &[], vec![stopped(EMPTY_A), None, None, None]),
        ),
    ] {
        assert_eq!(
            kase(&mx, archive, "format/rust"),
            want,
            "{archive} × format/rust"
        );
    }
    // The JSON writes no member as null, as Go's does.
    let data = json::marshal(&kase(&mx, EMPTY_A, "format/rust")).expect("a case encodes");
    assert_eq!(
        String::from_utf8(data).expect("JSON is UTF-8"),
        r#"{"test":"format/rust","paths":[{"corpus":"sheet","morphisms":["parse/rust"]}],"members":[{"standing":"stopped","reason":"parse","key":"stopped\u0000parse\u0000testdata/sheet/empty.txtar"},null,null,null],"hypercases":0,"na":0,"mark":"","failed":0,"gaps":0,"standing":"stopped","reason":"parse","key":"stopped\u0000parse\u0000testdata/sheet/empty.txtar","expands":[]}"#,
        "empty × format/rust's JSON"
    );
    m.matrix = Some(mx);
    m.add_stages();
    m.navigate();
    m.add_todo();
    for l in &m
        .todo
        .expect("add_todo gives the model its to-do lists")
        .lists
    {
        for c in l.groups.iter().flat_map(|g| &g.hypercases) {
            assert!(
                l.kind != TODO_NO_OUTCOME || !c.test.ends_with("/rust"),
                "the to-do lists list {} × {} with no outcome",
                c.input,
                c.test
            );
        }
    }
    let (mut base, mut head) = (sheets(), sheets());
    in_rust(&mut base, &["format", "parse"]);
    in_rust(&mut head, &["format", "parse"]);
    base.corpora[2].rows.remove(2);
    base.archives[0].sections.push(section(
        "perturbation/looped/go/declined",
        "A1 already refers to itself\n",
    ));
    let ch = compare(
        &base,
        &head,
        &ranked(
            KIND_APPEARED,
            "sheet/divide/perturbation/looped/go",
            &["parse", "resolve", "calc", "format", "evaluate"],
        ),
    );
    let mut changed: Vec<&str> = ch.cases.iter().map(|h| h.test.as_str()).collect();
    changed.sort();
    assert_eq!(
        changed,
        [
            "calc/go",
            "evaluate/go",
            "format/go",
            "parse/go",
            "resolve/go"
        ],
        "where Go's looped makes divide's variant, the hypercases that changed"
    );
}

/// Go: TestNewMatrixRefuses, of a model with a hypercase of a Rust test on Go's
/// looped's variant, whose sections and gap line the archive's grammar
/// refuses (archive's test_variant_problems and
/// test_base_gaps_with_perturbations).
#[test]
#[should_panic(
    expected = "view: sheet/divide/perturbation/looped/go has a hypercase of format/rust, a test of another language"
)]
fn test_new_matrix_refuses_hypercase_of_another_language() {
    let mut m = sheets();
    in_rust(&mut m, &["format", "parse"]);
    m.corpora[2].rows[2].hypercases.push(Hypercase {
        test: "format/rust".to_owned(),
        test_id: TestId::new("format", "rust"),
        ..hypercase("format", "passed", "")
    });
    new_matrix(&m);
}

/// Go: TestNewMatrixRefuses, of a model whose test's path names a morphism
/// that is no test of the model, which a registry's check refuses
/// (registry's test_parse).
#[test]
#[should_panic(
    expected = "view: format/go's path from sheet names reparse/go, which is no test of the model"
)]
fn test_new_matrix_refuses_path_through_no_test() {
    let mut m = sheets();
    test_of(&mut m, "format").paths.as_mut().expect("its paths")[0].morphisms =
        strs(&["reparse/go"]);
    new_matrix(&m);
}

/// Go: TestNewMatrixRefuses, of a model whose tests of one name consume two
/// types, as Go's count over the raw input view of grid and Rust's over those
/// of grid and sheet, which the registries' check refuses (registry's
/// test_declare_disagreements).
#[test]
#[should_panic(
    expected = "view: count/go consumes raw:grid and count/rust raw, though a test of one name consumes one type"
)]
fn test_new_matrix_refuses_two_types() {
    let mut m = sheets();
    raw_views(&mut m, &["rust"]);
    m.types.push(type_node(RAW_INPUT, "", false));
    let c = m
        .tests
        .iter_mut()
        .find(|c| c.id == TestId::new("count", "rust"))
        .expect("count/rust");
    c.consumes = RAW_INPUT.to_owned();
    c.corpora = strs(&["grid", "sheet"]);
    c.paths
        .as_mut()
        .expect("its paths")
        .push(path("sheet", &[]));
    new_matrix(&m);
}

/// sheets, with a second corpus of Sheet, sheet2, whose path to format
/// goes through reparse, a morphism from Sheet to Parsed over sheet2.
fn two_paths() -> Model {
    let mut model = sheets();
    model
        .corpora
        .push(corpus("sheet2", "Sheet", &["format"], vec![]));
    model.tests.push(morphism(
        "reparse",
        "Sheet",
        "Parsed",
        &["sheet2"],
        vec![path("sheet2", &[])],
    ));
    test_of(&mut model, "format")
        .paths
        .as_mut()
        .expect("format's paths")
        .push(Path {
            corpus: "sheet2".to_owned(),
            morphisms: go_names(&["reparse"]),
        });
    model
}

/// Go: TestNewMatrixTwoPaths. The path axis's extent is what the tests
/// record, not one by assumption: two corpora of one type whose paths to a
/// test differ give the pair two paths.
#[test]
fn test_new_matrix_two_paths() {
    let m = new_matrix(&two_paths());
    let mut seen = false;
    for g in &m.rows {
        if g.r#type != "Sheet" {
            continue;
        }
        seen = true;
        assert_eq!(g.corpora, strs(&["sheet", "sheet2"]), "Sheet's corpora");
        assert_eq!(
            g.reach[2].paths,
            Some(vec![strs(&["parse"]), strs(&["reparse"])]),
            "Sheet's paths to Parsed"
        );
    }
    assert!(seen, "no Sheet row group");
}

/// The axes each input and each of its cases expands, as `input` and
/// `input × test`, each test's, as `test`, and the matrix's, as the empty
/// string. Go: expandsOf.
fn expands_of(m: &Matrix) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::from([(String::new(), m.expands.clone())]);
    for cg in &m.test_groups {
        for tt in &cg.tests {
            out.insert(tt.name.clone(), tt.expands.clone());
        }
    }
    for g in &m.rows {
        for input in &g.inputs {
            out.insert(input.name.clone(), input.expands.clone());
            for (i, h) in input.cases.iter().enumerate() {
                out.insert(
                    format!("{} × {}", input.name, m.tests[i]),
                    h.expands.clone(),
                );
            }
        }
    }
    out
}

/// Go: TestNewMatrixExpands. A case expands only its axes with more
/// than one member: the variants of an input that has more than its base,
/// the paths where its row group's type has more than one to the test's
/// test group, and the variants of a test that has more than itself. An
/// input expands what one of its cases does, a test its variants where
/// one of its cases does, and the matrix each axis one case does;
/// so an axis of one member everywhere expands nowhere.
#[test]
fn test_new_matrix_expands() {
    let v: &[&str] = &[AXIS_VARIANTS];
    let vp: &[&str] = &[AXIS_VARIANTS, AXIS_PATHS];
    let none: &[&str] = &[];
    let mut bases = sheets();
    bases.corpora.truncate(2); // csv and grid, whose inputs have only their bases
    let mut mutant = new_matrix(&sheets());
    for cg in &mut mutant.test_groups {
        for tt in &mut cg.tests {
            if tt.name == "calc" {
                tt.variants.push("calc-mutant".to_owned());
            }
        }
    }
    mutant.expand();
    let cases: Vec<(&str, Matrix, Vec<(&str, &[&str])>)> = vec![
        (
            "one path to each group",
            new_matrix(&sheets()),
            vec![
                ("", v),
                ("calc", none),
                ("format", none),
                ("prices", none),
                ("prices × calc/go", none),
                ("prices × import/go", none),
                ("wide", none),
                ("wide × count/go", none),
                ("divide", v),
                ("divide × calc/go", v),
                ("divide × format/go", v),
                ("divide × import/go", v),
                ("loop", v),
                ("loop × format/go", v),
            ],
        ),
        (
            "two paths from Sheet to Parsed",
            new_matrix(&two_paths()),
            vec![
                ("", vp),
                ("format", none),
                ("prices", none),
                ("prices × format/go", none),
                ("prices × calc/go", none),
                ("divide", vp),
                ("divide × calc/go", v),
                ("divide × format/go", vp),
                ("divide × resolve/go", vp),
                ("divide × evaluate/go", v),
            ],
        ),
        (
            "inputs of only their bases",
            new_matrix(&bases),
            vec![
                ("", none),
                ("prices", none),
                ("prices × calc/go", none),
                ("wide", none),
                ("wide × evaluate/go", none),
            ],
        ),
        (
            "a test of two variants",
            mutant,
            vec![
                ("", &[AXIS_VARIANTS, AXIS_TEST_VARIANTS]),
                ("calc", &[AXIS_TEST_VARIANTS]),
                ("format", none),
                ("prices", none),
                ("prices × calc/go", &[AXIS_TEST_VARIANTS]),
                ("prices × parse/go", none),
                ("divide", v),
                ("divide × calc/go", &[AXIS_VARIANTS, AXIS_TEST_VARIANTS]),
                ("divide × format/go", v),
            ],
        ),
    ];
    for (name, m, want) in cases {
        let got = expands_of(&m);
        for (k, w) in want {
            assert_eq!(got.get(k), Some(&strs(w)), "{name}: {k:?} expands");
        }
    }
}

/// Go: TestNewMatrixNoPaths. Where no test records paths, no reach of a
/// test group whose tests run over the row group's corpora has paths, nor
/// any case; a reach of a group none of whose tests runs over them has
/// none.
#[test]
fn test_new_matrix_no_paths() {
    let mut model = sheets();
    for c in &mut model.tests {
        c.paths = None;
    }
    let m = new_matrix(&model);
    // A corpus type, a test group's type → a test of the group runs over a
    // corpus of the type.
    let mut over = BTreeSet::new();
    for c in &model.tests {
        for corpus in &c.corpora {
            for cp in &model.corpora {
                if cp.name == *corpus {
                    for cg in &m.test_groups {
                        if cg.tests.iter().any(|t| t.name == c.id.name()) {
                            over.insert((cp.r#type.clone(), cg.r#type.clone()));
                        }
                    }
                }
            }
        }
    }
    for g in &m.rows {
        for (ci, r) in g.reach.iter().enumerate() {
            let cg = &m.test_groups[ci].r#type;
            if over.contains(&(g.r#type.clone(), cg.clone())) {
                assert_eq!(
                    r.paths, None,
                    "{} reaches {cg} with paths without recorded paths, want None",
                    g.r#type
                );
            } else {
                assert_eq!(
                    r.paths,
                    Some(vec![]),
                    "{} reaches {cg} with paths, where no test runs over its corpora, want none",
                    g.r#type
                );
            }
        }
    }
    assert_eq!(
        kase(&m, DIVIDE_A, "evaluate/go").paths,
        None,
        "divide × evaluate's paths without recorded paths"
    );
}

/// Go: TestNewMatrixReadsIDs. The view takes an input's corpus, archive
/// and variant from the address the loader gives its row, as its id, and
/// parses no name it is given. So a row whose name the address grammar
/// refuses, by a model written by hand, still gives its input, its
/// variant, its hypercase's address and its perturbation's missing variant,
/// each by its id.
#[test]
fn test_new_matrix_reads_ids() {
    const A: &str = "testdata/Sheet/x.txtar";
    let at = |id: InputId| HypercaseId::new("Sheet", "x", &id, &TestId::ZERO);
    let calc = hypercase("calc", "passed", "");
    let mut m = Model {
        types: vec![Type {
            id: "Sheet".to_owned(),
            corpus: "Sheet".to_owned(),
            ..Type::default()
        }],
        tests: vec![suite("calc", "Sheet", &["Sheet"], vec![path("Sheet", &[])])],
        corpora: vec![Corpus {
            name: "Sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            perturbations: vec![perturbation("looped", &[], &[], false, "sheets")],
            variant_pairs: vec![],
            tests: go_names(&["calc"]),
            description: Text::default(),
            rows: vec![
                Row {
                    input: "Sheet/x".to_owned(),
                    id: at(InputId::BASE),
                    archive: A.to_owned(),
                    kind: BASE.to_owned(),
                    hypercases: vec![calc.clone()],
                    ..Row::default()
                },
                Row {
                    input: "Sheet/x/variant/v".to_owned(),
                    id: at(InputId::variant("v")),
                    archive: A.to_owned(),
                    prefix: "variant/v/".to_owned(),
                    kind: HAND_VARIANT.to_owned(),
                    name: "v".to_owned(),
                    hypercases: vec![calc],
                    ..Row::default()
                },
            ],
        }],
        archives: vec![Archive {
            path: A.to_owned(),
            sections: vec![
                Section {
                    name: "in/sheet/A1".to_owned(),
                    data: "1\n".to_owned(),
                    ..Section::default()
                },
                Section {
                    name: "variant/v/in/sheet/A1".to_owned(),
                    data: "2\n".to_owned(),
                    ..Section::default()
                },
            ],
            ..Archive::default()
        }],
        ..Model::default()
    };
    m.add_stages();
    let input = input(&new_matrix(&m), A);
    let got: Vec<String> = input
        .variants
        .iter()
        .map(|v| format!("{} {}", v.input, v.id))
        .collect();
    let want = strs(&[
        "Sheet/x ",
        "Sheet/x/variant/v variant/v",
        "Sheet/x/perturbation/looped/go perturbation/looped/go",
    ]);
    assert_eq!(
        (input.name.as_str(), input.address.as_str(), got),
        ("x", "Sheet/x", want),
        "the input's name, address and variants"
    );
    assert_eq!(
        m.corpora[0].rows[1].hypercases[0].address, "Sheet/x/variant/v#calc/go",
        "the variant's hypercase's address"
    );
}

/// An input file of a path and a section.
fn file(path: &str, section: &str) -> InputFile {
    InputFile {
        path: path.to_owned(),
        section: section.to_owned(),
    }
}

/// Go: TestNewMatrixVariants. An input's variant axis is its base, its
/// hand-written variants, then every perturbation of its type, by name,
/// made, declined with the reason its declined section gives, or missing
/// where the archive has neither, each with its perturbation's language;
/// each variant's input view is the base's with its own in/ laid over it
/// and its delete applied. The input's address is its base's.
#[test]
fn test_new_matrix_variants() {
    let m = new_matrix(&sheets());
    let divide = input(&m, DIVIDE_A);
    let base = vec![
        file("sheet/A1", "in/sheet/A1"),
        file("sheet/B1", "in/sheet/B1"),
    ];
    let variant =
        |input: &str, kind: &str, name: &str, files: Vec<InputFile>, deleted: &[&str]| Variant {
            input: input.to_owned(),
            hypercase_id: address(input),
            // The variant's ID is its input past the corpus and archive.
            id: input.splitn(3, '/').nth(2).unwrap_or_default().to_owned(),
            kind: kind.to_owned(),
            name: name.to_owned(),
            files,
            deleted: strs(deleted),
            ..Variant::default()
        };
    let mut broken_files = base.clone();
    broken_files.push(file("sheet/C1", "variant/broken/in/sheet/C1"));
    let want = vec![
        variant("sheet/divide", BASE, "", base.clone(), &[]),
        variant(
            "sheet/divide/variant/broken",
            HAND_VARIANT,
            "broken",
            broken_files,
            &[],
        ),
        Variant {
            lang: LANG.go.to_owned(),
            ..variant(
                "sheet/divide/perturbation/looped/go",
                PERTURBATION_VARIANT,
                "looped",
                vec![file("sheet/A1", "perturbation/looped/go/in/sheet/A1")],
                &["sheet/B1"],
            )
        },
        Variant {
            lang: LANG.go.to_owned(),
            declined: Some(Declined {
                reason: "A1048576 is on the last row, so it can't move down".to_owned(),
            }),
            ..variant(
                "sheet/divide/perturbation/renamed/go",
                PERTURBATION_VARIANT,
                "renamed",
                vec![],
                &[],
            )
        },
        Variant {
            lang: LANG.go.to_owned(),
            missing: true,
            ..variant(
                "sheet/divide/perturbation/spill/go",
                PERTURBATION_VARIANT,
                "spill",
                vec![],
                &[],
            )
        },
    ];
    assert_eq!(divide.variants, want, "divide's variants");
    assert_eq!(
        (divide.name.as_str(), divide.address.as_str()),
        ("divide", "sheet/divide"),
        "divide's name and address"
    );
    let mut got = Vec::new();
    for v in input(&m, LOOP_A).variants {
        let reason = if let Some(d) = &v.declined {
            format!("declined: {}", d.reason)
        } else if v.missing {
            "missing".to_owned()
        } else {
            String::new()
        };
        got.push(format!("{} {reason}", v.input));
    }
    let want = strs(&[
        "sheet/loop ",
        "sheet/loop/perturbation/looped/go declined: the base states dangling, which looped neither gives nor keeps",
        "sheet/loop/perturbation/renamed/go missing",
        "sheet/loop/perturbation/spill/go missing",
    ]);
    assert_eq!(got, want, "loop's variants");
}

/// A member of a standing, its reason and its key, which a page doesn't
/// open.
fn member(standing: &str, reason: &str, key: String) -> Option<Member> {
    Some(Member {
        standing: standing.to_owned(),
        reason: reason.to_owned(),
        key,
        opens: false,
    })
}

/// A member a page opens, of a standing and its reason.
fn opens(standing: &str, reason: &str) -> Option<Member> {
    Some(Member {
        standing: standing.to_owned(),
        reason: reason.to_owned(),
        key: String::new(),
        opens: true,
    })
}

/// A case's member of its input's ith variant, which it has.
fn nth_member(h: &Case, i: usize) -> &Member {
    h.members[i].as_ref().expect("a member of the variant")
}

/// Go: TestNewMatrixCases. Each case has a member for each
/// variant of its input: a hypercase, or why it is none, stopped at a morphism,
/// skipped by the probe, declined, with no outcome, or unreached, by type or
/// because the test doesn't run over the corpus; with the hypercases counted and
/// marked, and the n/a counted apart; a variant with no outcome with the
/// text of the gap that marks it; and each but a hypercase and an n/a,
/// which a page opens, with a key of its standing and reason, so two
/// perturbations that declined the base for one reason share one; a hypercase
/// whose test failed or panicked marks its case failed.
#[test]
fn test_new_matrix_cases() {
    let m = new_matrix(&sheets());
    const RENAMED: &str = "A1048576 is on the last row, so it can't move down";
    const DANGLING: &str = "the base states dangling, which looped neither gives nor keeps";
    let declined_at = |archive: &str| {
        vec![
            member(
                STAND_DECLINED,
                RENAMED,
                merge_key(&[STAND_DECLINED, RENAMED, archive]),
            ),
            member(STAND_MISSING, "", merge_key(&[STAND_MISSING, archive])),
        ]
    };
    let unreached = |why: &str, about: &str, n: usize| {
        vec![
            member(
                STAND_UNREACHED,
                "",
                merge_key(&[STAND_UNREACHED, why, about])
            );
            n
        ]
    };
    let vs = strs(&[AXIS_VARIANTS]); // the axes a sheet input's cases expand: its variants
    let sheet_path = |morphisms: &[&str]| Some(vec![path("sheet", morphisms)]);
    let h = |test: &str| Case {
        test: test.to_owned(),
        expands: vs.clone(),
        ..Case::default()
    };
    let cases = vec![
        (
            DIVIDE_A,
            "format/go",
            Case {
                paths: sheet_path(&["parse/go"]),
                members: [
                    vec![
                        opens(STAND_NA, "no formulas"),
                        member(
                            STAND_STOPPED,
                            "parse",
                            merge_key(&[STAND_STOPPED, "parse", DIVIDE_A]),
                        ),
                        opens(STAND_HYPERCASE, ""),
                    ],
                    declined_at(DIVIDE_A),
                ]
                .concat(),
                hypercases: 1,
                na: 1,
                mark: MARK_PASSED.to_owned(),
                ..h("format/go")
            },
        ),
        (
            DIVIDE_A,
            "resolve/go",
            Case {
                paths: sheet_path(&["parse/go"]),
                hypercases: 2,
                mark: MARK_GAP.to_owned(),
                gaps: 1,
                members: [
                    vec![
                        opens(STAND_HYPERCASE, ""),
                        member(
                            STAND_STOPPED,
                            "parse",
                            merge_key(&[STAND_STOPPED, "parse", DIVIDE_A]),
                        ),
                        opens(STAND_HYPERCASE, ""),
                    ],
                    declined_at(DIVIDE_A),
                ]
                .concat(),
                ..h("resolve/go")
            },
        ),
        (
            DIVIDE_A,
            "import/go",
            Case {
                unreached: BY_TYPE.to_owned(),
                paths: Some(vec![]),
                members: unreached(BY_TYPE, "Sheet", 5),
                key: merge_key(&[STAND_UNREACHED, BY_TYPE, "Sheet"]),
                ..h("import/go")
            },
        ),
        (
            LOOP_A,
            "calc/go",
            Case {
                paths: sheet_path(&[]),
                members: vec![
                    opens(STAND_HYPERCASE, ""),
                    member(
                        STAND_DECLINED,
                        DANGLING,
                        merge_key(&[STAND_DECLINED, DANGLING, LOOP_A]),
                    ),
                    member(STAND_MISSING, "", merge_key(&[STAND_MISSING, LOOP_A])),
                    member(STAND_MISSING, "", merge_key(&[STAND_MISSING, LOOP_A])),
                ],
                hypercases: 1,
                mark: MARK_FAILED.to_owned(),
                failed: 1,
                ..h("calc/go")
            },
        ),
        (
            LOOP_A,
            "format/go",
            Case {
                paths: sheet_path(&["parse/go"]),
                members: vec![
                    opens(STAND_HYPERCASE, ""),
                    member(
                        STAND_DECLINED,
                        DANGLING,
                        merge_key(&[STAND_DECLINED, DANGLING, LOOP_A]),
                    ),
                    member(STAND_MISSING, "", merge_key(&[STAND_MISSING, LOOP_A])),
                    member(STAND_MISSING, "", merge_key(&[STAND_MISSING, LOOP_A])),
                ],
                hypercases: 1,
                mark: MARK_FAILED.to_owned(),
                failed: 1,
                ..h("format/go")
            },
        ),
        (
            EMPTY_A,
            "evaluate/go",
            Case {
                paths: sheet_path(&["resolve/go", "parse/go"]),
                members: vec![
                    member(
                        STAND_STOPPED,
                        "parse",
                        merge_key(&[STAND_STOPPED, "parse", EMPTY_A]),
                    ),
                    member(
                        STAND_DECLINED,
                        "the sheet has no cells",
                        merge_key(&[STAND_DECLINED, "the sheet has no cells", EMPTY_A]),
                    ),
                    member(
                        STAND_DECLINED,
                        "the sheet has no cells",
                        merge_key(&[STAND_DECLINED, "the sheet has no cells", EMPTY_A]),
                    ),
                    member(STAND_MISSING, "", merge_key(&[STAND_MISSING, EMPTY_A])),
                ],
                standing: STAND_STOPPED.to_owned(),
                reason: "parse".to_owned(),
                key: merge_key(&[STAND_STOPPED, "parse", EMPTY_A]),
                ..h("evaluate/go")
            },
        ),
        (
            PRICES_A,
            "format/go",
            Case {
                expands: vec![],
                unreached: NOT_RUN.to_owned(),
                paths: Some(vec![]),
                members: unreached(NOT_RUN, "csv", 1),
                key: merge_key(&[STAND_UNREACHED, NOT_RUN, "csv"]),
                ..h("format/go")
            },
        ),
        (
            PRICES_A,
            "count/go",
            Case {
                expands: vec![],
                unreached: BY_TYPE.to_owned(),
                paths: Some(vec![]),
                members: unreached(BY_TYPE, "CSV", 1),
                key: merge_key(&[STAND_UNREACHED, BY_TYPE, "CSV"]),
                ..h("count/go")
            },
        ),
        (
            WIDE_A,
            "evaluate/go",
            Case {
                expands: vec![],
                paths: Some(vec![path("grid", &["gridparse/go"])]),
                members: vec![member(
                    STAND_NO_OUTCOME,
                    "evaluate should run on wide (#4)",
                    merge_key(&[STAND_NO_OUTCOME, "evaluate should run on wide (#4)", WIDE_A]),
                )],
                standing: STAND_NO_OUTCOME.to_owned(),
                reason: "evaluate should run on wide (#4)".to_owned(),
                key: merge_key(&[STAND_NO_OUTCOME, "evaluate should run on wide (#4)", WIDE_A]),
                ..h("evaluate/go")
            },
        ),
    ];
    for (archive, test, want) in cases {
        assert_eq!(kase(&m, archive, test), want, "{archive} × {test}");
    }
}

/// The report's changes of an input's hypercases under tests of the Go
/// registries' names, each of one rank and with no files. Go: ranked.
pub(crate) fn ranked(rank: &str, c: &str, tests: &[&str]) -> Vec<HypercaseChange> {
    tests
        .iter()
        .map(|test| HypercaseChange {
            input: c.to_owned(),
            test: go_name(test),
            rank: rank.to_owned(),
            ..HypercaseChange::default()
        })
        .collect()
}

/// The members of the changes' case of an archive and a test, the
/// last where there are more, or none.
fn members_of<'a>(ch: &'a Changes, archive: &str, test: &str) -> &'a [MemberChange] {
    ch.cases
        .iter()
        .rfind(|h| h.archive == archive && h.test == test)
        .map_or(&[], |h| &h.members)
}

/// A variant only the base has.
fn gone_variant(archive: &str, input: &str, kind: &str, name: &str) -> GoneVariant {
    GoneVariant {
        archive: archive.to_owned(),
        input: input.to_owned(),
        // The variant's ID is its input past the corpus and archive.
        id: input.splitn(3, '/').nth(2).unwrap_or_default().to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        // Each perturbation of the fixture's types is Go's.
        lang: if kind == PERTURBATION_VARIANT {
            LANG.go.to_owned()
        } else {
            String::new()
        },
    }
}

/// A test only the base has, with its type.
fn gone_test(name: &str, r#type: &str) -> GoneTest {
    GoneTest {
        name: name.to_owned(),
        r#type: r#type.to_owned(),
    }
}

/// Go: TestCompare. A variant that appears, a perturbation that no longer
/// declines the base, a hypercase where the input now stops, whose known gap
/// goes, an outcome, an expectation and an inputs file that change are each
/// a member change of their case, of the kinds the report ranks its
/// hypercase on, and those it doesn't, and a case with none isn't listed; a
/// hand-written variant only the base has is gone, and an input and a test
/// only the base has are named, with their types.
#[test]
fn test_compare() {
    let (mut base, mut head) = (sheets(), sheets());
    let all = ["parse", "resolve", "calc", "format", "evaluate"];
    let sheet = &mut head.corpora[2];
    // A new hand-written variant of divide, in place of broken.
    sheet.rows[1] = row(
        "sheet/divide/variant/wide",
        DIVIDE_A,
        "variant/wide/",
        HAND_VARIANT,
        "wide",
        vec![],
        all.iter().map(|t| hypercase(t, "passed", "")).collect(),
    );
    let looped = &mut sheet.rows[2];
    looped.hypercases[0] = Hypercase {
        outcome: "passed; codes P1".to_owned(),
        codes: strs(&["P1"]),
        ..hypercase("parse", "passed", "")
    }; // parse now errs on it
    looped.hypercases[1] = hypercase("resolve", "stopped", "parse");
    // empty goes, and so does the grid corpus, with its tests.
    sheet.rows.truncate(4);
    head.corpora = vec![head.corpora[0].clone(), head.corpora[2].clone()];
    head.tests
        .retain(|c| c.id != go_id("count") && c.id != go_id("gridparse"));
    // At the base, divide's looped variant doesn't exist: looped declined it.
    base.corpora[2].rows.remove(2);
    base.archives[0].sections.push(section(
        "perturbation/looped/go/declined",
        "A1 already refers to itself\n",
    ));
    // At the base, resolve ran on divide's base, with a known gap; at the
    // head, the input stops at parse.
    base.corpora[2].rows[0].hypercases[1].gap = text("resolve is slow on divide (#3)");
    head.corpora[1].rows[0].hypercases[1] = hypercase("resolve", "stopped", "parse");
    let changes = [
        ranked(KIND_OUTCOME, "sheet/divide", &["resolve"]),
        ranked(KIND_APPEARED, "sheet/divide/variant/wide", &all),
        ranked(KIND_APPEARED, "sheet/divide/perturbation/looped/go", &all),
        ranked(KIND_DISAPPEARED, "sheet/divide/variant/broken", &all),
        ranked(KIND_DISAPPEARED, "sheet/empty", &all),
        ranked(KIND_DISAPPEARED, "grid/wide", &["gridparse", "count"]),
        ranked(KIND_RANGES, "sheet/loop", &["parse"]),
    ]
    .concat();

    let ch = compare(&base, &head, &changes);
    let want = vec![
        GoneInput {
            corpus: "grid".to_owned(),
            archive: WIDE_A.to_owned(),
            name: "wide".to_owned(),
            address: "grid/wide".to_owned(),
            r#type: "Grid".to_owned(),
            variants: vec![gone_variant(WIDE_A, "grid/wide", BASE, "")],
        },
        GoneInput {
            corpus: "sheet".to_owned(),
            archive: EMPTY_A.to_owned(),
            name: "empty".to_owned(),
            address: "sheet/empty".to_owned(),
            r#type: "Sheet".to_owned(),
            variants: vec![
                gone_variant(EMPTY_A, "sheet/empty", BASE, ""),
                gone_variant(
                    EMPTY_A,
                    "sheet/empty/perturbation/looped/go",
                    PERTURBATION_VARIANT,
                    "looped",
                ),
                gone_variant(
                    EMPTY_A,
                    "sheet/empty/perturbation/renamed/go",
                    PERTURBATION_VARIANT,
                    "renamed",
                ),
                gone_variant(
                    EMPTY_A,
                    "sheet/empty/perturbation/spill/go",
                    PERTURBATION_VARIANT,
                    "spill",
                ),
            ],
        },
    ];
    assert_eq!(ch.inputs, want, "inputs only the base has");
    let want = vec![
        gone_test("count/go", "raw:grid"),
        gone_test("gridparse/go", "Grid"),
    ];
    assert_eq!(ch.tests, want, "tests only the base has");
    let want = vec![gone_variant(
        DIVIDE_A,
        "sheet/divide/variant/broken",
        HAND_VARIANT,
        "broken",
    )];
    assert_eq!(ch.gone, want, "gone");
    assert!(
        ch.unplaced.is_empty(),
        "unplaced {:?}, want every hypercase's change in a member",
        ch.unplaced
    );
    let got = |ch: &Changes| -> BTreeMap<(String, String), Vec<MemberChange>> {
        ch.cases
            .iter()
            .map(|h| ((h.archive.clone(), h.test.clone()), h.members.clone()))
            .collect()
    };
    let member = |got: &BTreeMap<(String, String), Vec<MemberChange>>,
                  archive: &str,
                  test: &str,
                  variant: &str| {
        got.get(&(archive.to_owned(), test.to_owned()))
            .and_then(|ms| ms.iter().find(|m| m.input == variant))
            .cloned()
    };
    let kinds = |m: &MemberChange, want: &[&str]| m.kinds == strs(want);
    let g = got(&ch);
    let m = member(&g, DIVIDE_A, "evaluate/go", "sheet/divide/variant/wide");
    assert!(
        m.as_ref().is_some_and(|m| m.from == STAND_NONE
            && m.to == STAND_HYPERCASE
            && m.to_outcome == "passed"
            && kinds(m, &[KIND_APPEARED])),
        "the new variant under evaluate: {m:?}, want none → hypercase, passed, appeared"
    );
    let m = member(&g, DIVIDE_A, "evaluate/go", "sheet/divide/variant/broken");
    assert!(
        m.as_ref().is_some_and(|m| m.from == STAND_STOPPED
            && m.to == STAND_NONE
            && m.kind == HAND_VARIANT
            && kinds(m, &[KIND_DISAPPEARED])),
        "the gone variant under evaluate: {m:?}, want stopped → none, disappeared"
    );
    let m = member(
        &g,
        DIVIDE_A,
        "resolve/go",
        "sheet/divide/perturbation/looped/go",
    );
    assert!(
        m.as_ref().is_some_and(|m| m.from == STAND_DECLINED
            && m.to == STAND_STOPPED
            && m.from_outcome.is_empty()
            && m.to_outcome == "stopped parse"
            && kinds(m, &[KIND_APPEARED])
            && m.kind == PERTURBATION_VARIANT
            && m.name == "looped"
            && m.lang == LANG.go),
        "looped under resolve: {m:?}, want declined → stopped, appeared, Go's looped's variant"
    );
    let m = member(&g, DIVIDE_A, "resolve/go", "sheet/divide");
    assert!(
        m.as_ref().is_some_and(|m| m.from == STAND_HYPERCASE
            && m.to == STAND_STOPPED
            && m.gap
            && plain_text(&m.from_gap) == "resolve is slow on divide (#3)"
            && plain_text(&m.to_gap).is_empty()
            && kinds(m, &[KIND_OUTCOME, KIND_GAP])
            && m.mark == MARK_GAP),
        "divide under resolve: {m:?}, want hypercase → stopped, outcome changed and its known gap gone, marked gap"
    );
    let m = member(&g, EMPTY_A, "parse/go", "sheet/empty");
    assert!(
        m.as_ref().is_some_and(|m| m.from == STAND_HYPERCASE
            && m.to == STAND_NONE
            && kinds(m, &[KIND_DISAPPEARED])),
        "empty under parse: {m:?}, want hypercase → none, disappeared"
    );
    let m = member(&g, LOOP_A, "parse/go", "sheet/loop");
    assert!(
        m.as_ref()
            .is_some_and(|m| m.from_outcome == m.to_outcome && kinds(m, &[KIND_RANGES])),
        "loop under parse: {m:?}, want only its ranges changed"
    );
    let m = member(
        &g,
        DIVIDE_A,
        "parse/go",
        "sheet/divide/perturbation/looped/go",
    );
    assert!(
        m.as_ref().is_some_and(|m| m.from_outcome.is_empty()
            && m.to_outcome == "passed; codes P1"
            && kinds(m, &[KIND_APPEARED])),
        "looped under parse: {m:?}, want declined → passed with codes P1, appeared"
    );
    let k = (LOOP_A.to_owned(), "format/go".to_owned());
    assert!(
        !g.contains_key(&k),
        "loop × format is listed, though nothing in it changed: {:?}",
        g.get(&k)
    );
    assert!(
        !g.contains_key(&(DIVIDE_A.to_owned(), "import/go".to_owned())),
        "divide × import is listed, though sheet reaches import at neither revision"
    );

    // A hypercase whose outcome and files moved takes the report's rank and
    // files; one whose outcome text alone moved, which the report doesn't
    // rank, is no change.
    let mut moved = sheets();
    moved.corpora[2].rows[2].hypercases[0] = Hypercase {
        outcome: "passed; codes P1".to_owned(),
        codes: strs(&["P1"]),
        ..hypercase("parse", "passed", "")
    };
    moved.corpora[2].rows[0].hypercases[0].outcome = "passed again".to_owned();
    let line = |kind: &str, text: &str| Line {
        kind: kind.to_owned(),
        text: text.to_owned(),
    };
    let files = vec![FileChange {
        path: "formulas.txt".to_owned(),
        section: "perturbation/looped/go/out/format/go/formulas.txt".to_owned(),
        how: "changed".to_owned(),
        diff: vec![line(LINE_DEL, "- A1 =A1"), line(LINE_ADD, "+ A1 =A1 ")],
        added: 1,
        removed: 1,
        ..FileChange::default()
    }];
    let ch = compare(
        &sheets(),
        &moved,
        &[
            HypercaseChange {
                input: "sheet/divide/perturbation/looped/go".to_owned(),
                test: go_name("format"),
                rank: KIND_BYTES.to_owned(),
                files: files.clone(),
                ..HypercaseChange::default()
            },
            HypercaseChange {
                input: "sheet/divide/perturbation/looped/go".to_owned(),
                test: go_name("parse"),
                rank: KIND_OUTCOME.to_owned(),
                ..HypercaseChange::default()
            },
        ],
    );
    let g = got(&ch);
    let m = member(
        &g,
        DIVIDE_A,
        "format/go",
        "sheet/divide/perturbation/looped/go",
    );
    assert!(
        m.as_ref()
            .is_some_and(|m| m.files == files && kinds(m, &[KIND_BYTES])),
        "looped under format: {m:?}, want its formulas.txt changed, bytes changed"
    );
    let m = member(
        &g,
        DIVIDE_A,
        "parse/go",
        "sheet/divide/perturbation/looped/go",
    );
    assert!(
        m.as_ref().is_some_and(|m| m.from_outcome == "passed"
            && m.to_outcome == "passed; codes P1"
            && m.from == STAND_HYPERCASE
            && m.to == STAND_HYPERCASE
            && kinds(m, &[KIND_OUTCOME])),
        "looped under parse: {m:?}, want passed → passed with codes P1, outcome changed"
    );
    let m = member(&g, DIVIDE_A, "parse/go", "sheet/divide");
    assert!(
        m.is_none(),
        "divide under parse: {m:?}, want no change where the report ranks none"
    );
    let same = compare(&base, &base, &[]);
    assert!(
        same.cases.is_empty()
            && same.gone.is_empty()
            && same.inputs.is_empty()
            && same.tests.is_empty()
            && same.new_inputs.is_empty()
            && same.new_tests.is_empty(),
        "a revision compared with itself changes {same:?}"
    );
}

/// Go: TestNewMatrixUntypedTest. A test whose type the model doesn't know,
/// as for a test no registry lists that the sheet corpus's hypercases name, is
/// unreached by a corpus that doesn't run it because it doesn't run there,
/// not by type: no type is known to reach.
#[test]
fn test_new_matrix_untyped_test() {
    let mut model = sheets();
    model.tests.push(go_test(Test {
        name: "orphan".to_owned(),
        corpora: strs(&["sheet"]),
        ..Test::default()
    }));
    model.corpora[2].tests.push(go_name("orphan"));
    let m = new_matrix(&model);
    let key = merge_key(&[STAND_UNREACHED, NOT_RUN, "csv"]);
    let want = Case {
        test: "orphan/go".to_owned(),
        unreached: NOT_RUN.to_owned(),
        paths: Some(vec![]),
        members: vec![member(STAND_UNREACHED, "", key.clone())],
        key,
        ..Case::default()
    };
    assert_eq!(kase(&m, PRICES_A, "orphan/go"), want, "prices × orphan/go");
}

/// Go: TestNewMatrixVariantView. A variant's input view is made as a run
/// makes it: its in/ laid over the base's, then its delete section's lines
/// removed, each as written, so a path it both writes and deletes is gone,
/// and a line with a trailing space deletes nothing; deleted are the base's
/// paths the view lacks.
#[test]
fn test_new_matrix_variant_view() {
    let mut model = sheets();
    section_of(&mut model.archives[0], "perturbation/looped/go/delete").data =
        "sheet/B1 \nsheet/A1\n".to_owned();
    let looped = input(&new_matrix(&model), DIVIDE_A).variants[2].clone();
    assert_eq!(
        looped.files,
        vec![file("sheet/B1", "in/sheet/B1")],
        "looped's input view"
    );
    assert_eq!(looped.deleted, strs(&["sheet/A1"]), "looped deletes");
    // A delete section that isn't UTF-8, kept as base64, deletes the lines
    // that are.
    *section_of(&mut model.archives[0], "perturbation/looped/go/delete") = Section {
        name: "perturbation/looped/go/delete".to_owned(),
        data: base64::encode(b"sheet/B1\n\xff\n"),
        base64: true,
        ..Section::default()
    };
    let looped = input(&new_matrix(&model), DIVIDE_A).variants[2].clone();
    assert_eq!(
        looped.deleted,
        strs(&["sheet/B1"]),
        "looped, with a delete section that isn't UTF-8, deletes"
    );
}

/// Go: TestCompareDeclinedReason. A perturbation that declines the base at
/// both revisions, for a reason that changed, is a member change, with both
/// reasons.
#[test]
fn test_compare_declined_reason() {
    let mut head = sheets();
    head.archives[1].sections[1].data = "A1 already refers to itself\n".to_owned();
    let ch = compare(&sheets(), &head, &[]);
    let got = members_of(&ch, LOOP_A, "calc/go");
    assert!(
        got.len() == 1
            && got[0].input == "sheet/loop/perturbation/looped/go"
            && got[0].from == STAND_DECLINED
            && got[0].to == STAND_DECLINED
            && got[0].from_declined
                == "the base states dangling, which looped neither gives nor keeps"
            && got[0].to_declined == "A1 already refers to itself",
        "loop × calc's changes {got:?}, want looped's declined reason changed"
    );
}

/// Go: TestNewMatrixRawInputSuite. A suite over the raw input view of more
/// than one corpus, whose type is the raw input view itself, is reached by
/// type from every corpus, since each has a raw input view; a corpus it
/// doesn't run over doesn't reach it because it doesn't run there.
#[test]
fn test_new_matrix_raw_input_suite() {
    let mut model = sheets();
    model.types.push(type_node(RAW_INPUT, "", false));
    model.tests.push(suite(
        "lint",
        RAW_INPUT,
        &["csv", "sheet"],
        vec![path("csv", &[]), path("sheet", &[])],
    ));
    model.corpora[0].tests.push(go_name("lint"));
    model.corpora[2].tests.push(go_name("lint"));
    let m = new_matrix(&model);
    let ci = m
        .test_groups
        .iter()
        .position(|cg| cg.r#type == RAW_INPUT)
        .unwrap_or_else(|| panic!("no test group of {RAW_INPUT} in {:?}", m.test_groups));
    for g in &m.rows {
        assert!(
            g.reach[ci].by_type,
            "{} doesn't reach {RAW_INPUT} by type",
            g.r#type
        );
    }
    let key = merge_key(&[STAND_UNREACHED, NOT_RUN, "grid"]);
    let want = Case {
        test: "lint/go".to_owned(),
        unreached: NOT_RUN.to_owned(),
        paths: Some(vec![]),
        members: vec![member(STAND_UNREACHED, "", key.clone())],
        key,
        ..Case::default()
    };
    assert_eq!(kase(&m, WIDE_A, "lint/go"), want, "wide × lint/go");
    for a in [PRICES_A, DIVIDE_A] {
        assert_eq!(
            kase(&m, a, "lint/go").unreached,
            "",
            "{a} × lint: want reached"
        );
    }
}

/// The model, without the sheet corpus's perturbation renamed, or its
/// declined section in divide's archive, or, given `all`, in each archive.
/// Go: the tests' DeleteFuncs.
fn without_renamed(mut m: Model, all: bool) -> Model {
    m.corpora[2].perturbations.retain(|tr| tr.name != "renamed");
    let n = if all { m.archives.len() } else { 1 };
    for a in &mut m.archives[..n] {
        a.sections
            .retain(|s| s.name != "perturbation/renamed/go/declined");
    }
    m
}

/// Go: TestCompareGoneDeclined. A perturbation that declined the base at
/// the base revision, and that the head's type no longer has, is gone, with
/// its language, so the page has a row for its change.
#[test]
fn test_compare_gone_declined() {
    let ch = compare(&sheets(), &without_renamed(sheets(), false), &[]);
    let gone: Vec<&GoneVariant> = ch.gone.iter().filter(|g| g.archive == DIVIDE_A).collect();
    let want = gone_variant(
        DIVIDE_A,
        "sheet/divide/perturbation/renamed/go",
        PERTURBATION_VARIANT,
        "renamed",
    );
    assert_eq!(gone, vec![&want], "divide's gone variants");
}

/// Go: TestCompareDeclineAddedRemoved. A perturbation added where it
/// declines an input, or removed where it declined one, changed its
/// standing in each case of the input, which no hypercase records; one
/// removed is among its input's variants with a change.
#[test]
fn test_compare_decline_added_removed() {
    let without = without_renamed(sheets(), true);
    const RENAMED: &str = "sheet/divide/perturbation/renamed/go";
    for (base, head, from, to) in [
        (without.clone(), sheets(), STAND_NONE, STAND_DECLINED),
        (sheets(), without.clone(), STAND_DECLINED, STAND_NONE),
    ] {
        let ch = compare(&base, &head, &[]);
        for test in ["parse/go", "calc/go", "evaluate/go"] {
            let m = member_of(&ch, DIVIDE_A, test, RENAMED);
            assert!(
                m.is_some_and(|m| m.from == from
                    && m.to == to
                    && m.kinds == strs(&[KIND_STANDING])),
                "{from} → {to}: renamed under {test} {m:?}, want {KIND_STANDING}"
            );
        }
        if to != STAND_NONE {
            continue;
        }
        for input in ch.rows.iter().flat_map(|g| &g.inputs) {
            assert!(
                input.archive != DIVIDE_A || input.variants.iter().any(|v| v == RENAMED),
                "divide's variants with a change {:?}, want its gone renamed among them",
                input.variants
            );
        }
    }
}

/// Go: TestCompareGoneUnchanged. A variant only the base has, with no
/// change under any test, a perturbation that declined its input under
/// tests the head's corpus doesn't reach, counts among its input's variants
/// with no change.
#[test]
fn test_compare_gone_unchanged() {
    let mut head = without_renamed(sheets(), false);
    head.corpora[2].tests = Vec::new(); // sheet reaches no test at the head
    let ch = compare(&sheets(), &head, &[]);
    let renamed = gone_variant(
        DIVIDE_A,
        "sheet/divide/perturbation/renamed/go",
        PERTURBATION_VARIANT,
        "renamed",
    );
    assert!(
        ch.gone.contains(&renamed),
        "gone {:?}, want divide's renamed",
        ch.gone
    );
    for input in ch.rows.iter().flat_map(|g| &g.inputs) {
        // spill, missing at both, and renamed, gone, changed nowhere.
        assert!(
            input.archive != DIVIDE_A
                || !input.variants.contains(&renamed.input) && input.unchanged == 2,
            "divide's variants with a change {:?} and {} with none, want renamed and spill among the second",
            input.variants,
            input.unchanged
        );
    }
}

/// Go: TestCompareGoneNoVariant. A perturbation that made no variant at the
/// base, missing there or of no recorded decline, and that the head's type
/// no longer has, is gone too.
#[test]
fn test_compare_gone_no_variant() {
    for owner in ["sheets", ""] {
        let mut base = sheets();
        base.corpora[2].perturbations[2].owner = owner.to_owned();
        let mut head = sheets();
        head.corpora[2]
            .perturbations
            .retain(|tr| tr.name != "spill");
        let ch = compare(&base, &head, &[]);
        let spill = gone_variant(
            DIVIDE_A,
            "sheet/divide/perturbation/spill/go",
            PERTURBATION_VARIANT,
            "spill",
        );
        assert!(
            ch.gone.contains(&spill),
            "spill owned by {owner:?} at the base: gone {:?}, want divide's spill, which made no variant there",
            ch.gone
        );
    }
}

/// A suite that consumes a Rust type whose path starts `raw::`, as
/// `raw::Sheet`, isn't reached by type from a corpus named `:Sheet`, whose
/// raw input view's ID, [`raw_id`](crate::internal::registry::raw_id), the
/// path follows: the type's node is `rust:raw::Sheet`, by its language. The
/// sheet corpus reaches it through a morphism.
#[test]
fn test_new_matrix_raw_path() {
    let model = Model {
        types: vec![
            type_node("rust:x::Grid", ":Sheet", false),
            type_node("rust:x::Sheet", "sheet", false),
            type_node("rust:raw::Sheet", "", false),
        ],
        tests: vec![
            morphism(
                "parse",
                "rust:x::Sheet",
                "rust:raw::Sheet",
                &["sheet"],
                vec![path("sheet", &[])],
            ),
            suite(
                "lint",
                "rust:raw::Sheet",
                &["sheet"],
                vec![path("sheet", &["parse"])],
            ),
        ],
        corpora: vec![
            corpus(":Sheet", "rust:x::Grid", &[], vec![]),
            corpus("sheet", "rust:x::Sheet", &["parse", "lint"], vec![]),
        ],
        ..Model::default()
    };
    let m = new_matrix(&model);
    let ci = m
        .test_groups
        .iter()
        .position(|cg| cg.r#type == "rust:raw::Sheet")
        .unwrap_or_else(|| panic!("no test group of rust:raw::Sheet in {:?}", m.test_groups));
    let reach: Vec<(&str, bool)> = m
        .rows
        .iter()
        .map(|g| (g.r#type.as_str(), g.reach[ci].by_type))
        .collect();
    assert_eq!(
        reach,
        [("rust:x::Grid", false), ("rust:x::Sheet", true)],
        "reached by type"
    );
}

/// Go: TestNewMatrixVariantRows. Each variant of the matrix's inputs is
/// made, as a perturbation that declined the base, whose variant is missing
/// or that has no recorded decline isn't, exactly where the model has a row
/// of it, and each row of the model is a variant of the matrix. A page reads
/// a variant's hypercases and its input view from its row, and opens a variant it
/// finds made by that alone. Here the sheets model has a base, a
/// hand-written variant, a perturbation's variant, one that declined the
/// base and one whose variant is missing; then one with no recorded
/// decline; then a made one beside a declined section.
#[test]
fn test_new_matrix_variant_rows() {
    let mut unowned = sheets();
    unowned.corpora[2].perturbations[2].owner = String::new();
    let mut beside = sheets();
    beside.archives[0].sections.push(section(
        "perturbation/looped/go/declined",
        "the sheet divides\n",
    ));
    for (name, model, want) in [
        (
            "sheets",
            sheets(),
            &["base", "declined", "hand", "made", "missing"][..],
        ),
        (
            "spill owned by no package",
            unowned,
            &["base", "declined", "hand", "made", "missing", "unrecorded"][..],
        ),
        (
            "looped beside a declined section",
            beside,
            &["base", "declined", "hand", "made", "missing"][..],
        ),
    ] {
        let rows = rows_by_input(&model);
        let mut seen = BTreeSet::new();
        let mut kinds = BTreeSet::new();
        for g in &new_matrix(&model).rows {
            for i in &g.inputs {
                for v in &i.variants {
                    let made = v.declined.is_none() && !v.missing && !v.unrecorded;
                    let row = rows.contains_key(v.input.as_str());
                    assert_eq!(
                        made, row,
                        "{name}: {} is made {made}, and has a row {row}",
                        v.input
                    );
                    seen.insert(v.input.clone());
                    kinds.insert(if v.declined.is_some() {
                        "declined"
                    } else if v.missing {
                        "missing"
                    } else if v.unrecorded {
                        "unrecorded"
                    } else if v.kind == PERTURBATION_VARIANT {
                        "made"
                    } else if v.kind == HAND_VARIANT {
                        "hand"
                    } else {
                        "base"
                    });
                }
            }
        }
        for input in rows.keys() {
            assert!(
                seen.contains(*input),
                "{name}: the model has a row of {input}, and the matrix no variant of it"
            );
        }
        assert_eq!(
            kinds.into_iter().collect::<Vec<_>>(),
            want,
            "{name}: the matrix's variants, and those the test needs"
        );
    }
}

/// Go: TestNewMatrixNoOwner. A perturbation with no variant that no package
/// owns has no recorded decline, since only its owner's update writes one.
#[test]
fn test_new_matrix_no_owner() {
    let mut model = sheets();
    model.corpora[2].perturbations[2].owner = String::new();
    let spill = input(&new_matrix(&model), DIVIDE_A).variants[4].clone();
    assert!(
        !spill.missing && spill.unrecorded,
        "spill, owned by no package: {spill:?}, want no recorded decline"
    );
}

/// Go: TestNewMatrixDeclinedNotUTF8. A declined reason that isn't UTF-8,
/// which the model keeps as base64, is its text, each run of bytes that
/// isn't UTF-8 shown as one U+FFFD.
#[test]
fn test_new_matrix_declined_not_utf8() {
    let mut model = sheets();
    *section_of(&mut model.archives[0], "perturbation/renamed/go/declined") = Section {
        name: "perturbation/renamed/go/declined".to_owned(),
        data: "bWFnaWMgiVBORwo=".to_owned(), // "magic \x89PNG\n"
        base64: true,
        ..Section::default()
    };
    let got = input(&new_matrix(&model), DIVIDE_A).variants[3]
        .declined
        .clone();
    assert_eq!(
        got,
        Some(Declined {
            reason: "magic \u{fffd}PNG".to_owned()
        }),
        "renamed's decline"
    );
    // A run of two bytes that aren't UTF-8 is one U+FFFD, as Go's
    // strings.ToValidUTF8 gives it, and a U+FFFD the section has stays one.
    *section_of(&mut model.archives[0], "perturbation/renamed/go/declined") = Section {
        name: "perturbation/renamed/go/declined".to_owned(),
        data: base64::encode(
            &[
                "a\u{fffd}\u{fffd}b\u{fffd}".as_bytes(),
                b"\xff\xfec\xe2\x82\n",
            ]
            .concat(),
        ),
        base64: true,
        ..Section::default()
    };
    let got = input(&new_matrix(&model), DIVIDE_A).variants[3]
        .declined
        .clone();
    assert_eq!(
        got.map(|d| d.reason),
        Some("a\u{fffd}\u{fffd}b\u{fffd}\u{fffd}c\u{fffd}".to_owned()),
        "renamed's decline of runs of bytes that aren't UTF-8"
    );
}

/// Go: TestNewMatrixOrderRaw. A corpus's raw input view comes just before
/// its corpus type, even where a type no morphism reaches sorts after the
/// view and reaches the corpus type through morphisms.
#[test]
fn test_new_matrix_order_raw() {
    let m = Model {
        types: vec![
            type_node("x.CSV", "csv", false),
            type_node("x.Sheet", "sheet", false),
            type_node("raw:sheet", "sheet", true),
        ],
        tests: vec![
            go_test(Test {
                name: "import".to_owned(),
                kind: MORPHISM.to_owned(),
                from: "x.CSV".to_owned(),
                to: "x.Sheet".to_owned(),
                ..Test::default()
            }),
            go_test(Test {
                name: "lint".to_owned(),
                kind: SUITE.to_owned(),
                consumes: "raw:sheet".to_owned(),
                ..Test::default()
            }),
        ],
        corpora: vec![
            corpus("csv", "x.CSV", &[], vec![]),
            corpus("sheet", "x.Sheet", &[], vec![]),
        ],
        ..Model::default()
    };
    assert_eq!(
        new_matrix(&m).order,
        strs(&["x.CSV", "raw:sheet", "x.Sheet"]),
        "morphism order"
    );
    // The view leaves its corpus type a root, which sorts by its own ID
    // among the roots, before raw: and after it.
    let m = Model {
        types: vec![
            type_node("example.com/a.A", "a", false),
            type_node("m.M", "m", false),
            type_node("zz.Z", "z", false),
            type_node("raw:a", "a", true),
        ],
        tests: vec![go_test(Test {
            name: "lint".to_owned(),
            kind: SUITE.to_owned(),
            consumes: "raw:a".to_owned(),
            ..Test::default()
        })],
        corpora: vec![
            corpus("a", "example.com/a.A", &[], vec![]),
            corpus("m", "m.M", &[], vec![]),
            corpus("z", "zz.Z", &[], vec![]),
        ],
        ..Model::default()
    };
    assert_eq!(
        new_matrix(&m).order,
        strs(&["raw:a", "example.com/a.A", "m.M", "zz.Z"]),
        "morphism order"
    );
}

/// Go: TestNewMatrixEmpty. A model with no types has an empty morphism
/// order, a list in its JSON as every list of the model is.
#[test]
fn test_new_matrix_empty() {
    let data = json::marshal(&new_matrix(&Model::default())).expect("a matrix encodes");
    assert_eq!(
        String::from_utf8(data).expect("JSON is UTF-8"),
        r#"{"order":[],"testGroups":[],"tests":[],"rows":[],"expands":[]}"#,
        "an empty model's matrix"
    );
}

/// Go: TestCompareDeclinedBytes. A declined reason whose bytes changed is a
/// member change, though its bytes that aren't UTF-8 read alike as text.
#[test]
fn test_compare_declined_bytes() {
    let model = |reason: &[u8]| {
        let mut m = sheets();
        *section_of(&mut m.archives[0], "perturbation/renamed/go/declined") = Section {
            name: "perturbation/renamed/go/declined".to_owned(),
            data: base64::encode(reason),
            base64: true,
            ..Section::default()
        };
        m
    };
    let ch = compare(
        &model(b"starts with \xff\xfe\n"),
        &model(b"starts with \xfe\n"),
        &[],
    );
    let got = members_of(&ch, DIVIDE_A, "calc/go");
    assert!(
        got.len() == 1
            && got[0].input == "sheet/divide/perturbation/renamed/go"
            && got[0].declined
            && got[0].from_declined == got[0].to_declined,
        "divide × calc's changes {got:?}, want renamed's declined section changed, its text alike"
    );
}

/// Go: TestCompareNowDeclined. A perturbation that made a variant at the
/// base and declines the base at the head is a member change from a hypercase
/// to declined, with the head's reason.
#[test]
fn test_compare_now_declined() {
    let mut base = sheets();
    base.corpora[2].rows.push(row(
        "sheet/loop/perturbation/looped/go",
        LOOP_A,
        "perturbation/looped/go/",
        PERTURBATION_VARIANT,
        "looped",
        vec![],
        vec![hypercase("calc", "passed", "")],
    ));
    base.archives[1].sections.truncate(1);
    let ch = compare(&base, &sheets(), &[]);
    let got = member_of(&ch, LOOP_A, "calc/go", "sheet/loop/perturbation/looped/go");
    assert!(
        got.is_some_and(|m| m.from == STAND_HYPERCASE
            && m.to == STAND_DECLINED
            && m.from_outcome == "passed"
            && m.to_declined == "the base states dangling, which looped neither gives nor keeps"),
        "looped under calc: {got:?}, want hypercase → declined"
    );
}

/// Go: TestCompareGaps. A gap whose text changed is a member change,
/// on a hypercase that exists and on one it marks that doesn't, with its links;
/// one whose links alone changed is none.
#[test]
fn test_compare_gaps() {
    let linked = |issue: &str| {
        Text(vec![
            Segment {
                text: "resolve misses the cycle (".to_owned(),
                url: String::new(),
            },
            Segment {
                text: format!("#{issue}"),
                url: format!("https://example.com/sheets/issues/{issue}"),
            },
            Segment {
                text: ")".to_owned(),
                url: String::new(),
            },
        ])
    };
    let mut head = sheets();
    head.corpora[2].rows[2].hypercases[1].gap = linked("10");
    head.corpora[1].rows[0].hypercases[2].gap = text("evaluate should run on wide (#5)");
    let ch = compare(&sheets(), &head, &[]);
    let got: BTreeMap<String, &MemberChange> = ch
        .cases
        .iter()
        .flat_map(|h| {
            h.members
                .iter()
                .map(|m| (format!("{} {}", m.input, h.test), m))
        })
        .collect();
    for (k, want) in [
        (
            "sheet/divide/perturbation/looped/go resolve/go",
            [
                "resolve misses the cycle (#9)",
                "resolve misses the cycle (#10)",
            ],
        ),
        (
            "grid/wide evaluate/go",
            [
                "evaluate should run on wide (#4)",
                "evaluate should run on wide (#5)",
            ],
        ),
    ] {
        let m = got.get(k);
        assert!(
            m.is_some_and(|m| m.gap
                && plain_text(&m.from_gap) == want[0]
                && plain_text(&m.to_gap) == want[1]),
            "{k}: {m:?}, want its known gap changed from {:?} to {:?}",
            want[0],
            want[1]
        );
    }
    let m = got.get("sheet/divide/perturbation/looped/go resolve/go");
    assert!(
        m.is_some_and(
            |m| m.to_gap.len() == 3 && m.to_gap[1].url == "https://example.com/sheets/issues/10"
        ),
        "looped under resolve: its gap now {:?}, want it with its link",
        m.map(|m| &m.to_gap)
    );
    let mut head = sheets();
    head.corpora[2].rows[2].hypercases[1].gap = linked("9");
    let ch = compare(&sheets(), &head, &[]);
    assert!(
        ch.cases.is_empty(),
        "a gap whose links alone changed: {:?}, want no change",
        ch.cases
    );
}

/// Go: TestCompareUnrecorded. Against a base where no package owns the
/// perturbations, so no archive records a decline, a perturbation the head
/// records as declined, or as missing, is no change, and neither is its
/// reason.
#[test]
fn test_compare_unrecorded() {
    let mut base = no_declined(sheets());
    for tr in &mut base.corpora[2].perturbations {
        tr.owner = String::new();
    }
    let ch = compare(&base, &sheets(), &[]);
    assert!(
        ch.cases.is_empty() && ch.gone.is_empty(),
        "owned at the head alone, with no other change, changes {ch:?}, want none"
    );
    let ch = compare(&sheets(), &base, &[]);
    assert!(
        ch.cases.is_empty() && ch.gone.is_empty(),
        "owned at the base alone, with no other change, changes {ch:?}, want none"
    );
}

/// Go: TestCompareMissingDeclined. Where both revisions record declines, a
/// perturbation missing at the base that declined the base at the head
/// changed standing.
#[test]
fn test_compare_missing_declined() {
    let ch = compare(&no_declined(sheets()), &sheets(), &[]);
    let found = ch
        .cases
        .iter()
        .flat_map(|h| &h.members)
        .any(|m| m.from == STAND_MISSING && m.to == STAND_DECLINED);
    assert!(
        found,
        "declined sections added change {:?}, want a perturbation missing at the base and declined at the head",
        ch.cases
    );
}

/// Go: TestNoProbe. A test a registry declares with no probe is a
/// morphism, or a suite of a registry that records it has none; one with a
/// probe, one of a registry that doesn't say, and one no registry lists
/// aren't.
#[test]
fn test_no_probe() {
    let t = |kind: &str, probe: Option<bool>| Test {
        kind: kind.to_owned(),
        probe,
        ..Test::default()
    };
    for (test, want) in [
        (t(MORPHISM, None), true),
        (t(SUITE, Some(false)), true),
        (t(SUITE, Some(true)), false),
        (t(SUITE, None), false),
        (Test::default(), false),
    ] {
        assert_eq!(test.no_probe(), want, "{test:?}: no_probe");
    }
}

/// Go: TestNewMatrixNoProbeSkipped. A hypercase whose outcome says skipped in a
/// test with no probe is a hypercase the run fails, not n/a; in one whose
/// registry doesn't say, it is n/a.
#[test]
fn test_new_matrix_no_probe_skipped() {
    let mut model = sheets();
    let c = hypercase_of(&mut model.corpora[2].rows[0], "parse");
    (c.state, c.detail, c.fails) = ("skipped".to_owned(), "no formulas".to_owned(), true);
    let h = kase(&new_matrix(&model), DIVIDE_A, "parse/go");
    let m = nth_member(&h, 0);
    assert!(
        m.standing == STAND_HYPERCASE
            && m.opens
            && h.na == 0
            && h.failed == 1
            && h.mark == MARK_FAILED,
        "divide × parse, its base skipped under a morphism: {h:?}, want a hypercase the run fails"
    );
    let mut model = sheets();
    let c = hypercase_of(&mut model.corpora[2].rows[0], "calc");
    (c.state, c.detail) = ("skipped".to_owned(), "no formulas".to_owned());
    let h = kase(&new_matrix(&model), DIVIDE_A, "calc/go");
    assert!(
        nth_member(&h, 0).standing == STAND_NA && h.na == 1,
        "divide × calc, its base skipped under a suite whose registry records no probe: {h:?}, want n/a"
    );
}

/// Go: TestNewMatrixMixedPaths. Where one test of a test group records no
/// paths, and runs over a row group's corpus, the group's paths from it
/// aren't known, whatever the group's other tests record; where no test of
/// the group runs over the corpora, the group has no path from them.
#[test]
fn test_new_matrix_mixed_paths() {
    let mut model = sheets();
    let resolve = test_of(&mut model, "resolve");
    (resolve.corpora, resolve.paths) = (strs(&["csv", "sheet"]), None);
    model.corpora[0].tests.push(go_name("resolve"));
    let mx = new_matrix(&model);
    let parsed = mx
        .test_groups
        .iter()
        .position(|g| g.r#type == "Parsed")
        .expect("a test group of Parsed");
    for g in &mx.rows {
        let got = &g.reach[parsed].paths;
        match g.r#type.as_str() {
            "CSV" | "Sheet" => assert_eq!(
                *got, None,
                "{}'s paths to Parsed, want None: resolve runs over it and records none",
                g.r#type
            ),
            "Grid" => assert_eq!(
                *got,
                Some(vec![]),
                "Grid's paths to Parsed, want none: no test of the group runs over grid"
            ),
            _ => {}
        }
    }
}

/// Go: TestNewMatrixStrayGap. A gap in one input's archive under a
/// test that doesn't run over its corpus, or that no registry lists,
/// reaches that input alone; the corpus's other inputs stay unreached. The
/// loader gives a test no registry lists the corpora its hypercases and gaps name.
#[test]
fn test_new_matrix_stray_gap() {
    let mut model = sheets();
    let sheet = &mut model.corpora[2];
    sheet.tests.push(go_name("import"));
    sheet.rows[0].hypercases.push(go_hypercase(Hypercase {
        test: "import".to_owned(),
        gap: text("import should read a sheet too (#7)"),
        ..Hypercase::default()
    }));
    let mx = new_matrix(&model);
    let h = kase(&mx, DIVIDE_A, "import/go");
    assert!(
        h.unreached.is_empty()
            && nth_member(&h, 0).standing == STAND_NO_OUTCOME
            && nth_member(&h, 0).reason == "import should read a sheet too (#7)",
        "divide × import: {h:?}, want reached, its base with no outcome and the known gap"
    );
    for a in [LOOP_A, EMPTY_A] {
        assert_eq!(kase(&mx, a, "import/go").unreached, BY_TYPE, "{a} × import");
    }

    let mut model = sheets();
    model.tests.push(go_test(Test {
        name: "evalute".to_owned(),
        corpora: strs(&["sheet"]),
        ..Test::default()
    }));
    let sheet = &mut model.corpora[2];
    sheet.tests.push(go_name("evalute"));
    sheet.rows[0].hypercases.push(go_hypercase(Hypercase {
        test: "evalute".to_owned(),
        gap: text("a mistyped test"),
        ..Hypercase::default()
    }));
    let mx = new_matrix(&model);
    // It runs over no corpus, so it has no path from one, known or not.
    let h = kase(&mx, DIVIDE_A, "evalute/go");
    assert!(
        h.unreached.is_empty()
            && nth_member(&h, 0).standing == STAND_NO_OUTCOME
            && h.paths == Some(vec![]),
        "divide × evalute: {h:?}, want reached, its base with no outcome, and no path"
    );
    let gi = mx
        .test_groups
        .iter()
        .position(|g| g.tests.iter().any(|t| t.name == "evalute"))
        .expect("a test group of evalute");
    let ri = mx
        .rows
        .iter()
        .position(|g| g.r#type == "Sheet")
        .expect("a Sheet row group");
    let r = &mx.rows[ri].reach[gi];
    assert_eq!(
        r.paths,
        Some(vec![]),
        "the Sheet group's reach of evalute's group: {r:?}, want no path"
    );
    for a in [LOOP_A, EMPTY_A] {
        assert_eq!(
            kase(&mx, a, "evalute/go").unreached,
            NOT_RUN,
            "{a} × evalute"
        );
    }
}

/// Go: TestNewMatrixOpens. A page opens an input's hypercase, one the probe
/// skipped, and a stopped one that a gap marks or that has files,
/// each apart; other stopped hypercases show as one.
#[test]
fn test_new_matrix_opens() {
    let mut model = sheets();
    let sheet = &mut model.corpora[2];
    let c = hypercase_of(&mut sheet.rows[0], "format");
    (c.gap, c.known_gap) = (text("the probe should not skip divide (#9)"), true);
    hypercase_of(&mut sheet.rows[1], "evaluate").gap =
        text("evaluate should see the broken cell (#9)");
    hypercase_of(&mut sheet.rows[1], "resolve").files = strs(&["stray.txt"]);
    hypercase_of(&mut sheet.rows[1], "format").product = strs(&["graph.txt"]);
    for r in [2, 3] {
        let c = hypercase_of(&mut sheet.rows[r], "format");
        (c.state, c.detail) = ("skipped".to_owned(), "no formulas".to_owned());
    }
    hypercase_of(&mut sheet.rows[4], "evaluate").gap =
        text("evaluate should see the empty sheet (#9)");
    let mx = new_matrix(&model);
    for (test, i, want) in [
        ("format/go", 0, true),
        ("format/go", 1, true),
        ("format/go", 2, true),
        ("evaluate/go", 1, true),
        ("resolve/go", 1, true),
        ("calc/go", 0, true),
    ] {
        let h = kase(&mx, DIVIDE_A, test);
        let m = nth_member(&h, i);
        assert!(
            m.opens == want && (m.opens == m.key.is_empty()),
            "divide × {test}, variant {i}: {m:?}, want opens {want}, with a key only where it doesn't"
        );
    }
    let h = kase(&mx, LOOP_A, "evaluate/go");
    let m = nth_member(&h, 0);
    assert!(
        m.standing == STAND_STOPPED && !m.opens && !m.key.is_empty(),
        "loop × evaluate's base: {m:?}, want stopped, with a key"
    );
    // A case with no hypercase whose variants a page opens has no key, and the
    // standing they share, if they share one.
    let h = kase(&mx, EMPTY_A, "evaluate/go");
    assert!(
        nth_member(&h, 0).opens
            && h.key.is_empty()
            && h.standing == STAND_STOPPED
            && h.reason == "parse",
        "empty × evaluate, its base stopped at parse with a gap: {h:?}, want no key, and stopped at parse"
    );
    let h = kase(&mx, LOOP_A, "format/go");
    assert!(
        h.key.is_empty() && h.standing == STAND_NA && h.reason == "no formulas",
        "loop × format, its one variant that exists skipped: {h:?}, want no key, and n/a for no formulas"
    );
    let h = kase(&mx, DIVIDE_A, "format/go");
    assert!(
        h.hypercases == 0 && h.key.is_empty() && h.standing.is_empty() && h.reason.is_empty(),
        "divide × format, of two variants skipped and one stopped: {h:?}, want no hypercase, no key, and no standing"
    );
}

/// The model, with no archive's declined section.
fn no_declined(mut model: Model) -> Model {
    for a in &mut model.archives {
        a.sections.retain(|s| !s.name.ends_with("/declined"));
    }
    model
}

/// Go: TestNewMatrixUnrecordedKey. Perturbations of no recorded decline,
/// which no package owns, show as one.
#[test]
fn test_new_matrix_unrecorded_key() {
    let mut model = no_declined(sheets());
    model.corpora[2].perturbations[1].owner = String::new();
    model.corpora[2].perturbations[2].owner = String::new();
    let h = kase(&new_matrix(&model), DIVIDE_A, "parse/go");
    let (renamed, spill) = (nth_member(&h, 3), nth_member(&h, 4));
    assert!(
        renamed.standing == STAND_UNRECORDED
            && spill.standing == STAND_UNRECORDED
            && renamed.key == spill.key,
        "renamed and spill, owned by no package: {renamed:?} and {spill:?}, want of no recorded decline, with one key"
    );
}

/// Go: TestNewMatrixPartialPaths. A test over two corpora that records a
/// path from one alone leaves its paths from the other unknown, for its row
/// group and for its cases there.
#[test]
fn test_new_matrix_partial_paths() {
    let mut model = sheets();
    let resolve = test_of(&mut model, "resolve");
    resolve.corpora = strs(&["csv", "sheet"]);
    resolve.paths = Some(vec![path("csv", &["parse/go", "import/go"])]);
    model.corpora[0].tests.push(go_name("resolve"));
    let mx = new_matrix(&model);
    let parsed = mx
        .test_groups
        .iter()
        .position(|g| g.r#type == "Parsed")
        .expect("a test group of Parsed");
    for g in &mx.rows {
        if g.r#type == "Sheet" {
            assert_eq!(
                g.reach[parsed].paths, None,
                "Sheet's paths to Parsed, want None: resolve runs over sheet and records no path from it"
            );
        }
    }
    assert_eq!(
        kase(&mx, DIVIDE_A, "resolve/go").paths,
        None,
        "divide × resolve's paths"
    );
    let paths = kase(&mx, PRICES_A, "resolve/go").paths;
    assert_eq!(
        paths.as_ref().map(Vec::len),
        Some(1),
        "prices × resolve's paths {paths:?}, want its one"
    );
}

/// Go: TestCompareGoneTests. The tests only the base has are by name,
/// whatever their order in its matrix, each with the type it consumes
/// there.
#[test]
fn test_compare_gone_tests() {
    let mut head = sheets();
    head.tests
        .retain(|c| c.id != go_id("gridparse") && c.id != go_id("evaluate"));
    for c in &mut head.corpora {
        c.tests
            .retain(|t| *t != go_name("gridparse") && *t != go_name("evaluate"));
    }
    let want = vec![
        gone_test("evaluate/go", "Graph"),
        gone_test("gridparse/go", "Grid"),
    ];
    assert_eq!(
        compare(&sheets(), &head, &[]).tests,
        want,
        "tests only the base has"
    );
}

/// Go: TestNewMatrixUndeclaredMark. A hypercase under a test no registry lists
/// is marked by its verdict, as any hypercase is.
#[test]
fn test_new_matrix_undeclared_mark() {
    let mut model = sheets();
    model.tests.push(go_test(Test {
        name: "ghost".to_owned(),
        corpora: strs(&["csv"]),
        ..Test::default()
    }));
    model.corpora[0].tests.push(go_name("ghost"));
    model.corpora[0].rows[0]
        .hypercases
        .push(fails(hypercase("ghost", "failed", "")));
    let h = kase(&new_matrix(&model), PRICES_A, "ghost/go");
    assert!(
        h.hypercases == 1 && h.mark == MARK_FAILED,
        "prices × ghost: {} hypercases, marked {:?}, want 1, {MARK_FAILED:?}",
        h.hypercases,
        h.mark
    );
}
