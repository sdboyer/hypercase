// Ported from github.com/sdboyer/hypercase/internal/view/stages_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::super::case::case_test::{
    address, go_hypercase, go_id, go_name, go_names, go_test, ranked, sheets,
};
use super::super::{
    Archive, BASE, CaseChange, Changes, Corpus, FileDiff, GoneVariant, HAND_VARIANT, Hypercase,
    InputOrder, KIND_APPEARED, KIND_BYTES, KIND_OUTCOME, KIND_RANGES, LineDiff, MORPHISM, Map,
    MemberChange, Model, Output, PERTURBATION_VARIANT, Package, Path, Range, Removed, Row,
    RowOrder, STAGE_MORPHISM, STAGE_TEST, SUITE, Section, Segment, Source, Stage, StageDiff, Test,
    TestGroupOrder, TestLang, TestLangOrder, TestOrder, Text, Type, compare, new_line_diff,
    new_matrix, plain_text,
};
use crate::archive::TestId;
use crate::toolchain::LANG;

/// The archive of the layouts model. Go: layoutA.
const LAYOUT_A: &str = "testdata/sheet/divide.txtar";

/// Strings, as a list.
fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// A section of text.
fn section(name: &str, data: &str) -> Section {
    Section {
        name: name.to_owned(),
        data: data.to_owned(),
        ..Section::default()
    }
}

/// A section of base64.
fn section64(name: &str, data: &str) -> Section {
    Section {
        base64: true,
        ..section(name, data)
    }
}

/// Lines `start` through `end` of a section, or the whole section for
/// both 0. Go: layouts' in.
fn lines_of(section: &str, start: usize, end: usize) -> Range {
    Range {
        section: section.to_owned(),
        start,
        end,
        ..Range::default()
    }
}

/// A file's reverse map, by ranges.
fn map_of(path: &str, ranges: Vec<Range>) -> Map {
    Map {
        path: path.to_owned(),
        ranges,
        ..Map::default()
    }
}

/// A hypercase that passed, with its files, its product and its reverse maps.
/// Go: layouts' hypercase.
fn passed(test: &str, files: &[&str], product: &[&str], maps: Vec<Map>) -> Hypercase {
    go_hypercase(Hypercase {
        test: test.to_owned(),
        present: true,
        outcome: "passed".to_owned(),
        state: "passed".to_owned(),
        files: strs(files),
        product: strs(product),
        inputs: (!maps.is_empty()).then_some(maps),
        ..Hypercase::default()
    })
}

/// The one path of a test from the sheet corpus. Go: layouts' path.
fn sheet_path(morphisms: &[&str]) -> Option<Vec<Path>> {
    Some(vec![Path {
        corpus: "sheet".to_owned(),
        morphisms: strs(morphisms),
    }])
}

/// A test of a kind over the sheet corpus, with its path from it, of the
/// Go registries' names.
fn sheet_test(name: &str, kind: &str, morphisms: &[&str]) -> Test {
    go_test(Test {
        name: name.to_owned(),
        kind: kind.to_owned(),
        corpora: strs(&["sheet"]),
        paths: sheet_path(morphisms),
        ..Test::default()
    })
}

/// A row of an archive, with its hypercases.
fn row(
    input: &str,
    archive: &str,
    prefix: &str,
    kind: &str,
    name: &str,
    hypercases: Vec<Hypercase>,
) -> Row {
    Row {
        input: input.to_owned(),
        id: address(input),
        archive: archive.to_owned(),
        prefix: prefix.to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        hypercases,
        ..Row::default()
    }
}

/// A model of a sheets project whose paths pass each kind of stage. parse
/// is a value morphism from Sheet to Parsed, which writes a rendering of
/// its product, parsed.txt; layout a file morphism from Parsed to Grid,
/// whose product is grid.txt; render a suite of Grid, through layout and
/// parse, and print one of Parsed, through parse. divide has a
/// hand-written variant, wide, which replaces B1 and adds D1. Go: layouts.
pub(crate) fn layouts() -> Model {
    Model {
        registry_version: 12,
        packages: vec![Package {
            dir: "sheets".to_owned(),
            registry_version: 12,
            ..Package::default()
        }],
        types: vec![
            Type {
                id: "Sheet".to_owned(),
                corpus: "sheet".to_owned(),
                ..Type::default()
            },
            Type {
                id: "Parsed".to_owned(),
                depth: 1,
                ..Type::default()
            },
            Type {
                id: "Grid".to_owned(),
                depth: 2,
                ..Type::default()
            },
        ],
        tests: vec![
            Test {
                consumes: "Parsed".to_owned(),
                ..sheet_test("print", SUITE, &["parse"])
            },
            Test {
                from: "Parsed".to_owned(),
                to: "Grid".to_owned(),
                file: true,
                ..sheet_test("layout", MORPHISM, &["parse"])
            },
            Test {
                from: "Sheet".to_owned(),
                to: "Parsed".to_owned(),
                ..sheet_test("parse", MORPHISM, &[])
            },
            Test {
                consumes: "Grid".to_owned(),
                ..sheet_test("render", SUITE, &["layout", "parse"])
            },
        ],
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: go_names(&["parse", "layout", "print", "render"]),
            rows: vec![
                row(
                    "sheet/divide",
                    LAYOUT_A,
                    "",
                    BASE,
                    "",
                    vec![
                        passed(
                            "parse",
                            &["parsed.txt"],
                            &[],
                            vec![map_of(
                                "parsed.txt",
                                vec![
                                    lines_of("in/sheet/A1", 1, 1),
                                    lines_of("in/sheet/B1", 1, 1),
                                    lines_of("in/sheet/C1", 1, 1),
                                ],
                            )],
                        ),
                        passed(
                            "layout",
                            &[],
                            &["grid.txt"],
                            vec![map_of(
                                "via/layout/grid.txt",
                                vec![lines_of("in/sheet/A1", 1, 1), lines_of("in/sheet/B1", 0, 0)],
                            )],
                        ),
                        passed(
                            "print",
                            &["formulas.txt"],
                            &[],
                            vec![map_of(
                                "formulas.txt",
                                vec![
                                    lines_of("in/sheet/A1", 1, 1),
                                    Range {
                                        bad: "the section has 1 line".to_owned(),
                                        ..lines_of("in/sheet/A1", 4, 4)
                                    },
                                ],
                            )],
                        ),
                        passed(
                            "render",
                            &["page.txt"],
                            &[],
                            vec![map_of(
                                "page.txt",
                                vec![lines_of("via/layout/go/grid.txt", 2, 2)],
                            )],
                        ),
                    ],
                ),
                row(
                    "sheet/divide/variant/wide",
                    LAYOUT_A,
                    "variant/wide/",
                    HAND_VARIANT,
                    "wide",
                    vec![
                        passed(
                            "parse",
                            &["error.txt"],
                            &[],
                            vec![Map {
                                all: true,
                                ..map_of("error.txt", vec![])
                            }],
                        ),
                        passed(
                            "print",
                            &["formulas.txt"],
                            &[],
                            vec![map_of(
                                "formulas.txt",
                                vec![
                                    lines_of("in/sheet/A1", 1, 1),
                                    lines_of("variant/wide/in/sheet/B1", 1, 1),
                                ],
                            )],
                        ),
                    ],
                ),
            ],
            ..Corpus::default()
        }],
        archives: vec![Archive {
            path: LAYOUT_A.to_owned(),
            sections: vec![
                section("in/sheet/A1", "=B1/C1\n"),
                section("in/sheet/B1", "4\n"),
                section("in/sheet/C1", "2\n"),
                section("out/parse/go/parsed.txt", "A1 = B1 / C1\nB1 = 4\nC1 = 2\n"),
                section("via/layout/go/grid.txt", "A1\nB1\n"),
                section("out/print/go/formulas.txt", "A1 =B1 / C1\n"),
                section("out/render/go/page.txt", "page\n"),
                section("variant/wide/in/sheet/B1", "5\n"),
                section("variant/wide/in/sheet/D1", "7\n"),
                section("variant/wide/out/parse/go/error.txt", "D1: no formula\n"),
                section("variant/wide/out/print/go/formulas.txt", "A1 =B1 / C1\n"),
            ],
            ..Archive::default()
        }],
        ..Model::default()
    }
}

