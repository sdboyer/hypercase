// Ported from github.com/sdboyer/hypercase/internal/report/view_test.go (47c280d9).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use jenny::fs::FileMode;

use super::super::load::{
    HypercaseAt, HypercaseKey, InputKey, OwnedTest, Snapshot, declare, declare_regs,
    load_harnessed, reg_at, unreadable,
};
use super::super::matrix::matrices;
use super::super::report::{COMMAND, Located, Rev};
use super::{
    VIEW_COMMAND, ViewOptions, WORKING_TREE, build_view, end_states, misplaced_gaps, new_model,
    view_tests,
};
use crate::archive::{
    DECLINED, Detail, FAILED, InputId, OUTCOME_FILE, Outcome, PANICKED, PASSED, SKIPPED, STATES,
    STOPPED, TestId, split_input,
};
use crate::internal::gittest;
use crate::internal::registry::{
    self, Check, CrossCheck, Format, IssueLink, Morphism, Path, RAW_INPUT, Refusal, Registry,
    Suite, TypeName, Update, VersionError,
};
use crate::internal::root::top_dir;
use crate::internal::view::{
    self, CrossCheckGroup, CrossCheckInput, EndState, FileDiff, Hypercase, LineDiff, MARK_FAILED,
    MARK_GAP, MORPHISM, Output, POSSIBLE, REACHED, Removed, SUITE, Segment, Test, Text,
    UNPREDICTED, VariantPair,
};
use crate::internal::{json, osfs, subtree};
use crate::toolchain::{LANG, MANIFEST, RUN_HYPERCASE, TEST_FILES, WORKSPACE};

/// The registry both misplaced-gaps tests load: a format, sheet, and a
/// morphism, parse, that the package owns, from it.
fn sheet_registry(suites: Vec<Suite>) -> Registry {
    Registry {
        version: registry::VERSION,
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            r#type: named("a.Sheet"),
            ..Format::default()
        }],
        morphisms: vec![Morphism {
            name: "parse".to_owned(),
            description: "Parses.".to_owned(),
            input: named("a.Sheet"),
            product: named("a.Parsed"),
            owned: true,
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            ..Morphism::default()
        }],
        suites,
        ..Registry::default()
    }
}

/// A suite over parse's product, with a probe.
fn format_suite(name: &str) -> Suite {
    Suite {
        name: name.to_owned(),
        description: "Formats.".to_owned(),
        consumes: named("a.Parsed"),
        corpora: vec!["sheet".to_owned()],
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            morphisms: vec!["parse".to_owned()],
        }],
        probe: Some(true),
        ..Suite::default()
    }
}

/// A suite, described as running, over the sheet corpus, which consumes
/// `consumes` through `morphisms`, with `probe`.
fn runs(name: &str, consumes: &str, morphisms: &[&str], probe: Option<bool>) -> Suite {
    Suite {
        name: name.to_owned(),
        description: "Runs.".to_owned(),
        consumes: named(consumes),
        corpora: vec!["sheet".to_owned()],
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            morphisms: strs(morphisms),
        }],
        probe,
        ..Suite::default()
    }
}

/// A morphism, from a.In to a.Out, over the sheet corpus, that its package
/// owns or only uses.
fn morphism(name: &str, owned: bool) -> Morphism {
    Morphism {
        name: name.to_owned(),
        description: "Morphisms.".to_owned(),
        input: named("a.In"),
        product: named("a.Out"),
        owned,
        corpora: vec!["sheet".to_owned()],
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        ..Morphism::default()
    }
}

/// A type as a registry records it, whose spelling is its path.
fn named(path: &str) -> TypeName {
    TypeName {
        spelling: path.to_owned(),
        path: path.to_owned(),
    }
}

/// The raw input view as a Rust suite's input records it. Go: rawInput,
/// as a Go suite's records it.
fn raw_input() -> TypeName {
    TypeName {
        spelling: RAW_INPUT.to_owned(),
        path: "hypercase::archive::fs::View".to_owned(),
    }
}

/// The type of the sheet corpus, with no type.
fn sheet_format() -> Format {
    Format {
        dir: "sheet".to_owned(),
        description: "A sheet.".to_owned(),
        ..Format::default()
    }
}

fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| s.to_string()).collect()
}

/// The packed file of `members`, by name, as text, for the members' bytes
/// are text. Go's tests build their harness directories through harnessed.
fn packed(members: &[(&str, &str)]) -> String {
    let m: BTreeMap<String, Vec<u8>> = members
        .iter()
        .map(|(n, data)| ((*n).to_owned(), data.as_bytes().to_vec()))
        .collect();
    let data = subtree::pack(&m).unwrap_or_else(|err| panic!("{err}"));
    String::from_utf8(data).unwrap_or_else(|err| panic!("{err}"))
}

/// Loads a revision, a, for `cmd`, from `d`, of a tree of the files given,
/// by path, as [`load_harnessed`] loads it. Go's tree is an fstest.MapFS.
fn load_at(
    cmd: &'static str,
    compares: bool,
    d: &registry::Declared,
    files: &[(&str, &str)],
) -> Snapshot {
    let files = files
        .iter()
        .map(|(p, data)| (p.to_string(), data.as_bytes().to_vec()))
        .collect();
    let rev = Rev {
        name: "a".to_owned(),
        ..Rev::default()
    };
    load_harnessed(
        cmd,
        compares,
        &rev,
        files,
        &Located::at_workspace_root(),
        d.clone(),
    )
    .unwrap_or_else(|err| panic!("{err}"))
}

/// Loads a revision, a, whose one archive is `testdata/sheet/x.txtar`.
fn load_x(reg: Registry, x: &str) -> Snapshot {
    let d = declare(vec![(".", reg)]);
    load_at(VIEW_COMMAND, false, &d, &[("testdata/sheet/x.txtar", x)])
}

/// No linked text: Go's `func(string) view.Text { return nil }`.
fn no_text(_: &[u8]) -> Text {
    Text::default()
}

/// Go: endStateTests. Tests of each kind a model has: declared, as a suite
/// or a morphism, with or without error.txt among its outputs, with paths
/// that have morphisms, paths that have none, or none recorded, and, for a
/// suite, with a probe or without one; and named only by hypercases.
fn end_state_tests() -> Vec<Test> {
    let mut tests = Vec::new();
    for kind in [SUITE, MORPHISM, ""] {
        for outputs in [vec![], vec!["error.txt"], vec!["*.txt"], vec!["values.txt"]] {
            let paths = [
                None,
                Some(vec![view::Path {
                    corpus: "a".to_owned(),
                    morphisms: vec![],
                }]),
                Some(vec![
                    view::Path {
                        corpus: "a".to_owned(),
                        morphisms: strs(&["r", "q", "p"]),
                    },
                    view::Path {
                        corpus: "b".to_owned(),
                        morphisms: strs(&["p"]),
                    },
                ]),
            ];
            for paths in paths {
                let probes = if kind == SUITE {
                    vec![Some(true), Some(false)]
                } else {
                    vec![None]
                };
                for probe in probes {
                    tests.push(Test {
                        name: "c/go".to_owned(),
                        id: TestId::new("c", LANG.go),
                        kind: kind.to_owned(),
                        outputs: outputs
                            .iter()
                            .map(|p| Output {
                                pattern: p.to_string(),
                                ..Output::default()
                            })
                            .collect(),
                        paths: paths.clone(),
                        probe,
                        ..Test::default()
                    });
                }
            }
        }
    }
    tests
}

/// Go: endStateHypercases. One hypercase of each outcome a test's hypercases take, each
/// of end_state_tests' test: each state, passed and failed with no code,
/// one and two, stopped at a morphism on a path and by one on none, and
/// passed with no code and with one twice over.
fn end_state_hypercases() -> Vec<Hypercase> {
    let hc = |state: &str, codes: &[&str], detail: &str| Hypercase {
        test: "c/go".to_owned(),
        test_id: TestId::new("c", LANG.go),
        state: state.to_owned(),
        codes: strs(codes),
        detail: detail.to_owned(),
        ..Hypercase::default()
    };
    vec![
        hc(PASSED, &[], ""),
        hc(PASSED, &[], ""),
        hc(PASSED, &["S1"], ""),
        hc(PASSED, &["S1"], ""),
        hc(FAILED, &["S1", "S2"], ""),
        hc(FAILED, &[], ""),
        hc(STOPPED, &[], "p"),
        hc(STOPPED, &[], "z"),
        hc(SKIPPED, &[], "no formulas"),
        hc(PANICKED, &[], ""),
    ]
}

/// Go: TestEndStatesGenerated. Over each test of end_state_tests, whether
/// its project supplies codes or not, and each subset of end_state_hypercases,
/// every hypercase reaches exactly one end state, which counts exactly the hypercases
/// that reach it, and no two end states are one; the states come in the
/// order archive::STATES gives; every state the test's declaration
/// predicts is listed, reached or not, on the basis the declaration gives
/// it; and every state a hypercase reaches that it doesn't is unpredicted, or,
/// for a test no registry declares, reached.
#[test]
fn test_end_states_generated() {
    let place = |state: &str| STATES.iter().position(|s| *s == state);
    // Go's key: an end state's state, codes and morphism.
    let key = |es: &EndState| (es.state.clone(), es.codes.clone(), es.morphism.clone());
    let reaches = |es: &EndState, hc: &Hypercase| {
        es.state == hc.state
            && es.codes.join(" ") == hc.codes.join(" ")
            && (hc.state != STOPPED
                || es.morphism == TestId::new(&hc.detail, LANG.go).to_string())
    };
    let all_hypercases = end_state_hypercases();
    for c in end_state_tests() {
        let declared = !c.kind.is_empty();
        let declares_error = c
            .outputs
            .iter()
            .any(|o| o.pattern == "error.txt" || o.pattern == "*.txt");
        let on_paths: Vec<&String> = c
            .paths
            .iter()
            .flatten()
            .flat_map(|p| &p.morphisms)
            .collect();
        // The basis the declaration gives each state it predicts, by key,
        // whether a hypercase reaches it or not.
        let predicted = || {
            let mut m = BTreeMap::new();
            if !declared {
                return m;
            }
            let state = |state: &str, morphism: &str| EndState {
                state: state.to_owned(),
                morphism: morphism.to_owned(),
                ..EndState::default()
            };
            m.insert(key(&state(PASSED, "")), POSSIBLE);
            m.insert(key(&state(FAILED, "")), POSSIBLE);
            m.insert(key(&state(PANICKED, "")), POSSIBLE);
            for l in &on_paths {
                m.insert(key(&state(STOPPED, l)), POSSIBLE);
            }
            if c.kind == SUITE && c.probe == Some(true) {
                m.insert(key(&state(SKIPPED, "")), POSSIBLE);
            }
            m
        };
        // The basis of a state some hypercase reaches that the declaration
        // doesn't list whatever the hypercases.
        let basis = |es: &EndState, codes: bool| {
            if !declared {
                return REACHED;
            }
            if (es.state == PASSED || es.state == FAILED)
                && !es.codes.is_empty()
                && declares_error
                && codes
            {
                return REACHED; // a set of codes, which no registry lists
            }
            UNPREDICTED
        };
        for codes in [false, true] {
            for subset in 0..1u32 << all_hypercases.len() {
                let hypercases: Vec<Hypercase> = all_hypercases
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| subset & (1 << i) != 0)
                    .map(|(_, hc)| hc.clone())
                    .collect();
                let name = || format!("test {c:?}, codes {codes}, hypercases {hypercases:?}");
                let got = end_states(&c, &hypercases, codes);
                for hc in &hypercases {
                    let n = got.iter().filter(|es| reaches(es, hc)).count();
                    assert_eq!(
                        n,
                        1,
                        "{}: the hypercase {hc:?} reaches {n} end states of {got:?}",
                        name()
                    );
                }
                let want = predicted();
                let mut seen = BTreeSet::new();
                for (i, es) in got.iter().enumerate() {
                    let k = key(es);
                    assert!(
                        seen.insert(k.clone()),
                        "{}: {k:?} is listed twice: {got:?}",
                        name()
                    );
                    let n = hypercases.iter().filter(|hc| reaches(es, hc)).count();
                    assert_eq!(
                        es.hypercases,
                        n,
                        "{}: {k:?} counts {} hypercases, and {n} reach it",
                        name(),
                        es.hypercases
                    );
                    if i > 0 {
                        assert!(
                            place(&es.state) >= place(&got[i - 1].state),
                            "{}: {} comes after {}",
                            name(),
                            es.state,
                            got[i - 1].state
                        );
                    }
                    let b = match want.get(&k) {
                        Some(b) => *b,
                        None => {
                            assert!(
                                n > 0,
                                "{}: {k:?}, which the test doesn't predict, is listed with no hypercase",
                                name()
                            );
                            basis(es, codes)
                        }
                    };
                    assert_eq!(es.basis, b, "{}: {k:?}'s basis", name());
                }
                for k in want.keys() {
                    assert!(
                        seen.contains(k),
                        "{}: {k:?}, which the test predicts, isn't listed: {got:?}",
                        name()
                    );
                }
            }
        }
    }
}

