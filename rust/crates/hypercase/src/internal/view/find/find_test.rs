// Ported from github.com/sdboyer/hypercase/internal/view/find_test.go (1b132d7c).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::super::case::case_test::{address, go_hypercase, go_id, go_names, strs};
use super::super::{
    BASE, Corpus, HAND_VARIANT, Hypercase, Model, PERTURBATION_VARIANT, Perturbation, Problem, Row,
    Segment, Stated, Text,
};
use super::{Found, FoundGap, FoundHypercase, FoundInput, Query, alone, equal_fold, folded};
use crate::toolchain::LANG;

/// The link of the issue sheets#`n`.
fn link(n: &str) -> Segment {
    Segment {
        text: format!("sheets#{n}"),
        url: format!("https://example.com/sheets/issues/{n}"),
    }
}

/// A segment of plain text.
fn plain(s: &str) -> Segment {
    Segment {
        text: s.to_owned(),
        url: String::new(),
    }
}

/// A flaw an input states, and how.
fn stated(name: &str, how: &str) -> Stated {
    Stated {
        name: name.to_owned(),
        how: how.to_owned(),
    }
}

/// A hypercase of the input's, of a test of the Go registries' name, that
/// exists, with its outcome and the codes it records, and its address.
fn hypercase(input: &str, test: &str, outcome: &str, codes: &[&str]) -> Hypercase {
    let state = outcome.split(';').next().unwrap_or("");
    let state = state.split(' ').next().unwrap_or("");
    let mut c = go_hypercase(Hypercase {
        test: test.to_owned(),
        present: true,
        outcome: outcome.to_owned(),
        state: state.to_owned(),
        codes: strs(codes),
        ..Hypercase::default()
    });
    c.address = format!("{input}#{}", c.test);
    c
}

/// The hypercase, a known gap the text marks.
fn known(mut c: Hypercase, t: &Text) -> Hypercase {
    c.known_gap = true;
    c.gap = t.clone();
    c
}

/// A row of the input, in the archive its corpus and name give, of a kind,
/// with a description of plain text, or none, its flaws and its hypercases.
fn row(input: &str, kind: &str, desc: &str, flaws: Vec<Stated>, hypercases: Vec<Hypercase>) -> Row {
    let archive = input.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
    let mut r = Row {
        input: input.to_owned(),
        id: address(input),
        archive: format!("testdata/{archive}.txtar"),
        kind: kind.to_owned(),
        flaws,
        hypercases,
        ..Row::default()
    };
    if !desc.is_empty() {
        r.description = Text(vec![plain(desc)]);
    }
    r
}