/// A row's stage by ID, failing the test where it has none. Go: stageOf.
fn stage_of<'r>(r: &'r Row, id: &str) -> &'r Stage {
    r.stages
        .iter()
        .find(|s| s.id == id)
        .unwrap_or_else(|| panic!("{} has no stage {id}", r.input))
}

/// A stage's file's sources at each earlier stage. Go: fromOf.
fn from_of(s: &Stage, path: &str) -> Option<BTreeMap<String, Vec<Source>>> {
    s.files
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("the stage {} has no file {path}", s.id))
        .from
        .clone()
}

/// A source of runs of lines of a file, or of the whole file for none.
fn src(file: usize, lines: &[[usize; 2]]) -> Source {
    Source {
        file,
        lines: lines.to_vec(),
        ..Source::default()
    }
}

/// A source of a whole file, where it meets a later one at a stage.
fn met(file: usize, at: &str) -> Source {
    Source {
        file,
        at: at.to_owned(),
        ..Source::default()
    }
}

/// Sources at each stage, by its ID.
fn from(entries: &[(&str, Vec<Source>)]) -> BTreeMap<String, Vec<Source>> {
    entries
        .iter()
        .map(|(id, s)| ((*id).to_owned(), s.clone()))
        .collect()
}

/// A line diff, of added runs and removed ones.
fn line_diff(added: &[[usize; 2]], removed: Vec<Removed>) -> LineDiff {
    LineDiff {
        added: added.to_vec(),
        removed,
    }
}

/// A removed run of lines.
fn removed(at: usize, from: usize, lines: &[&str]) -> Removed {
    Removed {
        at,
        from,
        lines: strs(lines),
    }
}

/// A path's diff between two stages.
fn file_diff(path: &str, how: &str, diff: LineDiff) -> FileDiff {
    FileDiff {
        path: path.to_owned(),
        product: false,
        how: how.to_owned(),
        diff,
    }
}

/// Go: TestStagePaths. A hypercase's path is its row's stages from the archive's
/// input to its test's: the variant's, then each morphism's on the test's
/// path, farthest first, one stage to each morphism, a file morphism's
/// with its product and its hypercase's own files alike, as one run writes them.
#[test]
fn test_stage_paths() {
    let mut m = layouts();
    m.add_stages();
    let rows = &m.corpora[0].rows;
    let mut got: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for r in rows {
        for c in &r.hypercases {
            got.insert(c.address.clone(), c.paths.clone());
        }
    }
    let want: BTreeMap<String, Vec<Vec<String>>> = [
        ("sheet/divide#parse/go", vec![strs(&["in", "out/parse/go"])]),
        (
            "sheet/divide#layout/go",
            vec![strs(&["in", "out/parse/go", "out/layout/go"])],
        ),
        (
            "sheet/divide#print/go",
            vec![strs(&["in", "out/parse/go", "out/print/go"])],
        ),
        (
            "sheet/divide#render/go",
            vec![strs(&[
                "in",
                "out/parse/go",
                "out/layout/go",
                "out/render/go",
            ])],
        ),
        (
            "sheet/divide/variant/wide#parse/go",
            vec![strs(&["in", "variant/wide", "out/parse/go"])],
        ),
        (
            "sheet/divide/variant/wide#print/go",
            vec![strs(&[
                "in",
                "variant/wide",
                "out/parse/go",
                "out/print/go",
            ])],
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(got, want, "the hypercases' paths");
    let kinds: Vec<String> = rows[0]
        .stages
        .iter()
        .map(|s| format!("{} {}", s.id, s.kind))
        .collect();
    assert_eq!(
        kinds,
        strs(&[
            "in input",
            "out/parse/go morphism",
            "out/layout/go morphism",
            "out/print/go test",
            "out/render/go test",
        ]),
        "divide's stages"
    );
    // A value morphism's stage whose hypercase wrote nothing of its own is
    // opaque, as is one that wrote only its error, which the stage names. A
    // file morphism's stage isn't, as its product is its files: those of
    // its product first, marked so, then those its hypercase wrote, as an
    // error.txt.
    let mut m = layouts();
    m.corpora[0].rows[0].hypercases[1].files = strs(&["stderr.txt"]);
    m.archives[0]
        .sections
        .push(section("out/layout/go/stderr.txt", "laid out\n"));
    m.add_stages();
    let rows = &m.corpora[0].rows;
    let cases: [(&Row, &str, bool, &str, &[&str]); 4] = [
        (
            &rows[0],
            "out/parse/go",
            false,
            "",
            &["out/parse/go/parsed.txt"],
        ),
        (
            &rows[0],
            "out/layout/go",
            false,
            "",
            &["via/layout/go/grid.txt", "out/layout/go/stderr.txt"],
        ),
        (
            &rows[1],
            "out/parse/go",
            true,
            "variant/wide/out/parse/go/error.txt",
            &["variant/wide/out/parse/go/error.txt"],
        ),
        (
            &rows[1],
            "variant/wide",
            false,
            "",
            &["sheet/A1", "sheet/B1", "sheet/C1", "sheet/D1"],
        ),
    ];
    for (row, id, opaque, error, files) in cases {
        let s = stage_of(row, id);
        for f in &s.files {
            assert_eq!(
                f.product,
                f.section.starts_with("via/"),
                "{}'s {id}'s file {}, of the section {}, is marked a product's",
                row.input,
                f.path,
                f.section
            );
        }
        let got: Vec<&str> = s
            .files
            .iter()
            .map(|f| {
                if s.kind == STAGE_MORPHISM || s.kind == STAGE_TEST {
                    f.section.as_str()
                } else {
                    f.path.as_str()
                }
            })
            .collect();
        assert_eq!(
            (s.opaque, s.error.as_str(), got),
            (opaque, error, files.to_vec()),
            "{}'s {id}: opaque, error and files",
            row.input
        );
    }
}

/// Go: TestStageSources. A file comes from the lines its inputs map names
/// of each earlier stage's files, composed through the stages between, a
/// whole file where its source there is one; a range the view shows no
/// lines of is no source; a value morphism's files, which no inputs map
/// names, are sources where they meet a later file at the morphism's
/// input; and a file that comes from all of its hypercase's input comes from
/// each file of the input view its test reads.
#[test]
fn test_stage_sources() {
    let mut m = layouts();
    m.add_stages();
    let (base, wide) = (&m.corpora[0].rows[0], &m.corpora[0].rows[1]);
    let one = [[1, 1]];
    let cases = [
        // in's files: sheet/A1, sheet/B1, sheet/C1.
        (
            base,
            "out/parse/go",
            "parsed.txt",
            from(&[("in", vec![src(0, &one), src(1, &one), src(2, &one)])]),
        ),
        (
            base,
            "out/layout/go",
            "grid.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("out/parse/go", vec![met(0, "in")]),
            ]),
        ),
        (
            base,
            "out/render/go",
            "page.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("out/parse/go", vec![met(0, "in")]),
                ("out/layout/go", vec![src(0, &[[2, 2]])]),
            ]),
        ),
        (
            base,
            "out/print/go",
            "formulas.txt",
            from(&[
                ("in", vec![src(0, &one)]),
                ("out/parse/go", vec![met(0, "in")]),
            ]),
        ),
        // wide's files: sheet/A1, sheet/B1 its own, sheet/C1, sheet/D1 its
        // own, which the input lacks.
        (
            wide,
            "variant/wide",
            "sheet/B1",
            from(&[("in", vec![src(1, &[])])]),
        ),
        (wide, "variant/wide", "sheet/D1", from(&[])),
        (
            wide,
            "out/parse/go",
            "error.txt",
            from(&[
                ("in", vec![src(0, &[]), src(1, &[]), src(2, &[])]),
                (
                    "variant/wide",
                    vec![src(0, &[]), src(1, &[]), src(2, &[]), src(3, &[])],
                ),
            ]),
        ),
        (
            wide,
            "out/print/go",
            "formulas.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("variant/wide", vec![src(0, &one), src(1, &one)]),
                ("out/parse/go", vec![met(0, "variant/wide")]),
            ]),
        ),
    ];
    for (row, stage, file, want) in cases {
        assert_eq!(
            from_of(stage_of(row, stage), file),
            Some(want),
            "{}'s {stage} {file} comes from",
            row.input
        );
    }
}