/// Go: TestViewMisplacedGaps. A gap that marks a hypercase that ran nothing, one
/// the probe skipped or one where the input stopped, is misplaced, not a
/// known gap: its hypercase is misplaced and no known gap, and the model has a
/// problem of it, at the gap, saying why the test ran nothing, which names
/// the hypercase by its address. One that marks a hypercase its test failed on makes
/// it a known gap.
#[test]
fn test_view_misplaced_gaps() {
    let suite = |name: &str| runs(name, "a.Parsed", &["parse"], Some(true));
    let reg = sheet_registry(vec![suite("calc"), suite("print"), suite("evaluate")]);
    let d = declare(vec![(".", reg)]);
    let x = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + "-- gaps --\ncalc/go calc should take a sheet with no formulas\nprint/go print should run where parse fails\nevaluate/go evaluate is wrong\n"
        + "-- out/calc/go/outcome --\nskipped no formulas\n"
        + "-- out/evaluate/go/failure --\nwrong\n-- out/evaluate/go/inputs --\n-- out/evaluate/go/outcome --\nfailed\n"
        + "-- out/print/go/outcome --\nstopped parse\n";
    let mut s = load_at(VIEW_COMMAND, false, &d, &[("testdata/sheet/x.txtar", &x)]);
    let links = s.linker();
    let m = new_model(&s, &links);
    // misplaced, known gap
    let want = BTreeMap::from([
        ("calc/go", (true, false)),
        ("print/go", (true, false)),
        ("evaluate/go", (false, true)),
    ]);
    for c in &m.corpora[0].rows[0].hypercases {
        let w = want[c.test.as_str()];
        assert_eq!(
            (c.misplaced, c.known_gap),
            w,
            "{}: misplaced, known gap",
            c.test
        );
    }
    for p in [
        view::Problem {
            r#where: "testdata/sheet/x.txtar, gaps, line 1".to_owned(),
            msg: "the line marks sheet/x under calc/go, and the test's probe skipped it: no formulas, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.".to_owned(),
            hypercase: "sheet/x#calc/go".to_owned(),
        },
        view::Problem {
            r#where: "testdata/sheet/x.txtar, gaps, line 2".to_owned(),
            msg: "the line marks sheet/x under print/go, and the input stopped at parse, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.".to_owned(),
            hypercase: "sheet/x#print/go".to_owned(),
        },
    ] {
        assert!(
            m.problems.contains(&p),
            "no problem {p:?} among {:?}",
            m.problems
        );
    }
    for p in &m.problems {
        assert!(
            !p.r#where.contains("line 3"),
            "a problem of the line on a hypercase that ran: {p:?}"
        );
    }
}

/// Go: TestViewCrossChecks. The model has each cross-check a registry
/// lists, with its tests in the order declared, by name or by pattern, the
/// files it compares, and the groups of tests it pairs: one, for a
/// cross-check that names its tests, and one for each test the first
/// pattern matches, for a cross-check by pattern. Each group has the
/// standing of each input that some test of the group has a hypercase of, from
/// the committed files: agrees where the hypercases commit the same files, the
/// outcome and the inputs file among them; differs, with the files that
/// differ; and unpaired, with the tests that have no hypercase. A cross-check
/// that lists files compares those alone. An input no test of a group has a
/// hypercase of is none of the group's.
#[test]
fn test_view_cross_checks() {
    let suite = |name: &str| runs(name, "a.Sheet", &[], Some(false));
    let check = |name: &str, description: &str, cc: Option<(&[&str], &[&str])>| Check {
        name: name.to_owned(),
        description: description.to_owned(),
        cross_check: cc.map(|(tests, files)| CrossCheck {
            tests: strs(tests),
            files: strs(files),
        }),
        ..Check::default()
    };
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: vec![
            suite("evaluate"),
            suite("evaluate-iterative"),
            suite("print"),
            suite("print-iterative"),
        ],
        checks: Some(vec![
            check(
                "same-values",
                "The evaluators print the same values.",
                Some((&["evaluate", "evaluate-iterative"], &["values.txt"])),
            ),
            check(
                "same-files",
                "The evaluators commit the same files.",
                Some((&["evaluate-iterative", "evaluate"], &[])),
            ),
            check(
                "twins",
                "Each iterative test commits its twin's files.",
                Some((&["*-iterative", "*"], &[])),
            ),
            check("failed", "Lists the failed hypercases.", None),
        ]),
        ..Registry::default()
    };
    let regs = declare(vec![(".", reg)]);
    let hc = |prefix: &str, test: &str, outcome: &str, values: &str| {
        let (input, _) = split_input(prefix);
        let id = TestId::new(test, LANG.go);
        format!(
            "-- {} --\n{outcome}\n-- {} --\n{values}\n",
            input.out(&id, OUTCOME_FILE),
            input.out(&id, "values.txt")
        )
    };
    let head = "A sheet.\n-- in/sheet/A1 --\n1\n";
    // The base's hypercases commit the same files. The variant's differ in
    // values.txt alone.
    let a = head.to_owned()
        + &hc("", "evaluate", "passed", "A1 1")
        + &hc("", "evaluate-iterative", "passed", "A1 1")
        + "-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n"
        + &hc("variant/two/", "evaluate", "passed", "A1 2")
        + &hc("variant/two/", "evaluate-iterative", "passed", "A1 3");
    // The hypercases print the same values, and their outcomes differ.
    let b = head.to_owned()
        + &hc("", "evaluate", "passed", "A1 1")
        + &hc("", "evaluate-iterative", "passed\ncodes S1", "A1 1");
    // Only evaluate has a hypercase.
    let c = head.to_owned() + &hc("", "evaluate", "passed", "A1 1");
    // Only print and print-iterative have hypercases, which no cross-check
    // names, and twins pairs.
    let d = head.to_owned()
        + &hc("", "print", "passed", "A1 1")
        + &hc("", "print-iterative", "passed", "A1 1");
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &regs,
        &[
            ("testdata/sheet/a.txtar", &a),
            ("testdata/sheet/b.txtar", &b),
            ("testdata/sheet/c.txtar", &c),
            ("testdata/sheet/d.txtar", &d),
        ],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let input = |input: &str, standing: &str, detail: &[&str]| CrossCheckInput {
        inputs: strs(&[input, input]),
        standing: standing.to_owned(),
        detail: strs(detail),
        product: vec![],
        unwritten: vec![],
        marked: vec![],
        by_variant: vec![],
    };
    let evaluators = vec![
        input("sheet/a", "agrees", &[]),
        input("sheet/a/variant/two", "differs", &["values.txt"]),
        input("sheet/b", "differs", &["outcome"]),
        input("sheet/c", "unpaired", &["evaluate-iterative/go"]),
    ];
    let text = |s: &str| {
        Text(vec![Segment {
            text: s.to_owned(),
            ..Segment::default()
        }])
    };
    let group = |tests: &[&str], inputs: Vec<CrossCheckInput>| CrossCheckGroup {
        tests: strs(tests),
        inputs,
    };
    let want = vec![
        view::CrossCheck {
            name: "same-files".to_owned(),
            description: text("The evaluators commit the same files."),
            package: ".".to_owned(),
            built_in: false,
            tests: strs(&["evaluate-iterative", "evaluate"]),
            files: vec![],
            groups: vec![group(
                &["evaluate-iterative/go", "evaluate/go"],
                evaluators.clone(),
            )],
        },
        view::CrossCheck {
            name: "same-values".to_owned(),
            description: text("The evaluators print the same values."),
            package: ".".to_owned(),
            built_in: false,
            tests: strs(&["evaluate", "evaluate-iterative"]),
            files: strs(&["values.txt"]),
            groups: vec![group(
                &["evaluate/go", "evaluate-iterative/go"],
                vec![
                    input("sheet/a", "agrees", &[]),
                    input("sheet/a/variant/two", "differs", &["values.txt"]),
                    input("sheet/b", "agrees", &[]),
                    input("sheet/c", "unpaired", &["evaluate-iterative/go"]),
                ],
            )],
        },
        view::CrossCheck {
            name: "twins".to_owned(),
            description: text("Each iterative test commits its twin's files."),
            package: ".".to_owned(),
            built_in: false,
            tests: strs(&["*-iterative", "*"]),
            files: vec![],
            groups: vec![
                group(&["evaluate-iterative/go", "evaluate/go"], evaluators),
                group(
                    &["print-iterative/go", "print/go"],
                    vec![input("sheet/d", "agrees", &[])],
                ),
            ],
        },
    ];
    assert_eq!(m.cross_checks, want, "the model's cross-checks");
    // Each input a cross-check names is a row of the model, by the same name.
    let rows: BTreeSet<&str> = m
        .corpora
        .iter()
        .flat_map(|c| &c.rows)
        .map(|r| r.input.as_str())
        .collect();
    for input in &m.cross_checks[0].groups[0].inputs {
        for name in &input.inputs {
            assert!(
                rows.contains(name.as_str()),
                "the cross-check's input {name} is no row of the model"
            );
        }
    }
    // A cross-check moves no test of the matrix: its tests stand where they
    // would with no cross-check, by their names here, which is not the order
    // the first cross-check names them in.
    assert_eq!(
        m.matrix.as_ref().expect("the model has a matrix").tests,
        [
            "evaluate/go",
            "evaluate-iterative/go",
            "print/go",
            "print-iterative/go"
        ],
        "the matrix's tests"
    );
}

/// Go: TestViewCrossCheckTestsInMatrix. Each test of a group of a
/// cross-check is a test of the matrix, as the view's page finds each by
/// the matrix: a group pairs the tests that have hypercases, a hypercase is read only
/// for a test a package owns over a corpus a registry declares, and each
/// test with a hypercase in a corpus is the corpus's, which the matrix has. Here
/// the cross-check twins pairs print-iterative with print, and
/// evaluate-iterative with evaluate. A file of a test that no registry
/// lists, stray-iterative, or that the registry lists over no corpus,
/// lone-iterative, is no hypercase, so no group pairs its test.
#[test]
fn test_view_cross_check_tests_in_matrix() {
    let over_none = Suite {
        corpora: vec![],
        paths: vec![],
        ..runs("lone-iterative", "a.Sheet", &[], Some(false))
    };
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: vec![
            runs("evaluate", "a.Sheet", &[], Some(false)),
            runs("evaluate-iterative", "a.Sheet", &[], Some(false)),
            runs("print", "a.Sheet", &[], Some(false)),
            runs("print-iterative", "a.Sheet", &[], Some(false)),
            over_none,
        ],
        checks: Some(vec![Check {
            name: "twins".to_owned(),
            description: "Each iterative test commits its twin's files.".to_owned(),
            cross_check: Some(CrossCheck {
                tests: strs(&["*-iterative", "*"]),
                files: vec![],
            }),
            ..Check::default()
        }]),
        ..Registry::default()
    };
    let regs = declare(vec![(".", reg)]);
    let hc = |test: &str| {
        format!(
            "-- {} --\npassed\n",
            InputId::default().out(&TestId::new(test, LANG.go), OUTCOME_FILE)
        )
    };
    let a = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc("evaluate")
        + &hc("evaluate-iterative")
        + &hc("print")
        + &hc("print-iterative")
        + &hc("lone-iterative")
        + &hc("stray-iterative");
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &regs,
        &[("testdata/sheet/a.txtar", &a)],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let groups: Vec<Vec<String>> = m
        .cross_checks
        .iter()
        .flat_map(|cl| cl.groups.iter().map(|g| g.tests.clone()))
        .collect();
    assert_eq!(
        groups,
        vec![
            strs(&["evaluate-iterative/go", "evaluate/go"]),
            strs(&["print-iterative/go", "print/go"])
        ],
        "the cross-check's groups"
    );
    let tests = &m.matrix.as_ref().expect("the model has a matrix").tests;
    for test in groups.iter().flatten() {
        assert!(
            tests.contains(test),
            "the cross-check's test {test} is no test of the matrix, whose tests are {tests:?}"
        );
    }
}

