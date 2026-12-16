// Ported from github.com/sdboyer/hypercase/internal/view/stages_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use super::super::hypercase::hypercase_test::{ranked, sheets};
use super::super::{
    Archive, BASE, Case, Changes, Corpus, FileDiff, HAND_VARIANT, HypercaseChange, InputOrder,
    KIND_APPEARED, KIND_BYTES, KIND_OUTCOME, KIND_RANGES, LIFT, LineDiff, Map, MemberChange, Model,
    Output, Package, Path, Range, Removed, Row, RowOrder, SUITE, Section, Segment, Source, Stage,
    StageDiff, Test, TestGroupOrder, TestOrder, Text, Type, compare, new_line_diff, new_matrix,
    plain_text,
};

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

/// A case that passed, with its files, its product and its reverse maps.
/// Go: layouts' kase.
fn passed(test: &str, files: &[&str], product: &[&str], maps: Vec<Map>) -> Case {
    Case {
        test: test.to_owned(),
        present: true,
        outcome: "passed".to_owned(),
        state: "passed".to_owned(),
        files: strs(files),
        product: strs(product),
        inputs: (!maps.is_empty()).then_some(maps),
        ..Case::default()
    }
}

/// The one path of a test from the sheet corpus. Go: layouts' path.
fn sheet_path(lifts: &[&str]) -> Option<Vec<Path>> {
    Some(vec![Path {
        corpus: "sheet".to_owned(),
        lifts: strs(lifts),
    }])
}

/// A test of a kind over the sheet corpus, with its path from it.
fn sheet_test(name: &str, kind: &str, lifts: &[&str]) -> Test {
    Test {
        name: name.to_owned(),
        kind: kind.to_owned(),
        corpora: Some(strs(&["sheet"])),
        paths: sheet_path(lifts),
        ..Test::default()
    }
}

/// A row of an archive, with its cases.
fn row(input: &str, archive: &str, prefix: &str, kind: &str, name: &str, cases: Vec<Case>) -> Row {
    Row {
        input: input.to_owned(),
        archive: archive.to_owned(),
        prefix: prefix.to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        cases,
        ..Row::default()
    }
}

/// A model of a sheets project whose paths pass each kind of stage. parse
/// is a value lift from Sheet to Parsed, which writes a rendering of its
/// product, parsed.txt; layout a file lift from Parsed to Grid, whose
/// product is grid.txt; render a suite of Grid, through layout and parse,
/// and format one of Parsed, through parse. divide has a hand-written
/// variant, wide, which replaces B1 and adds D1. Go: layouts.
pub(crate) fn layouts() -> Model {
    Model {
        format: 12,
        packages: vec![Package {
            dir: "sheets".to_owned(),
            format: 12,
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
                ..sheet_test("format", SUITE, &["parse"])
            },
            Test {
                from: "Parsed".to_owned(),
                to: "Grid".to_owned(),
                file: true,
                ..sheet_test("layout", LIFT, &["parse"])
            },
            Test {
                from: "Sheet".to_owned(),
                to: "Parsed".to_owned(),
                ..sheet_test("parse", LIFT, &[])
            },
            Test {
                consumes: "Grid".to_owned(),
                ..sheet_test("render", SUITE, &["layout", "parse"])
            },
        ],
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: strs(&["parse", "layout", "format", "render"]),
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
                            "format",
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
                                vec![lines_of("via/layout/grid.txt", 2, 2)],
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
                            "format",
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
                section("out/parse/parsed.txt", "A1 = B1 / C1\nB1 = 4\nC1 = 2\n"),
                section("via/layout/grid.txt", "A1\nB1\n"),
                section("out/format/formulas.txt", "A1 =B1 / C1\n"),
                section("out/render/page.txt", "page\n"),
                section("variant/wide/in/sheet/B1", "5\n"),
                section("variant/wide/in/sheet/D1", "7\n"),
                section("variant/wide/out/parse/error.txt", "D1: no formula\n"),
                section("variant/wide/out/format/formulas.txt", "A1 =B1 / C1\n"),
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
        how: how.to_owned(),
        diff,
    }
}