/// Go: TestStageFileMorphism. A file morphism's stage has its product and
/// its hypercase's own files, a product's file and an own file of one path being
/// two, each compared apart since the base. A test past the morphism reads
/// the product alone, so a file of its hypercase that comes from all of its
/// input comes from each of the product's files, and from none of the
/// morphism's hypercase's own.
#[test]
fn test_stage_file_morphism() {
    let model = |own: &str| {
        let mut m = layouts();
        let r = &mut m.corpora[0].rows[0];
        r.hypercases[1].files = strs(&["grid.txt"]);
        r.hypercases[3].inputs = Some(vec![Map {
            all: true,
            ..map_of("page.txt", vec![])
        }]);
        m.archives[0]
            .sections
            .push(section("out/layout/go/grid.txt", own));
        m.add_stages();
        m
    };
    let (base, mut head) = (model("laid out\n"), model("laid out again\n"));
    head.add_since(&base);
    let r = &head.corpora[0].rows[0];
    let files: Vec<String> = stage_of(r, "out/layout/go")
        .files
        .iter()
        .map(|f| {
            let since = f.since.as_ref().map_or("unchanged".to_owned(), |d| {
                format!("{}, product {}", d.how, d.product)
            });
            format!("{} {} product {}: {since}", f.path, f.section, f.product)
        })
        .collect();
    assert_eq!(
        files,
        strs(&[
            "grid.txt via/layout/go/grid.txt product true: unchanged",
            "grid.txt out/layout/go/grid.txt product false: changed, product false",
        ]),
        "layout's stage's files"
    );
    let want = from(&[
        ("in", vec![src(0, &[[1, 1]]), src(1, &[])]),
        ("out/parse/go", vec![met(0, "in")]),
        ("out/layout/go", vec![src(0, &[])]),
    ]);
    assert_eq!(
        from_of(stage_of(r, "out/render/go"), "page.txt"),
        Some(want),
        "render's page.txt, from all of its input, comes from"
    );
}

/// Go: TestStageFileMorphismMeets. A later file that comes from a file
/// morphism's product also comes from each of the morphism's hypercase's own
/// files whose sources at the morphism's input view overlap its own
/// there. Here layout also wrote warnings.txt, from A1's line 1, and
/// stderr.txt, from C1's; render's page.txt comes from grid.txt's line 2,
/// so from A1's line 1 and B1, and meets warnings.txt there, but not
/// stderr.txt.
#[test]
fn test_stage_file_morphism_meets() {
    let mut m = layouts();
    let layout = &mut m.corpora[0].rows[0].hypercases[1];
    layout.files = strs(&["stderr.txt", "warnings.txt"]);
    let maps = layout.inputs.get_or_insert_with(Vec::new);
    maps.push(map_of("stderr.txt", vec![lines_of("in/sheet/C1", 1, 1)]));
    maps.push(map_of("warnings.txt", vec![lines_of("in/sheet/A1", 1, 1)]));
    m.archives[0].sections.extend([
        section("out/layout/go/stderr.txt", "laid out\n"),
        section("out/layout/go/warnings.txt", "A1 is wide\n"),
    ]);
    m.add_stages();
    let r = &m.corpora[0].rows[0];
    let files: Vec<&str> = stage_of(r, "out/layout/go")
        .files
        .iter()
        .map(|f| f.section.as_str())
        .collect();
    assert_eq!(
        files,
        [
            "via/layout/go/grid.txt",
            "out/layout/go/stderr.txt",
            "out/layout/go/warnings.txt"
        ],
        "layout's stage's files"
    );
    let got = from_of(stage_of(r, "out/render/go"), "page.txt")
        .and_then(|from| from.get("out/layout/go").cloned());
    assert_eq!(
        got,
        Some(vec![src(0, &[[2, 2]]), met(2, "in")]),
        "render's page.txt comes from layout's stage's files: grid.txt's line 2 and warnings.txt, where both come from in"
    );
}

/// Go: TestStageProductsSame. Of two file morphisms' stages on a path,
/// each with its product, the later records how its files differ from the
/// earlier's where their products' files have the same paths, whatever else
/// each hypercase wrote, and the diff has every file of either. Here relayout, a
/// file morphism from Grid to Grid on render's path past layout, makes
/// grid.txt as layout does, a line of it otherwise, and writes stderr.txt
/// besides, which layout's hypercase doesn't.
#[test]
fn test_stage_products_same() {
    let mut m = layouts();
    m.tests.push(Test {
        from: "Grid".to_owned(),
        to: "Grid".to_owned(),
        file: true,
        ..sheet_test("relayout", MORPHISM, &["layout", "parse"])
    });
    let render = m
        .tests
        .iter()
        .position(|c| c.name == go_name("render"))
        .unwrap();
    m.tests[render].paths.as_mut().unwrap()[0].morphisms =
        go_names(&["relayout", "layout", "parse"]);
    m.corpora[0].tests.push(go_name("relayout"));
    m.corpora[0].rows[0].hypercases.push(passed(
        "relayout",
        &["stderr.txt"],
        &["grid.txt"],
        vec![],
    ));
    m.archives[0].sections.extend([
        section("via/relayout/go/grid.txt", "A1\nB2\n"),
        section("out/relayout/go/stderr.txt", "relaid\n"),
    ]);
    m.add_stages();
    let got = &stage_of(&m.corpora[0].rows[0], "out/relayout/go").same;
    let want = vec![StageDiff {
        stage: "out/layout/go".to_owned(),
        files: vec![
            FileDiff {
                product: true,
                ..file_diff(
                    "grid.txt",
                    "changed",
                    line_diff(&[[2, 2]], vec![removed(2, 2, &["B1"])]),
                )
            },
            file_diff("stderr.txt", "added", line_diff(&[[1, 1]], vec![])),
        ],
    }];
    assert_eq!(*got, want, "relayout's diffs");
}