/// Go: TestViewCrossChecksByLanguage. A cross-check compares the hypercases of
/// the tests in the language of its registry. Where the registries of two
/// languages list the same cross-checks over tests of the same names, each
/// pairs its own language's hypercases: here the Go hypercases agree, and the Rust
/// ones differ. A cross-check by pattern pairs the tests of its own
/// language alone: Rust's print and print-iterative, which only Rust
/// has, make a group of Rust's twins, and none of Go's. After them come the
/// cross-checks hypercase has built in, one for each test name both
/// languages run, of the two languages' hypercases: evaluate's agree, and
/// evaluate-iterative's differ. Only Rust runs print and
/// print-iterative, so neither has one.
#[test]
fn test_view_cross_checks_by_language() {
    let reg = |tests: &[&str]| Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: tests
            .iter()
            .map(|t| runs(t, "a.Sheet", &[], Some(false)))
            .collect(),
        checks: Some(vec![
            Check {
                name: "same-values".to_owned(),
                description: "The evaluators print the same values.".to_owned(),
                cross_check: Some(CrossCheck {
                    tests: strs(&["evaluate", "evaluate-iterative"]),
                    files: strs(&["values.txt"]),
                }),
                ..Check::default()
            },
            Check {
                name: "twins".to_owned(),
                description: "Each iterative test commits its twin's files.".to_owned(),
                cross_check: Some(CrossCheck {
                    tests: strs(&["*-iterative", "*"]),
                    files: vec![],
                }),
                ..Check::default()
            },
        ]),
        ..Registry::default()
    };
    let d = declare_regs(vec![
        reg_at(LANG.go, ".", reg(&["evaluate", "evaluate-iterative"])),
        reg_at(
            LANG.rust,
            "sheets",
            reg(&[
                "evaluate",
                "evaluate-iterative",
                "print",
                "print-iterative",
            ]),
        ),
    ]);
    let hc = |l: &str, test: &str, values: &str| {
        let id = TestId::new(test, l);
        format!(
            "-- {} --\npassed\n-- {} --\n{values}\n",
            InputId::BASE.out(&id, OUTCOME_FILE),
            InputId::BASE.out(&id, "values.txt")
        )
    };
    let a = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc(LANG.go, "evaluate", "A1 1")
        + &hc(LANG.go, "evaluate-iterative", "A1 1")
        + &hc(LANG.rust, "evaluate", "A1 1")
        + &hc(LANG.rust, "evaluate-iterative", "A1 2")
        + &hc(LANG.rust, "print", "A1 1")
        + &hc(LANG.rust, "print-iterative", "A1 1");
    let mut s = load_at(VIEW_COMMAND, false, &d, &[("testdata/sheet/a.txtar", &a)]);
    let links = s.linker();
    let m = new_model(&s, &links);
    let group = |l: &str, standing: &str, detail: &[&str], tests: &[&str]| CrossCheckGroup {
        tests: tests
            .iter()
            .map(|t| TestId::new(t, l).to_string())
            .collect(),
        inputs: vec![CrossCheckInput {
            inputs: strs(&["sheet/a", "sheet/a"]),
            standing: standing.to_owned(),
            detail: strs(detail),
            product: vec![],
            unwritten: vec![],
            marked: vec![],
            by_variant: vec![],
        }],
    };
    let text = |s: &str| {
        Text(vec![Segment {
            text: s.to_owned(),
            ..Segment::default()
        }])
    };
    let same_values = |pkg: &str, g: CrossCheckGroup| view::CrossCheck {
        name: "same-values".to_owned(),
        description: text("The evaluators print the same values."),
        package: pkg.to_owned(),
        built_in: false,
        tests: strs(&["evaluate", "evaluate-iterative"]),
        files: strs(&["values.txt"]),
        groups: vec![g],
    };
    let twins = |pkg: &str, groups: Vec<CrossCheckGroup>| view::CrossCheck {
        name: "twins".to_owned(),
        description: text("Each iterative test commits its twin's files."),
        package: pkg.to_owned(),
        built_in: false,
        tests: strs(&["*-iterative", "*"]),
        files: vec![],
        groups,
    };
    let built_in = |name: &str, standing: &str, detail: &[&str]| {
        let tests = vec![
            TestId::new(name, LANG.go).to_string(),
            TestId::new(name, LANG.rust).to_string(),
        ];
        view::CrossCheck {
            name: name.to_owned(),
            built_in: true,
            tests: tests.clone(),
            groups: vec![CrossCheckGroup {
                tests,
                inputs: vec![CrossCheckInput {
                    inputs: strs(&["sheet/a", "sheet/a"]),
                    standing: standing.to_owned(),
                    detail: strs(detail),
                    product: vec![],
                    unwritten: vec![],
                    marked: vec![],
                    by_variant: vec![],
                }],
            }],
            ..view::CrossCheck::default()
        }
    };
    let want = vec![
        same_values(
            ".",
            group(LANG.go, "agrees", &[], &["evaluate", "evaluate-iterative"]),
        ),
        twins(
            ".",
            vec![group(
                LANG.go,
                "agrees",
                &[],
                &["evaluate-iterative", "evaluate"],
            )],
        ),
        same_values(
            "sheets",
            group(
                LANG.rust,
                "differs",
                &["values.txt"],
                &["evaluate", "evaluate-iterative"],
            ),
        ),
        twins(
            "sheets",
            vec![
                group(
                    LANG.rust,
                    "differs",
                    &["values.txt"],
                    &["evaluate-iterative", "evaluate"],
                ),
                group(LANG.rust, "agrees", &[], &["print-iterative", "print"]),
            ],
        ),
        built_in("evaluate", "agrees", &[]),
        built_in("evaluate-iterative", "differs", &["values.txt"]),
    ];
    assert_eq!(m.cross_checks, want, "the model's cross-checks");
}