/// Go: TestStagePaths. A case's path is its row's stages from the
/// archive's input to its test's own: the variant's, then each lift's on
/// the test's path, farthest first, a file lift's product and a value
/// lift's own files; a file lift's own case ends with its product, then its
/// own files.
#[test]
fn test_stage_paths() {
    let mut m = layouts();
    m.add_stages();
    let rows = &m.corpora[0].rows;
    let mut got: BTreeMap<String, Vec<Vec<String>>> = BTreeMap::new();
    for r in rows {
        for c in &r.cases {
            got.insert(c.address.clone(), c.paths.clone());
        }
    }
    let want: BTreeMap<String, Vec<Vec<String>>> = [
        ("sheet/divide#parse", vec![strs(&["in", "out/parse"])]),
        (
            "sheet/divide#layout",
            vec![strs(&["in", "out/parse", "via/layout", "out/layout"])],
        ),
        (
            "sheet/divide#format",
            vec![strs(&["in", "out/parse", "out/format"])],
        ),
        (
            "sheet/divide#render",
            vec![strs(&["in", "out/parse", "via/layout", "out/render"])],
        ),
        (
            "sheet/divide/variant/wide#parse",
            vec![strs(&["in", "variant/wide", "out/parse"])],
        ),
        (
            "sheet/divide/variant/wide#format",
            vec![strs(&["in", "variant/wide", "out/parse", "out/format"])],
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert_eq!(got, want, "the cases' paths");
    let kinds: Vec<String> = rows[0]
        .stages
        .iter()
        .map(|s| format!("{} {}", s.id, s.kind))
        .collect();
    assert_eq!(
        kinds,
        strs(&[
            "in input",
            "out/parse lift",
            "via/layout product",
            "out/layout lift",
            "out/format test",
            "out/render test",
        ]),
        "divide's stages"
    );
    // A value lift's stage whose case wrote nothing of its own is opaque,
    // as is one that wrote only its error, which the stage names. A file
    // lift's own files' stage isn't, though it has none: its product is
    // the stage before it.
    let cases: [(&Row, &str, bool, &str, &[&str]); 5] = [
        (&rows[0], "out/parse", false, "", &["parsed.txt"]),
        (&rows[0], "out/layout", false, "", &[]),
        (&rows[0], "via/layout", false, "", &["grid.txt"]),
        (
            &rows[1],
            "out/parse",
            true,
            "variant/wide/out/parse/error.txt",
            &["error.txt"],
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
        let got: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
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
/// lines of is no source; a value lift's files, which no inputs map names,
/// are sources where they meet a later file at the lift's input; and a file
/// that comes from all of its case's input comes from each file of the
/// input view its test reads.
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
            "out/parse",
            "parsed.txt",
            from(&[("in", vec![src(0, &one), src(1, &one), src(2, &one)])]),
        ),
        (
            base,
            "via/layout",
            "grid.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("out/parse", vec![met(0, "in")]),
            ]),
        ),
        (
            base,
            "out/render",
            "page.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("out/parse", vec![met(0, "in")]),
                ("via/layout", vec![src(0, &[[2, 2]])]),
            ]),
        ),
        (
            base,
            "out/format",
            "formulas.txt",
            from(&[
                ("in", vec![src(0, &one)]),
                ("out/parse", vec![met(0, "in")]),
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
            "out/parse",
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
            "out/format",
            "formulas.txt",
            from(&[
                ("in", vec![src(0, &one), src(1, &[])]),
                ("variant/wide", vec![src(0, &one), src(1, &one)]),
                ("out/parse", vec![met(0, "variant/wide")]),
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

/// A file of a file lift's own stage that comes from all of its case's input
/// view comes from the input view the lift reads, the one before its
/// product: layout's error.txt comes from the whole of each of divide's
/// input files, and meets parse's parsed.txt there, but comes from no file
/// of layout's product. No test of Go's fails where inputOf's case for a
/// file lift's own files is lost.
#[test]
fn test_stage_file_lift_own_sources() {
    let mut m = layouts();
    let layout = &mut m.corpora[0].rows[0].cases[1];
    layout.files = strs(&["error.txt"]);
    layout.inputs.get_or_insert_default().push(Map {
        all: true,
        ..map_of("error.txt", vec![])
    });
    m.archives[0]
        .sections
        .push(section("out/layout/error.txt", "no grid\n"));
    m.add_stages();
    let got = from_of(stage_of(&m.corpora[0].rows[0], "out/layout"), "error.txt");
    let want = from(&[
        ("in", vec![src(0, &[]), src(1, &[]), src(2, &[])]),
        ("out/parse", vec![met(0, "in")]),
    ]);
    assert_eq!(got, Some(want), "divide's out/layout's error.txt: from");
}

/// A file whose case's inputs map names lines of a section, and after them
/// the whole section, comes from the whole file: divide's formulas.txt,
/// from line 1 of in/sheet/A1 and then all of it. Go's tests don't reach
/// the branch of merge where a later source is the whole file.
#[test]
fn test_stage_sources_whole_after_lines() {
    let mut m = layouts();
    m.corpora[0].rows[0].cases[2].inputs = Some(vec![map_of(
        "formulas.txt",
        vec![lines_of("in/sheet/A1", 1, 1), lines_of("in/sheet/A1", 0, 0)],
    )]);
    m.add_stages();
    let format = stage_of(&m.corpora[0].rows[0], "out/format");
    let want = from(&[("in", vec![src(0, &[])]), ("out/parse", vec![met(0, "in")])]);
    assert_eq!(
        from_of(format, "formulas.txt"),
        Some(want),
        "divide's out/format's formulas.txt: from"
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
        section64("in/bin", "AAE="),
        section64("variant/wide/in/bin", "AAI="),
        section64("variant/wide/in/new.bin", "AAM="),
    ]);
    m.add_stages();
    let wide = &m.corpora[0].rows[1];
    let got = &stage_of(wide, "variant/wide").same;
    let none = LineDiff::default();
    let want = vec![StageDiff {
        stage: "in".to_owned(),
        files: vec![
            file_diff("bin", "changed", none.clone()),
            file_diff("new.bin", "added", none),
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
    let parse = &mut m.corpora[0].rows[0].cases[0];
    parse.files = strs(&["input"]);
    parse.inputs = Some(vec![Map {
        all: true,
        ..map_of("input", vec![])
    }]);
    m.archives[0]
        .sections
        .push(section("out/parse/input", "A1\n"));
    m.add_stages();
    let s = stage_of(&m.corpora[0].rows[0], "out/parse");
    assert!(
        s.layout != stage_of(&m.corpora[0].rows[0], "in").layout && s.same.is_empty(),
        "parse's stage, whose only file is input, has the layout {:?} and the diffs {:?}, want no input view's layout and none",
        s.layout,
        s.same
    );

    // parse's stage and layout's own, after it on layout's path, have no
    // files.
    let mut m = layouts();
    let parse = &mut m.corpora[0].rows[0].cases[0];
    (parse.files, parse.inputs) = (Vec::new(), None);
    m.add_stages();
    let r = &m.corpora[0].rows[0];
    let n = stage_of(r, "out/parse").files.len() + stage_of(r, "out/layout").files.len();
    assert_eq!(
        n, 0,
        "parse's stage and layout's have {n} files, and the test needs none"
    );
    let same = &stage_of(r, "out/layout").same;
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

/// Go: TestStagesWithoutCases. A row with no cases has its input view's
/// stages still, the input's and its variant's, as a page shows its input
/// view. A value lift's stage whose case's only file is an inputs file the
/// run doesn't run beside it is opaque, as the lift wrote none.
#[test]
fn test_stages_without_cases() {
    let mut m = layouts();
    m.corpora[0].rows[1].cases = Vec::new();
    m.corpora[0].rows[0].cases[0].files = strs(&["inputs"]);
    m.add_stages();
    let ids: Vec<&str> = m.corpora[0].rows[1]
        .stages
        .iter()
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(ids, ["in", "variant/wide"], "wide's stages");
    let s = stage_of(&m.corpora[0].rows[0], "out/parse");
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
    divide.cases[2].files = Vec::new(); // format's formulas.txt, gone
    divide.cases[3].files = strs(&["extra.txt", "page.txt"]); // render's extra.txt, added
    let mut secs = Vec::new();
    for mut sec in head.archives[0].sections.clone() {
        match sec.name.as_str() {
            "out/parse/parsed.txt" => sec.data = "A1 = B1 / C1\nB1 = 4\nC1 = 3\n".to_owned(),
            "out/format/formulas.txt" | "variant/wide/in/sheet/B1" => continue,
            "out/render/page.txt" => (sec.data, sec.base64) = ("AAE=".to_owned(), true),
            _ => {}
        }
        secs.push(sec);
    }
    secs.extend([
        section("out/render/extra.txt", "x\n"),
        section("variant/wide/in/sheet/C1", "2\n"),
        section("variant/wide/delete", "sheet/A1\n"),
    ]);
    head.archives[0].sections = secs;
    for sec in &mut base.archives[0].sections {
        if sec.name == "out/render/page.txt" {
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
            "out/parse",
            since(vec![file_diff(
                "parsed.txt",
                "changed",
                line_diff(&[[3, 3]], vec![removed(3, 3, &["C1 = 2"])]),
            )]),
            vec![],
        ),
        (
            0,
            "out/format",
            since(vec![]),
            vec![file_diff(
                "formulas.txt",
                "removed",
                line_diff(&[], vec![removed(1, 1, &["A1 =B1 / C1"])]),
            )],
        ),
        (
            0,
            "out/render",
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
        (1, "out/format", since(vec![]), vec![]),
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
/// Go's tests call AddSince once on a model.
#[test]
fn test_stage_since_twice() {
    let (mut head, mut base, mut same) = (layouts(), layouts(), layouts());
    for sec in &mut base.archives[0].sections {
        if sec.name == "out/parse/parsed.txt" {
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
        "sheet/divide out/parse parsed.txt".to_owned(),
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

/// A case of the grid model, which passed with no files.
fn grid_case(test: &str) -> Case {
    passed(test, &[], &[], vec![])
}

/// A model of one corpus whose cases open in some of three suites' tests:
/// x's base opens in a and c, its variant v in a and b, and y's base in b
/// and c. Go: grid.
pub(crate) fn grid() -> Model {
    let suite = |name: &str| Test {
        consumes: "Sheet".to_owned(),
        ..sheet_test(name, SUITE, &[])
    };
    Model {
        format: 12,
        packages: vec![Package {
            dir: "sheets".to_owned(),
            format: 12,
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
            tests: strs(&["a", "b", "c"]),
            rows: vec![
                row(
                    "sheet/x",
                    "testdata/sheet/x.txtar",
                    "",
                    BASE,
                    "",
                    vec![grid_case("a"), grid_case("c")],
                ),
                row(
                    "sheet/x/variant/v",
                    "testdata/sheet/x.txtar",
                    "variant/v/",
                    HAND_VARIANT,
                    "v",
                    vec![grid_case("a"), grid_case("b")],
                ),
                row(
                    "sheet/y",
                    "testdata/sheet/y.txtar",
                    "",
                    BASE,
                    "",
                    vec![grid_case("b"), grid_case("c")],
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

/// Each case's neighbours, by address, once the model has its matrix, its
/// stages and its neighbours.
fn neighbours(mut m: Model) -> BTreeMap<String, Option<Vec<String>>> {
    m.matrix = Some(new_matrix(&m));
    m.add_stages();
    m.navigate();
    let mut got = BTreeMap::new();
    for r in &m.corpora[0].rows {
        for c in &r.cases {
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

/// A hypercase's change of one member, whose bytes changed.
fn bytes_changed(archive: &str, test: &str, input: &str) -> HypercaseChange {
    HypercaseChange {
        archive: archive.to_owned(),
        test: test.to_owned(),
        members: vec![MemberChange {
            input: input.to_owned(),
            kinds: strs(&[KIND_BYTES]),
            ..MemberChange::default()
        }],
        ..HypercaseChange::default()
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

/// A test as a page lays it out.
fn test_order(name: &str, gone: bool) -> TestOrder {
    TestOrder {
        name: name.to_owned(),
        gone,
        ..TestOrder::default()
    }
}

/// Go: TestNavigate. A case's neighbours are the nearest cases a page opens
/// above it, below it, before it and after it, past those it doesn't, in
/// the matrix's order, or, given changes, in theirs.
#[test]
fn test_navigate() {
    let want = want_neighbours(&[
        ("sheet/x#a", ["", "sheet/x/variant/v#a", "", "sheet/x#c"]),
        ("sheet/x#c", ["", "sheet/y#c", "sheet/x#a", ""]),
        (
            "sheet/x/variant/v#a",
            ["sheet/x#a", "", "", "sheet/x/variant/v#b"],
        ),
        (
            "sheet/x/variant/v#b",
            ["", "sheet/y#b", "sheet/x/variant/v#a", ""],
        ),
        ("sheet/y#b", ["sheet/x/variant/v#b", "", "", "sheet/y#c"]),
        ("sheet/y#c", ["sheet/x#c", "", "sheet/y#b", ""]),
    ]);
    assert_eq!(neighbours(grid()), want, "the neighbours");
    // Given changes, y comes first, then x's variant v, which changed,
    // then x's base; and the tests c, a, b. Only y's c and b and v's b
    // changed, so the neighbours are only those, the nearest that changed;
    // a case that didn't change has them too.
    let mut m = grid();
    m.changes = Some(Changes {
        hypercases: vec![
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
        ("sheet/y#c", ["", "", "", "sheet/y#b"]),
        ("sheet/y#b", ["", "sheet/x/variant/v#b", "sheet/y#c", ""]),
        ("sheet/x/variant/v#a", ["", "", "", "sheet/x/variant/v#b"]),
        ("sheet/x/variant/v#b", ["sheet/y#b", "", "", ""]),
        ("sheet/x#c", ["sheet/y#c", "", "", ""]),
        ("sheet/x#a", ["", "", "", ""]),
    ]);
    assert_eq!(neighbours(m), want, "the neighbours given changes");
    // Given changes where no hypercase changed, no case has a neighbour.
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

/// Go: TestNavigateChanged. Given a base, every neighbour of every case is
/// a case that changed, over the sheets' matrix and changes of four of the
/// report's ranks; and a case that didn't change has neighbours too, those
/// that did. test_navigate tests that each is the nearest.
#[test]
fn test_navigate_changed() {
    let (base, mut head) = (sheets(), sheets());
    let cases = [
        ranked(KIND_BYTES, "csv/prices", &["calc"]),
        ranked(KIND_OUTCOME, "sheet/loop", &["calc"]),
        ranked(KIND_APPEARED, "sheet/divide", &["parse"]),
        ranked(KIND_RANGES, "sheet/divide/perturbation/looped", &["format"]),
    ]
    .concat();
    head.changes = Some(compare(&base, &head, &cases));
    head.matrix = Some(new_matrix(&head));
    head.add_stages();
    head.navigate();
    let mut changed = BTreeSet::new();
    for hc in head.changes.iter().flat_map(|ch| &ch.hypercases) {
        for mc in &hc.members {
            changed.insert(format!("{}#{}", mc.input, hc.test));
        }
    }
    let (mut reached, mut from_unchanged) = (0, 0);
    let rows = head.corpora.iter().flat_map(|cp| &cp.rows);
    for c in rows.flat_map(|r| &r.cases) {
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
        "the neighbours reach {reached} cases, {from_unchanged} of them from a case that didn't change; the test needs some of each"
    );
}

/// Given changes, a test they mark gone has no place across, though the
/// matrix has it: its cases open nowhere, so they have no neighbours and
/// are no case's, even x × a, whose change is recorded. No test of Go's
/// fails where Navigate places a test the changes mark gone.
#[test]
fn test_navigate_gone_test() {
    let mut m = grid();
    m.changes = Some(Changes {
        hypercases: vec![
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
        ("sheet/x#c", ["", "sheet/y#c", "", ""]),
        ("sheet/x/variant/v#b", ["", "", "", ""]),
        ("sheet/y#b", ["", "", "sheet/y#c", ""]),
        ("sheet/y#c", ["", "", "", ""]),
    ]);
    want.insert("sheet/x#a".to_owned(), None);
    want.insert("sheet/x/variant/v#a".to_owned(), None);
    assert_eq!(neighbours(m), want, "the neighbours, a marked gone");
}

/// Given changes, a page opens a case whose change is recorded though its
/// member doesn't say it opens: y × c, stopped with no files, opens nowhere
/// without changes, so it has no neighbours and is no case's; given its
/// change, it opens, and is the neighbour of the cases beside it. No test
/// of Go's fails where a recorded change doesn't open a case.
#[test]
fn test_navigate_changed_opens() {
    let stopped = || {
        let mut m = grid();
        let c = &mut m.corpora[0].rows[2].cases[1];
        (c.outcome, c.state) = ("stopped".to_owned(), "stopped".to_owned());
        m
    };
    let mut want = want_neighbours(&[
        ("sheet/x#a", ["", "sheet/x/variant/v#a", "", "sheet/x#c"]),
        ("sheet/x#c", ["", "", "sheet/x#a", ""]),
        (
            "sheet/x/variant/v#a",
            ["sheet/x#a", "", "", "sheet/x/variant/v#b"],
        ),
        (
            "sheet/x/variant/v#b",
            ["", "sheet/y#b", "sheet/x/variant/v#a", ""],
        ),
        ("sheet/y#b", ["sheet/x/variant/v#b", "", "", ""]),
    ]);
    want.insert("sheet/y#c".to_owned(), None);
    assert_eq!(neighbours(stopped()), want, "the neighbours, y × c stopped");
    let mut m = stopped();
    m.changes = Some(Changes {
        hypercases: vec![HypercaseChange {
            archive: "testdata/sheet/y.txtar".to_owned(),
            test: "c".to_owned(),
            members: vec![MemberChange {
                input: "sheet/y".to_owned(),
                kinds: strs(&[KIND_OUTCOME]),
                ..MemberChange::default()
            }],
            ..HypercaseChange::default()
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
        ("sheet/x#a", ["", "", "", ""]),
        ("sheet/x#c", ["", "sheet/y#c", "", ""]),
        ("sheet/x/variant/v#a", ["", "", "", ""]),
        ("sheet/x/variant/v#b", ["", "", "", ""]),
        ("sheet/y#b", ["", "", "", "sheet/y#c"]),
        ("sheet/y#c", ["", "", "", ""]),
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
/// matches its path, and each file of a file lift's product that of the
/// one product declaration that matches it. A file no declaration
/// matches, or more than one does, has none, and so does each file of an
/// input view.
#[test]
fn test_stage_descriptions() {
    let mut m = layouts();
    for c in &mut m.tests {
        match c.name.as_str() {
            "parse" => {
                c.outputs = vec![
                    output("parsed.txt", "Each formula, parsed."),
                    output("error.txt", "What doesn't parse."),
                ];
            }
            "layout" => {
                // A product declaration describes a product's file, and an
                // output declaration of the same pattern none of it.
                c.outputs = vec![output("grid.txt", "Not the product's.")];
                c.product_files = vec![output("grid.txt", "The grid, a name a line.")];
            }
            "format" => {
                // Two patterns match formulas.txt, so no declaration decides
                // it.
                c.outputs = vec![
                    output("formulas.txt", "The formulas."),
                    output("*.txt", "Any text."),
                ];
            }
            _ => {}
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
        ("sheet/divide out/parse parsed.txt", "Each formula, parsed."),
        (
            "sheet/divide via/layout grid.txt",
            "The grid, a name a line.",
        ),
        ("sheet/divide out/format formulas.txt", ""),
        ("sheet/divide out/render page.txt", ""),
        ("sheet/divide/variant/wide in sheet/A1", ""),
        ("sheet/divide/variant/wide in sheet/B1", ""),
        ("sheet/divide/variant/wide in sheet/C1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/A1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/B1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/C1", ""),
        ("sheet/divide/variant/wide variant/wide sheet/D1", ""),
        (
            "sheet/divide/variant/wide out/parse error.txt",
            "What doesn't parse.",
        ),
        ("sheet/divide/variant/wide out/format formulas.txt", ""),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    assert_eq!(got, want, "the stages' files' descriptions");
}