/// A file of a file morphism's hypercase's own that comes from all of its hypercase's
/// input view comes from the input view the morphism reads: layout's
/// error.txt comes from the whole of each of divide's input files, and
/// meets parse's parsed.txt there, but comes from none of layout's
/// product's files, in its own stage. Not in Go's tests.
#[test]
fn test_stage_file_morphism_own_sources() {
    let mut m = layouts();
    let layout = &mut m.corpora[0].rows[0].hypercases[1];
    layout.files = strs(&["error.txt"]);
    layout.inputs.get_or_insert_default().push(Map {
        all: true,
        ..map_of("error.txt", vec![])
    });
    m.archives[0]
        .sections
        .push(section("out/layout/error.txt", "no grid\n"));
    m.add_stages();
    let got = from_of(
        stage_of(&m.corpora[0].rows[0], "out/layout/go"),
        "error.txt",
    );
    let want = from(&[
        ("in", vec![src(0, &[]), src(1, &[]), src(2, &[])]),
        ("out/parse/go", vec![met(0, "in")]),
    ]);
    assert_eq!(got, Some(want), "divide's out/layout's error.txt: from");
}

/// A file whose hypercase's inputs map names lines of a section, and after them
/// the whole section, comes from the whole file: divide's formulas.txt,
/// from line 1 of in/sheet/A1 and then all of it. Not in Go's tests.
#[test]
fn test_stage_sources_whole_after_lines() {
    let mut m = layouts();
    m.corpora[0].rows[0].hypercases[2].inputs = Some(vec![map_of(
        "formulas.txt",
        vec![lines_of("in/sheet/A1", 1, 1), lines_of("in/sheet/A1", 0, 0)],
    )]);
    m.add_stages();
    let print = stage_of(&m.corpora[0].rows[0], "out/print/go");
    let want = from(&[
        ("in", vec![src(0, &[])]),
        ("out/parse/go", vec![met(0, "in")]),
    ]);
    assert_eq!(
        from_of(print, "formulas.txt"),
        Some(want),
        "divide's out/print's formulas.txt: from"
    );
}

/// Go: TestStageSame. A stage records how its files differ from each
/// earlier stage's of its layout, an input view's with the archive's input,
/// and none from a stage of another. A file that isn't text, whose bytes
/// differ, or that one stage alone has, differs with no line diff.
#[test]
fn test_stage_same() {
    let mut m = layouts();
    m.archives[0].sections.extend([
        section64("in/bin/a", "AAE="),
        section64("variant/wide/in/bin/a", "AAI="),
        section64("variant/wide/in/bin/new", "AAM="),
    ]);
    m.add_stages();
    let wide = &m.corpora[0].rows[1];
    let got = &stage_of(wide, "variant/wide").same;
    let none = LineDiff::default();
    let want = vec![StageDiff {
        stage: "in".to_owned(),
        files: vec![
            file_diff("bin/a", "changed", none.clone()),
            file_diff("bin/new", "added", none),
            file_diff(
                "sheet/B1",
                "changed",
                line_diff(&[[1, 1]], vec![removed(1, 1, &["4"])]),
            ),
            file_diff("sheet/D1", "added", line_diff(&[[1, 1]], vec![])),
        ],
    }];
    assert_eq!(*got, want, "wide's diff from the input");
    for s in &m.corpora[0].rows[0].stages {
        assert!(
            s.same.is_empty(),
            "divide's {} has diffs {:?}, and no earlier stage on its paths has its layout",
            s.id,
            s.same
        );
    }
}

/// The diffs of a stage, as `<stage> <path> <how>` each, and
/// `<stage> with no file` for a diff of none.
fn diffs_of(s: &Stage) -> Vec<String> {
    let mut got = Vec::new();
    for d in &s.same {
        if d.files.is_empty() {
            got.push(format!("{} with no file", d.stage));
        }
        for f in &d.files {
            got.push(format!("{} {} {}", d.stage, f.path, f.how));
        }
    }
    got
}

/// Go: TestStageLayouts. A stage of a test's files is never laid out as an
/// input view, even where its only file is named input, so it records no
/// diff from one; and a stage with no files records no diff from an
/// earlier stage on its path that has none either, though it does from one
/// that has some, and the other way round: a variant that deletes every
/// file of the input's, one that adds files to an input of none, and one
/// of no files over an input of none.
#[test]
fn test_stage_layouts() {
    let mut m = layouts();
    let parse = &mut m.corpora[0].rows[0].hypercases[0];
    parse.files = strs(&["input"]);
    parse.inputs = Some(vec![Map {
        all: true,
        ..map_of("input", vec![])
    }]);
    m.archives[0]
        .sections
        .push(section("out/parse/go/input", "A1\n"));
    m.add_stages();
    let s = stage_of(&m.corpora[0].rows[0], "out/parse/go");
    assert!(
        s.layout != stage_of(&m.corpora[0].rows[0], "in").layout && s.same.is_empty(),
        "parse's stage, whose only file is input, has the layout {:?} and the diffs {:?}, want no input view's layout and none",
        s.layout,
        s.same
    );

    // parse's stage and layout's, after it on layout's path, have no
    // files: layout's hypercase has no product.
    let mut m = layouts();
    let parse = &mut m.corpora[0].rows[0].hypercases[0];
    (parse.files, parse.inputs) = (Vec::new(), None);
    m.corpora[0].rows[0].hypercases[1].product = Vec::new();
    m.add_stages();
    let r = &m.corpora[0].rows[0];
    let n = stage_of(r, "out/parse/go").files.len() + stage_of(r, "out/layout/go").files.len();
    assert_eq!(
        n, 0,
        "parse's stage and layout's have {n} files, and the test needs none"
    );
    let same = &stage_of(r, "out/layout/go").same;
    assert!(
        same.is_empty(),
        "layout's stage, with no files, has the diffs {same:?}, want none"
    );

    // wide deletes each of the input's files, and adds none.
    let mut m = layouts();
    m.archives[0]
        .sections
        .retain(|s| !s.name.starts_with("variant/wide/in/"));
    m.archives[0].sections.push(section(
        "variant/wide/delete",
        "sheet/A1\nsheet/B1\nsheet/C1\n",
    ));
    m.add_stages();
    let wide = stage_of(&m.corpora[0].rows[1], "variant/wide");
    let want = strs(&[
        "in sheet/A1 removed",
        "in sheet/B1 removed",
        "in sheet/C1 removed",
    ]);
    assert_eq!(
        (wide.files.len(), diffs_of(wide)),
        (0, want),
        "wide's files, and how it differs from the input"
    );

    // The input has no files; wide adds its own, or has none either.
    type Keep = fn(&Section) -> bool;
    let cases: [(&str, Keep, Vec<String>); 2] = [
        (
            "adds",
            |s| !s.name.starts_with("in/"),
            strs(&["in sheet/B1 added", "in sheet/D1 added"]),
        ),
        ("has none", |s| !s.name.contains("in/"), Vec::new()),
    ];
    for (name, keep, want) in cases {
        let mut m = layouts();
        m.archives[0].sections.retain(keep);
        m.add_stages();
        assert_eq!(
            diffs_of(stage_of(&m.corpora[0].rows[1], "variant/wide")),
            want,
            "wide, which {name}, differs from the input of no files"
        );
    }
}