/// A model of a sheets project for find: one corpus, sheet, whose tests
/// are parse and calc, and whose type has one perturbation, looped.
/// negative's two hypercases are known gaps whose text links sheets#3 twice,
/// and its hand-written variant doubled's parse is one too, marked by the
/// base's variant/* line. twice's variant cycle states circular, and its
/// description links sheets#7; looped's variant of twice states it as
/// given, and spill's variant of twice is of a perturbation no registry
/// lists. stray's parse records S101, and its calc no code. closed has a
/// gap on a hypercase whose test passed, a closed gap, stopped one on a hypercase
/// where the input stopped, a misplaced gap, and wide one on a hypercase that
/// doesn't exist; each of those three links sheets#3. blank's calc says
/// skipped under a test with no probe, which the run fails, and its gap
/// names #12 in plain text, as a project with no issue link patterns
/// writes it. The loader found one problem. Go: findModel.
fn find_model() -> Model {
    let gap = Text(vec![
        plain("A negative number is valid. Waits on "),
        link("3"),
        plain(", as "),
        link("3"),
        plain(" says."),
    ]);
    let mut cycle = row(
        "sheet/twice/variant/cycle",
        HAND_VARIANT,
        "",
        vec![stated("circular", "")],
        vec![
            hypercase("sheet/twice/variant/cycle", "parse", "passed", &[]),
            hypercase(
                "sheet/twice/variant/cycle",
                "calc",
                "passed; codes S201; reads circular",
                &["S201"],
            ),
        ],
    );
    cycle.description = Text(vec![
        plain("B1 refers back to A1, so the sheet has a cycle; see "),
        link("7"),
        plain("."),
    ]);
    let mut closed = hypercase("sheet/closed", "calc", "passed", &[]);
    closed.gap = Text(vec![plain("calc fails on closed. Waits on "), link("3")]);
    (closed.closed, closed.fails) = (true, true);
    let mut stopped = hypercase("sheet/stopped", "calc", "stopped parse", &[]);
    stopped.gap = Text(vec![plain("calc fails on stopped. Waits on "), link("3")]);
    stopped.misplaced = true;
    let mut absent = go_hypercase(Hypercase {
        test: "calc".to_owned(),
        gap: Text(vec![plain("calc fails on wide. Waits on "), link("3")]),
        ..Hypercase::default()
    });
    absent.address = "sheet/wide#calc/go".to_owned();
    let mut doubled = known(
        hypercase(
            "sheet/negative/variant/doubled",
            "parse",
            "failed; codes S101",
            &["S101"],
        ),
        &gap,
    );
    doubled.shared = true;
    let mut blank = hypercase("sheet/blank", "calc", "skipped no formulas", &[]);
    blank.gap = Text(vec![plain("calc runs on every sheet. Waits on #12.")]);
    blank.fails = true;
    Model {
        root: "sheets".to_owned(),
        problems: vec![Problem {
            r#where: "testdata/sheet/twice.txtar, gaps, line 1".to_owned(),
            msg: "a problem the loader found.".to_owned(),
            ..Problem::default()
        }],
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: vec![go_id("parse").to_string(), go_id("calc").to_string()],
            perturbations: vec![Perturbation {
                name: "looped".to_owned(),
                lang: LANG.go.to_owned(),
                description: Text(vec![plain(
                    "A1 replaced by a reference to itself, so the sheet has a cycle.",
                )]),
                gives: strs(&["circular"]),
                ..Perturbation::default()
            }],
            rows: vec![
                row(
                    "sheet/blank",
                    BASE,
                    "A sheet with nothing in it.",
                    vec![],
                    vec![blank],
                ),
                row("sheet/closed", BASE, "A closed gap.", vec![], vec![closed]),
                row(
                    "sheet/negative",
                    BASE,
                    "A1 is a negative number.",
                    vec![],
                    vec![
                        known(
                            hypercase("sheet/negative", "parse", "failed; codes S101", &["S101"]),
                            &gap,
                        ),
                        known(
                            hypercase("sheet/negative", "calc", "failed; codes S101", &["S101"]),
                            &gap,
                        ),
                    ],
                ),
                row(
                    "sheet/negative/variant/doubled",
                    HAND_VARIANT,
                    "B1 is twice A1.",
                    vec![],
                    vec![
                        doubled,
                        hypercase("sheet/negative/variant/doubled", "calc", "passed", &[]),
                    ],
                ),
                row(
                    "sheet/stopped",
                    BASE,
                    "A misplaced gap.",
                    vec![],
                    vec![stopped],
                ),
                row(
                    "sheet/stray",
                    BASE,
                    "D1 has a word.",
                    vec![stated("malformed", "")],
                    vec![
                        hypercase(
                            "sheet/stray",
                            "parse",
                            "passed; codes S101; reads malformed",
                            &["S101"],
                        ),
                        hypercase("sheet/stray", "calc", "passed", &[]),
                    ],
                ),
                row(
                    "sheet/twice",
                    BASE,
                    "A1 is twice B1.\nIts\tformula   is =B1*2.",
                    vec![],
                    vec![
                        hypercase("sheet/twice", "parse", "passed", &[]),
                        hypercase("sheet/twice", "calc", "passed", &[]),
                    ],
                ),
                cycle,
                row(
                    "sheet/twice/perturbation/looped/go",
                    PERTURBATION_VARIANT,
                    "",
                    vec![stated("circular", "given")],
                    vec![hypercase(
                        "sheet/twice/perturbation/looped/go",
                        "calc",
                        "passed; codes S201; reads circular",
                        &["S201"],
                    )],
                ),
                row(
                    "sheet/twice/perturbation/spill/go",
                    PERTURBATION_VARIANT,
                    "",
                    vec![],
                    vec![hypercase(
                        "sheet/twice/perturbation/spill/go",
                        "calc",
                        "passed",
                        &[],
                    )],
                ),
                row(
                    "sheet/wide",
                    BASE,
                    "A gap on no hypercase.",
                    vec![],
                    vec![absent],
                ),
            ],
            ..Corpus::default()
        }],
        ..Model::default()
    }
}