/// Go: TestViewLangChecks. For each test name that two languages run over a
/// corpus, the model has a cross-check hypercase has built in, named for the
/// test, after the registered ones, whose one group is the two languages'
/// tests, in the order of their owners' registries, and which compares
/// their hypercases as the root-package check does. evaluate's hypercases agree on
/// a's base, and differ on its variant two in values.txt; on the variants
/// each language's looped makes of a, each test's input is its own
/// language's variant, and they differ. On b, only Go's hypercase is written, so
/// b is unpaired, with Rust's test, which has no hypercase. On c, a gap marks
/// Rust's hypercase, so c is exempt, with Rust's test, whose gap exempts it,
/// though the hypercases differ. import, a file morphism, commits products that
/// differ in sheet/A1, which the input names as a product's file, apart
/// from the hypercase's files under out/. Only Go runs print, so it has none.
/// The sheet corpus has a variant pair for each archive whose variants of
/// looped some language's update wrote: a's agree; Go's looped made a
/// variant of b, where Rust's declined b, so b's differ in their declined
/// sections and their in/ trees; and only Go's of d is written, so d's are
/// unpaired, with Rust's variant, which isn't.
#[test]
fn test_view_lang_checks() {
    let reg = |spell: &dyn Fn(&str) -> TypeName, suites: &[&str]| {
        let (sheet, csv) = (spell("Sheet"), spell("CSV"));
        let path = |corpus: &str| Path {
            corpus: corpus.to_owned(),
            ..Path::default()
        };
        Registry {
            version: registry::VERSION,
            formats: vec![
                Format {
                    dir: "csv".to_owned(),
                    description: "A CSV.".to_owned(),
                    r#type: csv.clone(),
                    ..Format::default()
                },
                Format {
                    r#type: sheet.clone(),
                    perturbations: vec![registry::Perturbation {
                        name: "looped".to_owned(),
                        description: "Puts A1 on a cycle.".to_owned(),
                        owned: true,
                        ..registry::Perturbation::default()
                    }],
                    ..sheet_format()
                },
            ],
            morphisms: vec![Morphism {
                name: "import".to_owned(),
                description: "Imports a CSV.".to_owned(),
                input: csv,
                product: sheet.clone(),
                owned: true,
                file: true,
                corpora: strs(&["csv"]),
                paths: vec![path("csv")],
                product_files: vec![registry::Output {
                    pattern: "sheet/*".to_owned(),
                    description: "A cell.".to_owned(),
                    inputs: registry::INPUTS_ALL.to_owned(),
                    ..registry::Output::default()
                }],
                ..Morphism::default()
            }],
            suites: suites
                .iter()
                .map(|name| Suite {
                    name: (*name).to_owned(),
                    description: "Runs.".to_owned(),
                    consumes: sheet.clone(),
                    corpora: strs(&["sheet"]),
                    paths: vec![path("sheet")],
                    probe: Some(false),
                    ..Suite::default()
                })
                .collect(),
            ..Registry::default()
        }
    };
    let d = declare_regs(vec![
        reg_at(
            LANG.go,
            ".",
            reg(&|t| named(&format!("a.{t}")), &["evaluate", "print"]),
        ),
        reg_at(
            LANG.rust,
            "sheets",
            reg(&|t| named(&format!("a::{t}")), &["evaluate"]),
        ),
    ]);
    let hc = |input: &InputId, l: &str, test: &str, values: &str| {
        let id = TestId::new(test, l);
        format!(
            "-- {} --\npassed\n-- {} --\n{values}\n",
            input.out(&id, OUTCOME_FILE),
            input.out(&id, "values.txt")
        )
    };
    let (base, two) = (InputId::BASE, InputId::variant("two"));
    let (looped_go, looped_rust) = (
        InputId::perturbation("looped", LANG.go),
        InputId::perturbation("looped", LANG.rust),
    );
    let (import_go, import_rust) = (
        TestId::new("import", LANG.go),
        TestId::new("import", LANG.rust),
    );
    let a = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc(&base, LANG.go, "evaluate", "A1 1")
        + &hc(&base, LANG.rust, "evaluate", "A1 1")
        + &hc(&base, LANG.go, "print", "A1 1")
        + "-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n"
        + &hc(&two, LANG.go, "evaluate", "A1 2")
        + &hc(&two, LANG.rust, "evaluate", "A1 3")
        + &format!("-- {} --\n=A1\n", looped_go.r#in("sheet/A1"))
        + &hc(&looped_go, LANG.go, "evaluate", "A1 cycle")
        + &format!("-- {} --\n=A1\n", looped_rust.r#in("sheet/A1"))
        + &hc(&looped_rust, LANG.rust, "evaluate", "A1 loop");
    let b = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc(&base, LANG.go, "evaluate", "A1 1")
        + &format!(
            "-- {} --\n=A1\n-- {} --\nA1 is no number.\n",
            looped_go.r#in("sheet/A1"),
            looped_rust.section(DECLINED)
        );
    let c =
        "A sheet.\n-- gaps --\nevaluate/rust A1 is 1. Waits on sheets#1.\n-- in/sheet/A1 --\n1\n"
            .to_owned()
            + &hc(&base, LANG.go, "evaluate", "A1 1")
            + &hc(&base, LANG.rust, "evaluate", "A1 9");
    let d_archive = format!(
        "A sheet.\n-- in/sheet/A1 --\n1\n-- {} --\n=A1\n",
        looped_go.r#in("sheet/A1")
    );
    let p = format!(
        "A CSV.\n-- in/csv/data --\na\n-- {} --\npassed\n-- {} --\na\n-- {} --\npassed\n-- {} --\nb\n",
        base.out(&import_go, OUTCOME_FILE),
        base.via(&import_go, "sheet/A1"),
        base.out(&import_rust, OUTCOME_FILE),
        base.via(&import_rust, "sheet/A1")
    );
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[
            ("testdata/sheet/a.txtar", &a),
            ("testdata/sheet/b.txtar", &b),
            ("testdata/sheet/c.txtar", &c),
            ("testdata/sheet/d.txtar", &d_archive),
            ("testdata/csv/p.txtar", &p),
        ],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let built_in = |name: &str, inputs: Vec<CrossCheckInput>| {
        let tests = vec![
            TestId::new(name, LANG.go).to_string(),
            TestId::new(name, LANG.rust).to_string(),
        ];
        view::CrossCheck {
            name: name.to_owned(),
            built_in: true,
            tests: tests.clone(),
            groups: vec![CrossCheckGroup { tests, inputs }],
            ..view::CrossCheck::default()
        }
    };
    let input =
        |inputs: &[&str], standing: &str, detail: &[&str], product: &[&str]| CrossCheckInput {
            inputs: strs(inputs),
            standing: standing.to_owned(),
            detail: strs(detail),
            product: strs(product),
            unwritten: vec![],
            marked: vec![],
            by_variant: vec![],
        };
    let want = vec![
        built_in(
            "evaluate",
            vec![
                input(&["sheet/a", "sheet/a"], "agrees", &[], &[]),
                input(
                    &["sheet/a/variant/two", "sheet/a/variant/two"],
                    "differs",
                    &["values.txt"],
                    &[],
                ),
                input(
                    &[
                        "sheet/a/perturbation/looped/go",
                        "sheet/a/perturbation/looped/rust",
                    ],
                    "differs",
                    &["values.txt"],
                    &[],
                ),
                input(&["sheet/b", "sheet/b"], "unpaired", &["evaluate/rust"], &[]),
                input(&["sheet/c", "sheet/c"], "exempt", &["evaluate/rust"], &[]),
            ],
        ),
        built_in(
            "import",
            vec![input(&["csv/p", "csv/p"], "differs", &[], &["sheet/A1"])],
        ),
    ];
    assert_eq!(m.cross_checks, want, "the model's cross-checks");
    let looped = |archive: &str| {
        strs(&[
            &format!("sheet/{archive}/perturbation/looped/go"),
            &format!("sheet/{archive}/perturbation/looped/rust"),
        ])
    };
    let pair = |archive: &str, standing: &str, detail: Vec<String>| VariantPair {
        inputs: looped(archive),
        standing: standing.to_owned(),
        detail,
        unwritten: vec![],
        marked: vec![],
    };
    let want_pairs: BTreeMap<&str, Vec<VariantPair>> = BTreeMap::from([
        ("csv", vec![]),
        (
            "sheet",
            vec![
                pair("a", "agrees", vec![]),
                pair("b", "differs", strs(&["declined", "in/sheet/A1"])),
                pair("d", "unpaired", strs(&["sheet/d/perturbation/looped/rust"])),
            ],
        ),
    ]);
    for c in &m.corpora {
        assert_eq!(
            c.variant_pairs,
            want_pairs[c.name.as_str()],
            "the corpus {}'s variant pairs",
            c.name
        );
    }
    // Each input a built-in cross-check names is a row of the model, by the
    // same name.
    let rows: BTreeSet<&str> = m
        .corpora
        .iter()
        .flat_map(|c| &c.rows)
        .map(|r| r.input.as_str())
        .collect();
    for cl in &m.cross_checks {
        for input in &cl.groups[0].inputs {
            for name in &input.inputs {
                assert!(
                    rows.contains(name.as_str()),
                    "the cross-check {}'s input {name} is no row of the model",
                    cl.name
                );
            }
        }
    }
    // Each test of the model has its language.
    for c in &m.tests {
        assert_eq!(c.lang, c.id.lang(), "the test {}'s language", c.name);
    }
}

/// Go: TestViewLangChecksUnwritten. Where a third language registers a test
/// of the name two others run, and a perturbation of the name they list, as
/// a language's directory of registries can, and its update hasn't written
/// its hypercases or its variants, the built-in cross-check still compares the
/// other two, as the root-package check does. Where their hypercases differ, as
/// on a, the input differs, with the third language's test, which has no
/// hypercase; where they agree, as on b, the input is unpaired. Where the
/// variants of looped the two others made differ, as of a, the pair
/// differs, with the third language's variant, which isn't written; where
/// they agree, as of b, the pair is unpaired.
#[test]
fn test_view_lang_checks_unwritten() {
    const ZIG: &str = "zig";
    let reg = |l: &str| {
        let sheet = named(&format!("{l}.Sheet"));
        Registry {
            version: registry::VERSION,
            formats: vec![Format {
                r#type: sheet.clone(),
                perturbations: vec![registry::Perturbation {
                    name: "looped".to_owned(),
                    description: "Puts A1 on a cycle.".to_owned(),
                    owned: true,
                    ..registry::Perturbation::default()
                }],
                ..sheet_format()
            }],
            suites: vec![Suite {
                name: "evaluate".to_owned(),
                description: "Runs.".to_owned(),
                consumes: sheet,
                corpora: strs(&["sheet"]),
                paths: vec![Path {
                    corpus: "sheet".to_owned(),
                    ..Path::default()
                }],
                probe: Some(false),
                ..Suite::default()
            }],
            ..Registry::default()
        }
    };
    let d = declare_regs(vec![
        reg_at(LANG.go, ".", reg(LANG.go)),
        reg_at(LANG.rust, "sheets", reg(LANG.rust)),
        reg_at(ZIG, "zig", reg(ZIG)),
    ]);
    let hc = |l: &str, values: &str| {
        let id = TestId::new("evaluate", l);
        format!(
            "-- {} --\npassed\n-- {} --\n{values}\n",
            InputId::BASE.out(&id, OUTCOME_FILE),
            InputId::BASE.out(&id, "values.txt")
        )
    };
    let variant = |l: &str, formula: &str| {
        format!(
            "-- {} --\n{formula}\n",
            InputId::perturbation("looped", l).r#in("sheet/A1")
        )
    };
    let a = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc(LANG.go, "A1 1")
        + &hc(LANG.rust, "A1 2")
        + &variant(LANG.go, "=A1")
        + &variant(LANG.rust, "=B1");
    let b = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + &hc(LANG.go, "A1 1")
        + &hc(LANG.rust, "A1 1")
        + &variant(LANG.go, "=A1")
        + &variant(LANG.rust, "=A1");
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[
            ("testdata/sheet/a.txtar", &a),
            ("testdata/sheet/b.txtar", &b),
        ],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let tests = strs(&["evaluate/go", "evaluate/rust", "evaluate/zig"]);
    let want = vec![view::CrossCheck {
        name: "evaluate".to_owned(),
        built_in: true,
        tests: tests.clone(),
        groups: vec![CrossCheckGroup {
            tests,
            inputs: vec![
                CrossCheckInput {
                    inputs: strs(&["sheet/a", "sheet/a", "sheet/a"]),
                    standing: "differs".to_owned(),
                    detail: strs(&["values.txt"]),
                    product: vec![],
                    unwritten: strs(&["evaluate/zig"]),
                    marked: vec![],
                    by_variant: vec![],
                },
                CrossCheckInput {
                    inputs: strs(&["sheet/b", "sheet/b", "sheet/b"]),
                    standing: "unpaired".to_owned(),
                    detail: strs(&["evaluate/zig"]),
                    product: vec![],
                    unwritten: vec![],
                    marked: vec![],
                    by_variant: vec![],
                },
            ],
        }],
        ..view::CrossCheck::default()
    }];
    assert_eq!(m.cross_checks, want, "the model's cross-checks");
    let looped = |archive: &str| -> Vec<String> {
        [LANG.go, LANG.rust, ZIG]
            .iter()
            .map(|l| format!("sheet/{archive}/perturbation/looped/{l}"))
            .collect()
    };
    let want_pairs = vec![
        VariantPair {
            inputs: looped("a"),
            standing: "differs".to_owned(),
            detail: strs(&["in/sheet/A1"]),
            unwritten: strs(&["sheet/a/perturbation/looped/zig"]),
            marked: vec![],
        },
        VariantPair {
            inputs: looped("b"),
            standing: "unpaired".to_owned(),
            detail: strs(&["sheet/b/perturbation/looped/zig"]),
            unwritten: vec![],
            marked: vec![],
        },
    ];
    assert_eq!(m.corpora.len(), 1, "the model's corpora");
    assert_eq!(
        m.corpora[0].variant_pairs, want_pairs,
        "the corpus sheet's variant pairs"
    );
}

/// Go: TestViewLangChecksMarked. Where three languages run a test of one name,
/// and list a perturbation of one name, a gap that marks one language's hypercase,
/// or its variant, leaves that side out, and the built-in cross-check compares
/// the other two, as the root-package check does. Where a gap marks Go's hypercase
/// and the other two differ, as on a, the input differs, with Go's test among
/// those a gap marks; where they agree, as on b, it agrees; and where the third
/// language has no hypercase, as on c, too few are left to compare, so the input is
/// exempt. Where a gap marks Go's variant of looped, each pair of looped's
/// variants leaves Go's out in the same way, and Go's hypercase on its variant is
/// marked by its variant's gap.
#[test]
fn test_view_lang_checks_marked() {
    const ZIG: &str = "zig";
    let reg = |l: &str| {
        let sheet = named(&format!("{l}.Sheet"));
        Registry {
            version: registry::VERSION,
            formats: vec![Format {
                r#type: sheet.clone(),
                perturbations: vec![registry::Perturbation {
                    name: "looped".to_owned(),
                    description: "Puts A1 on a cycle.".to_owned(),
                    owned: true,
                    ..registry::Perturbation::default()
                }],
                ..sheet_format()
            }],
            suites: vec![Suite {
                name: "evaluate".to_owned(),
                description: "Runs.".to_owned(),
                consumes: sheet,
                corpora: strs(&["sheet"]),
                paths: vec![Path {
                    corpus: "sheet".to_owned(),
                    ..Path::default()
                }],
                probe: Some(false),
                ..Suite::default()
            }],
            ..Registry::default()
        }
    };
    let d = declare_regs(vec![
        reg_at(LANG.go, ".", reg(LANG.go)),
        reg_at(LANG.rust, "sheets", reg(LANG.rust)),
        reg_at(ZIG, "zig", reg(ZIG)),
    ]);
    // The hypercase of l's evaluate on input that prints values, and l's
    // looped's variant, whose A1 is formula, with its hypercase.
    let hc = |input: &InputId, l: &str, values: &str| {
        let id = TestId::new("evaluate", l);
        format!(
            "-- {} --\npassed\n-- {} --\n{values}\n",
            input.out(&id, OUTCOME_FILE),
            input.out(&id, "values.txt")
        )
    };
    let variant = |l: &str, formula: &str| {
        let input = InputId::perturbation("looped", l);
        format!("-- {} --\n{formula}\n", input.r#in("sheet/A1")) + &hc(&input, l, "A1 cycle")
    };
    const GAPS: &str = "-- gaps --\nevaluate/go Go's evaluate prints A1 0. Waits on sheets#1.\nperturbation/looped/go * Go's looped makes =A2. Waits on sheets#2.\n";
    let base = InputId::BASE;
    let head = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned() + GAPS;
    let a = head.clone()
        + &hc(&base, LANG.go, "A1 0")
        + &hc(&base, LANG.rust, "A1 1")
        + &hc(&base, ZIG, "A1 2")
        + &variant(LANG.go, "=A2")
        + &variant(LANG.rust, "=A1")
        + &variant(ZIG, "=B1");
    let b = head.clone()
        + &hc(&base, LANG.go, "A1 0")
        + &hc(&base, LANG.rust, "A1 1")
        + &hc(&base, ZIG, "A1 1")
        + &variant(LANG.go, "=A2")
        + &variant(LANG.rust, "=A1")
        + &variant(ZIG, "=A1");
    let c = head
        + &hc(&base, LANG.go, "A1 0")
        + &hc(&base, LANG.rust, "A1 1")
        + &variant(LANG.go, "=A2")
        + &variant(LANG.rust, "=A1");
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[
            ("testdata/sheet/a.txtar", &a),
            ("testdata/sheet/b.txtar", &b),
            ("testdata/sheet/c.txtar", &c),
        ],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let looped = |archive: &str| -> Vec<String> {
        [LANG.go, LANG.rust, ZIG]
            .iter()
            .map(|l| format!("sheet/{archive}/perturbation/looped/{l}"))
            .collect()
    };
    let three = |input: &str| strs(&[input, input, input]);
    let tests = strs(&["evaluate/go", "evaluate/rust", "evaluate/zig"]);
    let go_test = strs(&["evaluate/go"]);
    let input = |inputs: Vec<String>,
                 standing: &str,
                 detail: Vec<String>,
                 marked: Vec<String>,
                 by_variant: Vec<String>| CrossCheckInput {
        inputs,
        standing: standing.to_owned(),
        detail,
        marked,
        by_variant,
        ..CrossCheckInput::default()
    };
    let want = vec![view::CrossCheck {
        name: "evaluate".to_owned(),
        built_in: true,
        tests: tests.clone(),
        groups: vec![CrossCheckGroup {
            tests,
            inputs: vec![
                input(
                    three("sheet/a"),
                    "differs",
                    strs(&["values.txt"]),
                    go_test.clone(),
                    vec![],
                ),
                input(
                    looped("a"),
                    "agrees",
                    vec![],
                    go_test.clone(),
                    go_test.clone(),
                ),
                input(three("sheet/b"), "agrees", vec![], go_test.clone(), vec![]),
                input(
                    looped("b"),
                    "agrees",
                    vec![],
                    go_test.clone(),
                    go_test.clone(),
                ),
                input(three("sheet/c"), "exempt", go_test.clone(), vec![], vec![]),
                input(
                    looped("c"),
                    "exempt",
                    go_test.clone(),
                    vec![],
                    go_test.clone(),
                ),
            ],
        }],
        ..view::CrossCheck::default()
    }];
    assert_eq!(m.cross_checks, want, "the model's cross-checks");
    let go_looped = |archive: &str| looped(archive)[..1].to_vec();
    let want_pairs = vec![
        VariantPair {
            inputs: looped("a"),
            standing: "differs".to_owned(),
            detail: strs(&["in/sheet/A1"]),
            unwritten: vec![],
            marked: go_looped("a"),
        },
        VariantPair {
            inputs: looped("b"),
            standing: "agrees".to_owned(),
            detail: vec![],
            unwritten: vec![],
            marked: go_looped("b"),
        },
        VariantPair {
            inputs: looped("c"),
            standing: "exempt".to_owned(),
            detail: go_looped("c"),
            unwritten: vec![],
            marked: vec![],
        },
    ];
    assert_eq!(m.corpora.len(), 1, "the model's corpora");
    assert_eq!(
        m.corpora[0].variant_pairs, want_pairs,
        "the corpus sheet's variant pairs"
    );
}

/// Go: TestViewPerturbationsByLanguage. Where the registries of two
/// languages list a perturbation of one name, alike but for its owner, the
/// model has the perturbation of each, and writes each with its language
/// and owner, so a page finds the perturbation of a variant by its name
/// and language. Each variant of the input that a
/// perturbation of the name made, the Go one here, or would make, the Rust
/// one, has its perturbation's language.
#[test]
fn test_view_perturbations_by_language() {
    let reg = |description: &str| Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            perturbations: vec![registry::Perturbation {
                name: "looped".to_owned(),
                description: description.to_owned(),
                owned: true,
                ..registry::Perturbation::default()
            }],
            ..sheet_format()
        }],
        ..Registry::default()
    };
    let d = declare_regs(vec![
        reg_at(LANG.go, ".", reg("Puts A1 on a cycle.")),
        reg_at(LANG.rust, "sheets", reg("Puts A1 on a cycle.")),
    ]);
    let looped = InputId::perturbation("looped", LANG.go);
    let archive = format!(
        "A sheet.\n-- in/sheet/A1 --\n1\n-- {} --\n=A1\n",
        looped.r#in("sheet/A1")
    );
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[("testdata/sheet/a.txtar", archive.as_str())],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    assert_eq!(m.corpora.len(), 1, "the model's corpora");
    let got = json::marshal(&m.corpora[0].perturbations).expect("the perturbations' JSON");
    let one = |lang: &str, description: &str, owner: &str| {
        format!(
            r#"{{"name":"looped","lang":"{lang}","description":[{{"text":"{description}"}}],"gives":[],"keeps":[],"probe":false,"owner":"{owner}"}}"#
        )
    };
    assert_eq!(
        String::from_utf8_lossy(&got),
        format!(
            "[{},{}]",
            one(LANG.go, "Puts A1 on a cycle.", "."),
            one(LANG.rust, "Puts A1 on a cycle.", "sheets")
        ),
        "the model writes the perturbations"
    );
    let variants: Vec<String> = m
        .matrix
        .as_ref()
        .expect("the model has a matrix")
        .rows
        .iter()
        .flat_map(|g| &g.inputs)
        .flat_map(|input| &input.variants)
        .map(|v| {
            format!(
                "{} {} {:?} {:?}, made {}",
                v.kind, v.id, v.name, v.lang, !v.missing
            )
        })
        .collect();
    assert_eq!(
        variants,
        [
            r#"base  "" "", made true"#,
            r#"perturbation perturbation/looped/go "looped" "go", made true"#,
            r#"perturbation perturbation/looped/rust "looped" "rust", made false"#,
        ],
        "the input's variants"
    );
}