/// Go: TestStagesWithoutHypercases. A row with no hypercases has its input view's
/// stages still, the input's and its variant's, as a page shows its input
/// view. A value morphism's stage whose hypercase's only file is an inputs file
/// the run doesn't run beside it is opaque, as the morphism wrote none.
#[test]
fn test_stages_without_hypercases() {
    let mut m = layouts();
    m.corpora[0].rows[1].hypercases = Vec::new();
    m.corpora[0].rows[0].hypercases[0].files = strs(&["inputs"]);
    m.add_stages();
    let ids: Vec<&str> = m.corpora[0].rows[1]
        .stages
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(ids, ["in", "variant/wide"], "wide's stages");
    let s = stage_of(&m.corpora[0].rows[0], "out/parse/go");
    assert!(
        s.opaque && s.files.len() == 1,
        "divide's out/parse: opaque {}, files {:?}; want opaque, with its inputs file",
        s.opaque,
        s.files
    );
}

/// Go: TestStageSince. Each file of a stage records how it differs from
/// the file of its path in the same stage at the base, as the stage shows
/// it: a variant's input view's file by the bytes its view takes, whichever
/// section commits them, so one an overlay now commits with the bytes it
/// had is unchanged, and one whose overlay is gone changed. A file that
/// isn't text at either revision changed with no line diff. Each stage
/// lists the files it had at the base and lacks at the head, each removed
/// with its lines; a stage the base's row lacks, or a row the base lacks,
/// had no files.
#[test]
fn test_stage_since() {
    let (mut base, mut head) = (layouts(), layouts());
    let divide = &mut head.corpora[0].rows[0];
    divide.hypercases[2].files = Vec::new(); // print's formulas.txt, gone
    divide.hypercases[3].files = strs(&["extra.txt", "page.txt"]); // render's extra.txt, added
    let mut secs = Vec::new();
    for mut sec in head.archives[0].sections.clone() {
        match sec.name.as_str() {
            "out/parse/go/parsed.txt" => sec.data = "A1 = B1 / C1\nB1 = 4\nC1 = 3\n".to_owned(),
            "out/print/go/formulas.txt" | "variant/wide/in/sheet/B1" => continue,
            "out/render/go/page.txt" => (sec.data, sec.base64) = ("AAE=".to_owned(), true),
            _ => {}
        }
        secs.push(sec);
    }
    secs.extend([
        section("out/render/go/extra.txt", "x\n"),
        section("variant/wide/in/sheet/C1", "2\n"),
        section("variant/wide/delete", "sheet/A1\n"),
    ]);
    head.archives[0].sections = secs;
    for sec in &mut base.archives[0].sections {
        if sec.name == "out/render/go/page.txt" {
            (sec.data, sec.base64) = ("AAI=".to_owned(), true);
        }
    }
    base.add_stages();
    head.add_stages();
    head.add_since(&base);
    let none = LineDiff::default();
    let since = |entries: Vec<FileDiff>| -> BTreeMap<String, FileDiff> {
        entries.into_iter().map(|d| (d.path.clone(), d)).collect()
    };
    let cases = [
        (0, "in", since(vec![]), vec![]),
        (
            0,
            "out/parse/go",
            since(vec![file_diff(
                "parsed.txt",
                "changed",
                line_diff(&[[3, 3]], vec![removed(3, 3, &["C1 = 2"])]),
            )]),
            vec![],
        ),
        (
            0,
            "out/print/go",
            since(vec![]),
            vec![file_diff(
                "formulas.txt",
                "removed",
                line_diff(&[], vec![removed(1, 1, &["A1 =B1 / C1"])]),
            )],
        ),
        (
            0,
            "out/render/go",
            since(vec![
                file_diff("extra.txt", "added", line_diff(&[[1, 1]], vec![])),
                file_diff("page.txt", "changed", none.clone()),
            ]),
            vec![],
        ),
        (1, "in", since(vec![]), vec![]),
        (
            1,
            "variant/wide",
            since(vec![file_diff(
                "sheet/B1",
                "changed",
                line_diff(&[[1, 1]], vec![removed(1, 1, &["5"])]),
            )]),
            vec![file_diff(
                "sheet/A1",
                "removed",
                line_diff(&[], vec![removed(1, 1, &["=B1/C1"])]),
            )],
        ),
        (1, "out/print/go", since(vec![]), vec![]),
    ];
    for (row, id, want_since, want_gone) in cases {
        let r = &head.corpora[0].rows[row];
        let s = stage_of(r, id);
        let got: BTreeMap<String, FileDiff> = s
            .files
            .iter()
            .filter_map(|f| f.since.clone().map(|d| (f.path.clone(), d)))
            .collect();
        assert_eq!(got, want_since, "{}'s {id}: since", r.input);
        assert_eq!(s.gone, want_gone, "{}'s {id}: gone", r.input);
    }
    // A row the base lacks: each of its stages' files is added.
    let (mut base, mut head) = (layouts(), layouts());
    base.corpora[0].rows.truncate(1);
    base.add_stages();
    head.add_stages();
    head.add_since(&base);
    for s in &head.corpora[0].rows[1].stages {
        for f in &s.files {
            assert!(
                f.since.as_ref().is_some_and(|d| d.how == "added"),
                "wide's {}'s {}: since {:?}, want added",
                s.id,
                f.path,
                f.since
            );
        }
    }
}

/// A second AddSince leaves in place a file's diff from the first where
/// the second base has the file's bytes: divide's parsed.txt keeps its diff
/// from a base where C1 is 3 after a call with a base the same as the head.
/// Not in Go's tests.
#[test]
fn test_stage_since_twice() {
    let (mut head, mut base, mut same) = (layouts(), layouts(), layouts());
    for sec in &mut base.archives[0].sections {
        if sec.name == "out/parse/go/parsed.txt" {
            sec.data = "A1 = B1 / C1\nB1 = 4\nC1 = 3\n".to_owned();
        }
    }
    for m in [&mut head, &mut base, &mut same] {
        m.add_stages();
    }
    head.add_since(&base);
    head.add_since(&same);
    let mut got = BTreeMap::new();
    let mut gone = Vec::new();
    for r in &head.corpora[0].rows {
        for s in &r.stages {
            for f in &s.files {
                if let Some(d) = &f.since {
                    got.insert(format!("{} {} {}", r.input, s.id, f.path), d.clone());
                }
            }
            gone.extend(s.gone.iter().cloned());
        }
    }
    let want = BTreeMap::from([(
        "sheet/divide out/parse/go parsed.txt".to_owned(),
        file_diff(
            "parsed.txt",
            "changed",
            line_diff(&[[3, 3]], vec![removed(3, 3, &["C1 = 3"])]),
        ),
    )]);
    assert_eq!(got, want, "the files' diffs since the base, after both");
    assert!(
        gone.is_empty(),
        "the stages' files gone since the base: {gone:?}, want none"
    );
}

/// Go: TestLineDiff. A line diff marks the later file's added lines by
/// number, and gives each run of the earlier's removed lines with its text
/// and the later's line it comes before.
#[test]
fn test_line_diff() {
    let got = new_line_diff(b"a\nb\nc\nd\n", b"a\nB\nc\n");
    let want = line_diff(
        &[[2, 2]],
        vec![removed(2, 2, &["b"]), removed(4, 4, &["d"])],
    );
    assert_eq!(got, want, "new_line_diff");
    let got = new_line_diff(b"a\n", b"a\n");
    assert!(
        got.added.len() + got.removed.len() == 0,
        "new_line_diff of equal files = {got:?}, want nothing"
    );
}

/// A hypercase of the grid model, which passed with no files.
fn grid_hypercase(test: &str) -> Hypercase {
    passed(test, &[], &[], vec![])
}

