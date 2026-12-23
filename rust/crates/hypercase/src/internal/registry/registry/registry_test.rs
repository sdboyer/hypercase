// Ported from github.com/sdboyer/hypercase/internal/registry/registry_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::collections::BTreeMap;
use std::path::PathBuf;

use jenny::quote::quote;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    ADDED, Check, Classifier, Converter, CrossCheck, FORMAT, FormatError, Hypothesis, INPUTS_ALL,
    INPUTS_FUNC, INPUTS_NONE, INPUTS_POSITIONS, IssueLink, OLDEST, Output, PARSE_CHECKS, Path,
    Perturbation, Predicate, Prediction, Property, RAW_INPUT, Registry, Suite, Type, find, find_fs,
    has_test_file, one_match, parse, parse_any, path_of, peek, variant_flaws,
};
use crate::archive::View;
use crate::internal::registrytest::{Populated, key_paths};
use crate::internal::root::CorpusRoot;
use crate::internal::testutil::{TempDir, mkdir_all, write};
use crate::internal::{diff, json};

/// A registry of an older format, which only [`peek`] reads. Go:
/// olderData.
const OLDER_DATA: &str = r#"{"format": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": []}]}"#;

fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// The format of the [`FormatError`] `err` is, through what it wraps, if it
/// is one. Go: errors.As with a `*FormatError` target.
fn format_error_of(err: &jenny::Error) -> Option<i64> {
    err.find::<FormatError>().map(|fe| fe.format)
}