/// Go: TestViewVariantGap. A gap that names a perturbation's variant, and
/// no test, marks the variant's row with its text, a known gap, as its JSON
/// writes it, and no other row; a row no gap marks writes no gap. The row
/// is there where the archive has no section of the variant, and a line
/// that names a perturbation no registry lists is a problem.
#[test]
fn test_view_variant_gap() {
    let perturbation = |name: &str, description: &str| registry::Perturbation {
        name: name.to_owned(),
        description: description.to_owned(),
        owned: true,
        ..registry::Perturbation::default()
    };
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            perturbations: vec![
                perturbation("looped", "Puts A1 on a cycle."),
                perturbation("renamed", "Renames A1."),
            ],
            ..sheet_format()
        }],
        ..Registry::default()
    };
    let d = declare_regs(vec![reg_at(LANG.go, ".", reg)]);
    let x = "A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\nperturbation/looped/go * looped declines a sheet of one formula. Waits on sheets#11.\nperturbation/renamed/go * renamed keeps A1. Waits on sheets#12.\nperturbation/spill/go * spill is no perturbation. Waits on sheets#13.\n-- perturbation/looped/go/declined --\nthe sheet has one formula\n";
    let mut s = load_at(VIEW_COMMAND, false, &d, &[("testdata/sheet/x.txtar", x)]);
    let links = s.linker();
    let m = new_model(&s, &links);
    let rows: Vec<String> = m.corpora[0]
        .rows
        .iter()
        .map(|r| {
            let data = if r.gap.is_empty() {
                "null".to_owned()
            } else {
                String::from_utf8_lossy(&json::marshal(&r.gap).expect("the gap's JSON"))
                    .into_owned()
            };
            format!("{} {data}", r.input)
        })
        .collect();
    assert_eq!(
        rows,
        [
            "sheet/x null",
            r#"sheet/x/perturbation/looped/go [{"text":"looped declines a sheet of one formula. Waits on sheets#11."}]"#,
            r#"sheet/x/perturbation/renamed/go [{"text":"renamed keeps A1. Waits on sheets#12."}]"#,
            r#"sheet/x/perturbation/spill/go [{"text":"spill is no perturbation. Waits on sheets#13."}]"#,
        ],
        "the rows' gaps"
    );
    let data = json::marshal(&m.corpora[0].rows[0]).expect("the base's row's JSON");
    assert!(
        !String::from_utf8_lossy(&data).contains(r#""gap""#),
        "the base's row writes a gap: {}",
        String::from_utf8_lossy(&data)
    );
    let problems: Vec<String> = m
        .problems
        .iter()
        .map(|p| format!("{}: {}", p.r#where, p.msg))
        .collect();
    assert_eq!(
        problems,
        [
            "testdata/sheet/x.txtar, gaps, line 3: the line names perturbation/spill/go, and no format of testdata/sheet/ in a go registry lists a perturbation named spill."
        ],
        "the problems"
    );
}

/// Go: TestViewVariantGapStates. A gap that marks a perturbation's variant is
/// judged as the run judges it. It is unrecorded where the archive has none of
/// the variant's in/, delete and declined sections (renamed), even where it
/// commits a hypercase of the variant (spare). It is closed where the other
/// language's variant, which no gap marks, is the same (looped, declined alike
/// by dropped), and a known gap where it differs (upper), where the other
/// language commits no section of its variant (lone), or where a gap marks the
/// other language's variant too, the same as it (both): another marked variant
/// settles nothing. Each gap the archive records exempts its variants' pair,
/// whose detail names the variants the gaps mark. A gap that marks a variant
/// the archive doesn't record marks nothing, as the run judges it, so the pair
/// compares the variants: renamed's is unpaired, as Go's variant isn't written,
/// and spare's differs in in/sheet/A1, which only the other language's variant
/// commits.
#[test]
fn test_view_variant_gap_states() {
    const NAMES: [&str; 7] = [
        "both", "dropped", "lone", "looped", "renamed", "spare", "upper",
    ];
    let reg = || Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            perturbations: NAMES
                .iter()
                .map(|n| registry::Perturbation {
                    name: (*n).to_owned(),
                    description: "Changes A1.".to_owned(),
                    owned: true,
                    ..registry::Perturbation::default()
                })
                .collect(),
            ..sheet_format()
        }],
        ..Registry::default()
    };
    // calc, a Go suite, commits spare's hypercase.
    let go_reg = Registry {
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: named("a.Sheet"),
            corpora: vec!["sheet".to_owned()],
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        ..reg()
    };
    let d = declare_regs(vec![
        reg_at(LANG.go, ".", go_reg),
        reg_at(LANG.rust, "sheets", reg()),
    ]);
    let mut gaps: String = NAMES
        .iter()
        .map(|n| format!("perturbation/{n}/go * {n} waits on sheets#11.\n"))
        .collect();
    gaps.push_str("perturbation/both/rust * both waits on sheets#11.\n");
    let sections: String = [
        ("perturbation/both/go/in/sheet/A1", "X\n"),
        ("perturbation/both/rust/in/sheet/A1", "X\n"),
        (
            "perturbation/dropped/go/declined",
            "the sheet has one formula\n",
        ),
        (
            "perturbation/dropped/rust/declined",
            "the sheet has one formula\n",
        ),
        ("perturbation/lone/go/in/sheet/A1", "Y\n"),
        ("perturbation/looped/go/in/sheet/A1", "=A1\n"),
        ("perturbation/looped/go/delete", "sheet/B1\n"),
        ("perturbation/looped/rust/in/sheet/A1", "=A1\n"),
        ("perturbation/looped/rust/delete", "sheet/B1\n"),
        ("perturbation/renamed/rust/in/sheet/A1", "Z\n"),
        ("perturbation/spare/go/out/calc/go/outcome", "passed\n"),
        ("perturbation/spare/rust/in/sheet/A1", "W\n"),
        ("perturbation/upper/go/in/sheet/A1", "SIX\n"),
        ("perturbation/upper/rust/in/sheet/A1", "SEVEN\n"),
    ]
    .iter()
    .map(|(name, data)| format!("-- {name} --\n{data}"))
    .collect();
    let x = format!(
        "A sheet.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n2\n-- gaps --\n{gaps}{sections}"
    );
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[("testdata/sheet/x.txtar", x.as_str())],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let rows: Vec<String> = m.corpora[0]
        .rows
        .iter()
        .filter(|r| !r.gap.is_empty())
        .map(|r| {
            format!(
                "{} closed {}, unrecorded {}",
                r.input, r.gap_closed, r.gap_unrecorded
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            "sheet/x/perturbation/both/go closed false, unrecorded false",
            "sheet/x/perturbation/both/rust closed false, unrecorded false",
            "sheet/x/perturbation/dropped/go closed true, unrecorded false",
            "sheet/x/perturbation/lone/go closed false, unrecorded false",
            "sheet/x/perturbation/looped/go closed true, unrecorded false",
            "sheet/x/perturbation/renamed/go closed false, unrecorded true",
            "sheet/x/perturbation/spare/go closed false, unrecorded true",
            "sheet/x/perturbation/upper/go closed false, unrecorded false",
        ],
        "the rows' gaps"
    );
    let pairs: Vec<String> = m.corpora[0]
        .variant_pairs
        .iter()
        .map(|p| format!("{} {}", p.standing, p.detail.join(", ")))
        .collect();
    assert_eq!(
        pairs,
        [
            "exempt sheet/x/perturbation/both/go, sheet/x/perturbation/both/rust",
            "exempt sheet/x/perturbation/dropped/go",
            "exempt sheet/x/perturbation/lone/go",
            "exempt sheet/x/perturbation/looped/go",
            "unpaired sheet/x/perturbation/renamed/go",
            "differs in/sheet/A1",
            "exempt sheet/x/perturbation/upper/go",
        ],
        "the variant pairs"
    );
    for r in &m.corpora[0].rows {
        let data = String::from_utf8_lossy(&json::marshal(r).expect("the row's JSON")).into_owned();
        assert_eq!(
            data.contains(r#""gapClosed":true"#),
            r.gap_closed,
            "{}'s JSON writes gapClosed: {data}",
            r.input
        );
        assert_eq!(
            data.contains(r#""gapUnrecorded":true"#),
            r.gap_unrecorded,
            "{}'s JSON writes gapUnrecorded: {data}",
            r.input
        );
    }
}

/// Go: TestViewTypesByLanguage. The model has one type node for each set of
/// types that names the project gives relate, here the directory sheet and
/// the morphism parse, which list each language's type as the language
/// spells it, with its full path. Every test of the set, in either
/// language, consumes or makes the node, and the corpus's type is the node
/// of its type in every language.
#[test]
fn test_view_types_by_language() {
    let reg = |sheet: TypeName, parsed: TypeName| Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: sheet.clone(),
            ..sheet_format()
        }],
        morphisms: vec![Morphism {
            name: "parse".to_owned(),
            description: "Parses.".to_owned(),
            input: sheet,
            product: parsed.clone(),
            owned: true,
            corpora: strs(&["sheet"]),
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            ..Morphism::default()
        }],
        suites: vec![Suite {
            name: "evaluate".to_owned(),
            description: "Evaluates.".to_owned(),
            consumes: parsed,
            corpora: strs(&["sheet"]),
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                morphisms: strs(&["parse"]),
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let type_name = |spelling: &str, path: &str| TypeName {
        spelling: spelling.to_owned(),
        path: path.to_owned(),
    };
    let d = declare_regs(vec![
        reg_at(
            LANG.go,
            ".",
            reg(
                type_name("m.Sheet", "example.com/m.Sheet"),
                type_name("*m.Parsed", "*example.com/m.Parsed"),
            ),
        ),
        reg_at(
            LANG.rust,
            "sheets",
            reg(
                type_name("m::Sheet", "m::Sheet"),
                type_name("Box<m::Parsed>", "alloc::boxed::Box<m::Parsed>"),
            ),
        ),
    ]);
    let mut s = load_at(
        VIEW_COMMAND,
        false,
        &d,
        &[("testdata/sheet/a.txtar", "A sheet.\n-- in/sheet/A1 --\n1\n")],
    );
    let links = s.linker();
    let m = new_model(&s, &links);
    let got = json::marshal(&m.types).expect("the types' JSON");
    const SHEET: &str = "go:example.com/m.Sheet";
    const PARSED: &str = "go:*example.com/m.Parsed";
    let want = format!(
        r#"[{{"id":"{SHEET}","types":[{{"lang":"go","spelling":"m.Sheet","path":"example.com/m.Sheet"}},{{"lang":"rust","spelling":"m::Sheet","path":"m::Sheet"}}],"corpus":"sheet","raw":false,"description":[{{"text":"A sheet."}}],"depth":0,"packages":[".","sheets"]}},"#
    ) + &format!(
        r#"{{"id":"{PARSED}","types":[{{"lang":"go","spelling":"*m.Parsed","path":"*example.com/m.Parsed"}},{{"lang":"rust","spelling":"Box\u003cm::Parsed\u003e","path":"alloc::boxed::Box\u003cm::Parsed\u003e"}}],"corpus":"","raw":false,"description":null,"depth":1,"packages":[]}}]"#
    );
    assert_eq!(String::from_utf8_lossy(&got), want, "the model's types");
    let tests: Vec<String> = m
        .tests
        .iter()
        .map(|c| {
            format!(
                "{} consumes {:?}, from {:?} to {:?}",
                c.name, c.consumes, c.from, c.to
            )
        })
        .collect();
    assert_eq!(
        tests,
        [
            format!(r#"evaluate/go consumes "{PARSED}", from "" to """#),
            format!(r#"evaluate/rust consumes "{PARSED}", from "" to """#),
            format!(r#"parse/go consumes "", from "{SHEET}" to "{PARSED}""#),
            format!(r#"parse/rust consumes "", from "{SHEET}" to "{PARSED}""#),
        ],
        "the model's tests"
    );
    assert!(
        m.corpora.len() == 1 && m.corpora[0].r#type == SHEET,
        "the model's corpora are {:?}, want sheet, of the type {SHEET}",
        m.corpora
    );
}

/// A test a package owns, as the loader records it.
fn owned(no_probe: bool) -> OwnedTest {
    OwnedTest {
        description: String::new(),
        outputs: Vec::new(),
        classifier: None,
        corpora: BTreeSet::new(),
        positions: false,
        no_probe,
    }
}

/// Go: TestSnapshotNoProbe. A test skips nothing where a registry claims it
/// with no probe, as a morphism or as a suite whose registry records none,
/// or where it is a morphism no registry owns; not where the claim has a
/// probe, or no registry declares it. Go's test makes the snapshot itself;
/// this one loads an empty one, and gives it the same tests. Go's skipped
/// outcome has no reason, which a Rust outcome can't lack; runs reads only
/// its state.
#[test]
fn test_snapshot_no_probe() {
    let mut s = load_at(COMMAND, true, &registry::Declared::default(), &[]);
    let go = |name: &str| TestId::new(name, LANG.go);
    s.tests = BTreeMap::from([(go("morphism"), owned(true)), (go("probed"), owned(false))]);
    s.used_morphisms = BTreeSet::from([go("used")]);
    for (name, want) in [
        ("morphism", true),
        ("probed", false),
        ("used", true),
        ("nobody", false),
    ] {
        assert_eq!(s.no_probe(&go(name)), want, "no_probe({name:?})");
    }
    let skipped = HypercaseAt {
        outcome: Some(Outcome::Skipped {
            reason: Detail::parse("no formulas").expect("a detail"),
        }),
        line: Vec::new(),
        files: BTreeMap::new(),
        product: BTreeMap::new(),
        inputs: None,
    };
    let key = |test: &str| HypercaseKey {
        c: InputKey::base("", ""),
        test: go(test),
    };
    assert!(
        s.runs(&key("morphism"), &skipped) && !s.runs(&key("probed"), &skipped),
        "a skipped hypercase runs in a test that skips nothing alone"
    );
}

/// Go: TestNoProbeAgrees. The loader's rule of which tests skip nothing,
/// which decides the files and inputs maps of a skipped hypercase, and the
/// model's, Test::no_probe, which decides whether the run fails it as a
/// hypercase, agree on every test, over registries that declare it as an owned
/// morphism, one another package uses too, a morphism packages only use,
/// and a suite with a probe and one with none.
#[test]
fn test_no_probe_agrees() {
    let suite = |name: &str, probe: bool| runs(name, "a.In", &[], Some(probe));
    let ty = Format {
        r#type: named("a.In"),
        ..sheet_format()
    };
    let a = Registry {
        version: registry::VERSION,
        formats: vec![ty.clone()],
        morphisms: vec![
            morphism("owned", true),
            morphism("used", false),
            morphism("ownedused", true),
            morphism("usedtwice", false),
        ],
        suites: vec![suite("probed", true), suite("unprobed", false)],
        ..Registry::default()
    };
    let b = Registry {
        version: registry::VERSION,
        formats: vec![ty],
        morphisms: vec![morphism("ownedused", false), morphism("usedtwice", false)],
        ..Registry::default()
    };
    let d = declare(vec![("a", a), ("b", b)]);
    let s = load_at(
        COMMAND,
        true,
        &d,
        &[("testdata/sheet/x.txtar", "A sheet.\n-- in/sheet/A1 --\n1\n")],
    );
    let (tests, _) = view_tests(&s, &d, &no_text);
    let want = BTreeMap::from([
        ("owned", true),
        ("used", true),
        ("ownedused", true),
        ("usedtwice", true),
        ("unprobed", true),
        ("probed", false),
    ]);
    assert_eq!(
        tests.keys().map(TestId::name).collect::<Vec<_>>(),
        want.keys().copied().collect::<Vec<_>>(),
        "the tests"
    );
    for (id, c) in &tests {
        assert_eq!(
            id.lang(),
            LANG.go,
            "{id}: the test's language, not that of the registries"
        );
        let w = want[id.name()];
        assert!(
            c.no_probe() == s.no_probe(id) && c.no_probe() == w,
            "{id}: the model's no_probe is {} and the loader's {}, want {w}",
            c.no_probe(),
            s.no_probe(id)
        );
    }
}

/// Go: TestViewClosedGap. A gap on a hypercase whose test passed marks a
/// gap that is closed, which the run fails until the gap is removed, so the hypercase
/// is closed, fails and is no known gap, and its Case is marked
/// failed; so does a hypercase that says skipped under a test with no probe,
/// which the run runs, with a gap or without, though it isn't
/// closed; a gap on a hypercase whose test failed makes it a known gap.
/// The report's matrix has the same known gaps.
#[test]
fn test_view_closed_gap() {
    let suite = |name: &str, probe: bool| runs(name, "a.Sheet", &[], Some(probe));
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: vec![
            suite("calc", true),
            suite("evaluate", true),
            suite("lint", false),
        ],
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let x = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + "-- gaps --\ncalc/go calc should fail here\nevaluate/go evaluate is wrong\nlint/go lint has no probe\n"
        + "-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n"
        + "-- out/evaluate/go/failure --\nwrong\n-- out/evaluate/go/inputs --\n-- out/evaluate/go/outcome --\nfailed\n"
        + "-- out/lint/go/outcome --\nskipped nothing to check\n";
    let mut s = load_at(VIEW_COMMAND, false, &d, &[("testdata/sheet/x.txtar", &x)]);
    let links = s.linker();
    let m = new_model(&s, &links);
    // fails, known gap, closed
    let want = BTreeMap::from([
        ("calc/go", (true, false, true)),
        ("evaluate/go", (false, true, false)),
        ("lint/go", (true, false, false)),
    ]);
    for c in &m.corpora[0].rows[0].hypercases {
        assert_eq!(
            (c.fails, c.known_gap, c.closed),
            want[c.test.as_str()],
            "{}: fails, known gap, closed",
            c.test
        );
    }
    for c in &matrices(&s, &[], &s.flaws, &links)[0].rows[0].hypercases {
        assert_eq!(
            c.known_gap,
            want[c.test.as_str()].1,
            "{}: the report's matrix has it a known gap",
            c.test
        );
    }
    let mut marks = BTreeMap::new();
    for g in view::new_matrix(&m).rows {
        for input in g.inputs {
            for h in input.cases {
                marks.insert(h.test, h.mark);
            }
        }
    }
    let want = BTreeMap::from([
        ("calc/go".to_owned(), MARK_FAILED.to_owned()),
        ("evaluate/go".to_owned(), MARK_GAP.to_owned()),
        ("lint/go".to_owned(), MARK_FAILED.to_owned()),
    ]);
    assert_eq!(marks, want, "the hypercases' marks");
}

/// The files of a revision of TestViewBaseLinks' repository: a project
/// whose root package is at the corpus root, with the link patterns and
/// the corpus checks given, each check with a findings file, and an archive
/// whose hypercase under calc failed with a gap of the text given. Go:
/// TestViewBaseLinks' rev.
fn base_links_rev(
    links: Vec<IssueLink>,
    gap: &str,
    checks: Vec<Check>,
) -> BTreeMap<String, String> {
    let reg = Registry {
        root_package: true,
        issue_links: links,
        checks: Some(checks.clone()),
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: raw_input(),
            corpora: strs(&["sheet"]),
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let harness = registry::dir_of(LANG.go, &top_dir());
    let mut files = vec![
        (
            root_registry_path(),
            String::from_utf8(at_root(reg).marshal()).expect("a registry's JSON is UTF-8"),
        ),
        (
            "testdata/sheet/x.txtar".to_owned(),
            format!("A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go {gap}\n"),
        ),
        (
            format!("{harness}/sheet/x.hypercase"),
            packed(&[
                ("out/calc/failure", "wrong\n"),
                ("out/calc/inputs", ""),
                ("out/calc/outcome", "failed\n"),
            ]),
        ),
    ];
    for c in &checks {
        files.push((
            format!(
                "{}/{}.txt",
                registry::findings_of(LANG.go, &top_dir()),
                c.name
            ),
            "x\n".to_owned(),
        ));
    }
    let files: Vec<(&str, String)> = files.iter().map(|(p, d)| (p.as_str(), d.clone())).collect();
    workspace(&files)
}

/// Go: TestViewBaseLinks. Given a base, the base's model links its text
/// with the base's issue link patterns, not the head's, so a gap that
/// changed links as each revision's patterns say; and a base's pattern that
/// isn't a regular expression is a problem among the base's, which the
/// head, without it, doesn't have. The description of a corpus check only
/// the base has is linked by the head's patterns, which hypercase#123
/// records.
#[test]
fn test_view_base_links() {
    let link = |pattern: &str, url: &str| IssueLink {
        pattern: pattern.to_owned(),
        url: url.to_owned(),
    };
    let g = gittest::Repo::new();
    g.write(&base_links_rev(
        vec![
            link(r"base#(\d+)", "https://example.com/base/$1"),
            link("(", "https://example.com/bad"),
        ],
        "calc should pass, base#4",
        vec![Check {
            name: "codes".to_owned(),
            description: "Lists the codes, as base#3 asks.".to_owned(),
            ..Check::default()
        }],
    ));
    g.commit("the base");
    g.remove(&[&registry::findings_of(LANG.go, &top_dir())]);
    g.write(&base_links_rev(
        vec![link(r"head#(\d+)", "https://example.com/head/$1")],
        "calc should pass, head#5",
        Vec::new(),
    ));
    let m = build_view(&ViewOptions {
        dir: g.dir.clone(),
        env: Some(gittest::env()),
        base: "HEAD".to_owned(),
        ..ViewOptions::default()
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let changes = m
        .changes
        .as_ref()
        .expect("the model's changes, given a base");
    let mc = changes
        .cases
        .iter()
        .filter(|h| h.test == "calc/go")
        .flat_map(|h| &h.members)
        .last()
        .unwrap_or_else(|| {
            panic!(
                "x × calc has no change, and the test needs its gap's: {:?}",
                changes.cases
            )
        });
    let segment = |text: &str, url: &str| Segment {
        text: text.to_owned(),
        url: url.to_owned(),
    };
    let want = vec![
        segment("calc should pass, ", ""),
        segment("base#4", "https://example.com/base/4"),
    ];
    assert_eq!(
        mc.from_gap, want,
        "the base's gap, want it linked by the base's pattern"
    );
    let want = vec![
        segment("calc should pass, ", ""),
        segment("head#5", "https://example.com/head/5"),
    ];
    assert_eq!(
        mc.to_gap, want,
        "the head's gap, want it linked by the head's pattern"
    );
    let bad = |ps: &[view::Problem]| {
        ps.iter().any(|p| {
            p.msg
                .contains(r#"the issue link pattern "(", which is not a regular expression"#)
        })
    };
    assert!(
        bad(&changes.problems) && !bad(&m.problems),
        "the base's problems are {:?}, and the head's {:?}; want the base's bad pattern among the base's alone",
        changes.problems,
        m.problems
    );
    // Today's: the base's check is described in plain text, where the
    // base's pattern would link base#3 (hypercase#123).
    let f = &changes.findings;
    assert!(
        f.len() == 1 && f[0].description == [segment("Lists the codes, as base#3 asks.", "")],
        "the findings changes are {f:?}, want today's one, of codes, its description in plain text"
    );
}

/// Given a base, each stage's file that changed since the base has its diff
/// from the base's file of its path in the same stage, as viewChanges gives
/// it through Model.AddSince, and a file that didn't change has none: x ×
/// calc's failure is "wrong" at the base and "worse" at the head, and its
/// notes.txt is the same at both. Not in Go's tests.
#[test]
fn test_view_since() {
    let rev = |failure: &str| {
        let suite = Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: raw_input(),
            corpora: strs(&["sheet"]),
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            probe: Some(false),
            ..Suite::default()
        };
        let x = format!("{}/sheet/x.hypercase", registry::dir_of(LANG.go, &top_dir()));
        workspace(&[
            (&root_registry_path(), root_registry(vec![suite])),
            (
                "testdata/sheet/x.txtar",
                "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned(),
            ),
            (
                &x,
                packed(&[
                    ("out/calc/failure", &format!("{failure}\n")),
                    ("out/calc/inputs", ""),
                    ("out/calc/notes.txt", "the same\n"),
                    ("out/calc/outcome", "failed\n"),
                ]),
            ),
        ])
    };
    let g = gittest::Repo::new();
    g.write(&rev("wrong"));
    g.commit("the base");
    g.write(&rev("worse"));
    let m = build_view(&ViewOptions {
        dir: g.dir.clone(),
        env: Some(gittest::env()),
        base: "HEAD".to_owned(),
        ..ViewOptions::default()
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let stage = m
        .corpora
        .iter()
        .flat_map(|c| &c.rows)
        .filter(|r| r.input == "sheet/x")
        .flat_map(|r| &r.stages)
        .find(|s| s.id == "out/calc/go")
        .unwrap_or_else(|| panic!("sheet/x has no stage out/calc/go: {:?}", m.corpora));
    let since: BTreeMap<&str, Option<&FileDiff>> = stage
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.since.as_ref()))
        .collect();
    let failure = FileDiff {
        path: "failure".to_owned(),
        product: false,
        how: "changed".to_owned(),
        diff: LineDiff {
            added: vec![[1, 1]],
            removed: vec![Removed {
                at: 1,
                from: 1,
                lines: strs(&["wrong"]),
            }],
        },
    };
    let want = BTreeMap::from([("failure", Some(&failure)), ("notes.txt", None)]);
    assert_eq!(since, want, "out/calc's files' diffs since the base");
    assert!(
        stage.gone.is_empty(),
        "out/calc's files gone since the base: {:?}, want none",
        stage.gone
    );
}

/// The model has its to-do lists, as BuildView gives it them with
/// Model.AddTodo: x × calc, which failed with no gap, is the one hypercase
/// to do, a failure, which opens at its input and calc's outputs. Not in
/// Go's tests.
#[test]
fn test_view_todo() {
    let suite = Suite {
        name: "calc".to_owned(),
        description: "Runs calc.".to_owned(),
        consumes: raw_input(),
        corpora: strs(&["sheet"]),
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        ..Suite::default()
    };
    let x = format!("{}/sheet/x.hypercase", registry::dir_of(LANG.go, &top_dir()));
    let g = gittest::Repo::new();
    g.write(&workspace(&[
        (&root_registry_path(), root_registry(vec![suite])),
        (
            "testdata/sheet/x.txtar",
            "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned(),
        ),
        (
            &x,
            packed(&[
                ("out/calc/failure", "wrong\n"),
                ("out/calc/inputs", ""),
                ("out/calc/outcome", "failed\n"),
            ]),
        ),
    ]));
    g.commit("the toy");
    let m = build_view(&ViewOptions {
        dir: g.dir.clone(),
        env: Some(gittest::env()),
        ..ViewOptions::default()
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let got = json::marshal(&m.todo).expect("the to-do lists encode");
    let want = r#"{"lists":[{"kind":"failed","n":1,"groups":[{"kind":"failed","hypercases":[{"archive":"testdata/sheet/x.txtar","name":"sheet/x","input":"sheet/x","kind":"base","test":"calc/go","address":"sheet/x#calc/go","key":"sheet/x#calc/go","l":"in","r":"out/calc/go","standing":"hypercase"}]}]}]}"#;
    assert_eq!(
        String::from_utf8_lossy(&got),
        want,
        "the model's to-do lists, as JSON"
    );
}

/// Go: TestUnreadableAdvice. A registry of a newer version than this
/// hypercase reads, in the working tree, is read by the hypercase its
/// workspace requires; at a commit, by the commit's. Go's advice runs go
/// run with GOWORK=off; the port's runs cargo, as RUN_HYPERCASE says.
#[test]
fn test_unreadable_advice() {
    for (rev, want) in [
        (
            Rev {
                name: WORKING_TREE.to_owned(),
                ..Rev::default()
            },
            format!(
                "Run the view with the hypercase its {} requires, which reads it: run the same command as {}.",
                WORKSPACE.rust, RUN_HYPERCASE.rust
            ),
        ),
        (
            Rev {
                name: "HEAD".to_owned(),
                commit: "c0ffee".to_owned(),
            },
            format!(
                "Run the view from HEAD's hypercase, which reads it: in a checkout of HEAD, run the same command as {}.",
                RUN_HYPERCASE.rust
            ),
        ),
    ] {
        let newer = jenny::Error::from(VersionError {
            version: registry::VERSION + 1,
        });
        let err = unreadable(
            VIEW_COMMAND,
            "step11/testdata/hypercase/go/..json",
            &rev,
            &Refusal::Parse(newer),
        );
        let msg = err.to_string();
        let advice = msg.split_once('\n').map_or("", |(_, advice)| advice);
        assert_eq!(advice, want, "at {}: the advice", rev.name);
    }
}

/// The files of a workspace whose root is the top of the repository, its
/// root package one with tests, as the update writes a registry only in
/// one. Go writes a go.mod, and m_test.go; a Cargo.toml with a workspace
/// table marks the root here, and a file in its tests directory gives the
/// root package tests.
fn workspace(files: &[(&str, String)]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::from([
        (MANIFEST.rust.to_owned(), "[workspace]\n".to_owned()),
        ("tests/m.rs".to_owned(), String::new()),
    ]);
    for (p, data) in files {
        out.insert(p.to_string(), data.clone());
    }
    out
}

/// The path of the registry of a Go package at the top of the repository.
/// Go: rootRegistry.
fn root_registry_path() -> String {
    registry::path_of(LANG.go, &top_dir())
}

/// The registry of a project whose root package is at the corpus root, with
/// the suites given.
fn root_registry(suites: Vec<Suite>) -> String {
    let reg = Registry {
        root_package: true,
        suites,
        ..Registry::default()
    };
    String::from_utf8(at_root(reg).marshal()).expect("a registry's JSON is UTF-8")
}

/// `reg` with the corpus root and the test file patterns the registry of a
/// package at the top of the repository records, whose corpus root is the
/// top, which [`workspace`]'s test file matches. Go: atRoot.
fn at_root(mut reg: Registry) -> Registry {
    reg.corpus_root = top_dir();
    reg.test_files = TEST_FILES.rust.iter().map(|p| p.to_string()).collect();
    reg.update = Update {
        dir: top_dir(),
        command: "M_UPDATE_GOLDEN=1 cargo test --workspace".to_owned(),
    };
    reg
}

/// Go: TestViewWorkTreeLinks. Without a revision, the view reads the
/// working tree as it reads a commit's tree, following no symbolic link, so
/// a clean checkout's links read as its commit's do (hypercase#123): a
/// registry that is a link fails the view with the same error, and a corpus
/// whose directory is a link has no archive.
#[test]
fn test_view_work_tree_links() {
    let reg = root_registry(vec![Suite {
        name: "calc".to_owned(),
        description: "Runs calc.".to_owned(),
        consumes: raw_input(),
        corpora: strs(&["sheet"]),
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        ..Suite::default()
    }]);
    let x = "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n";
    let root_reg = root_registry_path();
    // Each case's files, then its link and the link's target.
    let cases = [
        (
            "registry",
            workspace(&[
                ("shared/..json", reg.clone()),
                ("testdata/sheet/x.txtar", x.to_owned()),
            ]),
            [root_reg.as_str(), "../../../shared/..json"],
        ),
        (
            "corpus",
            workspace(&[(&root_reg, reg.clone()), ("shared/x.txtar", x.to_owned())]),
            ["testdata/sheet", "../shared"],
        ),
    ];
    for (name, files, link) in cases {
        let g = gittest::Repo::new();
        g.write(&files);
        let at = jenny::fs::join(&[g.dir.as_str(), link[0]]);
        std::fs::create_dir_all(jenny::fs::dir(&at)).expect("the link's directory");
        if let Err(err) = osfs::symlink(link[1], &at) {
            eprintln!("skipped: no symbolic links here: {err}");
            return;
        }
        g.commit("a link");
        // read gives the model's JSON, less its revision, or the error, less
        // the revision's name.
        let read = |rev: &str, rev_name: &str| {
            let opts = ViewOptions {
                dir: g.dir.clone(),
                env: Some(gittest::env()),
                rev: rev.to_owned(),
                ..ViewOptions::default()
            };
            match build_view(&opts) {
                Err(err) => err.to_string().replace(rev_name, "<rev>"),
                Ok(mut m) => {
                    m.rev = view::Rev::default();
                    String::from_utf8(json::marshal(&m).expect("a model encodes"))
                        .expect("JSON is UTF-8")
                }
            }
        };
        let (work, head) = (read("", WORKING_TREE), read("HEAD", "HEAD"));
        assert_eq!(work, head, "{name}: the working tree reads, and HEAD");
    }
}

/// An archive whose name isn't UTF-8 fails the view of the working tree as
/// it fails the view of a commit that has it: the listing of its corpus's
/// directory refuses the name at either, as it breaks the naming rule, and
/// names the entry by the name's lossy form. A file system that refuses
/// such a name, as macOS's does, can't have one, so the test skips there.
#[test]
fn test_view_work_tree_name_not_utf8() {
    use std::os::unix::ffi::OsStrExt;

    let reg = root_registry(vec![Suite {
        name: "calc".to_owned(),
        description: "Runs calc.".to_owned(),
        consumes: raw_input(),
        corpora: strs(&["sheet"]),
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        ..Suite::default()
    }]);
    let x = "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n";
    let g = gittest::Repo::new();
    g.write(&workspace(&[
        (&root_registry_path(), reg),
        ("testdata/sheet/x.txtar", x.to_owned()),
    ]));
    let p = [g.dir.as_bytes(), b"/testdata/sheet/\xff.txtar"].concat();
    if let Err(err) = std::fs::write(std::ffi::OsStr::from_bytes(&p), x) {
        eprintln!("skipped: the file system here refuses a name that isn't UTF-8: {err}");
        return;
    }
    g.commit("an archive whose name isn't UTF-8");
    // read gives the view's error, less the revision's name.
    let read = |rev: &str, rev_name: &str| {
        let opts = ViewOptions {
            dir: g.dir.clone(),
            env: Some(gittest::env()),
            rev: rev.to_owned(),
            ..ViewOptions::default()
        };
        match build_view(&opts) {
            Err(err) => err.to_string().replace(rev_name, "<rev>"),
            Ok(_) => panic!("the view at {rev_name}: got no error"),
        }
    };
    let want = "testdata/sheet/\u{fffd}.txtar at <rev> is no archive a run reads: the archive's name, \"\\xff\", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so no test runs on it, and no update writes its files.\nRename the archive.";
    assert_eq!(read("HEAD", "HEAD"), want, "the view of HEAD");
    assert_eq!(read("", WORKING_TREE), want, "the view of the working tree");
}

/// Gives a directory back its permissions when it is dropped, so that the
/// repository it is in can be removed. Go: the test's t.Cleanup.
struct Unlock(String);

impl Drop for Unlock {
    fn drop(&mut self) {
        let _ = osfs::chmod(&self.0, FileMode(0o755));
    }
}

/// Go: TestViewUnreadableDir. The view of the working tree reads one
/// directory of registries, the repository's testdata/hypercase/, and
/// walks no tree, so an untracked directory it can't read, which a commit's
/// tree doesn't have, fails it no more than it fails the view of the
/// commit.
#[test]
fn test_view_unreadable_dir() {
    let g = gittest::Repo::new();
    g.write(&workspace(&[(
        &root_registry_path(),
        root_registry(vec![]),
    )]));
    g.commit("a workspace");
    let locked = jenny::fs::join(&[g.dir.as_str(), "scratch"]);
    osfs::mkdir(&locked, FileMode(0)).unwrap_or_else(|err| panic!("{err}"));
    let _unlock = Unlock(locked.clone());
    if osfs::read_dir(&locked).is_ok() {
        eprintln!(
            "skipped: a directory with no permissions reads here, as it does for root, so no walk fails on it"
        );
        return;
    }
    let opts = |rev: &str| ViewOptions {
        dir: g.dir.clone(),
        env: Some(gittest::env()),
        rev: rev.to_owned(),
        ..ViewOptions::default()
    };
    if let Err(err) = build_view(&opts("HEAD")) {
        panic!("the view of HEAD: {err}");
    }
    if let Err(err) = build_view(&opts("")) {
        panic!("the view of the working tree: {err}");
    }
}

/// Each entry of a registry's harness directory that belongs to no archive
/// the loader reads is a problem, by its path from the top of the
/// repository: a file at the directory's top, a file in a corpus's
/// directory that is no archive's packed file, by its name, a directory in
/// a corpus's directory, a corpus's directory that no registry declares,
/// and a packed file whose archive the corpus lacks. The registry and the
/// packed file of an archive read are none. Not in Go's tests.
#[test]
fn test_view_harness_dirs() {
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: vec![runs("calc", "a.Sheet", &[], Some(false))],
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let harness = registry::dir_of(LANG.go, &top_dir());
    let at = |p: &str| format!("{harness}/{p}");
    let files = [
        (
            "testdata/sheet/x.txtar".to_owned(),
            "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n",
        ),
        (at("registry.json"), "{}\n"),
        (at("stray.txt"), "s\n"),
        (at("sheet/Notes.txt"), "n\n"),
        (at("sheet/Bad_Name.hypercase"), "b\n"),
        (at("sheet/z/out/calc/outcome"), "passed\n"),
        (at("sheet/y.hypercase"), "== out/calc/outcome 7 ==\npassed\n\n"),
        (at("tables/x.hypercase"), "== out/calc/outcome 7 ==\npassed\n\n"),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(p, d)| (p.as_str(), *d)).collect();
    let s = load_at(VIEW_COMMAND, false, &d, &files);
    let fix = "Delete it, or run hypercase strip, which removes it.";
    let no_place =
        format!("a harness directory has no place for it, so the view leaves it out. {fix}");
    let got: Vec<(&str, &str)> = s
        .problems
        .iter()
        .map(|p| (p.r#where.as_str(), p.msg.as_str()))
        .collect();
    let want = [
        (at("sheet/Bad_Name.hypercase"), no_place.clone()),
        (at("sheet/Notes.txt"), no_place.clone()),
        (
            at("sheet/y.hypercase"),
            format!(
                "testdata/sheet/y.txtar is no archive the view reads, so it reads no member here. {fix}"
            ),
        ),
        (at("sheet/z"), no_place.clone()),
        (at("stray.txt"), no_place.clone()),
        (
            at("tables/"),
            format!(
                "no registry declares a corpus of testdata/tables/, so the view reads no archive's files here. {fix}"
            ),
        ),
    ];
    let want: Vec<(&str, &str)> = want.iter().map(|(p, m)| (p.as_str(), m.as_str())).collect();
    assert_eq!(got, want, "the problems of the harness directory");
}

/// The model has each archive the loader read, merged with its harness
/// files, with its sections in their order, and the rows of its inputs name
/// it by its path. A section that isn't UTF-8 is base64. A section the
/// loader leaves out, with a problem that says why, is dropped: one it
/// can't place, a file of a hypercase with no outcome file, and the inputs file
/// of a hypercase that didn't run, which is among the hypercase's files. A harness
/// file no update writes, a product of a morphism that no registry
/// declares as a file morphism or a file of a test no package owns, is no
/// section of the archive, and has a problem too. Go's view tests leave
/// these to its CLI's tests.
#[test]
fn test_view_archives() {
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        suites: vec![
            runs("calc", "a.Sheet", &[], Some(false)),
            runs("lint", "a.Sheet", &[], Some(false)),
        ],
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let files = BTreeMap::from([(
        "testdata/sheet/x.txtar".to_owned(),
        [
            &b"A sheet.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n\xff\n-- stray --\nx\n"[..],
            b"-- via/calc/go/sheet/out.txt --\nr\n-- out/ghost/go/values.txt --\nv\n",
            b"-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nstopped parse\n-- out/calc/go/values.txt --\nA1 1\n",
            b"-- out/lint/go/values.txt --\nl\n",
        ]
        .concat(),
    )]);
    let rev = Rev {
        name: "a".to_owned(),
        ..Rev::default()
    };
    let mut s = load_harnessed(
        VIEW_COMMAND,
        false,
        &rev,
        files,
        &Located::at_workspace_root(),
        d,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let links = s.linker();
    let m = new_model(&s, &links);
    let section = |name: &str, data: &str, base64: bool, dropped: bool| view::Section {
        name: name.to_owned(),
        data: data.to_owned(),
        base64,
        dropped,
    };
    let want = vec![view::Archive {
        path: "testdata/sheet/x.txtar".to_owned(),
        corpus: "sheet".to_owned(),
        name: "x".to_owned(),
        sections: vec![
            section("in/sheet/A1", "1\n", false, false),
            section("in/sheet/B1", "/wo=", true, false),
            section("stray", "x\n", false, true),
            section("out/calc/go/inputs", "", false, true),
            section("out/calc/go/outcome", "stopped parse\n", false, false),
            section("out/calc/go/values.txt", "A1 1\n", false, false),
            section("out/lint/go/values.txt", "l\n", false, true),
        ],
    }];
    assert_eq!(m.archives, want, "the model's archives");
    let problem = |r#where: &str, msg: &str| view::Problem {
        r#where: r#where.to_owned(),
        msg: msg.to_owned(),
        ..view::Problem::default()
    };
    let unwritten = "no update writes the member, by what the registries say, so the view leaves it out. Delete it, or run hypercase strip, which removes it.";
    let harness = registry::dir_of(LANG.go, &top_dir());
    assert_eq!(
        m.problems,
        [
            problem(
                &format!("{harness}/sheet/x.hypercase/out/ghost/values.txt"),
                unwritten
            ),
            problem(
                &format!("{harness}/sheet/x.hypercase/via/calc/sheet/out.txt"),
                unwritten
            ),
            problem(
                "testdata/sheet/x.txtar, stray",
                "the view can't place the section in an input or a hypercase, and leaves it out."
            ),
            problem(
                "testdata/sheet/x.txtar, out/lint/",
                "the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the view shows no hypercase here."
            ),
            problem(
                "testdata/sheet/x.txtar, out/calc/inputs",
                "the hypercase is stopped, and a hypercase that didn't run has no inputs file, so the view shows no ranges from it."
            ),
        ],
        "the model's problems"
    );
    let row = &m.corpora[0].rows[0];
    assert_eq!(row.archive, "testdata/sheet/x.txtar", "the row's archive");
    assert_eq!(
        row.hypercases[0].files,
        ["inputs", "values.txt"],
        "the files of the hypercase that didn't run"
    );
}

/// The model of a registry whose format, a::Sheet, a morphism, parse,
/// takes to raw::Sheet, a type of a crate or module named raw, which a
/// suite, calc, consumes over `corpora`.
fn raw_path_model(corpora: &[&str]) -> view::Model {
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a::Sheet"),
            ..sheet_format()
        }],
        morphisms: vec![Morphism {
            name: "parse".to_owned(),
            description: "Parses.".to_owned(),
            input: named("a::Sheet"),
            product: named("raw::Sheet"),
            owned: true,
            corpora: strs(&["sheet"]),
            paths: vec![Path {
                corpus: "sheet".to_owned(),
                ..Path::default()
            }],
            ..Morphism::default()
        }],
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Calculates.".to_owned(),
            consumes: named("raw::Sheet"),
            corpora: strs(corpora),
            paths: corpora
                .iter()
                .map(|c| Path {
                    corpus: c.to_string(),
                    morphisms: strs(&["parse"]),
                })
                .collect(),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let d = declare(vec![(".", reg)]);
    let mut s = load_at(VIEW_COMMAND, false, &d, &[]);
    let links = s.linker();
    new_model(&s, &links)
}

/// The model's type nodes: each one's ID, its type in each language, its
/// corpus, and whether it is a raw input view.
fn type_nodes(m: &view::Model) -> Vec<(&str, String, &str, bool)> {
    m.types
        .iter()
        .map(|t| {
            let types: Vec<String> = t
                .types
                .iter()
                .map(|lt| format!("{} {} ({})", lt.lang, lt.spelling, lt.path))
                .collect();
            (t.id.as_str(), types.join(", "), t.corpus.as_str(), t.raw)
        })
        .collect()
}

/// A suite over a corpus that consumes a type whose path starts `raw::`
/// consumes that type, not the corpus's raw input view: its type node is
/// the type, which comes after the format the morphism goes from.
#[test]
fn test_view_raw_path_type() {
    let m = raw_path_model(&["sheet"]);
    assert_eq!(
        type_nodes(&m),
        [
            (
                "go:a::Sheet",
                "go a::Sheet (a::Sheet)".to_owned(),
                "sheet",
                false
            ),
            (
                "go:raw::Sheet",
                "go raw::Sheet (raw::Sheet)".to_owned(),
                "",
                false
            ),
        ],
        "the model's type nodes"
    );
    let calc = m
        .tests
        .iter()
        .find(|c| c.name == "calc/go")
        .expect("calc/go");
    assert_eq!(calc.consumes, "go:raw::Sheet", "the type calc consumes");
    assert_eq!(
        m.matrix.expect("a matrix").order,
        ["go:a::Sheet", "go:raw::Sheet"],
        "morphism order"
    );
}

/// A suite over no corpus that consumes a type whose path starts `raw::`
/// consumes that type too.
#[test]
fn test_view_raw_path_type_no_corpus() {
    let m = raw_path_model(&[]);
    assert_eq!(
        type_nodes(&m),
        [
            (
                "go:a::Sheet",
                "go a::Sheet (a::Sheet)".to_owned(),
                "sheet",
                false
            ),
            (
                "go:raw::Sheet",
                "go raw::Sheet (raw::Sheet)".to_owned(),
                "",
                false
            ),
        ],
        "the model's type nodes"
    );
}

/// Go: TestMisplacedSharedGapsOrder. A `variant/*` line that marks the
/// hypercases of many hand-written variants, each where the input stopped,
/// gives a problem of each hypercase at the one line, and the problems come by
/// the hypercase's address, whatever order the archive has the variants in.
#[test]
fn test_misplaced_shared_gaps_order() {
    let reg = sheet_registry(vec![format_suite("print")]);
    let mut x = "A sheet.\n-- in/sheet/A1 --\n1\n".to_owned()
        + "-- gaps --\nprint/go print should take a sheet of one cell\nvariant/* print/go print should take a sheet of one cell\n"
        + "-- out/print/go/failure --\nwrong\n-- out/print/go/inputs --\n-- out/print/go/outcome --\nfailed\n";
    let mut want = Vec::new();
    for i in (1..=20).rev() {
        let v = format!("v{i:02}");
        x += &format!(
            "-- variant/{v}/about --\nA1 is another number.\n-- variant/{v}/in/sheet/A1 --\n2\n-- variant/{v}/out/print/go/failure --\nwrong\n-- variant/{v}/out/print/go/outcome --\nstopped parse\n"
        );
        want.push(format!("sheet/x/variant/{v}#print/go"));
    }
    want.sort();
    let s = load_x(reg, &x);
    let mut got = Vec::new();
    for p in misplaced_gaps(&s) {
        assert_eq!(
            p.r#where, "testdata/sheet/x.txtar, gaps, line 2",
            "a problem not at the variant/* line: {p:?}"
        );
        got.push(p.hypercase);
    }
    assert_eq!(
        got, want,
        "the problems are of the wrong hypercases, or out of order"
    );
}

/// Go: TestMisplacedGapsLineOrder. The problems of an archive's misplaced
/// gaps come in the text order of where each gap is, so line 10 comes
/// before line 2. That is wrong: they should come by line number, which
/// waits on hypercase#181. The test records today's order.
#[test]
fn test_misplaced_gaps_line_order() {
    let mut suites = Vec::new();
    let mut gaps = String::new();
    let mut outs = String::new();
    for i in 1..=10 {
        let name = format!("print{i}");
        suites.push(format_suite(&name));
        let id = TestId::new(&name, LANG.go);
        gaps += &format!("{id} {name} should run where parse fails\n");
        outs += &format!(
            "-- {} --\nstopped parse\n",
            InputId::BASE.out(&id, OUTCOME_FILE)
        );
    }
    let reg = sheet_registry(suites);
    let x = format!("A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\n{gaps}{outs}");
    let s = load_x(reg, &x);
    let got: Vec<String> = misplaced_gaps(&s).into_iter().map(|p| p.r#where).collect();
    let want: Vec<String> = [1, 10, 2, 3, 4, 5, 6, 7, 8, 9]
        .iter()
        .map(|n| format!("testdata/sheet/x.txtar, gaps, line {n}"))
        .collect();
    assert_eq!(got, want, "the problems are out of today's order");
}

/// A file that isn't a directory where a corpus's directory would be, in a
/// harness directory of the working tree the view reads, gives the archive
/// no members, and the view lists it as a file a harness directory has no
/// place for, though [`subtree::read`] refuses it. Go: TestLoadCorpusFile.
#[test]
fn test_load_corpus_file() {
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            ..sheet_format()
        }],
        ..Registry::default()
    };
    let d = declare_regs(vec![reg_at(LANG.go, ".", reg)]);
    let file = format!("{}/sheet", registry::dir_of(LANG.go, &top_dir()));
    let top = crate::internal::testutil::TempDir::new();
    crate::internal::testutil::write(
        &top.join("testdata/sheet/x.txtar"),
        b"A sheet.\n-- in/sheet/A1 --\n1\n",
    );
    crate::internal::testutil::write(&top.join(&file), b"passed\n");
    let rev = Rev {
        name: "a".to_owned(),
        ..Rev::default()
    };
    let s = super::super::load::load(
        VIEW_COMMAND,
        false,
        &rev,
        &crate::internal::gitfs::work_tree(top.path()),
        &Located::at_workspace_root(),
        d,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let problems: Vec<String> = s
        .problems
        .iter()
        .map(|p| format!("{}: {}", p.r#where, p.msg))
        .collect();
    assert_eq!(
        problems,
        [format!(
            "{file}: a harness directory has no place for it, so the view leaves it out. Delete it, or run hypercase strip, which removes it."
        )],
        "the problems"
    );
}

/// A perturbation's declined member whose bytes aren't UTF-8, in the
/// packed file of the package that owns the perturbation, is a member the
/// view leaves out, and it says why: a declined member says in text why the
/// perturbation declines the base. Go: TestLoadDeclinedNotUTF8.
#[test]
fn test_load_declined_not_utf8() {
    let reg = Registry {
        version: registry::VERSION,
        formats: vec![Format {
            r#type: named("a.Sheet"),
            perturbations: vec![registry::Perturbation {
                name: "looped".to_owned(),
                description: "Makes A1 refer to itself.".to_owned(),
                owned: true,
                ..registry::Perturbation::default()
            }],
            ..sheet_format()
        }],
        ..Registry::default()
    };
    let d = declare_regs(vec![reg_at(LANG.go, ".", reg)]);
    let file = format!(
        "{}/{}",
        registry::dir_of(LANG.go, &top_dir()),
        subtree::packed_file("sheet", "x")
    );
    let members = BTreeMap::from([(
        "perturbation/looped/declined".to_owned(),
        b"\xff\n".to_vec(),
    )]);
    let packed = subtree::pack(&members).unwrap_or_else(|err| panic!("{err}"));
    let top = crate::internal::testutil::TempDir::new();
    crate::internal::testutil::write(
        &top.join("testdata/sheet/x.txtar"),
        b"A sheet.\n-- in/sheet/A1 --\n1\n",
    );
    crate::internal::testutil::write(&top.join(&file), &packed);
    let rev = Rev {
        name: "a".to_owned(),
        ..Rev::default()
    };
    let s = super::super::load::load(
        VIEW_COMMAND,
        false,
        &rev,
        &crate::internal::gitfs::work_tree(top.path()),
        &Located::at_workspace_root(),
        d,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let problems: Vec<String> = s
        .problems
        .iter()
        .map(|p| format!("{}: {}", p.r#where, p.msg))
        .collect();
    assert_eq!(
        problems,
        [format!(
            "{file}/perturbation/looped/declined: its bytes aren't UTF-8, and a perturbation's declined member says, in text, why the perturbation declines the base, so the view leaves it out. Delete it, or run hypercase strip, which removes it."
        )],
        "the problems"
    );
}