/// A model of one corpus whose hypercases open in some of three suites' tests:
/// x's base opens in a and c, its variant v in a and b, and y's base in b
/// and c. Go: grid.
pub(crate) fn grid() -> Model {
    let suite = |name: &str| Test {
        consumes: "Sheet".to_owned(),
        ..sheet_test(name, SUITE, &[])
    };
    Model {
        registry_version: 12,
        packages: vec![Package {
            dir: "sheets".to_owned(),
            registry_version: 12,
            ..Package::default()
        }],
        types: vec![Type {
            id: "Sheet".to_owned(),
            corpus: "sheet".to_owned(),
            ..Type::default()
        }],
        tests: vec![suite("a"), suite("b"), suite("c")],
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: go_names(&["a", "b", "c"]),
            rows: vec![
                row(
                    "sheet/x",
                    "testdata/sheet/x.txtar",
                    "",
                    BASE,
                    "",
                    vec![grid_hypercase("a"), grid_hypercase("c")],
                ),
                row(
                    "sheet/x/variant/v",
                    "testdata/sheet/x.txtar",
                    "variant/v/",
                    HAND_VARIANT,
                    "v",
                    vec![grid_hypercase("a"), grid_hypercase("b")],
                ),
                row(
                    "sheet/y",
                    "testdata/sheet/y.txtar",
                    "",
                    BASE,
                    "",
                    vec![grid_hypercase("b"), grid_hypercase("c")],
                ),
            ],
            ..Corpus::default()
        }],
        archives: vec![
            Archive {
                path: "testdata/sheet/x.txtar".to_owned(),
                sections: vec![section("in/sheet/A1", "1\n")],
                ..Archive::default()
            },
            Archive {
                path: "testdata/sheet/y.txtar".to_owned(),
                sections: vec![section("in/sheet/A1", "2\n")],
                ..Archive::default()
            },
        ],
        ..Model::default()
    }
}

/// Each hypercase's neighbours, by address, once the model has its matrix, its
/// stages and its neighbours.
fn neighbours(mut m: Model) -> BTreeMap<String, Option<Vec<String>>> {
    m.matrix = Some(new_matrix(&m));
    m.add_stages();
    m.navigate();
    let mut got = BTreeMap::new();
    for r in &m.corpora[0].rows {
        for c in &r.hypercases {
            got.insert(c.address.clone(), c.neighbours.clone());
        }
    }
    got
}

/// Neighbours, by address.
fn want_neighbours(entries: &[(&str, [&str; 4])]) -> BTreeMap<String, Option<Vec<String>>> {
    entries
        .iter()
        .map(|(address, n)| ((*address).to_owned(), Some(strs(n))))
        .collect()
}

/// A Case's change of one member, whose bytes changed, under a test of
/// the Go registries' name.
fn bytes_changed(archive: &str, test: &str, input: &str) -> CaseChange {
    CaseChange {
        archive: archive.to_owned(),
        test: go_name(test),
        members: vec![MemberChange {
            input: input.to_owned(),
            kinds: strs(&[KIND_BYTES]),
            ..MemberChange::default()
        }],
        ..CaseChange::default()
    }
}

/// An input as a page lays it out, with its variants that changed.
fn input_order(archive: &str, variants: &[&str], gone: bool) -> InputOrder {
    InputOrder {
        archive: archive.to_owned(),
        variants: strs(variants),
        gone,
        ..InputOrder::default()
    }
}

/// A test of the Go registries' name, in Go alone, as a page lays it out.
fn test_order(name: &str, gone: bool) -> TestOrder {
    TestOrder {
        name: name.to_owned(),
        langs: vec![TestLangOrder {
            test_lang: TestLang {
                lang: LANG.go.to_owned(),
                test: go_name(name),
            },
            gone,
            ..TestLangOrder::default()
        }],
        gone,
        ..TestOrder::default()
    }
}

/// Go: TestNavigate. A hypercase's neighbours are the nearest hypercases a page opens
/// above it, below it, before it and after it, past those it doesn't, in
/// the matrix's order, or, given changes, in theirs.
#[test]
fn test_navigate() {
    let want = want_neighbours(&[
        (
            "sheet/x#a/go",
            ["", "sheet/x/variant/v#a/go", "", "sheet/x#c/go"],
        ),
        ("sheet/x#c/go", ["", "sheet/y#c/go", "sheet/x#a/go", ""]),
        (
            "sheet/x/variant/v#a/go",
            ["sheet/x#a/go", "", "", "sheet/x/variant/v#b/go"],
        ),
        (
            "sheet/x/variant/v#b/go",
            ["", "sheet/y#b/go", "sheet/x/variant/v#a/go", ""],
        ),
        (
            "sheet/y#b/go",
            ["sheet/x/variant/v#b/go", "", "", "sheet/y#c/go"],
        ),
        ("sheet/y#c/go", ["sheet/x#c/go", "", "sheet/y#b/go", ""]),
    ]);
    assert_eq!(neighbours(grid()), want, "the neighbours");
    // Given changes, y comes first, then x's variant v, which changed,
    // then x's base; and the tests c, a, b. Only y's c and b and v's b
    // changed, so the neighbours are only those, the nearest that changed;
    // a hypercase that didn't change has them too.
    let mut m = grid();
    m.changes = Some(Changes {
        cases: vec![
            bytes_changed("testdata/sheet/y.txtar", "c", "sheet/y"),
            bytes_changed("testdata/sheet/y.txtar", "b", "sheet/y"),
            bytes_changed("testdata/sheet/x.txtar", "b", "sheet/x/variant/v"),
        ],
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order("testdata/sheet/y.txtar", &[], false),
                input_order("testdata/sheet/x.txtar", &["sheet/x/variant/v"], false),
                input_order("testdata/sheet/gone.txtar", &[], true),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                test_order("c", false),
                test_order("a", false),
                test_order("gone", true),
                test_order("b", false),
            ],
            ..TestGroupOrder::default()
        }],
        ..Changes::default()
    });
    let want = want_neighbours(&[
        ("sheet/y#c/go", ["", "", "", "sheet/y#b/go"]),
        (
            "sheet/y#b/go",
            ["", "sheet/x/variant/v#b/go", "sheet/y#c/go", ""],
        ),
        (
            "sheet/x/variant/v#a/go",
            ["", "", "", "sheet/x/variant/v#b/go"],
        ),
        ("sheet/x/variant/v#b/go", ["sheet/y#b/go", "", "", ""]),
        ("sheet/x#c/go", ["sheet/y#c/go", "", "", ""]),
        ("sheet/x#a/go", ["", "", "", ""]),
    ]);
    assert_eq!(neighbours(m), want, "the neighbours given changes");
    // Given changes, each language's test of one name is next to the
    // others, in the order of their languages: Rust's b is between Go's b
    // and c.
    let mut m = grid();
    let rb = TestId::new("b", LANG.rust);
    m.tests.push(Test {
        name: rb.to_string(),
        id: rb.clone(),
        ..m.tests[1].clone()
    });
    m.corpora[0].tests.push(rb.to_string());
    m.corpora[0].rows[2].hypercases.push(Hypercase {
        test: rb.to_string(),
        test_id: rb.clone(),
        ..grid_hypercase("b")
    });
    let mut rust_b = bytes_changed("testdata/sheet/y.txtar", "b", "sheet/y");
    rust_b.test = rb.to_string();
    m.changes = Some(Changes {
        cases: vec![
            bytes_changed("testdata/sheet/y.txtar", "b", "sheet/y"),
            rust_b,
            bytes_changed("testdata/sheet/y.txtar", "c", "sheet/y"),
        ],
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order("testdata/sheet/y.txtar", &[], false),
                input_order("testdata/sheet/x.txtar", &[], false),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                TestOrder {
                    name: "b".to_owned(),
                    langs: vec![
                        TestLangOrder {
                            test_lang: TestLang {
                                lang: LANG.go.to_owned(),
                                test: go_name("b"),
                            },
                            ..TestLangOrder::default()
                        },
                        TestLangOrder {
                            test_lang: TestLang {
                                lang: LANG.rust.to_owned(),
                                test: rb.to_string(),
                            },
                            ..TestLangOrder::default()
                        },
                    ],
                    ..TestOrder::default()
                },
                test_order("c", false),
                test_order("a", false),
            ],
            ..TestGroupOrder::default()
        }],
        ..Changes::default()
    });
    let got = neighbours(m);
    for (address, want) in [
        ("sheet/y#b/go", ["", "", "", "sheet/y#b/rust"]),
        ("sheet/y#b/rust", ["", "", "sheet/y#b/go", "sheet/y#c/go"]),
        ("sheet/y#c/go", ["", "", "sheet/y#b/rust", ""]),
    ] {
        assert_eq!(
            got.get(address),
            Some(&Some(strs(&want))),
            "given changes of a test in two languages, {address}'s neighbours"
        );
    }
    // Given changes where no Case changed, no hypercase has a neighbour.
    let mut m = grid();
    m.changes = Some(Changes {
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order("testdata/sheet/x.txtar", &[], false),
                input_order("testdata/sheet/y.txtar", &[], false),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                test_order("a", false),
                test_order("b", false),
                test_order("c", false),
            ],
            ..TestGroupOrder::default()
        }],
        ..Changes::default()
    });
    for (address, n) in neighbours(m) {
        assert_eq!(
            n,
            Some(strs(&["", "", "", ""])),
            "given changes where nothing changed, {address}'s neighbours, want none"
        );
    }
}