/// What find found, as lines a test compares: each gap's address, then
/// each input's name, with the tests of the hypercases it lists after it. Go:
/// foundOutline.
fn outline(f: &Found) -> Vec<String> {
    let mut out = Vec::new();
    for g in &f.gaps {
        out.push(format!("gap {}", g.address));
    }
    for i in &f.inputs {
        let mut line = format!("input {}", i.input);
        for c in &i.hypercases {
            line += " ";
            line += &c.test;
        }
        out.push(line);
    }
    out
}

/// Go: TestFindQueries. What find finds for each kind of filter, alone and
/// together. Repeats of a filter ask for any of them, and filters of
/// different kinds for all. Every gap is found, the closed, the misplaced
/// and the one on a hypercase that doesn't exist among them. An input lists the
/// hypercases that match the tests and codes, where the query asks for either,
/// and is found only where one hypercase matches both. A perturbation's variant
/// is described by its perturbation, where a registry lists it.
#[test]
fn test_find_queries() {
    let m = find_model();
    let q = |codes: &[&str], issues: &[&str], tests: &[&str], words: &[&str]| Query {
        codes: strs(codes),
        issues: strs(issues),
        tests: go_names(tests),
        words: strs(words),
    };
    let s101 = [
        "gap sheet/negative#parse/go",
        "gap sheet/negative#calc/go",
        "gap sheet/negative/variant/doubled#parse/go",
        "input sheet/negative parse/go calc/go",
        "input sheet/negative/variant/doubled parse/go",
        "input sheet/stray parse/go",
    ];
    let sheets3 = [
        "gap sheet/closed#calc/go",
        "gap sheet/negative#parse/go",
        "gap sheet/negative#calc/go",
        "gap sheet/negative/variant/doubled#parse/go",
        "gap sheet/stopped#calc/go",
        "gap sheet/wide#calc/go",
    ];
    let table: Vec<(&str, Query, Vec<&str>)> = vec![
        ("code", q(&["S101"], &[], &[], &[]), s101.to_vec()),
        (
            "code in another case",
            q(&["s101"], &[], &[], &[]),
            s101.to_vec(),
        ),
        (
            "either code",
            q(&["S201", "S999", "S101"], &[], &[], &[]),
            [
                &s101[..],
                &[
                    "input sheet/twice/variant/cycle calc/go",
                    "input sheet/twice/perturbation/looped/go calc/go",
                ],
            ]
            .concat(),
        ),
        (
            "test",
            q(&[], &[], &["calc"], &[]),
            vec![
                "gap sheet/blank#calc/go",
                "gap sheet/closed#calc/go",
                "gap sheet/negative#calc/go",
                "gap sheet/stopped#calc/go",
                "gap sheet/wide#calc/go",
                "input sheet/blank calc/go",
                "input sheet/closed calc/go",
                "input sheet/negative calc/go",
                "input sheet/negative/variant/doubled calc/go",
                "input sheet/stopped calc/go",
                "input sheet/stray calc/go",
                "input sheet/twice calc/go",
                "input sheet/twice/variant/cycle calc/go",
                "input sheet/twice/perturbation/looped/go calc/go",
                "input sheet/twice/perturbation/spill/go calc/go",
                "input sheet/wide calc/go",
            ],
        ),
        // One hypercase must match both: stray's parse records S101, and its
        // calc records none.
        (
            "test and code",
            q(&["S101"], &[], &["calc"], &[]),
            vec!["gap sheet/negative#calc/go", "input sheet/negative calc/go"],
        ),
        (
            "issue by text",
            q(&[], &["sheets#3"], &[], &[]),
            sheets3.to_vec(),
        ),
        // An issue's letters match in either case, in its text and its
        // URL.
        (
            "issue in another case",
            q(&[], &["SHEETS#7"], &[], &[]),
            vec!["input sheet/twice/variant/cycle"],
        ),
        (
            "URL in another case",
            q(&[], &["HTTPS://EXAMPLE.COM/sheets/issues/7"], &[], &[]),
            vec!["input sheet/twice/variant/cycle"],
        ),
        (
            "issue by URL",
            q(&[], &["https://example.com/sheets/issues/7"], &[], &[]),
            vec!["input sheet/twice/variant/cycle"],
        ),
        (
            "either issue",
            q(&[], &["sheets#7", "sheets#3"], &[], &[]),
            [&sheets3[..], &["input sheet/twice/variant/cycle"]].concat(),
        ),
        // A text names an issue in so many words too, with no letter or
        // digit next to it.
        (
            "issue in plain text",
            q(&[], &["#12"], &[], &[]),
            vec!["gap sheet/blank#calc/go"],
        ),
        ("part of an issue", q(&[], &["#1"], &[], &[]), vec![]),
        ("issue's prefix", q(&[], &["sheets#"], &[], &[]), vec![]),
        (
            "issue and code",
            q(&["S201"], &["sheets#7"], &[], &[]),
            vec!["input sheet/twice/variant/cycle calc/go"],
        ),
        // A word is in a gap's text, an address, an input's name or
        // description, or the name of a flaw it states, in any case.
        (
            "word in gap text and names",
            q(&[], &[], &[], &["NEGATIVE"]),
            vec![
                "gap sheet/negative#parse/go",
                "gap sheet/negative#calc/go",
                "gap sheet/negative/variant/doubled#parse/go",
                "input sheet/negative",
                "input sheet/negative/variant/doubled",
            ],
        ),
        (
            "word in perturbation's description",
            q(&[], &[], &[], &["reference to itself"]),
            vec!["input sheet/twice/perturbation/looped/go"],
        ),
        (
            "word in flaws",
            q(&[], &[], &[], &["malformed"]),
            vec!["input sheet/stray"],
        ),
        // A gap is found by its input's texts too.
        (
            "word in a gap's input",
            q(&[], &[], &[], &["a closed gap"]),
            vec!["gap sheet/closed#calc/go", "input sheet/closed"],
        ),
        // A perturbation's variant whose perturbation no registry lists
        // has no description, and is found by its name.
        (
            "undeclared perturbation",
            q(&[], &[], &[], &["spill"]),
            vec!["input sheet/twice/perturbation/spill/go"],
        ),
        (
            "word in outcome",
            q(&[], &[], &[], &["S101"]),
            vec![
                "gap sheet/negative#parse/go",
                "gap sheet/negative#calc/go",
                "gap sheet/negative/variant/doubled#parse/go",
            ],
        ),
        // White space runs match one space, either way.
        (
            "white space",
            q(&[], &[], &[], &["its formula\n is"]),
            vec!["input sheet/twice"],
        ),
        // Every word must be in the item, each in one of its texts.
        (
            "words",
            q(&[], &[], &[], &["cycle", "B1"]),
            vec!["input sheet/twice/variant/cycle"],
        ),
        (
            "phrase",
            q(&[], &[], &[], &["cycle; see sheets#7"]),
            vec!["input sheet/twice/variant/cycle"],
        ),
        (
            "word spanning two texts",
            q(&[], &[], &[], &["twice/variant/cycle B1"]),
            vec![],
        ),
        (
            "words and test",
            q(&[], &[], &["parse"], &["negative"]),
            vec![
                "gap sheet/negative#parse/go",
                "gap sheet/negative/variant/doubled#parse/go",
                "input sheet/negative parse/go",
                "input sheet/negative/variant/doubled parse/go",
            ],
        ),
        ("nothing", q(&["S999"], &[], &[], &[]), vec![]),
    ];
    let mut failed = Vec::new();
    for (name, q, want) in table {
        let got = outline(&m.find(&q));
        if got != want {
            failed.push(format!(
                "{name}: find({q:?}) found\n{}\nwant\n{}",
                got.join("\n"),
                want.join("\n")
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n\n"));
}

/// Go: TestFindItems. What find says of each item it finds. A gap's issues
/// are each link of its text once, and its `shared` records the base's
/// variant/* line. An input's description is its own, or its
/// perturbation's, and its issues are its description's links. The
/// model's problems come whatever the query.
#[test]
fn test_find_items() {
    let got = find_model().find(&Query {
        codes: strs(&["S101", "S201"]),
        tests: go_names(&["parse", "calc"]),
        ..Query::default()
    });
    const GAP: &str = "A negative number is valid. Waits on sheets#3, as sheets#3 says.";
    let gap = |address: &str, input: &str, test: &str| FoundGap {
        address: address.to_owned(),
        input: input.to_owned(),
        test: test.to_owned(),
        archive: "testdata/sheet/negative.txtar".to_owned(),
        outcome: "failed; codes S101".to_owned(),
        codes: strs(&["S101"]),
        gap: GAP.to_owned(),
        issues: vec![link("3")],
        known_gap: true,
        ..FoundGap::default()
    };
    let hypercase = |address: &str, test: &str, outcome: &str, codes: &[&str]| FoundHypercase {
        address: address.to_owned(),
        test: test.to_owned(),
        outcome: outcome.to_owned(),
        codes: strs(codes),
    };
    let input = |input: &str, archive: &str, kind: &str, desc: &str| FoundInput {
        input: input.to_owned(),
        archive: archive.to_owned(),
        kind: kind.to_owned(),
        description: desc.to_owned(),
        ..FoundInput::default()
    };
    let want = Found {
        root: "sheets".to_owned(),
        gaps: vec![
            gap("sheet/negative#parse/go", "sheet/negative", "parse/go"),
            gap("sheet/negative#calc/go", "sheet/negative", "calc/go"),
            FoundGap {
                shared: true,
                ..gap(
                    "sheet/negative/variant/doubled#parse/go",
                    "sheet/negative/variant/doubled",
                    "parse/go",
                )
            },
        ],
        inputs: vec![
            FoundInput {
                hypercases: vec![
                    hypercase(
                        "sheet/negative#parse/go",
                        "parse/go",
                        "failed; codes S101",
                        &["S101"],
                    ),
                    hypercase(
                        "sheet/negative#calc/go",
                        "calc/go",
                        "failed; codes S101",
                        &["S101"],
                    ),
                ],
                ..input(
                    "sheet/negative",
                    "testdata/sheet/negative.txtar",
                    BASE,
                    "A1 is a negative number.",
                )
            },
            FoundInput {
                hypercases: vec![hypercase(
                    "sheet/negative/variant/doubled#parse/go",
                    "parse/go",
                    "failed; codes S101",
                    &["S101"],
                )],
                ..input(
                    "sheet/negative/variant/doubled",
                    "testdata/sheet/negative.txtar",
                    HAND_VARIANT,
                    "B1 is twice A1.",
                )
            },
            FoundInput {
                flaws: vec![stated("malformed", "")],
                hypercases: vec![hypercase(
                    "sheet/stray#parse/go",
                    "parse/go",
                    "passed; codes S101; reads malformed",
                    &["S101"],
                )],
                ..input(
                    "sheet/stray",
                    "testdata/sheet/stray.txtar",
                    BASE,
                    "D1 has a word.",
                )
            },
            FoundInput {
                issues: vec![link("7")],
                flaws: vec![stated("circular", "")],
                hypercases: vec![hypercase(
                    "sheet/twice/variant/cycle#calc/go",
                    "calc/go",
                    "passed; codes S201; reads circular",
                    &["S201"],
                )],
                ..input(
                    "sheet/twice/variant/cycle",
                    "testdata/sheet/twice.txtar",
                    HAND_VARIANT,
                    "B1 refers back to A1, so the sheet has a cycle; see sheets#7.",
                )
            },
            FoundInput {
                flaws: vec![stated("circular", "given")],
                hypercases: vec![hypercase(
                    "sheet/twice/perturbation/looped/go#calc/go",
                    "calc/go",
                    "passed; codes S201; reads circular",
                    &["S201"],
                )],
                ..input(
                    "sheet/twice/perturbation/looped/go",
                    "testdata/sheet/twice.txtar",
                    PERTURBATION_VARIANT,
                    "A1 replaced by a reference to itself, so the sheet has a cycle.",
                )
            },
        ],
        problems: vec![Problem {
            r#where: "testdata/sheet/twice.txtar, gaps, line 1".to_owned(),
            msg: "a problem the loader found.".to_owned(),
            ..Problem::default()
        }],
    };
    assert_eq!(got, want, "find found, against what it should");
}

/// Go: TestFindNoHypercasesAsked. An input found by its words or its issues
/// alone lists no hypercase, and a query that asks nothing finds every gap and
/// every input.
#[test]
fn test_find_no_hypercases_asked() {
    let m = find_model();
    for q in [
        Query {
            words: strs(&["cycle"]),
            ..Query::default()
        },
        Query {
            issues: strs(&["sheets#7"]),
            ..Query::default()
        },
    ] {
        for i in m.find(&q).inputs {
            assert!(
                i.hypercases.is_empty(),
                "find({q:?}) lists the hypercases of {}: {:?}",
                i.input,
                i.hypercases
            );
        }
    }
    let got = outline(&m.find(&Query::default()));
    let want = [
        "gap sheet/blank#calc/go",
        "gap sheet/closed#calc/go",
        "gap sheet/negative#parse/go",
        "gap sheet/negative#calc/go",
        "gap sheet/negative/variant/doubled#parse/go",
        "gap sheet/stopped#calc/go",
        "gap sheet/wide#calc/go",
        "input sheet/blank",
        "input sheet/closed",
        "input sheet/negative",
        "input sheet/negative/variant/doubled",
        "input sheet/stopped",
        "input sheet/stray",
        "input sheet/twice",
        "input sheet/twice/variant/cycle",
        "input sheet/twice/perturbation/looped/go",
        "input sheet/twice/perturbation/spill/go",
        "input sheet/wide",
    ];
    assert!(
        got == want,
        "find of an empty query found\n{}\nwant\n{}",
        got.join("\n"),
        want.join("\n")
    );
}

/// Go: TestFindGapStates. A gap says whether it is a known gap, whether
/// the run fails it, and whether it is closed or misplaced, as its hypercase
/// does, and a gap on a hypercase that doesn't exist is none of them, with no
/// outcome and no codes.
#[test]
fn test_find_gap_states() {
    let got = find_model().find(&Query {
        tests: go_names(&["calc"]),
        ..Query::default()
    });
    let states: Vec<(&str, &str, &[String], [bool; 4])> = got
        .gaps
        .iter()
        .map(|g| {
            (
                g.address.as_str(),
                g.outcome.as_str(),
                &g.codes[..],
                [g.known_gap, g.fails, g.closed, g.misplaced],
            )
        })
        .collect();
    let s101 = strs(&["S101"]);
    let want: Vec<(&str, &str, &[String], [bool; 4])> = vec![
        (
            "sheet/blank#calc/go",
            "skipped no formulas",
            &[],
            [false, true, false, false],
        ),
        (
            "sheet/closed#calc/go",
            "passed",
            &[],
            [false, true, true, false],
        ),
        (
            "sheet/negative#calc/go",
            "failed; codes S101",
            &s101,
            [true, false, false, false],
        ),
        (
            "sheet/stopped#calc/go",
            "stopped parse",
            &[],
            [false, false, false, true],
        ),
        ("sheet/wide#calc/go", "", &[], [false, false, false, false]),
    ];
    assert_eq!(
        states, want,
        "find found the gaps, known, fails, closed, misplaced"
    );
}

/// Go: TestFindVariantGap. A gap that marks a perturbation's variant
/// itself is found by the variant, its address and its row's input, with no
/// test, no outcome and no codes, a known gap the run doesn't fail. A word
/// finds it in the gap's text, the variant's address or one of its texts,
/// and an issue in the gap's text; a query that asks for a test or a code
/// doesn't, since it marks no hypercase. The variant's own hypercase's gap is found
/// apart.
#[test]
fn test_find_variant_gap() {
    let issue = link("11");
    let input = "sheet/twice/perturbation/looped/go";
    let calc = known(
        hypercase(input, "calc", "failed; codes S201", &["S201"]),
        &Text(vec![plain("calc names the cycle.")]),
    );
    let mut looped = row(
        input,
        PERTURBATION_VARIANT,
        "",
        vec![stated("circular", "given")],
        vec![calc.clone()],
    );
    looped.gap = Text(vec![
        plain("looped declines a sheet of one formula. Waits on "),
        issue.clone(),
        plain("."),
    ]);
    let m = Model {
        root: "sheets".to_owned(),
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: go_names(&["calc"]),
            perturbations: vec![Perturbation {
                name: "looped".to_owned(),
                lang: LANG.go.to_owned(),
                description: Text(vec![plain("A1 replaced by a reference to itself.")]),
                gives: strs(&["circular"]),
                ..Perturbation::default()
            }],
            rows: vec![
                row(
                    "sheet/twice",
                    BASE,
                    "A1 is twice B1.",
                    Vec::new(),
                    Vec::new(),
                ),
                looped,
            ],
            ..Corpus::default()
        }],
        ..Model::default()
    };
    let want = FoundGap {
        address: input.to_owned(),
        input: input.to_owned(),
        archive: "testdata/sheet/twice.txtar".to_owned(),
        gap: "looped declines a sheet of one formula. Waits on sheets#11.".to_owned(),
        issues: vec![issue],
        variant: true,
        known_gap: true,
        ..FoundGap::default()
    };
    let words = |ws: &[&str]| Query {
        words: strs(ws),
        ..Query::default()
    };
    for q in [
        words(&["one formula"]),
        Query {
            issues: strs(&["sheets#11"]),
            ..Query::default()
        },
    ] {
        let got = m.find(&q).gaps;
        assert!(
            got.len() == 1 && got[0] == want,
            "find({q:?}) found the gaps {got:?}, want {want:?}"
        );
    }
    // The variant's address and texts are its hypercase's input's too.
    for q in [
        words(&["perturbation/looped"]),
        words(&["itself", "circular"]),
    ] {
        let got = m.find(&q).gaps;
        assert!(
            got.len() == 2 && got[0] == want && got[1].address == calc.address,
            "find({q:?}) found the gaps {got:?}, want {want:?}, then the gap of {}",
            calc.address
        );
    }
    for q in [
        Query {
            tests: go_names(&["calc"]),
            words: strs(&["one formula"]),
            ..Query::default()
        },
        Query {
            codes: strs(&["S201"]),
            issues: strs(&["sheets#11"]),
            ..Query::default()
        },
        words(&["two formulas"]),
    ] {
        let got = m.find(&q).gaps;
        assert!(
            got.is_empty(),
            "find({q:?}) found the gaps {got:?}, want none"
        );
    }
    assert_eq!(
        outline(&m.find(&words(&["looped"]))),
        [
            "gap sheet/twice/perturbation/looped/go",
            "gap sheet/twice/perturbation/looped/go#calc/go",
            "input sheet/twice/perturbation/looped/go",
        ],
        "find of looped"
    );
}

/// Go: TestFindVariantGapStates. A gap that marks a perturbation's variant
/// is found as its row judges it: a closed gap, which the run fails, where
/// the row says `gap_closed`, and one the archive doesn't record where it
/// says `gap_unrecorded`, each no known gap.
#[test]
fn test_find_variant_gap_states() {
    let variant = |name: &str, closed: bool, unrecorded: bool| {
        let mut r = row(
            &format!("sheet/twice/perturbation/{name}/go"),
            PERTURBATION_VARIANT,
            "",
            Vec::new(),
            Vec::new(),
        );
        r.gap = Text(vec![plain(&format!("{name} waits on sheets#11."))]);
        (r.gap_closed, r.gap_unrecorded) = (closed, unrecorded);
        r
    };
    let m = Model {
        root: "sheets".to_owned(),
        corpora: vec![Corpus {
            name: "sheet".to_owned(),
            r#type: "Sheet".to_owned(),
            tests: go_names(&["calc"]),
            rows: vec![
                row("sheet/twice", BASE, "", Vec::new(), Vec::new()),
                variant("looped", false, false),
                variant("renamed", false, true),
                variant("upper", true, false),
            ],
            ..Corpus::default()
        }],
        ..Model::default()
    };
    let q = Query {
        words: strs(&["sheets#11"]),
        ..Query::default()
    };
    let got: Vec<String> = m
        .find(&q)
        .gaps
        .iter()
        .map(|g| {
            format!(
                "{} known {}, fails {}, closed {}, unrecorded {}",
                g.address, g.known_gap, g.fails, g.closed, g.unrecorded
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            "sheet/twice/perturbation/looped/go known true, fails false, closed false, unrecorded false",
            "sheet/twice/perturbation/renamed/go known false, fails false, closed false, unrecorded true",
            "sheet/twice/perturbation/upper/go known false, fails true, closed true, unrecorded false",
        ],
        "find found the gaps"
    );
}

/// Go: TestHoldsAlone. A text names an issue in its own words where no
/// letter or digit is next to it, so any other character ends it, an
/// underscore, a dash and a full stop among them, as find's docs say.
#[test]
fn test_alone() {
    for (s, sub, want) in [
        ("waits on sheets#3.", "sheets#3", true),
        ("sheets#3", "sheets#3", true),
        ("(sheets#3)", "sheets#3", true),
        ("sheets#31", "sheets#3", false),
        ("xsheets#3", "sheets#3", false),
        ("sheets#3é", "sheets#3", false),
        ("sheets#31 and sheets#3", "sheets#3", true),
        ("sheets#3_2", "sheets#3", true),
        ("sheets#3-followup", "sheets#3", true),
        ("sheets#3.1", "sheets#3", true),
        ("sheets#3", "", false),
    ] {
        assert_eq!(alone(s, sub), want, "alone({s:?}, {sub:?})");
    }
}

/// A letter or a digit is next to an issue where Go's `unicode.IsLetter`
/// or `unicode.IsDigit` says so: a number's other characters, as ² and Ⅳ,
/// and a mark, as U+0345, end it. Each want is what Go's
/// `unicode.IsLetter(r) || unicode.IsDigit(r)` returns. Go has no such
/// test.
#[test]
fn test_word_char() {
    for (c, want) in [
        ('a', true),
        ('é', true),
        ('3', true),
        ('٣', true),
        ('²', false),
        ('Ⅳ', false),
        ('_', false),
        ('-', false),
        ('.', false),
        ('\u{345}', false),
        ('ª', true),
        ('\u{fffd}', false),
        ('ǅ', true),
        ('ʰ', true),
        ('\u{903}', false),
        ('〇', false),
        ('½', false),
        (' ', false),
    ] {
        assert_eq!(super::word_char(c), want, "{c:?}");
    }
    assert!(
        alone("waits on sheets#3².", "sheets#3"),
        "a superscript two, no digit to Go, ends an issue"
    );
}

/// Codes and issues match whatever the case of their letters, as Go's
/// `strings.EqualFold` matches them, through simple case folding: the
/// Kelvin sign is a K, a long s an s, and a final sigma a sigma, but a
/// dotless i is no i, and ß no s. Each want is what Go's
/// `strings.EqualFold` returns. Go has no such test.
#[test]
fn test_equal_fold() {
    for (a, b, want) in [
        ("S101", "s101", true),
        ("S101", "S1O1", false),
        ("K", "\u{212a}", true),
        ("k", "\u{212a}", true),
        ("s", "ſ", true),
        ("S", "ſ", true),
        ("σ", "ς", true),
        ("Σ", "ς", true),
        ("ß", "ẞ", true),
        ("ß", "s", false),
        ("ß", "ss", false),
        ("i", "ı", false),
        ("I", "ı", false),
        ("i", "İ", false),
        ("I", "İ", false),
        ("θ", "ϑ", true),
        ("ϑ", "ϴ", true),
        ("Θ", "ϴ", true),
        ("é", "É", true),
        ("abc", "ab", false),
        ("", "", true),
        ("sheets#3", "SHEETS#3", true),
        ("µ", "Μ", true),
        ("µ", "μ", true),
        ("Å", "\u{212b}", true),
        ("ǅ", "ǆ", true),
        ("Ǆ", "ǅ", true),
        ("ꭰ", "Ꭰ", true),
        ("ᲀ", "в", true),
        ("ᾀ", "ᾈ", true),
        ("ﬀ", "FF", false),
        ("ǰ", "J", false),
    ] {
        assert_eq!(equal_fold(a, b), want, "equal_fold({a:?}, {b:?})");
        assert_eq!(equal_fold(b, a), want, "equal_fold({b:?}, {a:?})");
    }
}

/// Words match with their letters in lower case, a character for a
/// character, as Go's `strings.ToLower` writes them, and each run of white
/// space, as Go's `strings.Fields` reads it, one space. Each want is what
/// Go's `strings.Join(strings.Fields(strings.ToLower(s)), " ")` returns. Go
/// has no such test.
#[test]
fn test_folded() {
    for (s, want) in [
        ("İ", "i"),
        ("ΣΑΣ", "σασ"),
        ("Ⱥ", "ⱥ"),
        ("ABC", "abc"),
        ("ẞ", "ß"),
        ("\u{212a}", "k"),
        ("ǅ", "ǆ"),
        ("ᾈ", "ᾀ"),
        ("Ꭰ", "ꭰ"),
        ("İSTANBUL Σ", "istanbul σ"),
        ("a\u{a0}b", "a b"),
        ("a\u{2028}b\u{3000}c", "a b c"),
        ("a\u{200b}b", "a\u{200b}b"),
        ("a\u{85}b", "a b"),
        ("a\u{180e}b", "a\u{180e}b"),
        ("\u{b}\u{c}x\r\n", "x"),
    ] {
        assert_eq!(folded(s), want, "folded({s:?})");
    }
}