/// TestParse: a registry of this hypercase's format reads back as what was
/// marshaled; one of another format, older or newer, is a FormatError that
/// names it; and what is no registry is refused as none. Marshal sorts a
/// test's paths by corpus, and keeps each path's converters in their order,
/// the nearest to the test first, writing none as [], sorts the corpus
/// checks by name, keeps a cross-check's tests, by name or by pattern, in
/// their order and sorts its files, and records whether each suite has a
/// probe. A registry
/// the update couldn't have written is refused: one whose paths it
/// couldn't have planned, that records an Inputs registration refuses,
/// that lists a corpus check twice, that names a corpus's directory
/// registration refuses, or that doesn't say whether a suite has a probe.
///
/// Go checks that the perturbation given no keeps reads back with a non-nil
/// list: a Vec has no nil, so this checks that Marshal wrote it as `[]`.
#[test]
fn test_parse() {
    let now = parse_now();
    let marshaled = now.marshal();
    let got = parse(&marshaled).expect("parseNow's registry parses");
    assert_eq!(
        String::from_utf8_lossy(&got.marshal()),
        String::from_utf8_lossy(&marshaled),
        "format {FORMAT} read back otherwise"
    );
    let text = String::from_utf8_lossy(&marshaled);
    // Marshal sorts the perturbations by name, and their flaws.
    let trs = &got.types[0].perturbations;
    assert!(
        trs[0].name == "looped"
            && trs[1].keeps == strs(&["circular", "dangling"])
            && text.contains(r#""keeps": [],"#),
        "the perturbations are written as {trs:?}"
    );
    let checks = got.checks.as_deref().unwrap_or_default();
    let names: Vec<&str> = checks.iter().map(|c| c.name.as_str()).collect();
    assert!(
        names == ["circular", "codes", "failed", "same"]
            && checks[1..].iter().all(|c| c.hypothesis.is_none()),
        "the corpus checks, hypotheses and cross-checks are written as {checks:?}, want {names:?} with the last three with no hypothesis"
    );
    // Marshal keeps a cross-check's tests in the order declared, and sorts
    // the files it compares. No other check has a cross-check.
    let c = checks[3].cross_check.as_ref();
    assert!(
        c.is_some_and(|c| c.tests == strs(&["evaluate", "calc"])
            && c.files == strs(&["error.txt", "values.txt"]))
            && checks[..3].iter().all(|c| c.cross_check.is_none()),
        "the cross-check same is written as {c:?}, and the checks as {checks:?}"
    );
    // A cross-check that gives its tests by pattern reads back as written.
    let mut patterned = parse_now();
    let patterns = strs(&["*-iterative", "*", "go-*"]);
    patterned.checks.as_mut().expect("parseNow's checks")[3]
        .cross_check
        .as_mut()
        .expect("parseNow's cross-check")
        .tests = patterns.clone();
    match parse(&patterned.marshal()) {
        Ok(p)
            if p.checks.as_ref().expect("checks")[3]
                .cross_check
                .as_ref()
                .is_some_and(|c| c.tests == patterns) => {}
        got => panic!(
            "a cross-check by pattern reads back as {:?}; want its patterns in their order",
            got.map_err(|e| e.to_string())
        ),
    }
    // Marshal sorts a hypothesis's predictions by test, and its
    // predicate's corpora and paths by corpus.
    let h = checks[0].hypothesis.as_ref();
    assert!(
        h.is_some_and(|h| h.predictions[0].test == "evaluate"
            && h.predicate.as_ref().is_some_and(
                |p| p.corpora == strs(&["csv", "sheet"]) && p.paths[0].corpus == "csv"
            )),
        "the hypothesis circular is written as {h:?}"
    );
    let (p, q) = (got.suites[0].probe, got.suites[1].probe);
    assert!(
        p == Some(true)
            && q == Some(false)
            && text.contains(r#""probe": true,"#)
            && text.contains(r#""probe": false,"#),
        "the suites' probes are written as {p:?} and {q:?}, and the registry as\n{text}"
    );
    let want_paths = vec![
        Path {
            corpus: "csv".to_owned(),
            converters: strs(&["resolve", "parse", "import"]),
        },
        Path {
            corpus: "sheet".to_owned(),
            converters: strs(&["resolve", "parse"]),
        },
    ];
    assert_eq!(got.suites[1].paths, want_paths, "evaluate's paths");
    let ps = &got.converters[1].paths;
    assert!(
        ps.len() == 1
            && text.contains(
                "\"corpus\": \"sheet\",
          \"converters\": []"
            ),
        "parse's path is written as {ps:?}, and the registry as\n{text}"
    );

    // A registry the update couldn't have written is refused.
    for tt in BY_HAND {
        let mut r = parse(&marshaled).expect("parseNow's registry parses");
        (tt.edit)(&mut r);
        let data = json::marshal_indent(&r, "  ").expect("a Registry always encodes");
        match parse(&data) {
            Err(err) if err.to_string().contains(tt.want) => {}
            got => panic!(
                "a registry edited by hand: got {:?}, want {:?}",
                got.err().map(|e| e.to_string()),
                tt.want
            ),
        }
    }
    // A registry without "checks" is refused, as one whose checks are null
    // is: a registry with no checks lists none.
    let Value::Object(mut m) = serde_json::from_slice(&marshaled).expect("the registry is JSON")
    else {
        panic!("the registry is an object");
    };
    m.remove("checks");
    let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
    assert_eq!(
        parse(&data).err().map(|e| e.to_string()).as_deref(),
        Some(
            "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none"
        ),
        "a registry without checks"
    );

    // The format is read alone, first: a registry of another format is a
    // FormatError though it gives its corpus root another type, as another
    // format may, and one with no format is refused as having none.
    for (data, want) in [
        (OLDER_DATA.to_owned(), 1),
        (format!(r#"{{"format": {}}}"#, FORMAT + 1), FORMAT + 1),
        (
            format!(
                r#"{{"format": {}, "corpusRoot": {{"go": "."}}}}"#,
                FORMAT + 1
            ),
            FORMAT + 1,
        ),
    ] {
        let err = parse(data.as_bytes()).expect_err("another format is refused");
        assert_eq!(
            format_error_of(&err),
            Some(want),
            "format {want}: got {}, want a FormatError",
            err
        );
    }
    assert_eq!(
        parse(br#"{"format": 0, "corpusRoot": {"go": "."}}"#)
            .err()
            .map(|e| e.to_string())
            .as_deref(),
        Some("it is not a registry: it holds no format version"),
        "no format, and a corpus root of another type"
    );

    for bad in [
        r#"{"format": 0}"#.to_owned(),
        r#"{"updateVar": "X"}"#.to_owned(),
        r#"{"format": "3"}"#.to_owned(),
        format!(r#"{{"format": {FORMAT}, "a field this hypercase doesn't know": []}}"#),
        "[]".to_owned(),
    ] {
        match parse(bad.as_bytes()) {
            Err(err) if err.to_string().starts_with("it is not a registry") => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry",
                got.err().map(|e| e.to_string())
            ),
        }
    }
}

/// Rust-only: marshal_indent writes the registry as it stands, its lists
/// in their order, where marshal sorts them, and its missing checks as
/// null, where marshal writes an empty list. It ends with no newline, as
/// Go's json.MarshalIndent doesn't.
#[test]
fn test_marshal_indent() {
    let mut r = parse_now();
    r.format = FORMAT;
    let got = parse(&r.marshal_indent()).expect("parseNow's registry parses");
    assert_eq!(got, r, "parseNow's registry, through marshal_indent");
    let sorted = parse(&r.marshal()).expect("parseNow's registry parses");
    assert_eq!(
        sorted.suites[1].corpora,
        strs(&["csv", "sheet"]),
        "parseNow's registry, through marshal, which sorts the lists"
    );
    assert_eq!(
        r.suites[1].corpora,
        strs(&["sheet", "csv"]),
        "parseNow's evaluate"
    );
    r.checks = None;
    let text = String::from_utf8(r.marshal_indent()).expect("JSON is UTF-8");
    assert!(
        text.ends_with('}') && text.contains("\"checks\": null"),
        "marshal_indent wrote\n{text}"
    );
}

/// A registry of today's format that the update could have written, with
/// a test of each kind, and paths and output declarations of each kind
/// [`parse`] checks. Go: parseNow.
fn parse_now() -> Registry {
    let out = |pattern: &str, description: &str, inputs: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    };
    let path = |corpus: &str, converters: &[&str]| Path {
        corpus: corpus.to_owned(),
        converters: strs(converters),
    };
    let converter = |name: &str, corpus: &str, paths: Vec<Path>| Converter {
        name: name.to_owned(),
        corpora: strs(&[corpus]),
        paths,
        ..Converter::default()
    };
    Registry {
        update_var: "X".to_owned(),
        corpus_root: CorpusRoot::workspace_root(),
        positions: true,
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/$1".to_owned(),
        }],
        types: vec![Type {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            go_type: "example.com/m.Sheet".to_owned(),
            perturbations: vec![
                Perturbation {
                    name: "renamed".to_owned(),
                    description: "Moves.".to_owned(),
                    gives: Vec::new(),
                    keeps: strs(&["dangling", "circular"]),
                    probe: true,
                    owned: false,
                },
                Perturbation {
                    name: "looped".to_owned(),
                    description: "Loops.".to_owned(),
                    gives: strs(&["circular"]),
                    keeps: Vec::new(),
                    probe: false,
                    owned: true,
                },
            ],
        }],
        suites: vec![
            Suite {
                name: "calc".to_owned(),
                description: "Runs calc.".to_owned(),
                consumes: RAW_INPUT.to_owned(),
                corpora: strs(&["sheet"]),
                paths: vec![path("sheet", &[])],
                probe: Some(true),
                outputs: vec![
                    out("stdout.txt", "What it prints.", INPUTS_FUNC),
                    out("error.txt", "Why it fails.", INPUTS_POSITIONS),
                ],
                classifier: None,
            },
            Suite {
                name: "evaluate".to_owned(),
                description: "Evaluates.".to_owned(),
                consumes: "*example.com/m.Graph".to_owned(),
                corpora: strs(&["sheet", "csv"]),
                paths: vec![
                    path("sheet", &["resolve", "parse"]),
                    path("csv", &["resolve", "parse", "import"]),
                ],
                probe: Some(false),
                outputs: vec![
                    out("values.txt", "The values.", INPUTS_NONE),
                    out("e*", "Its e files.", INPUTS_ALL),
                ],
                classifier: None,
            },
        ],
        converters: vec![
            Converter {
                outputs: vec![out("error.txt", "Why it fails.", INPUTS_ALL)],
                ..converter("parse", "sheet", vec![path("sheet", &[])])
            },
            converter("resolve", "sheet", vec![path("sheet", &["parse"])]),
            // A product file's pattern may match error.txt: no product file
            // is a case's error.txt.
            Converter {
                file: true,
                product_files: vec![out("*", "A file.", INPUTS_FUNC)],
                ..converter("import", "csv", vec![path("csv", &[])])
            },
        ],
        properties: vec![Property {
            name: "circular".to_owned(),
            description: "A cycle.".to_owned(),
        }],
        checks: Some(vec![
            check("failed", "Lists the failed cases."),
            check("codes", "Lists the codes."),
            Check {
                hypothesis: Some(Hypothesis {
                    property: "circular".to_owned(),
                    predicate: Some(Predicate {
                        description: "Finds a cycle.".to_owned(),
                        consumes: "*example.com/m.Parsed".to_owned(),
                        corpora: strs(&["sheet", "csv"]),
                        paths: vec![path("sheet", &["parse"]), path("csv", &["parse", "import"])],
                    }),
                    predictions: vec![
                        Prediction {
                            test: "resolve".to_owned(),
                            p: "passed; codes S201".to_owned(),
                            anti_p: "passed".to_owned(),
                            same_outcome: false,
                        },
                        Prediction {
                            test: "evaluate".to_owned(),
                            p: "stopped resolve".to_owned(),
                            ..Prediction::default()
                        },
                    ],
                }),
                ..check("circular", "Cycles stop evaluate.")
            },
            Check {
                cross_check: Some(CrossCheck {
                    tests: strs(&["evaluate", "calc"]),
                    files: strs(&["values.txt", "error.txt"]),
                }),
                ..check("same", "evaluate and calc give the same files.")
            },
        ]),
        ..Registry::default()
    }
}

/// A corpus check of the given name and description, neither a hypothesis
/// nor a cross-check.
fn check(name: &str, description: &str) -> Check {
    Check {
        name: name.to_owned(),
        description: description.to_owned(),
        ..Check::default()
    }
}

/// The hypothesis of [`parse_now`]'s first check, as read back: circular.
fn hypothesis(r: &mut Registry) -> &mut Hypothesis {
    r.checks.as_mut().expect("parseNow's checks")[0]
        .hypothesis
        .as_mut()
        .expect("parseNow's hypothesis")
}

/// The cross-check of [`parse_now`]'s last check, as read back: same.
fn cross_check(r: &mut Registry) -> &mut CrossCheck {
    r.checks.as_mut().expect("parseNow's checks")[3]
        .cross_check
        .as_mut()
        .expect("parseNow's cross-check")
}

/// An edit of [`parse_now`]'s registry, read back by [`parse`], that the
/// update couldn't have written, with what [`parse`]'s error says.
struct ByHand {
    edit: fn(&mut Registry),
    want: &'static str,
}

/// Edits of [`parse_now`]'s registry, read back by [`parse`], that the
/// update couldn't have written, each with what [`parse`]'s error says.
/// Each is written by hand, as Marshal, which sorts, doesn't write it. The
/// converters read back sorted: import, parse, resolve. Go: byHand.
const BY_HAND: &[ByHand] = &[
    ByHand {
        edit: |r| r.types[0].dir = "Sheet".to_owned(),
        want: r#"the corpus type example.com/m.Sheet declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than checks, the directory of corpus checks' findings"#,
    },
    ByHand {
        edit: |r| r.types[0].dir = "checks".to_owned(),
        want: r#"the corpus type example.com/m.Sheet declares the directory "checks", where a corpus's directory has a name that follows the naming rule,"#,
    },
    ByHand {
        edit: |r| {
            r.suites[0].corpora[0] = "sheet/x".to_owned();
            r.suites[0].paths[0].corpus = "sheet/x".to_owned();
        },
        want: r#"the suite calc runs over the corpus "sheet/x", where a corpus's directory has a name that follows the naming rule,"#,
    },
    ByHand {
        edit: |r| {
            r.converters[0].corpora[0] = "checks".to_owned();
            r.converters[0].paths[0].corpus = "checks".to_owned();
        },
        want: r#"the converter import runs over the corpus "checks", where"#,
    },
    ByHand {
        edit: |r| {
            let p = hypothesis(r).predicate.as_mut().expect("a predicate");
            p.corpora[0] = String::new();
            p.paths[0].corpus = String::new();
        },
        want: r#"the predicate of the hypothesis circular runs over the corpus "", where"#,
    },
    ByHand {
        edit: |r| {
            r.suites[1].paths.remove(0);
        },
        want: "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/, where a registry gives each test one path from each corpus it runs over, in the same order",
    },
    ByHand {
        edit: |r| r.suites[1].paths.reverse(),
        want: "the suite evaluate runs over testdata/csv/ and testdata/sheet/, and has paths from testdata/sheet/ and testdata/csv/,",
    },
    ByHand {
        edit: |r| {
            let p = r.suites[1].paths[1].clone();
            r.suites[1].paths.push(p);
        },
        want: "has paths from testdata/csv/, testdata/sheet/ and testdata/sheet/,",
    },
    ByHand {
        edit: |r| r.suites[0].paths.clear(),
        want: "the suite calc runs over testdata/sheet/, and has paths from none,",
    },
    ByHand {
        edit: |r| r.converters[2].paths.clear(),
        want: "the converter resolve runs over testdata/sheet/, and has paths from none,",
    },
    ByHand {
        edit: |r| r.suites[1].paths[0].converters[2] = "nosuch".to_owned(),
        want: "the suite evaluate's path from testdata/csv/ names nosuch, and the registry lists no converter of that name, where every converter on a test's path is one its package registers",
    },
    ByHand {
        edit: |r| r.converters[2].paths[0].converters = strs(&["resolve"]),
        want: "the converter resolve's path from testdata/sheet/ names the converter itself, where a test's path names the converters before it",
    },
    ByHand {
        edit: |r| {
            r.converters[2].corpora = strs(&["sheet", "sheet"]);
            let p = r.converters[2].paths[0].clone();
            r.converters[2].paths.push(p);
        },
        want: "the converter resolve runs over testdata/sheet/ twice, where a registry lists each corpus a test runs over once",
    },
    ByHand {
        edit: |r| r.suites[0].paths[0].converters = strs(&["parse"]),
        want: "the suite calc consumes the raw input view, and its path from testdata/sheet/ names parse, where a suite over the raw input view passes through no converter",
    },
    ByHand {
        edit: |r| r.suites[1].paths[1].converters = strs(&["resolve", "parse", "parse"]),
        want: "the suite evaluate's path from testdata/sheet/ names parse twice, where a test's path names each converter before it once",
    },
    ByHand {
        edit: |r| {
            let l = r.converters[2].clone();
            r.converters.push(l);
        },
        want: "the registry lists the converter resolve twice, where each suite and converter a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| {
            let s = r.suites[0].clone();
            r.suites.push(s);
        },
        want: "the registry lists the suite calc twice, where each suite and converter a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| r.suites[0].name = "parse".to_owned(),
        want: "the registry lists a suite and a converter named parse, where each suite and converter a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| r.suites[0].outputs[1].inputs = String::new(),
        want: r#"the suite calc declares the output stdout.txt with inputs "", where a registry records "func", "positions", "all" or "none""#,
    },
    ByHand {
        edit: |r| r.converters[0].product_files[0].inputs = "lines".to_owned(),
        want: r#"the converter import declares the product file * with inputs "lines", where a registry records "func", "positions", "all" or "none""#,
    },
    ByHand {
        edit: |r| r.suites[1].outputs[1].inputs = INPUTS_POSITIONS.to_owned(),
        want: r#"the suite evaluate declares the output values.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions"#,
    },
    ByHand {
        edit: |r| {
            r.converters[0].product_files[0] = Output {
                pattern: "error.txt".to_owned(),
                description: String::new(),
                inputs: INPUTS_POSITIONS.to_owned(),
            }
        },
        want: r#"the converter import declares the product file error.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions"#,
    },
    ByHand {
        edit: |r| r.suites[1].outputs[0].inputs = INPUTS_FUNC.to_owned(),
        want: r#"the suite evaluate declares the output e* with inputs "func", and the pattern matches error.txt, where error.txt's ranges come from Positions or the whole input view, never from a function"#,
    },
    ByHand {
        edit: |r| r.converters[1].outputs[0].inputs = INPUTS_FUNC.to_owned(),
        want: r#"the converter parse declares the output error.txt with inputs "func", and the pattern matches error.txt,"#,
    },
    ByHand {
        edit: |r| r.checks = None,
        want: "the registry gives no list of corpus checks, where a registry lists each corpus check its package registers, and an empty list for none",
    },
    ByHand {
        edit: |r| {
            r.checks
                .get_or_insert_default()
                .push(check("codes", "Lists them again."))
        },
        want: "the registry lists the corpus check codes twice, where each corpus check a package registers has a name of its own",
    },
    ByHand {
        edit: |r| r.suites[1].probe = None,
        want: "the registry doesn't say whether the suite evaluate has a probe, where a registry records it for each suite",
    },
    ByHand {
        edit: |r| {
            let p = r.properties[0].clone();
            r.properties.push(p);
        },
        want: "the registry lists the property circular twice, where a package registers each property once",
    },
    ByHand {
        edit: |r| r.properties.clear(),
        want: "the hypothesis circular classifies inputs by the property circular, which the registry doesn't list, where a package registers the property of each hypothesis it registers",
    },
    ByHand {
        edit: |r| hypothesis(r).predictions.clear(),
        want: "the hypothesis circular has no predictions, where registration refuses a hypothesis that predicts nothing",
    },
    ByHand {
        edit: |r| hypothesis(r).predictions[0].test = String::new(),
        want: "the hypothesis circular has a prediction of no test, where each prediction names its test",
    },
    ByHand {
        edit: |r| hypothesis(r).predictions[0].test = "resolve".to_owned(),
        want: "the hypothesis circular has two predictions of resolve, where a hypothesis has one prediction per test",
    },
    ByHand {
        edit: |r| hypothesis(r).predictions[0].p = String::new(),
        want: "the hypothesis circular's prediction of evaluate predicts nothing, where registration refuses one that does",
    },
    ByHand {
        edit: |r| {
            let h = hypothesis(r).clone();
            r.checks.get_or_insert_default().push(Check {
                hypothesis: Some(h),
                ..check("loops", "Loops.")
            });
        },
        want: "the hypotheses circular and loops both classify inputs by a predicate for the property circular, where a corpus root has one predicate per property",
    },
    ByHand {
        edit: |r| {
            let p = hypothesis(r).predicate.as_mut().expect("a predicate");
            p.corpora.push("sheet".to_owned());
            let q = p.paths[1].clone();
            p.paths.push(q);
        },
        want: "the predicate of the hypothesis circular runs over testdata/sheet/ twice, where a registry lists each corpus a predicate runs over once",
    },
    ByHand {
        edit: |r| {
            hypothesis(r)
                .predicate
                .as_mut()
                .expect("a predicate")
                .paths
                .clear()
        },
        want: "the predicate of the hypothesis circular runs over testdata/csv/ and testdata/sheet/, and has paths from none, where a registry gives each predicate one path from each corpus it runs over, in the same order",
    },
    ByHand {
        edit: |r| {
            hypothesis(r).predicate.as_mut().expect("a predicate").paths[1].converters =
                strs(&["nosuch"])
        },
        want: "the predicate of the hypothesis circular's path from testdata/sheet/ names nosuch, and the registry lists no converter of that name, where every converter on a predicate's path is one its package registers",
    },
    ByHand {
        edit: |r| {
            hypothesis(r).predicate.as_mut().expect("a predicate").paths[1].converters =
                strs(&["parse", "parse"])
        },
        want: "the predicate of the hypothesis circular's path from testdata/sheet/ names parse twice, where a predicate's path names each converter before it once",
    },
    ByHand {
        edit: |r| {
            let cl = cross_check(r).clone();
            r.checks.as_mut().expect("checks")[0].cross_check = Some(cl);
        },
        want: "the check circular is both a hypothesis and a cross-check, where a check is one or the other, or neither",
    },
    ByHand {
        edit: |r| cross_check(r).tests.truncate(1),
        want: "the cross-check same names fewer than two tests, where a cross-check relates two tests or more",
    },
    ByHand {
        edit: |r| cross_check(r).tests[1] = String::new(),
        want: r#"the cross-check same gives the test "", which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other"#,
    },
    ByHand {
        edit: |r| cross_check(r).tests[1] = "ca*".to_owned(),
        want: r#"the cross-check same gives the test "ca*", which is neither a test's name nor a pattern, where a cross-check gives each of its tests by one or the other"#,
    },
    ByHand {
        edit: |r| cross_check(r).tests[1] = "evaluate".to_owned(),
        want: "the cross-check same gives the test evaluate twice, where a cross-check gives each of its tests once",
    },
    ByHand {
        edit: |r| cross_check(r).tests[1] = "*-iterative".to_owned(),
        want: "the cross-check same gives evaluate and *-iterative, a name and a pattern, where a cross-check gives every test by name or every test by pattern",
    },
    ByHand {
        edit: |r| cross_check(r).tests = strs(&["*", "*-iterative"]),
        want: "the cross-check same gives * first, where the first pattern picks the tests the cross-check pairs and * would pick every test",
    },
    ByHand {
        edit: |r| cross_check(r).files[1] = String::new(),
        want: "the cross-check same lists a file with no name, where each file a cross-check compares has a path",
    },
    ByHand {
        edit: |r| cross_check(r).files[1] = "error.txt".to_owned(),
        want: "the cross-check same lists the file error.txt twice, where a cross-check lists each file it compares once",
    },
];

/// `s` with its first `old` replaced by `new`. Go: strings.Replace with n
/// 1.
fn replace1(s: &str, old: &str, new: &str) -> String {
    s.replacen(old, new, 1)
}

/// TestParseAny: a registry of today's format reads in today's form; one
/// with a key no format has, without a corpus root or with a null one, is
/// no registry; and a format older than Oldest or newer than Format is a
/// FormatError that names it. Oldest is Format, so no test here gives
/// ParseAny a registry of an older format it reads, with or without a key
/// a later format added: none exists until a format after Oldest adds one.
/// Parse still reads Format alone. ParseAny refuses what Parse refuses:
/// each of byHand's edits breaks one of Parse's checks, each check is
/// broken by one of them, and an edited registry, given at each format that
/// has the key the check reads, is refused with the check's error.
#[test]
fn test_parse_any() {
    let now = Registry {
        corpus_root: CorpusRoot::workspace_root(),
        codes: true,
        positions: true,
        suites: vec![Suite {
            name: "evaluate".to_owned(),
            classifier: Some(Classifier {
                name: "div-zero".to_owned(),
                description: "Divides by zero.".to_owned(),
            }),
            corpora: strs(&["csv"]),
            paths: vec![Path {
                corpus: "csv".to_owned(),
                converters: strs(&["import"]),
            }],
            probe: Some(true),
            outputs: vec![Output {
                pattern: "error.txt".to_owned(),
                description: "Why it fails.".to_owned(),
                inputs: INPUTS_POSITIONS.to_owned(),
            }],
            ..Suite::default()
        }],
        converters: vec![Converter {
            name: "import".to_owned(),
            file: true,
            product_files: vec![Output {
                pattern: "sheet/*".to_owned(),
                description: "A cell.".to_owned(),
                inputs: INPUTS_FUNC.to_owned(),
            }],
            corpora: strs(&["csv"]),
            paths: vec![Path {
                corpus: "csv".to_owned(),
                converters: Vec::new(),
            }],
            ..Converter::default()
        }],
        checks: Some(vec![check("codes", "Lists the codes.")]),
        ..Registry::default()
    };
    let g = parse_any(&now.marshal()).unwrap_or_else(|err| panic!("format {FORMAT}: {}", err));
    assert!(
        g.marshal() == now.marshal()
            && g.checks.as_ref().map(Vec::len) == Some(1)
            && g.suites[0].probe == Some(true),
        "format {FORMAT}: got {g:?}"
    );

    let now_data = String::from_utf8(now.marshal()).expect("a registry is UTF-8");
    for (data, want) in [
        // The decoder's text is serde_json's, where Go's is encoding/json's
        // (`json: unknown field "later"`). Both name the field.
        (
            replace1(
                &now_data,
                r#""corpusRoot": ".","#,
                r#""corpusRoot": ".", "later": 1,"#,
            ),
            "it is not a registry: unknown field `later`",
        ),
        // A registry names its corpus root, as Peek requires.
        (
            replace1(&now_data, r#""corpusRoot": ".","#, ""),
            "it is not a registry: it names no corpus root",
        ),
        (
            replace1(&now_data, r#""corpusRoot": ".","#, r#""corpusRoot": null,"#),
            "it is not a registry: it names no corpus root",
        ),
        (
            format!(r#"{{"format": {FORMAT}, "corpusRoot": null}}"#),
            "it is not a registry: it names no corpus root",
        ),
        (
            r#"{"format": 0}"#.to_owned(),
            "it is not a registry: it holds no format version",
        ),
        (
            r#"{"format": 0, "corpusRoot": {"go": "."}}"#.to_owned(),
            "it is not a registry: it holds no format version",
        ),
        ("[]".to_owned(), "it is not a registry"),
    ] {
        match parse_any(data.as_bytes()) {
            Err(err) if err.to_string().starts_with(want) => {}
            got => panic!(
                "{:.60}…: got {:?}, want {want:?}",
                data,
                got.err().map(|e| e.to_string())
            ),
        }
    }
    // A format outside those ParseAny reads is a FormatError, whatever
    // else the registry has, a corpus root of another type included, and a
    // format one below Oldest included.
    for format in [1, OLDEST - 1, FORMAT + 1] {
        let data = replace1(
            &now_data,
            &format!(r#""format": {FORMAT}"#),
            &format!(r#""format": {format}"#),
        );
        for data in [
            data,
            format!(r#"{{"format": {format}}}"#),
            format!(r#"{{"format": {format}, "corpusRoot": {{"go": "."}}}}"#),
        ] {
            let err = parse_any(data.as_bytes()).expect_err("a format ParseAny doesn't read");
            assert_eq!(
                format_error_of(&err),
                Some(format),
                "format {format}: got {}, want a FormatError",
                err
            );
        }
    }

    // ParseAny refuses what Parse refuses. parseNow's registry, and each
    // of byHand's edits of it, is given at each format, with only the keys
    // of that format.
    let keys = format_keys();
    let at = |r: &Registry, f: i64| -> Vec<u8> {
        let data = json::marshal(r).expect("a Registry always encodes");
        let v: Value = serde_json::from_slice(&data).expect("a Registry encodes as JSON");
        let Value::Object(mut m) = shape(&v, "", &|k| keys[&f].iter().any(|h| h == k), "") else {
            panic!("a registry is an object");
        };
        m.insert("format".to_owned(), Value::from(f));
        json::marshal(&Value::Object(m)).expect("JSON values encode")
    };
    let base = parse_now();
    for f in OLDEST..=FORMAT {
        if let Err(err) = parse_any(&at(&base, f)) {
            panic!("parseNow's registry, at format {f}: {}", err);
        }
    }
    // Each of byHand's edits breaks one of Parse's checks, and each check
    // is broken by one of them, so that every check is tried at every
    // format.
    let mut broken = vec![false; PARSE_CHECKS.len()];
    for e in BY_HAND {
        let mut r = parse(&base.marshal()).expect("parseNow's registry parses");
        (e.edit)(&mut r);
        let by: Vec<usize> = PARSE_CHECKS
            .iter()
            .enumerate()
            .filter(|(_, c)| (c.check)(&r).is_err())
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            by.len(),
            1,
            "the registry edited by hand that Parse refuses with {:?} breaks {} of Parse's checks, where each of byHand's edits breaks one",
            e.want,
            by.len()
        );
        let c = &PARSE_CHECKS[by[0]];
        broken[by[0]] = true;
        let want = (c.check)(&r)
            .expect_err("the edit breaks the check")
            .to_string();
        let since = CHECK_SINCE
            .iter()
            .find(|(name, _)| *name == c.name)
            .map_or(OLDEST, |&(_, f)| f.max(OLDEST));
        for f in since..=FORMAT {
            let got = parse_any(&at(&r, f)).err().map(|e| e.to_string());
            assert_eq!(
                got.as_deref(),
                Some(want.as_str()),
                "a format {f} registry, edited by hand to break {}",
                c.name
            );
        }
    }
    for (i, c) in PARSE_CHECKS.iter().enumerate() {
        assert!(
            broken[i],
            "none of byHand's edits breaks {}: give byHand an edit that breaks it alone.",
            c.name
        );
    }
}

/// The format that added the key one of Parse's checks reads, for each
/// check of a key a format after Oldest added. A registry of an older
/// format has no such key, so no edit of it breaks the check. No format
/// after Oldest adds a key yet. Go: checkSince.
const CHECK_SINCE: &[(&str, i64)] = &[];

/// The file that holds format `f`'s key paths: Go's testdata, read from the
/// Go tree, as every golden of Go's is. Go: keysFile.
fn keys_file(f: i64) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../internal/registry/testdata")
        .join(format!("keys-{f}.txt"))
}

/// The key paths of each format from [`OLDEST`] to [`FORMAT`], as
/// `testdata/keys-<N>.txt` holds them. Go: formatKeys.
fn format_keys() -> BTreeMap<i64, Vec<String>> {
    (OLDEST..=FORMAT)
        .map(|f| {
            let data = std::fs::read_to_string(keys_file(f)).expect("the format's keys");
            (f, data.split_whitespace().map(str::to_owned).collect())
        })
        .collect()
}

/// The SHA-256 sum of `testdata/keys-<N>.txt` for each format N from
/// [`OLDEST`] to today's. A format that is no longer today's is history:
/// some commit of main holds registries of it, and its keys never change.
/// Today's keys change only with its sum, by hand. Go: keySums.
const KEY_SUMS: &[(i64, &str)] = &[(
    16,
    "2cab0b66139de7935b49b4f8142acc38c00843f89b3ff2c8fbf50d544eb5923f",
)];

/// TestFormatKeys: testdata/keys-<N>.txt holds the key paths of a registry
/// of format N, as encoding/json writes them, each written while its format
/// was today's, and recorded by its sum in keySums, today's too. ParseAny's
/// added table is what they say each format added. No format drops a key
/// an older one holds. A key a format adds, whose parent the format before
/// it holds, is in added, at that format. A registry of each format, holding
/// every key its format holds, reads, and with any key a later format
/// added, null or not, is refused as no registry, by that key and the
/// format that added it. Oldest is Format, so added is empty and that last
/// refusal runs for no key, until a format after Oldest adds one.
///
/// Go's HYPERCASE_UPDATE_GOLDEN=1 writes today's format's keys. The keys
/// here are Go's, which nothing here writes: today's format's keys must be
/// those the registry's encoding writes.
#[test]
fn test_format_keys() {
    let now = key_paths::<Registry>().join("\n") + "\n";
    let sums: BTreeMap<i64, &str> = KEY_SUMS.iter().copied().collect();
    let mut keys: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for f in OLDEST..=FORMAT {
        let data = std::fs::read(keys_file(f))
            .unwrap_or_else(|err| panic!("{}: {err}", keys_file(f).display()));
        if f == FORMAT {
            assert!(
                data == now.as_bytes(),
                "a registry's keys are not those of format {FORMAT} (-{} +today):\n{}\nA change to them is a new format.",
                keys_file(f).display(),
                diff::lines(&data, now.as_bytes())
            );
        }
        let sum: String = Sha256::digest(&data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        match sums.get(&f) {
            None => panic!(
                "keySums has no sum of format {f}'s keys, {}.\nGive keySums {f}: {sum:?}.",
                keys_file(f).display()
            ),
            Some(want) => assert_eq!(
                &sum,
                want,
                "{} changed: keySums has the sum {want}, where the file's is {sum}.\nRestore the keys whose sum keySums records. A change to a registry's keys is a new format.",
                keys_file(f).display()
            ),
        }
        keys.insert(
            f,
            String::from_utf8_lossy(&data)
                .split_whitespace()
                .map(str::to_owned)
                .collect(),
        );
    }
    for f in sums.keys() {
        assert!(
            (OLDEST..=FORMAT).contains(f),
            "keySums has a sum for format {f}, and records sums only for the formats from Oldest, {OLDEST}, to today's, {FORMAT}."
        );
    }

    let mut adds: Vec<(i64, String)> = Vec::new();
    for f in OLDEST + 1..=FORMAT {
        for k in &keys[&(f - 1)] {
            assert!(
                keys[&f].contains(k),
                "format {f} drops {k}, which format {} holds: ParseAny reads format {} in today's form, which refuses it.",
                f - 1,
                f - 1
            );
        }
        for k in &keys[&f] {
            let p = parent_key(k);
            if !keys[&(f - 1)].contains(k) && (p.is_empty() || keys[&(f - 1)].contains(&p)) {
                adds.push((f, k.clone()));
            }
        }
    }
    let table: Vec<(i64, String)> = ADDED.iter().map(|a| (a.format, a.key.to_owned())).collect();
    assert_eq!(
        table, adds,
        "added holds the left, and the formats' keys say each format added the right, in format order.\nGive added each key a format adds, whose parent the format before it holds, at that format."
    );

    // A registry that holds every key, and that the update could have
    // written, so that ParseAny's checks of what it holds pass: its
    // converter is named apart from its suite, the suite's path and the
    // hypothesis's predicate's pass through the converter, each output
    // declaration records one of the statements of Inputs, and the
    // cross-check is a check of its own, of two tests, since no check is
    // both a hypothesis and a cross-check.
    let mut g = Registry::populated();
    g.converters[0].name = "y".to_owned();
    g.converters[0].paths[0].converters = Vec::new();
    g.suites[0].paths[0].converters = strs(&["y"]);
    hypothesis(&mut g)
        .predicate
        .as_mut()
        .expect("a populated predicate")
        .paths[0]
        .converters = strs(&["y"]);
    g.suites[0].outputs[0].inputs = INPUTS_ALL.to_owned();
    g.converters[0].outputs[0].inputs = INPUTS_ALL.to_owned();
    g.converters[0].product_files[0].inputs = INPUTS_ALL.to_owned();
    let checks = g.checks.as_mut().expect("populated checks");
    checks[0].cross_check = None;
    checks.push(Check {
        cross_check: Some(CrossCheck {
            tests: strs(&["x", "y"]),
            files: strs(&["x"]),
        }),
        ..check("z", "x")
    });
    let full: Value = serde_json::from_slice(&g.marshal()).expect("a registry is JSON");
    for f in OLDEST..=FORMAT {
        let holds = |more: &str, k: &str| {
            keys[&f].iter().any(|h| h == k)
                || !more.is_empty()
                    && (k == more
                        || k.starts_with(&format!("{more}."))
                        || k.starts_with(&format!("{more}[].")))
        };
        let reg = |more: &str, null: &str| -> Vec<u8> {
            let Value::Object(mut m) = shape(&full, "", &|k| holds(more, k), null) else {
                panic!("a registry is an object");
            };
            m.insert("format".to_owned(), Value::from(f));
            json::marshal(&Value::Object(m)).expect("JSON values encode")
        };
        match parse_any(&reg("", "")) {
            Ok(g) if g.format == f => {}
            got => panic!(
                "a format {f} registry that holds every key of its format: got {:?}",
                got.map_err(|e| e.to_string())
            ),
        }
        for (format, key) in &adds {
            let p = parent_key(key);
            if *format <= f || !p.is_empty() && !keys[&f].contains(&p) {
                continue;
            }
            let want = format!(
                "it is not a registry: it holds format {f}, and {key}, which format {format} added"
            );
            for null in ["", key.as_str()] {
                assert_eq!(
                    parse_any(&reg(key, null)).err().map(|e| e.to_string()),
                    Some(want.clone()),
                    "a format {f} registry that holds {key} (null: {})",
                    !null.is_empty()
                );
            }
        }
    }
}

/// The key path of the key that holds `k`, or `""` for a key of the
/// registry itself. Go: parentKey.
fn parent_key(k: &str) -> String {
    match k.rfind('.') {
        None => String::new(),
        Some(i) => k[..i].strip_suffix("[]").unwrap_or(&k[..i]).to_owned(),
    }
}

/// `v` holding only the keys that `holds` holds, and null for the key
/// `null` names. A list keeps its length, an empty one included, and a key
/// that holds null keeps it. Go: shape.
// STACK: recursion as deep as the value's nesting.
fn shape(v: &Value, prefix: &str, holds: &dyn Fn(&str) -> bool, null: &str) -> Value {
    match v {
        Value::Object(src) => {
            let mut m = serde_json::Map::new();
            for (k, c) in src {
                let p = format!("{prefix}{k}");
                if !holds(&p) {
                    continue;
                }
                let kept = match c {
                    _ if p == null => Value::Null,
                    Value::Null => Value::Null,
                    Value::Array(_) => shape(c, &format!("{p}[]."), holds, null),
                    _ => shape(c, &format!("{p}."), holds, null),
                };
                m.insert(k.clone(), kept);
            }
            Value::Object(m)
        }
        Value::Array(l) => Value::Array(l.iter().map(|c| shape(c, prefix, holds, null)).collect()),
        _ => v.clone(),
    }
}

/// TestPeek: a registry's corpus root is read whatever its format, an older
/// or a newer one's included, so a reader can leave another root's registry
/// unread. Its update variable is read too, and is "" when it holds none.
#[test]
fn test_peek() {
    let newer = format!(
        r#"{{"format": {}, "corpusRoot": "step09", "rootPackage": true, "a field of a later hypercase": {{}}}}"#,
        FORMAT + 1
    );
    let today = Registry {
        corpus_root: CorpusRoot::workspace_root(),
        update_var: "Y".to_owned(),
        ..Registry::default()
    }
    .marshal();
    for (data, root, update_var) in [
        (OLDER_DATA.as_bytes(), "step05", "X"),
        (&today[..], ".", "Y"),
        (newer.as_bytes(), "step09", ""),
    ] {
        let shown = String::from_utf8_lossy(data);
        let h = peek(data).unwrap_or_else(|err| panic!("Peek({shown:.40}…): {}", err));
        assert!(
            h.corpus_root.as_str() == root && h.update_var == update_var,
            "Peek({shown:.40}…) = {h:?}; want the corpus root {root} and the update variable {update_var:?}"
        );
    }
    let h = peek(newer.as_bytes()).expect("a newer format's head");
    assert!(
        h.format == FORMAT + 1 && h.root_package,
        "Peek of a newer format = {h:?}"
    );

    let err = peek(format!(r#"{{"format": {}}}"#, FORMAT + 1).as_bytes())
        .expect_err("a newer format that names no corpus root");
    assert_eq!(
        format_error_of(&err),
        Some(FORMAT + 1),
        "a newer format that names no corpus root: got {}, want a FormatError",
        err
    );
    let null = format!(r#"{{"format": {FORMAT}, "corpusRoot": null}}"#);
    for bad in [
        r#"{"format": 1}"#,
        r#"{"format": 3, "corpusRoot": 7}"#,
        null.as_str(),
        "not json",
    ] {
        match peek(bad.as_bytes()) {
            Err(err) if err.to_string().starts_with("it is not a registry") => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry",
                got.map_err(|e| e.to_string())
            ),
        }
    }
}

/// [`parse`] or [`parse_any`].
type ParseFn = fn(&[u8]) -> Result<Registry, jenny::Error>;

/// TestCorpusRoot: a registry whose corpus root isn't a slash path relative
/// to the workspace root that [`valid_path`](jenny::fs::valid_path) accepts,
/// "" or "./" or "sheets/", is refused as no registry by Parse, ParseAny
/// and Peek, so no reader takes it for another corpus root's
/// (sdboyer/hypercase#105). So is one that names no corpus root
/// (sdboyer/hypercase#106), and one of a newer format whose corpus root
/// Peek can't read is a FormatError, as one that names none is.
#[test]
fn test_corpus_root() {
    let now = String::from_utf8(parse_now().marshal()).expect("a registry is UTF-8");
    for bad in ["", "./", "sheets/"] {
        let data = replace1(
            &now,
            r#""corpusRoot": ".""#,
            &format!(r#""corpusRoot": {}"#, quote(bad)),
        );
        let want = format!(
            "it is not a registry: the corpus root {} isn't a slash path relative to the workspace root, such as walkthrough/step05",
            quote(bad)
        );
        let parsers: [(&str, ParseFn); 2] = [("Parse", parse), ("ParseAny", parse_any)];
        for (name, parse) in parsers {
            match parse(data.as_bytes()) {
                Err(err) if err.to_string() == want => {}
                got => panic!(
                    "{name} with the corpus root {bad:?}: got {:?}, want it refused: {want}",
                    got.map(|g| g.corpus_root).map_err(|e| e.to_string())
                ),
            }
        }
        match peek(data.as_bytes()) {
            Err(err) if err.to_string() == want => {}
            got => panic!(
                "Peek with the corpus root {bad:?}: got {:?}, want it refused: {want}",
                got.map(|h| h.corpus_root).map_err(|e| e.to_string())
            ),
        }
        let newer = format!(
            r#"{{"format": {}, "corpusRoot": {}}}"#,
            FORMAT + 1,
            quote(bad)
        );
        let got = peek(newer.as_bytes());
        assert!(
            got.as_ref()
                .is_err_and(|err| format_error_of(err) == Some(FORMAT + 1)),
            "Peek of a newer format with the corpus root {bad:?}: got {:?}, want a FormatError",
            got.map(|h| h.corpus_root).map_err(|e| e.to_string())
        );
    }
    let rootless = replace1(&now, r#""corpusRoot": ".","#, "");
    assert!(
        rootless != now,
        "the registry names no corpus root to remove"
    );
    let parsers: [(&str, ParseFn); 2] = [("Parse", parse), ("ParseAny", parse_any)];
    for (name, parse) in parsers {
        match parse(rootless.as_bytes()) {
            Err(err) if err.to_string() == "it is not a registry: it names no corpus root" => {}
            got => panic!(
                "{name} with no corpusRoot: got {:?}, want it refused",
                got.map(|g| g.corpus_root).map_err(|e| e.to_string())
            ),
        }
    }
}

/// TestDeclarations: a registry declares the corpora of each suite over the
/// raw input, in the suites' order, then each corpus type's Dir, with its
/// type. A suite over a corpus type declares nothing.
#[test]
fn test_declarations() {
    let suite = |name: &str, consumes: &str, corpora: &[&str]| Suite {
        name: name.to_owned(),
        consumes: consumes.to_owned(),
        corpora: strs(corpora),
        ..Suite::default()
    };
    let r = Registry {
        types: vec![
            Type {
                dir: "sheet".to_owned(),
                ..Type::default()
            },
            Type {
                dir: "grid".to_owned(),
                ..Type::default()
            },
        ],
        suites: vec![
            suite("count", RAW_INPUT, &["csv"]),
            suite("evaluate", "example.com/m.Sheet", &["sheet", "book"]),
            suite("tally", RAW_INPUT, &["loose"]),
        ],
        ..Registry::default()
    };
    let mut got = Vec::new();
    for d in r.declarations() {
        let Some(t) = d.r#type else {
            got.push(format!("{} (raw)", d.dir));
            continue;
        };
        let i = r
            .types
            .iter()
            .position(|ct| ct.dir == d.dir)
            .unwrap_or_else(|| {
                panic!(
                    "the declaration of {} has a type, and no corpus type of the registry has that Dir",
                    d.dir
                )
            });
        assert!(
            std::ptr::eq(t, &r.types[i]),
            "the declaration of {} points at another type than the registry's {}",
            d.dir,
            d.dir
        );
        got.push(d.dir.clone());
    }
    assert_eq!(got, ["csv (raw)", "loose (raw)", "sheet", "grid"]);
}

/// TestFindFS: registries are found in every directory a package of the
/// workspace may be in, and nowhere else. Go's are where go list ./...
/// looks, skipping vendor and the directories whose names start with . or
/// _; here the walk skips target, and no directory by its name's start, and
/// a manifest marks a nested workspace only with a workspace table, so a
/// member package's directory is walked.
#[test]
fn test_find_fs() {
    let reg = "{}\n";
    let files = [
        ("Cargo.toml", "[workspace]\nmembers = [\"member\"]\n"),
        ("testdata/hypercase.json", reg),
        ("a/testdata/hypercase.json", reg),
        ("a/b/testdata/hypercase.json", reg),
        ("testdata/c/testdata/hypercase.json", reg),
        ("target/v/testdata/hypercase.json", reg),
        (".hidden/testdata/hypercase.json", reg),
        ("_skip/testdata/hypercase.json", reg),
        ("nested/Cargo.toml", "[workspace]\n"),
        ("nested/testdata/hypercase.json", reg),
        ("member/Cargo.toml", "[package]\nname = \"member\"\n"),
        ("member/testdata/hypercase.json", reg),
        ("dir/testdata/hypercase.json/x", reg), // a directory, not a registry
    ];
    let fsys = View::new(
        files
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
            .collect(),
    );
    let (pkgs, err) = find_fs(&fsys);
    if let Some(err) = err {
        panic!("{}", err.to_string());
    }
    let got: Vec<&str> = pkgs.iter().map(|p| p.dir()).collect();
    assert_eq!(got, [".", ".hidden", "_skip", "a", "a/b", "member"]);
    let paths: Vec<String> = pkgs.iter().map(path_of).collect();
    assert_eq!(
        paths,
        [
            "testdata/hypercase.json",
            ".hidden/testdata/hypercase.json",
            "_skip/testdata/hypercase.json",
            "a/testdata/hypercase.json",
            "a/b/testdata/hypercase.json",
            "member/testdata/hypercase.json",
        ],
        "the registries' paths"
    );
}

/// [`find`] gives each registry's file and package directory under the
/// workspace root, as OS paths. Go has no test of its own of Find.
#[test]
fn test_find() {
    let root = TempDir::new();
    write(&root.join("Cargo.toml"), b"[workspace]\n");
    write(&root.join("testdata/hypercase.json"), b"{}\n");
    write(&root.join("a/b/testdata/hypercase.json"), b"{}\n");
    let (found, err) = find(root.path());
    assert!(err.is_none(), "{:?}", err.map(|e| e.to_string()));
    let got: Vec<(String, String)> = found.into_iter().map(|f| (f.path, f.pkg)).collect();
    assert_eq!(
        got,
        [
            (root.join("testdata/hypercase.json"), root.path().to_owned()),
            (root.join("a/b/testdata/hypercase.json"), root.join("a/b")),
        ]
    );
}

/// [`has_test_file`]: a package has tests when it holds a manifest and a
/// file in its tests directory whose name ends in `.rs`, Cargo's facts
/// that stand for Go's `_test.go` file beside the package's others. Go has
/// no test of its own of HasTestFile.
#[test]
fn test_has_test_file() {
    let root = TempDir::new();
    write(&root.join("tested/Cargo.toml"), b"[package]\n");
    write(&root.join("tested/tests/calc_test.rs"), b"");
    write(&root.join("bare/Cargo.toml"), b"[package]\n");
    mkdir_all(&root.join("bare/tests/calc.rs"));
    write(&root.join("bare/tests/notes.txt"), b"");
    write(&root.join("bare/src/lib.rs"), b"");
    write(&root.join("loose/tests/calc_test.rs"), b"");
    for (dir, want) in [
        ("tested", true),
        ("bare", false),
        ("loose", false),
        ("missing", false),
    ] {
        assert_eq!(has_test_file(&root.join(dir)), want, "has_test_file({dir})");
    }
}

/// [`RAW_INPUT`] is the name [`type_name`] gives the raw input view's type,
/// as every type a registry names is named: a suite over [`View`] records
/// it. Go's RawInput is the name Go's hypercase gives fs.FS.
#[test]
fn test_raw_input() {
    assert_eq!(RAW_INPUT, type_name::<View>());
}

/// TestVariantFlaws: a perturbation's variant states what the perturbation
/// gives, then what it keeps that the base states, in the base's order; a
/// base that states a flaw the perturbation neither gives nor keeps is
/// declined, and its variant states nothing.
#[test]
fn test_variant_flaws() {
    let none: &[&str] = &[];
    for (name, gives, keeps, base, want_flaws, want_neither) in [
        (
            "gives",
            &["circular"][..],
            none,
            none,
            &["circular"][..],
            none,
        ),
        (
            "keeps in the base's order",
            &["x"],
            &["b", "a", "c"],
            &["a", "b"],
            &["x", "a", "b"],
            none,
        ),
        (
            "a given flaw the base states",
            &["a"],
            &["b"],
            &["b", "a"],
            &["a", "b"],
            none,
        ),
        (
            "declines",
            &["circular"],
            &["a"],
            &["a", "dangling", "z"],
            none,
            &["dangling", "z"],
        ),
    ] {
        let (flaws, neither) = variant_flaws(&strs(gives), &strs(keeps), &strs(base));
        assert_eq!(
            (flaws, neither),
            (strs(want_flaws), strs(want_neither)),
            "{name}: VariantFlaws"
        );
    }
}

/// TestOneMatch: the one pattern that matches a path is the one that
/// decides it; with none, or more than one, none does. A pattern that
/// isn't one in the syntax of path.Match matches nothing. Go's -1 is
/// `None`.
#[test]
fn test_one_match() {
    let none: &[&str] = &[];
    for (patterns, path, want) in [
        (none, "values.txt", None),
        (&["values.txt"][..], "values.txt", Some(0)),
        (&["error.txt", "values.txt"], "values.txt", Some(1)),
        (&["error.txt"], "values.txt", None),
        (&["values.txt", "*.txt"], "values.txt", None),
        (&["*.txt"], "tables/a.txt", None),
        (&["tables/*.csv", "*.txt"], "tables/a.csv", Some(0)),
        (&["[", "values.txt"], "values.txt", Some(1)),
    ] {
        assert_eq!(
            one_match(patterns, path),
            want,
            "one_match({patterns:?}, {path:?})"
        );
    }
}