/// Go: TestNavigateLanguages. A perturbation's variants of every language
/// are one row, as a page draws them, so before and after a hypercase of one
/// language's variant is the hypercase of another language's variant beside it,
/// as on the base's row. Here y's perturbation p made a variant in Go,
/// which a and c have hypercases of, and one in Rust, which Rust's b has a hypercase
/// of, and the matrix orders Rust's b between Go's b and c.
#[test]
fn test_navigate_languages() {
    let mut m = grid();
    let rb = TestId::new("b", LANG.rust);
    m.tests.push(Test {
        name: rb.to_string(),
        id: rb.clone(),
        ..m.tests[1].clone()
    });
    m.corpora[0].tests.push(rb.to_string());
    let variant = |lang: &str, hypercases: Vec<Hypercase>| {
        row(
            &format!("sheet/y/perturbation/p/{lang}"),
            "testdata/sheet/y.txtar",
            &format!("perturbation/p/{lang}/"),
            PERTURBATION_VARIANT,
            "p",
            hypercases,
        )
    };
    let rust_b = Hypercase {
        test: rb.to_string(),
        test_id: rb.clone(),
        ..grid_hypercase("b")
    };
    m.corpora[0].rows.extend([
        variant("go", vec![grid_hypercase("a"), grid_hypercase("c")]),
        variant("rust", vec![rust_b]),
    ]);
    let got = neighbours(m);
    for (address, want) in [
        (
            "sheet/y/perturbation/p/go#a/go",
            [
                "sheet/x/variant/v#a/go",
                "",
                "",
                "sheet/y/perturbation/p/rust#b/rust",
            ],
        ),
        (
            "sheet/y/perturbation/p/rust#b/rust",
            [
                "",
                "",
                "sheet/y/perturbation/p/go#a/go",
                "sheet/y/perturbation/p/go#c/go",
            ],
        ),
        (
            "sheet/y/perturbation/p/go#c/go",
            ["sheet/y#c/go", "", "sheet/y/perturbation/p/rust#b/rust", ""],
        ),
    ] {
        assert_eq!(
            got.get(address),
            Some(&Some(strs(&want))),
            "{address}'s neighbours"
        );
    }
}

/// Go: TestNavigateGoneVariant. Given changes, an input's rows of variants
/// are in the order of their first variant that changed, as a page draws
/// them, one only the base has included. Here y's perturbation p made a
/// variant in Go, at both revisions, and one in Rust only the base has;
/// Rust's disappeared, the most significant change, then y's c and Go's
/// variant's c changed. So p's row is above y's own, though y changed
/// before Go's variant did.
#[test]
fn test_navigate_gone_variant() {
    let mut m = grid();
    let (input, archive) = ("sheet/y/perturbation/p/go", "testdata/sheet/y.txtar");
    m.corpora[0].rows.push(row(
        input,
        archive,
        "perturbation/p/go/",
        PERTURBATION_VARIANT,
        "p",
        vec![grid_hypercase("c")],
    ));
    let member = |input: &str| MemberChange {
        input: input.to_owned(),
        kinds: strs(&[KIND_BYTES]),
        ..MemberChange::default()
    };
    m.changes = Some(Changes {
        cases: vec![CaseChange {
            archive: archive.to_owned(),
            test: go_name("c"),
            members: vec![member("sheet/y"), member(input)],
            ..CaseChange::default()
        }],
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order(
                    archive,
                    &["sheet/y/perturbation/p/rust", "sheet/y", input],
                    false,
                ),
                input_order("testdata/sheet/x.txtar", &[], false),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                test_order("c", false),
                test_order("a", false),
                test_order("b", false),
            ],
            ..TestGroupOrder::default()
        }],
        gone: vec![GoneVariant {
            archive: archive.to_owned(),
            input: "sheet/y/perturbation/p/rust".to_owned(),
            kind: PERTURBATION_VARIANT.to_owned(),
            name: "p".to_owned(),
            lang: LANG.rust.to_owned(),
            ..GoneVariant::default()
        }],
        ..Changes::default()
    });
    let got = neighbours(m);
    let at = format!("{input}#c/go");
    for (address, want) in [
        (at.as_str(), ["", "sheet/y#c/go", "", ""]),
        ("sheet/y#c/go", [at.as_str(), "", "", ""]),
    ] {
        assert_eq!(
            got.get(address),
            Some(&Some(strs(&want))),
            "{address}'s neighbours"
        );
    }
}

/// Go: TestNavigateChanged. Given a base, every neighbour of every hypercase is
/// a hypercase that changed, over the sheets' matrix and changes of four of the
/// report's ranks; and a hypercase that didn't change has neighbours too, those
/// that did. test_navigate tests that each is the nearest.
#[test]
fn test_navigate_changed() {
    let (base, mut head) = (sheets(), sheets());
    let hypercases = [
        ranked(KIND_BYTES, "csv/prices", &["calc"]),
        ranked(KIND_OUTCOME, "sheet/loop", &["calc"]),
        ranked(KIND_APPEARED, "sheet/divide", &["parse"]),
        ranked(
            KIND_RANGES,
            "sheet/divide/perturbation/looped/go",
            &["print"],
        ),
    ]
    .concat();
    head.changes = Some(compare(&base, &head, &hypercases));
    head.matrix = Some(new_matrix(&head));
    head.add_stages();
    head.navigate();
    let mut changed = BTreeSet::new();
    for cc in head.changes.iter().flat_map(|ch| &ch.cases) {
        for mc in &cc.members {
            changed.insert(format!("{}#{}", mc.input, cc.test));
        }
    }
    let (mut reached, mut from_unchanged) = (0, 0);
    let rows = head.corpora.iter().flat_map(|cp| &cp.rows);
    for c in rows.flat_map(|r| &r.hypercases) {
        for n in c.neighbours.iter().flatten() {
            if n.is_empty() {
                continue;
            }
            assert!(
                changed.contains(n),
                "{} has the neighbour {n}, which didn't change",
                c.address
            );
            reached += 1;
            if !changed.contains(&c.address) {
                from_unchanged += 1;
            }
        }
    }
    assert!(
        reached > 0 && from_unchanged > 0,
        "the neighbours reach {reached} hypercases, {from_unchanged} of them from a hypercase that didn't change; the test needs some of each"
    );
}

