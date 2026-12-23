// Ported from github.com/sdboyer/hypercase/internal/registry/registry_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::cell::Cell;
use std::path::PathBuf;

use jenny::fs::{DirEntry, FileInfo, Fs, PathError};
use jenny::quote::quote;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    Check, Converter, CrossCheck, FORMAT, FormatError, Hypothesis, INPUTS_ALL, INPUTS_FUNC,
    INPUTS_NONE, INPUTS_POSITIONS, IssueLink, Output, PARSE_CHECKS, Path, Perturbation, Predicate,
    Prediction, Property, RAW_INPUT, Refusal, Registry, SetFailure, Suite, Type, find_fs,
    has_test_file, one_match, parse, path_of, peek, read_set, variant_flaws,
};
use crate::archive::View;
use crate::internal::registrytest::{Populated, key_paths};
use crate::internal::root::CorpusRoot;
use crate::internal::testutil::{TempDir, write};
use crate::internal::{diff, json, osfs};
use crate::toolchain::LANG;

/// A registry of an older format, whose head [`peek`] reads. Go:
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

    // Each of byHand's edits breaks one of Parse's checks, and each check
    // is broken by one of them, so every check is tried.
    let mut broken = vec![false; PARSE_CHECKS.len()];
    for e in BY_HAND {
        let mut r = parse(&marshaled).expect("parseNow's registry parses");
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
        broken[by[0]] = true;
    }
    for (i, c) in PARSE_CHECKS.iter().enumerate() {
        assert!(
            broken[i],
            "none of byHand's edits breaks {}: give byHand an edit that breaks it alone.",
            c.name
        );
    }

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

    for (data, want) in [
        (OLDER_DATA.to_owned(), 1),
        (format!(r#"{{"format": {}}}"#, FORMAT + 1), FORMAT + 1),
    ] {
        let err = parse(data.as_bytes()).expect_err("another format is refused");
        assert_eq!(
            format_error_of(&err),
            Some(want),
            "format {want}: got {}, want a FormatError",
            err
        );
    }

    for bad in [
        r#"{"format": 0}"#.to_owned(),
        r#"{"updateVar": "X"}"#.to_owned(),
        r#"{"format": "3"}"#.to_owned(),
        format!(r#"{{"format": {FORMAT}, "a field this hypercase doesn't know": []}}"#),
        "[]".to_owned(),
    ] {
        match parse(bad.as_bytes()) {
            Err(err)
                if err.to_string().starts_with("it is not a registry")
                    && format_error_of(&err).is_none() => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry",
                got.err().map(|e| e.to_string())
            ),
        }
    }
    // These record a known gap, hypercase#222: parse reads the head as peek
    // does, the format with the update variable, the corpus root and the
    // root package, as Go's Parse does, so a registry with one of those of
    // another type is no registry, whatever its format, a newer or an older
    // one included. What is right is that the format is read alone first: a
    // format other than this one is a FormatError whatever the types of the
    // rest of the head, and one with no format is refused as having none.
    // Once hypercase#222 is fixed, make these cases require that.
    for bad in [
        format!(
            r#"{{"format": {}, "corpusRoot": {{"go": "."}}}}"#,
            FORMAT + 1
        ),
        format!(
            r#"{{"format": {}, "updateVar": {{"go": "X"}}}}"#,
            FORMAT + 1
        ),
        format!(r#"{{"format": {}, "rootPackage": "yes"}}"#, FORMAT + 1),
        r#"{"format": 1, "corpusRoot": {"go": "."}}"#.to_owned(),
        r#"{"format": 0, "corpusRoot": {"go": "."}}"#.to_owned(),
    ] {
        match parse(bad.as_bytes()) {
            Err(err)
                if err.to_string().starts_with("it is not a registry")
                    && format_error_of(&err).is_none() => {}
            got => panic!(
                "{bad}: got {:?}, where today it is refused as no registry (hypercase#222). If hypercase#222 is fixed, make this case require what it decides.",
                got.err().map(|e| e.to_string())
            ),
        }
    }
    // A registry whose corpus root Peek reads, and that gives no format
    // version, is no registry, and no FormatError.
    for bad in [
        r#"{"format": 0, "corpusRoot": "."}"#,
        r#"{"format": -1, "corpusRoot": "."}"#,
        r#"{"corpusRoot": "."}"#,
    ] {
        match parse(bad.as_bytes()) {
            Err(err) if err.to_string() == "it is not a registry: it holds no format version" => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry, for no format version",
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
        lang: LANG.rust.to_owned(),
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
        edit: |r| r.lang = "Go".to_owned(),
        want: r#"the registry records the language "Go", where the language of the hypercase that wrote it follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter"#,
    },
    ByHand {
        edit: |r| r.lang = String::new(),
        want: r#"the registry records the language "", where the language of the hypercase that wrote it follows the naming rule,"#,
    },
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

/// The file of today's format's key paths: Go's testdata, read from the
/// Go tree, as every golden of Go's is. Go: keysFile.
fn keys_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../internal/registry/testdata")
        .join(format!("keys-{FORMAT}.txt"))
}

/// The SHA-256 sum of [`keys_file`]. Today's keys change only with it, by
/// hand: once a commit of main has today's format, a change to its keys
/// is a new format, which only the person changing them knows, so no
/// update rewrites the sum. Go: keysSum.
const KEYS_SUM: &str = "2a7390c0973e991d2caa7be7550efaf59f96049d6c9be51b91aedf5f89d42999";

/// TestFormatKeys: testdata/keys-<N>.txt lists the key paths of a registry
/// of today's format, N, as encoding/json writes them, recorded by its sum
/// in [`KEYS_SUM`], so a change to a registry's keys is a new format, and a
/// registry with every key reads.
///
/// Go's HYPERCASE_UPDATE_GOLDEN=1 writes the keys. The keys here are Go's,
/// which nothing here writes: they must be those the registry's encoding
/// writes.
#[test]
fn test_format_keys() {
    let now = key_paths::<Registry>().join("\n") + "\n";
    let data =
        std::fs::read(keys_file()).unwrap_or_else(|err| panic!("{}: {err}", keys_file().display()));
    assert!(
        data == now.as_bytes(),
        "a registry's keys are not those of format {FORMAT} (-{} +today):\n{}\nA change to them is a new format.",
        keys_file().display(),
        diff::lines(&data, now.as_bytes())
    );
    let sum: String = Sha256::digest(&data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(
        sum,
        KEYS_SUM,
        "{} changed: KEYS_SUM is {KEYS_SUM}, the sum of today's format's keys, where the file's is {sum}.\nA change to a registry's keys is a new format.",
        keys_file().display()
    );

    // A registry with every key, and that the update could have written, so
    // that Parse's checks of what it records pass: its converter is named apart
    // from its suite, the suite's path and the hypothesis's predicate's pass
    // through the converter, each output declaration records one of the
    // statements of Inputs, and the cross-check is a check of its own, of two
    // tests, since no check is both a hypothesis and a cross-check.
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
    if let Err(err) = parse(&g.marshal()) {
        panic!("a registry with every key of format {FORMAT}: {err}");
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

/// TestCorpusRoot: a registry whose corpus root isn't a slash path relative
/// to the workspace root that [`valid_path`](jenny::fs::valid_path) accepts,
/// "" or "./" or "sheets/", is refused as no registry by Parse and Peek, so
/// no reader takes it for another corpus root's (sdboyer/hypercase#105).
/// So is one that names no corpus root (sdboyer/hypercase#106), and one of
/// a newer format whose corpus root Peek can't read is a FormatError, as
/// one that names none is.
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
        match parse(data.as_bytes()) {
            Err(err) if err.to_string() == want => {}
            got => panic!(
                "Parse with the corpus root {bad:?}: got {:?}, want it refused: {want}",
                got.map(|g| g.corpus_root).map_err(|e| e.to_string())
            ),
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
    match parse(rootless.as_bytes()) {
        Err(err) if err.to_string() == "it is not a registry: it names no corpus root" => {}
        got => panic!(
            "Parse with no corpusRoot: got {:?}, want it refused",
            got.map(|g| g.corpus_root).map_err(|e| e.to_string())
        ),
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

/// A view of `files`, each a slash path and its contents.
fn view(files: &[(&str, &[u8])]) -> View {
    View::new(
        files
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.to_vec()))
            .collect(),
    )
}

/// TestReadSet: a corpus root's set is its registries, each in a package
/// with tests, read whole, in their packages' order, and the corpus roots
/// of the others, read only by their heads, whatever their format, with or
/// without tests. A registry the set can't take refuses the set, each with
/// its reason, in their packages' order: one in a package with no tests,
/// one whose head can't be read, so its corpus root can't be told, one of
/// another format, and one Parse refuses. A package with tests is one with
/// a manifest whose tests directory has a `.rs` file, where Go's has a
/// `_test.go` file.
#[test]
fn test_read_set() {
    let now = parse_now().marshal();
    let newer = format!(
        r#"{{"format": {}, "corpusRoot": "step05", "a field of a later hypercase": {{}}}}"#,
        FORMAT + 1
    );
    let s = read_set(
        &view(&[
            ("Cargo.toml", b"[workspace]\n"),
            ("tests/x.rs", b""),
            ("testdata/hypercase.json", &now),
            ("a/Cargo.toml", b"[package]\n"),
            ("a/tests/x.rs", b""),
            ("a/testdata/hypercase.json", &now),
            ("b/Cargo.toml", b"[package]\n"),
            ("b/tests/x.rs", b""),
            ("b/testdata/hypercase.json", newer.as_bytes()),
            (
                "c/testdata/hypercase.json",
                br#"{"format": 1, "corpusRoot": "c"}"#,
            ),
            ("d/Cargo.toml", b"[package]\n"),
            ("d/tests/x.rs", b""),
            (
                "d/testdata/hypercase.json",
                br#"{"format": 1, "corpusRoot": "step05"}"#,
            ),
        ]),
        &CorpusRoot::workspace_root(),
    )
    .unwrap_or_else(|f| panic!("{f:?}"));
    let mut dirs = Vec::new();
    for g in &s.regs {
        dirs.push(g.package.dir());
        assert!(
            g.registry.marshal() == now,
            "the registry at {} reads as\n{}",
            g.path(),
            String::from_utf8_lossy(&g.registry.marshal())
        );
    }
    let others: Vec<&str> = s.others.iter().map(CorpusRoot::as_str).collect();
    assert!(
        dirs == [".", "a"] && s.root == CorpusRoot::workspace_root(),
        "the set of {} has the registries of {dirs:?}, want [\".\", \"a\"]",
        s.root.as_str()
    );
    assert_eq!(others, ["c", "step05"], "the other corpus roots");

    let mut edited = parse(&now).expect("parseNow's registry parses");
    (BY_HAND[0].edit)(&mut edited);
    let data = json::marshal(&edited).expect("a Registry always encodes");
    let got = read_set(
        &view(&[
            ("Cargo.toml", b"[workspace]\n"),
            ("testdata/hypercase.json", &now),
            ("a/Cargo.toml", b"[package]\n"),
            ("a/tests/x.rs", b""),
            ("a/testdata/hypercase.json", b"not json\n"),
            ("b/Cargo.toml", b"[package]\n"),
            ("b/tests/x.rs", b""),
            (
                "b/testdata/hypercase.json",
                br#"{"format": 1, "corpusRoot": "."}"#,
            ),
            ("c/Cargo.toml", b"[package]\n"),
            ("c/tests/x.rs", b""),
            ("c/testdata/hypercase.json", &now),
            ("d/Cargo.toml", b"[package]\n"),
            ("d/tests/x.rs", b""),
            ("d/testdata/hypercase.json", &data),
        ]),
        &CorpusRoot::workspace_root(),
    );
    let errs = match got {
        Err(SetFailure::Refused(errs)) if errs.len() == 4 => errs,
        got => panic!("read_set of a tree with four registries it can't take gave {got:?}"),
    };
    type Is = fn(&Refusal) -> bool;
    let cases: [(&str, Is); 4] = [
        ("testdata/hypercase.json", |why| {
            matches!(why, Refusal::NoTests)
        }),
        (
            "a/testdata/hypercase.json",
            |why| matches!(why, Refusal::Head(err) if err.to_string().starts_with("it is not a registry")),
        ),
        ("b/testdata/hypercase.json", |why| {
            matches!(why, Refusal::Parse(_)) && why.format_error().is_some_and(|fe| fe.format == 1)
        }),
        (
            "d/testdata/hypercase.json",
            |why| matches!(why, Refusal::Parse(err) if err.to_string().contains(BY_HAND[0].want)),
        ),
    ];
    for (i, (path, is)) in cases.iter().enumerate() {
        let e = &errs[i];
        let dir = jenny::fs::dir(&jenny::fs::dir(path)).to_owned();
        assert!(
            e.path() == *path && e.package.dir() == dir && is(&e.why),
            "refusal {i} is of {}, in {}, for {:?}; want one of {path}",
            e.path(),
            e.package.dir(),
            e.why
        );
    }

    // A registry, or a file of a package's that tells whether it has
    // tests, that the tree can't read fails read_set at once, as no
    // registry it refuses: the tree's reading is what is wrong. find_fs
    // reads each first, as it finds the registries: it states each
    // registry, and its walk lists each directory, and states and reads
    // each manifest. So the read that fails is the one after those.
    let good = view(&[
        ("Cargo.toml", b"[workspace]\n"),
        ("tests/x.rs", b""),
        ("testdata/hypercase.json", &now),
        ("a/Cargo.toml", b"[package]\n"),
        ("a/tests/x.rs", b""),
        ("a/testdata/hypercase.json", &now),
    ]);
    for (name, from, want) in [
        (
            "a/testdata/hypercase.json",
            2,
            "reading a/testdata/hypercase.json: open a/testdata/hypercase.json: permission denied",
        ),
        (
            "a/Cargo.toml",
            3,
            "reading a: open a/Cargo.toml: permission denied",
        ),
        ("a/tests", 2, "reading a: open a/tests: permission denied"),
    ] {
        let fsys = Failing {
            fs: &good,
            name,
            from,
            reads: Cell::new(0),
        };
        match read_set(&fsys, &CorpusRoot::workspace_root()) {
            Err(SetFailure::Reading(err)) if err.to_string() == want => {}
            got => panic!(
                "read_set of a tree that can't read {name} gave {got:?}, want {want:?} alone"
            ),
        }
    }
}

/// A tree whose reads of `name`, by read_file, read_dir or stat, fail from
/// its `from`th on, as permission denied. Go: failing, whose Open of name
/// fails so; Go's fs.ReadFile, fs.ReadDir and fs.Stat each open the file.
struct Failing<'a> {
    fs: &'a dyn Fs,
    name: &'a str,
    from: usize,
    reads: Cell<usize>,
}

impl Failing<'_> {
    fn fail(&self, name: &str) -> Result<(), jenny::Error> {
        if name == self.name {
            self.reads.set(self.reads.get() + 1);
            if self.reads.get() >= self.from {
                return Err(
                    PathError::new("open", name, jenny::Error::new("permission denied")).into(),
                );
            }
        }
        Ok(())
    }
}

impl Fs for Failing<'_> {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        self.fail(name)?;
        self.fs.read_file(name)
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        self.fail(name)?;
        self.fs.read_dir(name)
    }

    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        self.fail(name)?;
        self.fs.stat(name)
    }
}

/// [`has_test_file`]: a package has tests when it has a manifest, a
/// regular file, and a test target: a file in its tests directory whose
/// name ends in `.rs`, a directory there with a regular `main.rs`, or a
/// regular file a `[[test]]` table's path names, relative to the package
/// and inside the tree. These stand for Go's `_test.go` file beside the
/// package's others. A name in the tests directory that starts with a dot
/// is no test target, and one that starts with an underscore is one. A
/// manifest, a tests directory or a target's file of the wrong kind makes
/// no package with tests. Go has no test of its own of hasTestFile.
#[test]
fn test_has_test_file() {
    const TABLED: &[u8] =
        b"[package]\nname = \"t\"\n\n[[test]]\nname = \"it\"\npath = \"check/it.rs\"\n";
    let fsys = view(&[
        ("tested/Cargo.toml", b"[package]\n"),
        ("tested/tests/calc_test.rs", b""),
        ("bare/Cargo.toml", b"[package]\n"),
        ("bare/tests/calc.rs/x", b""),
        ("bare/tests/notes.txt", b""),
        ("bare/src/lib.rs", b""),
        ("loose/tests/calc_test.rs", b""),
        ("dirmanifest/Cargo.toml/x", b""),
        ("dirmanifest/tests/calc_test.rs", b""),
        ("filetests/Cargo.toml", b"[package]\n"),
        ("filetests/tests", b""),
        ("targetdir/Cargo.toml", b"[package]\n"),
        ("targetdir/tests/it/main.rs", b""),
        ("helpers/Cargo.toml", b"[package]\n"),
        ("helpers/tests/sub/helper.rs", b""),
        ("dotfile/Cargo.toml", b"[package]\n"),
        ("dotfile/tests/.z.rs", b""),
        ("dotmain/Cargo.toml", b"[package]\n"),
        ("dotmain/tests/.y/main.rs", b""),
        ("underfile/Cargo.toml", b"[package]\n"),
        ("underfile/tests/_w.rs", b""),
        ("undermain/Cargo.toml", b"[package]\n"),
        ("undermain/tests/_x/main.rs", b""),
        ("dirmain/Cargo.toml", b"[package]\n"),
        ("dirmain/tests/it/main.rs/x", b""),
        ("tabled/Cargo.toml", TABLED),
        ("tabled/check/it.rs", b""),
        ("tablemissing/Cargo.toml", TABLED),
        ("tabledir/Cargo.toml", TABLED),
        ("tabledir/check/it.rs/x", b""),
        (
            "tableup/Cargo.toml",
            b"[[test]]\nname = \"it\"\npath = \"../shared/it.rs\"\n",
        ),
        ("shared/it.rs", b""),
        (
            "tableout/Cargo.toml",
            b"[[test]]\nname = \"it\"\npath = \"../../it.rs\"\n",
        ),
        (
            "tableabs/Cargo.toml",
            b"[[test]]\nname = \"it\"\npath = \"/shared/it.rs\"\n",
        ),
        (
            "tableother/Cargo.toml",
            b"[[bench]]\nname = \"it\"\npath = \"check/it.rs\"\n",
        ),
        ("tableother/check/it.rs", b""),
    ]);
    let mut wrong = Vec::new();
    for (dir, want) in [
        ("tested", true),
        ("bare", false),
        ("loose", false),
        ("missing", false),
        ("dirmanifest", false),
        ("filetests", false),
        ("targetdir", true),
        ("helpers", false),
        ("dotfile", false),
        ("dotmain", false),
        ("underfile", true),
        ("undermain", true),
        ("dirmain", false),
        ("tabled", true),
        ("tablemissing", false),
        ("tabledir", false),
        ("tableup", true),
        ("tableout", false),
        ("tableabs", false),
        ("tableother", false),
    ] {
        match has_test_file(&fsys, dir) {
            Ok(got) if got == want => {}
            got => wrong.push(format!(
                "has_test_file({dir}): got {:?}, want {want}",
                got.map_err(|e| e.to_string())
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// [`has_test_file`] counts a test target where Cargo lists one, by the
/// cargo that runs the test: `cargo metadata` of a workspace with a
/// package of each layout. They part where Cargo lists a target whose file
/// is missing or a directory, which it then fails to build, so no test of
/// it runs, and where the manifest's `autotests` key turns off the targets
/// of the tests directory, a key [`has_test_file`] doesn't read. Go has no
/// counterpart: a Go package's tests are its `_test.go` files.
#[test]
fn test_has_test_file_as_cargo_finds_it() {
    let cargo = std::env::var("CARGO").expect("cargo sets CARGO for the tests it runs");
    const TABLE: &str = "\n[[test]]\nname = \"it\"\npath = \"check/it.rs\"\n";
    // Each package's name, what its manifest adds to its package table,
    // its files, whether Cargo lists a test target of it, and whether
    // has_test_file says it has tests.
    let table: [(&str, &str, &[&str], bool, bool); 17] = [
        ("none", "", &[], false, false),
        ("rsfile", "", &["tests/a.rs"], true, true),
        ("dotfile", "", &["tests/.z.rs"], false, false),
        ("underfile", "", &["tests/_w.rs"], true, true),
        ("main", "", &["tests/it/main.rs"], true, true),
        ("dotmain", "", &["tests/.y/main.rs"], false, false),
        ("undermain", "", &["tests/_x/main.rs"], true, true),
        ("helpers", "", &["tests/sub/helper.rs"], false, false),
        ("notrs", "", &["tests/notes.txt"], false, false),
        ("dirrs", "", &["tests/a.rs/x"], false, false),
        ("dirmain", "", &["tests/it/main.rs/x"], true, false),
        ("tabled", TABLE, &["check/it.rs"], true, true),
        ("tablemissing", TABLE, &[], true, false),
        ("tabledir", TABLE, &["check/it.rs/x"], true, false),
        (
            "tableup",
            "\n[[test]]\nname = \"it\"\npath = \"../shared/it.rs\"\n",
            &[],
            true,
            true,
        ),
        (
            "tableother",
            "\n[[bench]]\nname = \"it\"\npath = \"check/it.rs\"\n",
            &["check/it.rs"],
            false,
            false,
        ),
        (
            "autotests",
            "autotests = false\n",
            &["tests/a.rs"],
            false,
            true,
        ),
    ];
    let dir = TempDir::new();
    let members: Vec<String> = table.iter().map(|(n, ..)| quote(n)).collect();
    write(
        &dir.join("Cargo.toml"),
        format!("[workspace]\nmembers = [{}]\n", members.join(", ")).as_bytes(),
    );
    write(&dir.join("shared/it.rs"), b"");
    for (name, extra, files, ..) in table {
        write(
            &dir.join(&format!("{name}/Cargo.toml")),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n{extra}"
            )
            .as_bytes(),
        );
        write(&dir.join(&format!("{name}/src/lib.rs")), b"");
        for f in files {
            write(&dir.join(&format!("{name}/{f}")), b"");
        }
    }
    let out = std::process::Command::new(&cargo)
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
        ])
        .current_dir(dir.path())
        .output()
        .unwrap_or_else(|err| panic!("running cargo: {err}"));
    assert!(
        out.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: Value = serde_json::from_slice(&out.stdout).expect("cargo metadata's JSON");
    let listed = |name: &str| -> bool {
        let pkg = meta["packages"]
            .as_array()
            .expect("cargo metadata's packages")
            .iter()
            .find(|p| p["name"] == name)
            .unwrap_or_else(|| panic!("cargo metadata lists no package {name}"));
        pkg["targets"]
            .as_array()
            .expect("the package's targets")
            .iter()
            .any(|t| {
                t["kind"]
                    .as_array()
                    .is_some_and(|k| k.iter().any(|k| k == "test"))
            })
    };
    let fsys = osfs::dir_fs(dir.path());
    let mut wrong = Vec::new();
    for (name, _, _, lists, has) in table {
        if listed(name) != lists {
            wrong.push(format!(
                "{name}: cargo lists a test target: {}, and the test expects {lists}",
                !lists
            ));
        }
        match has_test_file(&fsys, name) {
            Ok(got) if got == has => {}
            got => wrong.push(format!(
                "has_test_file({name}): got {:?}, want {has}",
                got.map_err(|e| e.to_string())
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