/// Given changes, a test they mark gone has no place across, though the
/// matrix has it: its hypercases open nowhere, so they have no neighbours and
/// are no hypercase's, even x × a, whose change is recorded. Not in Go's tests.
#[test]
fn test_navigate_gone_test() {
    let mut m = grid();
    m.changes = Some(Changes {
        cases: vec![
            bytes_changed("testdata/sheet/y.txtar", "c", "sheet/y"),
            bytes_changed("testdata/sheet/x.txtar", "a", "sheet/x"),
        ],
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order("testdata/sheet/x.txtar", &[], false),
                input_order("testdata/sheet/y.txtar", &[], false),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                test_order("c", false),
                test_order("a", true),
                test_order("b", false),
            ],
            ..TestGroupOrder::default()
        }],
        ..Changes::default()
    });
    let mut want = want_neighbours(&[
        ("sheet/x#c/go", ["", "sheet/y#c/go", "", ""]),
        ("sheet/x/variant/v#b/go", ["", "", "", ""]),
        ("sheet/y#b/go", ["", "", "sheet/y#c/go", ""]),
        ("sheet/y#c/go", ["", "", "", ""]),
    ]);
    want.insert("sheet/x#a/go".to_owned(), None);
    want.insert("sheet/x/variant/v#a/go".to_owned(), None);
    assert_eq!(neighbours(m), want, "the neighbours, a marked gone");
}

/// Given changes, a page opens a hypercase whose change is recorded though its
/// member doesn't say it opens: y × c, stopped with no files, opens nowhere
/// without changes, so it has no neighbours and is no hypercase's; given its
/// change, it opens, and is the neighbour of the hypercases beside it. Not in
/// Go's tests.
#[test]
fn test_navigate_changed_opens() {
    let stopped = || {
        let mut m = grid();
        let c = &mut m.corpora[0].rows[2].hypercases[1];
        (c.outcome, c.state) = ("stopped".to_owned(), "stopped".to_owned());
        m
    };
    let mut want = want_neighbours(&[
        (
            "sheet/x#a/go",
            ["", "sheet/x/variant/v#a/go", "", "sheet/x#c/go"],
        ),
        ("sheet/x#c/go", ["", "", "sheet/x#a/go", ""]),
        (
            "sheet/x/variant/v#a/go",
            ["sheet/x#a/go", "", "", "sheet/x/variant/v#b/go"],
        ),
        (
            "sheet/x/variant/v#b/go",
            ["", "sheet/y#b/go", "sheet/x/variant/v#a/go", ""],
        ),
        ("sheet/y#b/go", ["sheet/x/variant/v#b/go", "", "", ""]),
    ]);
    want.insert("sheet/y#c/go".to_owned(), None);
    assert_eq!(neighbours(stopped()), want, "the neighbours, y × c stopped");
    let mut m = stopped();
    m.changes = Some(Changes {
        cases: vec![CaseChange {
            archive: "testdata/sheet/y.txtar".to_owned(),
            test: go_name("c"),
            members: vec![MemberChange {
                input: "sheet/y".to_owned(),
                kinds: strs(&[KIND_OUTCOME]),
                ..MemberChange::default()
            }],
            ..CaseChange::default()
        }],
        rows: vec![RowOrder {
            group: 0,
            inputs: vec![
                input_order("testdata/sheet/x.txtar", &[], false),
                input_order("testdata/sheet/y.txtar", &[], false),
            ],
            ..RowOrder::default()
        }],
        test_groups: vec![TestGroupOrder {
            group: 0,
            tests: vec![
                test_order("a", false),
                test_order("b", false),
                test_order("c", false),
            ],
            ..TestGroupOrder::default()
        }],
        ..Changes::default()
    });
    let want = want_neighbours(&[
        ("sheet/x#a/go", ["", "", "", ""]),
        ("sheet/x#c/go", ["", "sheet/y#c/go", "", ""]),
        ("sheet/x/variant/v#a/go", ["", "", "", ""]),
        ("sheet/x/variant/v#b/go", ["", "", "", ""]),
        ("sheet/y#b/go", ["", "", "", "sheet/y#c/go"]),
        ("sheet/y#c/go", ["", "", "", ""]),
    ]);
    assert_eq!(
        neighbours(m),
        want,
        "the neighbours given y × c's change, y × c stopped"
    );
}

/// Plain text of one segment.
fn text(s: &str) -> Text {
    Text(vec![Segment {
        text: s.to_owned(),
        url: String::new(),
    }])
}

/// An output declaration of a pattern, with its description.
fn output(pattern: &str, description: &str) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: text(description),
        ..Output::default()
    }
}

/// Go: TestStageDescriptions. Each file of a test's own stage has the
/// description of the one output declaration of the test whose pattern
/// matches its path, and each file of a file morphism's product that of
/// the one product declaration that matches it. A file no declaration
/// matches, or more than one does, has none, and so does each file of an
/// input view.
#[test]
fn test_stage_descriptions() {
    let mut m = layouts();
    for c in &mut m.tests {
        if c.id == go_id("parse") {
            c.outputs = vec![
                output("parsed.txt", "Each formula, parsed."),
                output("error.txt", "What doesn't parse."),
            ];
        } else if c.id == go_id("layout") {
            // A product declaration describes a product's file, and an
            // output declaration of the same pattern none of it.
            c.outputs = vec![output("grid.txt", "Not the product's.")];
            c.product_files = vec![output("grid.txt", "The grid, a name a line.")];
        } else if c.id == go_id("print") {
            // Two patterns match formulas.txt, so no declaration decides it.
            c.outputs = vec![
                output("formulas.txt", "The formulas."),
                output("*.txt", "Any text."),
            ];
        }
    }
    m.add_stages();
    let mut got = BTreeMap::new();
    for r in &m.corpora[0].rows {
        for s in &r.stages {
            for f in &s.files {
                got.insert(
                    format!("{} {} {}", r.input, s.id, f.path),
                    plain_text(&f.description.0),
                );
            }
        }
    }
    let want: BTreeMap<String, String> = [
        ("sheet/divide in sheet/A1", ""),
        ("sheet/divide in sheet/B1", ""),
        ("sheet/divide in sheet/C1", ""),
        (
            "sheet/divide out/parse/go parsed.txt",
            "Each formula, parsed.",
        ),
        (
            "sheet/divide out/layout/go grid.txt",
            "The grid, a name a line.",
        ),
        ("sheet/divide out/print/go formulas.txt", ""),
        ("sheet/divide out/render/go page.txt", ""),
        ("sheet/divide/variant/wide in sheet/A1", ""),
        ("sheet/divide/variant/wide in sheet/B1", ""),
        ("sheet/divide/variant/wide in sheet/C1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/A1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/B1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/C1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/D1", ""),
        (
            "sheet/divide/variant/wide out/parse/go error.txt",
            "What doesn't parse.",
        ),
        ("sheet/divide/variant/wide out/print/go formulas.txt", ""),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    assert_eq!(got, want, "the stages' files' descriptions");
}
