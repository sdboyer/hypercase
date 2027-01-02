// Ported from github.com/sdboyer/hypercase/internal/registry/registry_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

use jenny::fs::{DirEntry, FileInfo, Fs, PathError};
use jenny::quote::quote;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::{
    Check, CrossCheck, FlatError, Format, Hypothesis, INPUTS_ALL, INPUTS_FUNC, INPUTS_NONE,
    INPUTS_POSITIONS, IssueLink, LinkError, Morphism, NoRegistryError, Output, OutsideError,
    PARSE_CHECKS, Path, Perturbation, Predicate, Prediction, Property, RAW_INPUT, Refusal, Reg,
    Registry, RootError, SetFailure, Suite, TempError, TypeName, Update, VERSION, VersionError,
    has_test_file, one_match, parse, peek, read_roots, read_set, variant_flaws,
};
use crate::archive::View;
use crate::internal::registry::{rewrite, run_updates, updates};
use crate::internal::registrytest::{Populated, key_paths};
use crate::internal::root::{RepoDir, TestFilesError, harness_of, parse_repo_dir, top_dir};
use crate::internal::testutil::{TempDir, write};
use crate::internal::{conflict, diff, gitfs, gittest, hooks, json, osfs, tempwrite};
use crate::toolchain::TEST_FILES;

/// A registry of an older version, whose head [`peek`] reads. Go:
/// olderData.
const OLDER_DATA: &str = r#"{"version": 1, "updateVar": "X", "corpusRoot": "step05", "rootPackage": true,
	"suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet",
		"outputs": [{"pattern": "stdout.txt", "description": "What it prints."}], "rejects": []}]}"#;

fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// The version of the [`VersionError`] `err` is, through what it wraps, if it
/// is one. Go: errors.As with a `*VersionError` target.
fn version_error_of(err: &jenny::Error) -> Option<i64> {
    err.find::<VersionError>().map(|fe| fe.version)
}

/// TestParse: a registry of this hypercase's version reads back as what was
/// marshaled; one of another version, older or newer, is a VersionError that
/// names it; and what is no registry is refused as none. Marshal sorts a
/// test's paths by corpus, and keeps each path's morphisms in their order,
/// the nearest to the test first, writing none as [], sorts the corpus
/// checks by name, keeps a cross-check's tests, by name or by pattern, in
/// their order and sorts its files, and records whether each suite has a
/// probe. A registry the update couldn't have written is refused: one that
/// records no corpus root, or test file patterns the update couldn't have
/// written, one that records no update, or one with no directory, no
/// command or a command of more than one line, one whose paths it couldn't
/// have planned, that records an Inputs registration refuses, that lists a
/// corpus check twice, that names a corpus's directory registration
/// refuses, or that doesn't say whether a suite has a probe.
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
        "version {VERSION} read back otherwise"
    );
    let text = String::from_utf8_lossy(&marshaled);
    // Marshal sorts the perturbations by name, and their flaws.
    let trs = &got.formats[0].perturbations;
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
            morphisms: strs(&["resolve", "parse", "import"]),
        },
        Path {
            corpus: "sheet".to_owned(),
            morphisms: strs(&["resolve", "parse"]),
        },
    ];
    assert_eq!(got.suites[1].paths, want_paths, "evaluate's paths");
    let ps = &got.morphisms[1].paths;
    assert!(
        ps.len() == 1
            && text.contains(
                "\"corpus\": \"sheet\",
          \"morphisms\": []"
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
    // A registry without "corpusRoot" is refused, as one whose corpus root
    // is null is.
    for null in [false, true] {
        let Value::Object(mut m) =
            serde_json::from_slice(&marshaled).expect("the registry is JSON")
        else {
            panic!("the registry is an object");
        };
        m.remove("corpusRoot");
        if null {
            m.insert("corpusRoot".to_owned(), Value::Null);
        }
        let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
        assert_eq!(
            parse(&data).err().map(|e| e.to_string()).as_deref(),
            Some(NO_CORPUS_ROOT),
            "a registry without a corpus root, null {null}"
        );
    }
    // A registry without "update" is refused, as one whose update is null
    // or records nothing is, and one whose update lacks its directory, or
    // its command, is refused for that, each key absent or null alike. One
    // whose update's directory isn't a clean slash path from the
    // repository's top is no registry.
    const NO_UPDATE: &str = "the registry records no update, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command";
    const NO_DIR: &str = "the registry records its update with no directory, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command";
    const NO_COMMAND: &str = "the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command";
    for (update, want) in [
        (None, NO_UPDATE),
        (Some(Value::Null), NO_UPDATE),
        (Some(serde_json::json!({})), NO_UPDATE),
        (
            Some(serde_json::json!({"dir": null, "command": null})),
            NO_UPDATE,
        ),
        (
            Some(serde_json::json!({"command": "X=1 cargo test --workspace"})),
            NO_DIR,
        ),
        (
            Some(serde_json::json!({"dir": null, "command": "X=1 cargo test --workspace"})),
            NO_DIR,
        ),
        (Some(serde_json::json!({"dir": "m"})), NO_COMMAND),
        (
            Some(serde_json::json!({"dir": "m", "command": null})),
            NO_COMMAND,
        ),
    ] {
        let Value::Object(mut m) =
            serde_json::from_slice(&marshaled).expect("the registry is JSON")
        else {
            panic!("the registry is an object");
        };
        m.remove("update");
        if let Some(u) = &update {
            m.insert("update".to_owned(), u.clone());
        }
        let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
        assert_eq!(
            parse(&data).err().map(|e| e.to_string()).as_deref(),
            Some(want),
            "a registry whose update is {update:?}"
        );
    }
    for dir in ["", "../m", "/m", "m/"] {
        let Value::Object(mut m) =
            serde_json::from_slice(&marshaled).expect("the registry is JSON")
        else {
            panic!("the registry is an object");
        };
        m.insert(
            "update".to_owned(),
            serde_json::json!({"dir": dir, "command": "X=1 cargo test --workspace"}),
        );
        let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
        match parse(&data) {
            Err(err)
                if err.to_string().starts_with("it is not a registry: ")
                    && err
                        .to_string()
                        .contains("is no clean slash path from the repository's top") => {}
            got => panic!(
                "a registry whose update's directory is {}: got {:?}, want it refused as no registry",
                quote(dir),
                got.err().map(|e| e.to_string())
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
        (format!(r#"{{"version": {}}}"#, VERSION + 1), VERSION + 1),
    ] {
        let err = parse(data.as_bytes()).expect_err("another version is refused");
        assert_eq!(
            version_error_of(&err),
            Some(want),
            "version {want}: got {}, want a VersionError",
            err
        );
    }

    for bad in [
        r#"{"version": 0}"#,
        r#"{"updateVar": "X"}"#,
        r#"{"version": "3"}"#,
        "[]",
    ] {
        match parse(bad.as_bytes()) {
            Err(err)
                if err.to_string().starts_with("it is not a registry")
                    && version_error_of(&err).is_none() => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry",
                got.err().map(|e| e.to_string())
            ),
        }
    }
    // A registry of today's version that has a key the version doesn't is no
    // registry: its path gives its language and its package, so one that
    // records either, as older versions did, is refused, and so is one that
    // records an update variable, as older versions did in place of the
    // update. Go's message is encoding/json's, `json: unknown field "lang"`;
    // serde's names the key and the fields it expected.
    for key in [
        "lang",
        "harness",
        "updateVar",
        "a field this hypercase doesn't know",
    ] {
        let Value::Object(mut m) =
            serde_json::from_slice(&marshaled).expect("the registry is JSON")
        else {
            panic!("the registry is an object");
        };
        m.insert(key.to_owned(), Value::String(".".to_owned()));
        let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
        let want = format!("it is not a registry: unknown field `{key}`, expected one of");
        match parse(&data) {
            Err(err) if err.to_string().starts_with(&want) => {}
            got => panic!(
                "a registry with the key {key}: got {:?}, want it refused as no registry",
                got.err().map(|e| e.to_string())
            ),
        }
    }
    // A registry of another version is a VersionError whatever the types of
    // the rest of what it records, as the version is read alone first, and
    // one that gives no version is no registry, and no VersionError,
    // whatever else it records. These were the known gap hypercase#222.
    for (bad, want) in [
        (
            format!(
                r#"{{"version": {}, "corpusRoot": {{"go": "."}}}}"#,
                VERSION + 1
            ),
            VERSION + 1,
        ),
        (
            format!(
                r#"{{"version": {}, "updateVar": {{"go": "X"}}}}"#,
                VERSION + 1
            ),
            VERSION + 1,
        ),
        (
            format!(r#"{{"version": {}, "rootPackage": "yes"}}"#, VERSION + 1),
            VERSION + 1,
        ),
        (r#"{"version": 1, "corpusRoot": {"go": "."}}"#.to_owned(), 1),
    ] {
        let err = parse(bad.as_bytes()).expect_err("another version is refused");
        assert_eq!(
            version_error_of(&err),
            Some(want),
            "{bad}: got {err}, want a VersionError"
        );
    }
    for bad in [
        r#"{"version": 0, "corpusRoot": "."}"#,
        r#"{"version": -1, "corpusRoot": "."}"#,
        r#"{"corpusRoot": "."}"#,
        r#"{"version": 0, "corpusRoot": {"go": "."}}"#,
    ] {
        match parse(bad.as_bytes()) {
            Err(err) if err.to_string() == "it is not a registry: it records no version" => {}
            got => panic!(
                "{bad}: got {:?}, want it refused as no registry, for no version",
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
    r.version = VERSION;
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

/// Why [`peek`] refuses a registry that records no corpus root. Go:
/// noCorpusRoot.
const NO_CORPUS_ROOT: &str = "it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top";

/// A registry of today's version that the update could have written, over
/// the corpus root at the repository's top, with a test of each kind, and
/// paths and output declarations of each kind [`parse`] checks. Go:
/// parseNow.
fn parse_now() -> Registry {
    let out = |pattern: &str, description: &str, inputs: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    };
    let path = |corpus: &str, morphisms: &[&str]| Path {
        corpus: corpus.to_owned(),
        morphisms: strs(morphisms),
    };
    let morphism = |name: &str,
                    (input, product): (TypeName, TypeName),
                    corpus: &str,
                    paths: Vec<Path>| Morphism {
        name: name.to_owned(),
        input,
        product,
        corpora: strs(&[corpus]),
        paths,
        ..Morphism::default()
    };
    let sheet = || type_name_of("m.Sheet", "example.com/m.Sheet");
    let parsed = || type_name_of("*m.Parsed", "*example.com/m.Parsed");
    let graph = || type_name_of("*m.Graph", "*example.com/m.Graph");
    Registry {
        corpus_root: top_dir(),
        test_files: strs(TEST_FILES.rust),
        update: Update {
            dir: dir_at("m"),
            command: "X=1 cargo test --workspace".to_owned(),
        },
        positions: true,
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: "https://example.com/$1".to_owned(),
        }],
        formats: vec![Format {
            dir: "sheet".to_owned(),
            description: "A sheet.".to_owned(),
            r#type: sheet(),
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
                consumes: raw_rust(),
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
                consumes: graph(),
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
        morphisms: vec![
            Morphism {
                outputs: vec![out("error.txt", "Why it fails.", INPUTS_ALL)],
                ..morphism(
                    "parse",
                    (sheet(), parsed()),
                    "sheet",
                    vec![path("sheet", &[])],
                )
            },
            morphism(
                "resolve",
                (parsed(), graph()),
                "sheet",
                vec![path("sheet", &["parse"])],
            ),
            // A product file's pattern may match error.txt: no product file
            // is a hypercase's error.txt.
            Morphism {
                file: true,
                product_files: vec![out("*", "A file.", INPUTS_FUNC)],
                ..morphism(
                    "import",
                    (type_name_of("m.CSV", "example.com/m.CSV"), sheet()),
                    "csv",
                    vec![path("csv", &[])],
                )
            },
        ],
        properties: vec![Property {
            name: "circular".to_owned(),
            description: "A cycle.".to_owned(),
        }],
        checks: Some(vec![
            check("failed", "Lists the failed hypercases."),
            check("codes", "Lists the codes."),
            Check {
                hypothesis: Some(Hypothesis {
                    property: "circular".to_owned(),
                    predicate: Some(Predicate {
                        description: "Finds a cycle.".to_owned(),
                        consumes: parsed(),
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

/// The directory `dir` of a repository, which [`parse_repo_dir`] accepts.
/// Go: dirAt.
fn dir_at(dir: &str) -> RepoDir {
    parse_repo_dir(dir).unwrap_or_else(|err| panic!("{err}"))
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
/// morphisms read back sorted: import, parse, resolve. Go: byHand.
const BY_HAND: &[ByHand] = &[
    ByHand {
        edit: |r| r.update.command = String::new(),
        want: "the registry records its update with no command, where a registry records the update that writes it: the directory to run it in, from the repository's top, and its command",
    },
    ByHand {
        edit: |r| r.update.command = "X=1 cargo test --workspace\ncargo clippy".to_owned(),
        want: r#"the registry records its update with the command "X=1 cargo test --workspace\ncargo clippy", of more than one line, where an update's command is one line"#,
    },
    ByHand {
        edit: |r| r.formats[0].dir = "Sheet".to_owned(),
        want: r#"the format m.Sheet (example.com/m.Sheet) declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than checks, the directory of corpus checks' findings, and hypercase, that of the repository's registries"#,
    },
    ByHand {
        edit: |r| r.formats[0].dir = "checks".to_owned(),
        want: r#"the format m.Sheet (example.com/m.Sheet) declares the directory "checks", where a corpus's directory has a name that follows the naming rule,"#,
    },
    ByHand {
        edit: |r| r.formats[0].dir = "hypercase".to_owned(),
        want: r#"the format m.Sheet (example.com/m.Sheet) declares the directory "hypercase", where a corpus's directory has a name that follows the naming rule,"#,
    },
    ByHand {
        edit: |r| r.morphisms[1].product.path = String::new(),
        want: r#"the registry records the product of the morphism parse with the spelling "*m.Parsed" and the path "", where a registry records each type by its spelling and its path"#,
    },
    ByHand {
        edit: |r| r.morphisms[0].input.spelling = RAW_INPUT.to_owned(),
        want: "the registry records the input of the morphism import as raw, where only a suite consumes the raw input view",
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
            r.morphisms[0].corpora[0] = "checks".to_owned();
            r.morphisms[0].paths[0].corpus = "checks".to_owned();
        },
        want: r#"the morphism import runs over the corpus "checks", where"#,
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
        edit: |r| r.morphisms[2].paths.clear(),
        want: "the morphism resolve runs over testdata/sheet/, and has paths from none,",
    },
    ByHand {
        edit: |r| r.suites[1].paths[0].morphisms[2] = "nosuch".to_owned(),
        want: "the suite evaluate's path from testdata/csv/ names nosuch, and the registry lists no morphism of that name, where every morphism on a test's path is one its package registers",
    },
    ByHand {
        edit: |r| r.morphisms[2].paths[0].morphisms = strs(&["resolve"]),
        want: "the morphism resolve's path from testdata/sheet/ names the morphism itself, where a test's path names the morphisms before it",
    },
    ByHand {
        edit: |r| {
            r.morphisms[2].corpora = strs(&["sheet", "sheet"]);
            let p = r.morphisms[2].paths[0].clone();
            r.morphisms[2].paths.push(p);
        },
        want: "the morphism resolve runs over testdata/sheet/ twice, where a registry lists each corpus a test runs over once",
    },
    ByHand {
        edit: |r| r.suites[0].paths[0].morphisms = strs(&["parse"]),
        want: "the suite calc consumes the raw input view, and its path from testdata/sheet/ names parse, where a suite over the raw input view passes through no morphism",
    },
    ByHand {
        edit: |r| r.suites[1].paths[1].morphisms = strs(&["resolve", "parse", "parse"]),
        want: "the suite evaluate's path from testdata/sheet/ names parse twice, where a test's path names each morphism before it once",
    },
    ByHand {
        edit: |r| {
            let l = r.morphisms[2].clone();
            r.morphisms.push(l);
        },
        want: "the registry lists the morphism resolve twice, where each suite and morphism a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| {
            let s = r.suites[0].clone();
            r.suites.push(s);
        },
        want: "the registry lists the suite calc twice, where each suite and morphism a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| r.suites[0].name = "parse".to_owned(),
        want: "the registry lists a suite and a morphism named parse, where each suite and morphism a package registers, owned or used, has a name of its own",
    },
    ByHand {
        edit: |r| r.suites[0].outputs[1].inputs = String::new(),
        want: r#"the suite calc declares the output stdout.txt with inputs "", where a registry records "func", "positions", "all" or "none""#,
    },
    ByHand {
        edit: |r| r.morphisms[0].product_files[0].inputs = "lines".to_owned(),
        want: r#"the morphism import declares the product file * with inputs "lines", where a registry records "func", "positions", "all" or "none""#,
    },
    ByHand {
        edit: |r| r.suites[1].outputs[1].inputs = INPUTS_POSITIONS.to_owned(),
        want: r#"the suite evaluate declares the output values.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions"#,
    },
    ByHand {
        edit: |r| {
            r.morphisms[0].product_files[0] = Output {
                pattern: "error.txt".to_owned(),
                description: String::new(),
                inputs: INPUTS_POSITIONS.to_owned(),
            }
        },
        want: r#"the morphism import declares the product file error.txt with inputs "positions", where only an output whose pattern is error.txt takes its ranges from Positions"#,
    },
    ByHand {
        edit: |r| r.suites[1].outputs[0].inputs = INPUTS_FUNC.to_owned(),
        want: r#"the suite evaluate declares the output e* with inputs "func", and the pattern matches error.txt, where error.txt's ranges come from Positions or the whole input view, never from a function"#,
    },
    ByHand {
        edit: |r| r.morphisms[1].outputs[0].inputs = INPUTS_FUNC.to_owned(),
        want: r#"the morphism parse declares the output error.txt with inputs "func", and the pattern matches error.txt,"#,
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
            hypothesis(r).predicate.as_mut().expect("a predicate").paths[1].morphisms =
                strs(&["nosuch"])
        },
        want: "the predicate of the hypothesis circular's path from testdata/sheet/ names nosuch, and the registry lists no morphism of that name, where every morphism on a predicate's path is one its package registers",
    },
    ByHand {
        edit: |r| {
            hypothesis(r).predicate.as_mut().expect("a predicate").paths[1].morphisms =
                strs(&["parse", "parse"])
        },
        want: "the predicate of the hypothesis circular's path from testdata/sheet/ names parse twice, where a predicate's path names each morphism before it once",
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

/// TestUpdates: an update is named by its command, then the directory it
/// runs in, from the repository's top, or the top named as such.
/// [`updates`] gives each update registries record once, in the order of
/// the first registry that records it, and [`run_updates`] says to run
/// them, in their order. [`rewrite`] says to run each registry's own
/// update, to rewrite a stale one.
#[test]
fn test_updates() {
    let update = |dir: RepoDir, command: &str| Update {
        dir,
        command: command.to_owned(),
    };
    let top = update(top_dir(), "M_UPDATE_GOLDEN=1 go test ./...");
    let rust = update(top_dir(), "M_UPDATE_GOLDEN=1 cargo test --workspace");
    let toy = update(
        dir_at("walkthrough/sheets"),
        "SHEETS_UPDATE_GOLDEN=1 go test ./...",
    );
    for (u, want) in [
        (
            &top,
            "M_UPDATE_GOLDEN=1 go test ./... at the repository's top",
        ),
        (
            &toy,
            "SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets",
        ),
    ] {
        assert_eq!(u.to_string(), want, "{u:?} names itself");
    }
    let reg = |u: &Update| Reg {
        lang: "go".to_owned(),
        dir: top_dir(),
        package: Default::default(),
        registry: std::rc::Rc::new(Registry {
            update: u.clone(),
            ..Registry::default()
        }),
    };
    let regs = [reg(&toy), reg(&top), reg(&toy), reg(&rust), reg(&top)];
    assert_eq!(
        updates(&regs),
        [toy.clone(), top.clone(), rust.clone()],
        "updates"
    );
    for (n, want) in [
        (
            1,
            "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets",
        ),
        (
            3,
            "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets and M_UPDATE_GOLDEN=1 go test ./... at the repository's top",
        ),
        (
            5,
            "run SHEETS_UPDATE_GOLDEN=1 go test ./... in walkthrough/sheets, M_UPDATE_GOLDEN=1 go test ./... at the repository's top and M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top",
        ),
    ] {
        assert_eq!(run_updates(&updates(&regs[..n])), want, "run_updates");
    }
    assert_eq!(
        rewrite(&regs[1..2]),
        "Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 go test ./... at the repository's top.",
        "rewrite"
    );
}

/// The file of today's version's key paths: Go's testdata, read from the
/// Go tree, as every golden of Go's is. Go: keysFile.
fn keys_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../internal/registry/testdata")
        .join(format!("keys-{VERSION}.txt"))
}

/// The SHA-256 sum of [`keys_file`]. Today's keys change only with it, by
/// hand: once a commit of main has today's version, a change to its keys
/// is a new version, which only the person changing them knows, so no
/// update rewrites the sum. Go: keysSum.
const KEYS_SUM: &str = "2ba5956b5458574b2853816a256dc513ae3b8008a317fa0c89e4075918905151";

/// TestVersionKeys: testdata/keys-<N>.txt lists the key paths of a registry
/// of today's version, N, as encoding/json writes them, recorded by its sum
/// in [`KEYS_SUM`], so a change to a registry's keys is a new version, and a
/// registry with every key reads.
///
/// Go's HYPERCASE_UPDATE_GOLDEN=1 writes the keys. The keys here are Go's,
/// which nothing here writes: they must be those the registry's encoding
/// writes.
#[test]
fn test_version_keys() {
    let now = key_paths::<Registry>().join("\n") + "\n";
    let data =
        std::fs::read(keys_file()).unwrap_or_else(|err| panic!("{}: {err}", keys_file().display()));
    assert!(
        data == now.as_bytes(),
        "a registry's keys are not those of version {VERSION} (-{} +today):\n{}\nA change to them is a new version.",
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
        "{} changed: KEYS_SUM is {KEYS_SUM}, the sum of today's version's keys, where the file's is {sum}.\nA change to a registry's keys is a new version.",
        keys_file().display()
    );

    // A registry with every key, and that the update could have written, so
    // that Parse's checks of what it records pass: its morphism is named apart
    // from its suite, the suite's path and the hypothesis's predicate's pass
    // through the morphism, each output declaration records one of the
    // statements of Inputs, and the cross-check is a check of its own, of two
    // tests, since no check is both a hypothesis and a cross-check.
    let mut g = Registry::populated();
    g.morphisms[0].name = "y".to_owned();
    g.morphisms[0].paths[0].morphisms = Vec::new();
    g.suites[0].paths[0].morphisms = strs(&["y"]);
    hypothesis(&mut g)
        .predicate
        .as_mut()
        .expect("a populated predicate")
        .paths[0]
        .morphisms = strs(&["y"]);
    g.suites[0].outputs[0].inputs = INPUTS_ALL.to_owned();
    g.morphisms[0].outputs[0].inputs = INPUTS_ALL.to_owned();
    g.morphisms[0].product_files[0].inputs = INPUTS_ALL.to_owned();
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
        panic!("a registry with every key of version {VERSION}: {err}");
    }
}

/// TestPeek: a registry's head, its corpus root and the patterns of its
/// test files, is read once its version is today's, a corpus root with a ~
/// included. One that gives no version is no registry, and one of
/// another version, older or newer, is a VersionError that names it,
/// whatever else it records, since another version may record its head
/// otherwise. Of today's version, one that records no corpus root, a corpus
/// root that isn't a clean slash path from the repository's top or that
/// starts with .., or test file patterns the update couldn't have written,
/// is refused as no registry, by Peek and Parse alike.
#[test]
fn test_peek() {
    let mut rust = parse_now();
    rust.corpus_root = dir_at("a/b~c");
    rust.test_files = strs(&["tests/[^.]*.rs", "tests/[^.]*/main.rs"]);
    match peek(&rust.marshal()) {
        Ok(h) if h.corpus_root == dir_at("a/b~c") && h.test_files == rust.test_files => {}
        got => panic!(
            "Peek of a registry over a/b~c = {:?}; want the corpus root a/b~c and the test file patterns {:?}",
            got.map_err(|e| e.to_string()),
            rust.test_files
        ),
    }

    for (data, version) in [
        (OLDER_DATA.to_owned(), 1),
        (
            format!(
                r#"{{"version": {}, "harness": "a", "testFiles": ["tests/[^.]*.rs"]}}"#,
                VERSION - 1
            ),
            VERSION - 1,
        ),
        (format!(r#"{{"version": {}}}"#, VERSION + 1), VERSION + 1),
        (
            format!(
                r#"{{"version": {}, "corpusRoot": 7, "testFiles": "x"}}"#,
                VERSION + 1
            ),
            VERSION + 1,
        ),
        (
            format!(
                r#"{{"version": {}, "corpusRoot": "../a", "a field of a later hypercase": {{}}}}"#,
                VERSION + 1
            ),
            VERSION + 1,
        ),
    ] {
        let got = peek(data.as_bytes());
        assert!(
            got.as_ref()
                .is_err_and(|err| version_error_of(err) == Some(version)),
            "Peek({data:.50}…): got {:?}, want a VersionError of version {version}",
            got.map_err(|e| e.to_string())
        );
    }
    // A registry written before version 25 records its version under
    // format, and reads as no registry too, which hypercase#341 asks about.
    for bad in [
        r#"{"version": 0, "corpusRoot": "."}"#,
        r#"{"version": -1}"#,
        r#"{"corpusRoot": "."}"#,
        r#"{"format": 24, "corpusRoot": ".", "testFiles": ["tests/[^.]*.rs"]}"#,
    ] {
        match peek(bad.as_bytes()) {
            Err(err) if err.to_string() == "it is not a registry: it records no version" => {}
            got => panic!(
                "Peek({bad}): got {:?}, want it refused as no registry, for no version",
                got.map_err(|e| e.to_string())
            ),
        }
    }
    for bad in ["not json", "[]", r#"{"version": "18"}"#] {
        match peek(bad.as_bytes()) {
            Err(err) if err.to_string().starts_with("it is not a registry: ") => {}
            got => panic!(
                "Peek({bad}): got {:?}, want it refused as no registry",
                got.map_err(|e| e.to_string())
            ),
        }
    }

    // Each edit is of parse_now's registry, which parse reads: it sets a
    // key of the head to a JSON value, or removes it where the value is "".
    const PATTERN: &str = "where each is a slash path relative to the package's directory, other than ., each of whose elements is a pattern in the syntax of path.Match";
    const NO_FILES: &str = "it is not a registry: the registry records no test file patterns, where a registry records the patterns of its package's test files";
    let unclean = |c: &str| {
        format!(
            "it is not a registry: the corpus root {} is no clean slash path from the repository's top, such as walkthrough/sheets or .",
            quote(c)
        )
    };
    let pattern = |p: &str| {
        format!(
            "it is not a registry: the registry records the test file pattern {}, {PATTERN}",
            quote(p)
        )
    };
    for (key, value, want) in [
        ("corpusRoot", "", NO_CORPUS_ROOT.to_owned()),
        ("corpusRoot", "null", NO_CORPUS_ROOT.to_owned()),
        ("corpusRoot", r#""""#, unclean("")),
        ("corpusRoot", r#""./a""#, unclean("./a")),
        ("corpusRoot", r#""a/""#, unclean("a/")),
        ("corpusRoot", r#""/a""#, unclean("/a")),
        ("corpusRoot", r#""a/../b""#, unclean("a/../b")),
        ("corpusRoot", r#""..""#, unclean("..")),
        ("corpusRoot", r#""../go""#, unclean("../go")),
        ("testFiles", "", NO_FILES.to_owned()),
        ("testFiles", "null", NO_FILES.to_owned()),
        ("testFiles", "[]", NO_FILES.to_owned()),
        ("testFiles", r#"["../x.rs"]"#, pattern("../x.rs")),
        ("testFiles", r#"["tests/"]"#, pattern("tests/")),
        ("testFiles", r#"["."]"#, pattern(".")),
        ("testFiles", r#"["tests/[a-.rs"]"#, pattern("tests/[a-.rs")),
        // An element of a pattern is a pattern of its own, so an escaped
        // slash is none.
        ("testFiles", r#"["a\\/b.rs"]"#, pattern(r"a\/b.rs")),
        (
            "testFiles",
            r#"["tests/x.rs", "tests/x.rs"]"#,
            "it is not a registry: the registry records the test file pattern tests/x.rs twice, where it records each once".to_owned(),
        ),
    ] {
        let Value::Object(mut m) =
            serde_json::from_slice(&parse_now().marshal()).expect("the registry is JSON")
        else {
            panic!("the registry is an object");
        };
        m.remove(key);
        if !value.is_empty() {
            m.insert(
                key.to_owned(),
                serde_json::from_str(value).expect("the test's value is JSON"),
            );
        }
        let data = json::marshal(&Value::Object(m)).expect("JSON values encode");
        let got = peek(&data).map(|_| ()).map_err(|e| e.to_string());
        assert!(
            got.as_ref().is_err_and(|e| *e == want),
            "Peek with {key} {value}: got {got:?}, want {want}"
        );
        let got = parse(&data).map(|_| ()).map_err(|e| e.to_string());
        assert!(
            got.as_ref().is_err_and(|e| *e == want),
            "Parse with {key} {value}: got {got:?}, want {want}"
        );
    }
}

/// TestPeekHandEdited records how [`peek`] reads three heads a person might
/// write by hand, which Go and Rust read differently, until hypercase#243
/// settles how both read them. Rust refuses `"version": null` and a key
/// given twice as no registry, where Go reads the first as no
/// version and the second as its last value, and reads a key that differs
/// from a field's name only in case, `"CorpusRoot"`, as no field of the
/// head, so that the registry records no corpus root, where Go reads it as
/// that field.
#[test]
fn test_peek_hand_edited() {
    let files = r#""testFiles": ["tests/[^.]*.rs"]"#;
    for (name, data, want) in [
        (
            "a null version",
            format!(r#"{{"version": null, "corpusRoot": "p", {files}}}"#),
            "it is not a registry: invalid type: null, expected i64 at line 1 column 16",
        ),
        (
            "a key in another case",
            format!(r#"{{"version": {VERSION}, "CorpusRoot": "p", {files}}}"#),
            NO_CORPUS_ROOT,
        ),
        (
            "a key twice",
            format!(r#"{{"version": {VERSION}, "corpusRoot": "p", "corpusRoot": "q", {files}}}"#),
            "it is not a registry: duplicate field `corpusRoot` at line 1 column 47",
        ),
    ] {
        let got = peek(data.as_bytes()).map_err(|err| err.to_string());
        assert!(
            got.as_ref().is_err_and(|e| e == want),
            "{name}: peek({data}) = {got:?}, want {want}"
        );
    }
}

/// TestParseHandEdited records how [`parse`] reads a registry a person
/// might edit by hand, with a key that differs from a field's name only in
/// case, `"SPELLING"` for a type's spelling, which Go and Rust read
/// differently, until hypercase#243 settles how both read it. Rust refuses
/// it as no registry, naming the key, the keys a type has, and where the key
/// ends.
#[test]
fn test_parse_hand_edited() {
    let marshaled = String::from_utf8(parse_now().marshal()).expect("a registry is UTF-8");
    let key = r#""SPELLING""#;
    let data = marshaled.replacen(
        r#""spelling": "m.Sheet""#,
        &format!(r#"{key}: "m.Sheet""#),
        1,
    );
    let (line, text) = data
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains(key))
        .unwrap_or_else(|| panic!("parseNow's registry spells no type m.Sheet:\n{data}"));
    let column = text.find(key).expect("the line has the key") + key.len();
    assert_eq!(
        parse(data.as_bytes())
            .map(|_| ())
            .map_err(|err| err.to_string()),
        Err(format!(
            "it is not a registry: unknown field `SPELLING`, expected `spelling` or `path` at line {} column {column}",
            line + 1
        ))
    );
}

/// TestDeclarations: a registry declares the corpora of each suite over the
/// raw input, in the suites' order, then each format's Dir, with its
/// type. A suite over a format declares nothing.
#[test]
fn test_declarations() {
    let suite = |name: &str, consumes: TypeName, corpora: &[&str]| Suite {
        name: name.to_owned(),
        consumes,
        corpora: strs(corpora),
        ..Suite::default()
    };
    let r = Registry {
        formats: vec![
            Format {
                dir: "sheet".to_owned(),
                ..Format::default()
            },
            Format {
                dir: "grid".to_owned(),
                ..Format::default()
            },
        ],
        suites: vec![
            suite("count", raw_rust(), &["csv"]),
            suite(
                "evaluate",
                type_name_of("m.Sheet", "example.com/m.Sheet"),
                &["sheet", "book"],
            ),
            suite("tally", raw_rust(), &["loose"]),
        ],
        ..Registry::default()
    };
    let mut got = Vec::new();
    for d in r.declarations() {
        let Some(t) = d.format else {
            got.push(format!("{} (raw)", d.dir));
            continue;
        };
        let i = r
            .formats
            .iter()
            .position(|ct| ct.dir == d.dir)
            .unwrap_or_else(|| {
                panic!(
                    "the declaration of {} has a type, and no format of the registry has that Dir",
                    d.dir
                )
            });
        assert!(
            std::ptr::eq(t, &r.formats[i]),
            "the declaration of {} points at another type than the registry's {}",
            d.dir,
            d.dir
        );
        got.push(d.dir.clone());
    }
    assert_eq!(got, ["csv (raw)", "loose (raw)", "sheet", "grid"]);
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

/// A tree on disk of `files`, each a slash path and its contents, and of
/// `links`, each a slash path and its target.
fn disk(files: &[(&str, &[u8])], links: &[(&str, &str)]) -> TempDir {
    let dir = TempDir::new();
    for (p, data) in files {
        write(&dir.join(p), data);
    }
    for (l, target) in links {
        let link = dir.join(l);
        std::fs::create_dir_all(jenny::fs::dir(&link)).expect("the link's directory");
        std::os::unix::fs::symlink(target, &link)
            .unwrap_or_else(|err| panic!("linking {l}: {err}"));
    }
    dir
}

/// The registry of [`parse_now`], of the corpus root `c`, with the test
/// file patterns given. Go: at.
fn at(c: &str, test_files: &[&str]) -> Vec<u8> {
    let mut r = parse_now();
    r.corpus_root = dir_at(c);
    r.test_files = strs(test_files);
    r.marshal()
}

/// The test file patterns of Go's packages, as Go's update writes them.
/// Go: goTests.
const GO_TESTS: &[&str] = &["[^._]*_test.go"];

/// TestReadSet: a corpus root's set is the registries in the repository's
/// testdata/hypercase/ that name it, read whole, in their harnesses'
/// order, and by language for one harness: every language's, in a
/// directory named by the language, a language neither port writes among
/// them, each the registry.json of a harness directory named by its
/// package's path from the repository's top, one of whose test file
/// patterns matches a test file in the package's directory, the top's own package and one beside the corpus
/// root among them. The set's roots are the corpus roots every registry
/// names, each once. read_set walks no tree: a file elsewhere, in a corpus
/// root's testdata/hypercase/ or a nested repository's, isn't read. A temp
/// file a write left is passed over where writes may be in flight, as in
/// an update, and refused as a write cut short, whatever package it was
/// of, where none may be. A corpus root no registry names has none, and so
/// has every corpus root of a repository with no testdata/hypercase/.
#[test]
fn test_read_set() {
    let rust_tests: &[&str] = TEST_FILES.rust;
    let test: &[u8] = b"package x\n";
    let fsys = view(&[
        ("c/x_test.go", test),
        ("testdata/hypercase/go/c/registry.json", &at("c", GO_TESTS)),
        ("c/a/x_test.go", test),
        (
            "testdata/hypercase/go/c~a/registry.json",
            &at("c", GO_TESTS),
        ),
        ("c/a/b/x_test.go", test),
        (
            "testdata/hypercase/go/c~a~b/registry.json",
            &at("c", GO_TESTS),
        ),
        ("c/a/tests/t/main.rs", test),
        (
            "testdata/hypercase/rust/c~a/registry.json",
            &at("c", rust_tests),
        ),
        ("c/py/test_x.py", test),
        (
            "testdata/hypercase/py/c~py/registry.json",
            &at("c", &["test_*.py"]),
        ),
        ("go/x_test.go", test),
        ("testdata/hypercase/go/go/registry.json", &at("c", GO_TESTS)),
        ("x_test.go", test),
        ("testdata/hypercase/go/_top/registry.json", &at("c", GO_TESTS)),
        ("d/x_test.go", test),
        ("testdata/hypercase/go/d/registry.json", &at("d", GO_TESTS)),
        ("testdata/hypercase/go/.hypercase-tmp-1", b"{"),
        ("c/testdata/hypercase/go/_top/registry.json", b"not json\n"),
        ("n/testdata/hypercase/go/_top/registry.json", b"not json\n"),
        ("testdata/hypercase.json", b"not json\n"),
    ]);
    let s = read_set(&fsys, &dir_at("c"), true).unwrap_or_else(|f| panic!("{f:?}"));
    let mut got = Vec::new();
    for g in &s.regs {
        got.push(format!("{} {} {}", g.lang, g.package.dir(), g.path()));
        assert!(
            g.registry.corpus_root == dir_at("c") && g.package == harness_of(&dir_at("c"), &g.dir),
            "the registry at {} records the corpus root {}, and is taken as the harness {}",
            g.path(),
            g.registry.corpus_root,
            g.package
        );
    }
    let want = [
        "go . testdata/hypercase/go/c/registry.json",
        "go .. testdata/hypercase/go/_top/registry.json",
        "go ../go testdata/hypercase/go/go/registry.json",
        "go a testdata/hypercase/go/c~a/registry.json",
        "rust a testdata/hypercase/rust/c~a/registry.json",
        "go a/b testdata/hypercase/go/c~a~b/registry.json",
        "py py testdata/hypercase/py/c~py/registry.json",
    ];
    assert!(
        got == want,
        "the set of c is\n{}\nwant\n{}",
        got.join("\n"),
        want.join("\n")
    );
    assert_eq!(s.roots, [dir_at("c"), dir_at("d")], "the set's roots");
    let temp = "testdata/hypercase/go/.hypercase-tmp-1: it is a temp file left by a write that was cut short";
    match read_set(&fsys, &dir_at("c"), false) {
        Err(SetFailure::Refused(errs))
            if errs.len() == 1
                && errs[0].to_string() == temp
                && matches!(&errs[0].why, Refusal::Unowned(err) if err.find::<TempError>().is_some()) =>
            {}
        got => panic!(
            "read_set with no write in flight gave {got:?}; want the temp file refused alone, as no registry's file:\n{temp}"
        ),
    }
    match read_set(&fsys, &dir_at("c/a"), true) {
        Ok(s) if s.regs.is_empty() => {}
        got => panic!("read_set of a corpus root no registry names = {got:?}; want no registry"),
    }
    match read_set(&view(&[("c/x_test.go", test)]), &dir_at("c"), false) {
        Ok(s) if s.regs.is_empty() && s.roots.is_empty() => {}
        got => panic!(
            "read_set of a repository with no testdata/hypercase/ = {got:?}; want no registry"
        ),
    }

    let mut edited = parse(&parse_now().marshal()).expect("parseNow's registry parses");
    (BY_HAND[0].edit)(&mut edited);
    edited.test_files = strs(GO_TESTS);
    let parse_refuses = json::marshal(&edited).expect("a Registry always encodes");
    let dot = at(".", GO_TESTS);
    let outside = String::from_utf8(dot.clone())
        .expect("a registry is UTF-8")
        .replacen(r#""corpusRoot": ".""#, r#""corpusRoot": "../o""#, 1);
    assert!(
        outside.as_bytes() != dot,
        "the registry records no corpus root to edit"
    );
    let old = String::from_utf8(dot.clone())
        .expect("a registry is UTF-8")
        .replacen(&format!(r#""version": {VERSION}"#), r#""version": 22"#, 1);
    assert!(
        old.as_bytes() != dot,
        "the registry records no version to edit"
    );
    // On disk, as a view has no symbolic link.
    let i_temp = format!(
        "testdata/hypercase/go/i/{}registry.json-123",
        crate::internal::tempwrite::PREFIX
    );
    let dir = disk(
        &[
            ("x_test.go", test),
            ("testdata/hypercase/go/_top/registry.json", &dot),
            ("testdata/hypercase/notes.txt", test),
            ("testdata/hypercase/Go/..json", &dot),
            ("testdata/hypercase/go/x.txt", test),
            ("testdata/hypercase/go/a~~b/registry.json", &dot),
            ("testdata/hypercase/go/x~/registry.json", &dot),
            ("testdata/hypercase/go/h/checks/x.txt", test),
            // A write of i's registry, its first, was cut short.
            (&i_temp, test),
            ("testdata/hypercase/go/old.json", old.as_bytes()),
            ("testdata/hypercase/go/d/registry.json/x", test),
            ("testdata/hypercase/go/n/registry.json", b"not json\n"),
            (
                "testdata/hypercase/go/f/registry.json",
                br#"{"version": 1, "corpusRoot": "."}"#,
            ),
            ("o/x_test.go", test),
            ("testdata/hypercase/go/o/registry.json", outside.as_bytes()),
            ("testdata/hypercase/go/s/registry.json", &dot),
            ("t", test),
            ("testdata/hypercase/go/t/registry.json", &dot),
            // Rust's test file is a directory, which matches no pattern.
            ("r/tests/a.rs/x", test),
            (
                "testdata/hypercase/rust/r/registry.json",
                &at(".", rust_tests),
            ),
            ("e/x_test.go", test),
            ("testdata/hypercase/go/e/registry.json", &parse_refuses),
            ("testdata/hypercase/go/..~..~x/registry.json", &dot),
            // The registry of another corpus root fails the reader of this
            // one.
            ("g/x_test.go", test),
            ("testdata/hypercase/go/g/registry.json", &at("g", &["x"])),
        ],
        &[
            ("testdata/hypercase/go/k", "_top"),
            ("testdata/hypercase/go/l/registry.json", "..json"),
        ],
    );
    let errs = match read_set(&osfs::dir_fs(dir.path()), &top_dir(), false) {
        Err(SetFailure::Refused(errs)) => errs,
        got => panic!("read_set of a repository with registries it can't take gave {got:?}"),
    };
    fn stale(why: &Refusal, patterns: &[&str]) -> bool {
        matches!(why, Refusal::Stale(e) if e.patterns == strs(patterns))
    }
    fn is(why: &Refusal, want: &str) -> bool {
        why.to_string() == want
    }
    fn not_dir(why: &Refusal) -> bool {
        is(
            why,
            "it is no harness directory: a package's harness directory is a directory, named by its package's path from the repository's top, each / written ~, or _top for the package at the top",
        )
    }
    fn not_file(why: &Refusal) -> bool {
        is(why, "it is no registry: a registry is a regular file")
    }
    fn flat(why: &Refusal) -> bool {
        is(
            why,
            "it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it",
        )
    }
    type Is = fn(&Refusal) -> bool;
    let want_errs: [(&str, Is, bool); 20] = [
        (
            "testdata/hypercase/Go",
            |why| {
                is(
                    why,
                    r#"its name, "Go", breaks the naming rule, lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, which a language's directory of registries follows"#,
                )
            },
            true,
        ),
        ("testdata/hypercase/go/..~..~x", not_dir, true),
        ("testdata/hypercase/go/a~~b", not_dir, true),
        ("testdata/hypercase/go/d/registry.json", not_file, true),
        (
            "testdata/hypercase/go/e/registry.json",
            |why| why.to_string().contains(BY_HAND[0].want),
            false,
        ),
        (
            "testdata/hypercase/go/f/registry.json",
            |why| why.version_error().is_some_and(|fe| fe.version == 1),
            false,
        ),
        (
            "testdata/hypercase/go/g/registry.json",
            |why| stale(why, &["x"]),
            false,
        ),
        (
            "testdata/hypercase/go/h",
            |why| {
                matches!(why, Refusal::Unowned(err) if err.find::<NoRegistryError>().is_some())
                    && is(why, "it has no registry.json, the package's registry")
            },
            true,
        ),
        (
            "testdata/hypercase/go/i",
            |why| {
                is(
                    why,
                    "it has no registry.json, the package's registry, only a temp file a write of it left",
                )
            },
            true,
        ),
        ("testdata/hypercase/go/k", not_dir, true),
        ("testdata/hypercase/go/l/registry.json", not_file, true),
        (
            "testdata/hypercase/go/n/registry.json",
            |why| why.to_string().starts_with("it is not a registry: "),
            true,
        ),
        (
            "testdata/hypercase/go/o/registry.json",
            |why| {
                is(
                    why,
                    r#"it is not a registry: the corpus root "../o" is no clean slash path from the repository's top, such as walkthrough/sheets or ."#,
                )
            },
            true,
        ),
        (
            "testdata/hypercase/go/old.json",
            |why| match why {
                Refusal::Unowned(err) => {
                    err.find::<FlatError>().is_some()
                        && err.find::<VersionError>().is_some_and(|fe| fe.version == 22)
                        && err
                            .to_string()
                            .starts_with("it is a registry, of another version: ")
                }
                _ => false,
            },
            true,
        ),
        (
            "testdata/hypercase/go/s/registry.json",
            |why| stale(why, GO_TESTS),
            false,
        ),
        (
            "testdata/hypercase/go/t/registry.json",
            |why| stale(why, GO_TESTS),
            false,
        ),
        ("testdata/hypercase/go/x.txt", flat, true),
        ("testdata/hypercase/go/x~", not_dir, true),
        (
            "testdata/hypercase/notes.txt",
            |why| {
                is(
                    why,
                    "it is no registry's file: testdata/hypercase has a directory for each language, of its registries",
                )
            },
            true,
        ),
        (
            "testdata/hypercase/rust/r/registry.json",
            |why| stale(why, TEST_FILES.rust),
            false,
        ),
    ];
    assert!(
        errs.len() == want_errs.len(),
        "read_set refused {} files, want {}:\n{errs:?}",
        errs.len(),
        want_errs.len()
    );
    for (i, (path, is, unowned)) in want_errs.iter().enumerate() {
        let e = &errs[i];
        assert!(
            e.path == *path && is(&e.why) && e.why.unowned() == *unowned,
            "refusal {i} is of {}, for {}, unowned {}; want one of {path}, unowned {unowned}",
            e.path,
            e.why,
            e.why.unowned()
        );
    }
    assert_eq!(
        errs[errs.len() - 1].to_string(),
        "testdata/hypercase/rust/r/registry.json: its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers",
        "the stale registry's refusal"
    );

    // A file, or a directory, the tree can't read fails read_set at once,
    // as no registry it refuses: the tree's reading is what is wrong. What
    // fails is named by its path from the repository's top, whatever
    // corpus root is read.
    let good = view(&[
        ("c/x_test.go", test),
        ("testdata/hypercase/go/c/registry.json", &at("c", GO_TESTS)),
        ("c/a/x_test.go", test),
        (
            "testdata/hypercase/go/c~a/registry.json",
            &at("c", GO_TESTS),
        ),
    ]);
    for (name, want) in [
        ("testdata", "reading testdata: permission denied"),
        (
            "testdata/hypercase",
            "reading testdata/hypercase: permission denied",
        ),
        (
            "testdata/hypercase/go",
            "reading testdata/hypercase/go: permission denied",
        ),
        (
            "testdata/hypercase/go/c~a/registry.json",
            "reading testdata/hypercase/go/c~a/registry.json: permission denied",
        ),
        ("c/a", "reading c/a: permission denied"),
    ] {
        let fsys = Failing {
            fs: &good,
            name,
            from: 1,
            reads: Cell::new(0),
        };
        match read_set(&fsys, &dir_at("c"), false) {
            Err(SetFailure::Reading(err)) if err.to_string() == want => {}
            got => panic!(
                "read_set of a tree that can't read {name} gave {got:?}, want {want:?} alone"
            ),
        }
    }
    // testdata/, or testdata/hypercase/, as a symbolic link fails read_set
    // and read_roots at once, whatever it leads to: a revision's tree has
    // no files under it. On disk, as a view has no symbolic link.
    for (link, target) in [("testdata", "shared"), ("testdata/hypercase", "../shared")] {
        let reg = at("c", GO_TESTS);
        let files: [(&str, &[u8]); 3] = [
            ("c/x_test.go", test),
            ("shared/hypercase/go/c.json", &reg),
            ("shared/go/c.json", &reg),
        ];
        let dir = disk(&files, &[(link, target)]);
        let want = format!(
            "{link} is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it"
        );
        let fsys = osfs::dir_fs(dir.path());
        match read_set(&fsys, &dir_at("c"), false) {
            Err(SetFailure::Reading(err)) if err.to_string() == want => {}
            got => panic!("read_set with {link} a link gave {got:?}, want {want:?} alone"),
        }
        match read_roots(&fsys) {
            Err(SetFailure::Reading(err)) if err.to_string() == want => {}
            got => panic!("read_roots with {link} a link gave {got:?}, want {want:?} alone"),
        }
    }
}

/// TestReadRoots: the corpus roots a repository's registries name, each
/// root once, in order. read_roots checks every registry as read_set does,
/// so each file read_set refuses fails it, with the same refusals: one
/// whose head can't be read, whose corpus root can't be told, and one that
/// is stale, though its head names a corpus root. A repository with no
/// testdata/hypercase/ names none.
#[test]
fn test_read_roots() {
    let test: &[u8] = b"package x\n";
    let rust_tests: &[&str] = TEST_FILES.rust;
    let mut files: BTreeMap<&str, Vec<u8>> = BTreeMap::from([
        ("x_test.go", test.to_vec()),
        ("a/x/x_test.go", test.to_vec()),
        ("b/x_test.go", test.to_vec()),
        ("b/tests/corpus.rs", test.to_vec()),
        ("c/py/test_x.py", test.to_vec()),
        ("testdata/hypercase/go/b/registry.json", at("b", GO_TESTS)),
        (
            "testdata/hypercase/rust/b/registry.json",
            at("b", rust_tests),
        ),
        (
            "testdata/hypercase/go/a~x/registry.json",
            at("a/x", GO_TESTS),
        ),
        ("testdata/hypercase/go/_top/registry.json", at("a", GO_TESTS)),
        (
            "testdata/hypercase/py/c~py/registry.json",
            at(".", &["test_*.py"]),
        ),
    ]);
    let tree = |files: &BTreeMap<&str, Vec<u8>>| {
        View::new(
            files
                .iter()
                .map(|(p, d)| ((*p).to_owned(), d.clone()))
                .collect(),
        )
    };
    match read_roots(&tree(&files)) {
        Ok(roots) if roots == [top_dir(), dir_at("a"), dir_at("a/x"), dir_at("b")] => {}
        got => panic!("read_roots = {got:?}; want ., a, a/x and b"),
    }
    files.insert(
        "testdata/hypercase/go/n/registry.json",
        b"not json\n".to_vec(),
    );
    files.insert("testdata/hypercase/go/.hypercase-tmp-1", b"{".to_vec());
    files.remove("a/x/x_test.go");
    // serde's words for JSON it can't parse are its own, where Go's are
    // encoding/json's.
    let want = [
        "testdata/hypercase/go/.hypercase-tmp-1: it is a temp file left by a write that was cut short",
        "testdata/hypercase/go/a~x/registry.json: its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers",
        "testdata/hypercase/go/n/registry.json: it is not a registry: ",
    ];
    match read_roots(&tree(&files)) {
        Err(SetFailure::Refused(errs))
            if errs.len() == want.len()
                && errs[..2]
                    .iter()
                    .map(ToString::to_string)
                    .eq(want[..2].iter().map(|w| w.to_string()))
                && errs[2].to_string().starts_with(want[2]) => {}
        got => panic!(
            "read_roots of a repository with files read_set refuses = {got:?}; want\n{}",
            want.join("\n")
        ),
    }
    match read_roots(&view(&[("x_test.go", test)])) {
        Ok(roots) if roots.is_empty() => {}
        got => {
            panic!("read_roots of a repository with no testdata/hypercase/ = {got:?}; want none")
        }
    }
}

/// A registry a merge left git's conflict markers in is refused, by
/// [`peek`] and so by [`read_set`], with a message that names it, the byte
/// of the first marker and how to end the conflict, and is the registry of
/// its package, which its update writes. Go: TestReadSetConflict.
#[test]
fn test_read_set_conflict() {
    let data = String::from_utf8(at("c", GO_TESTS)).expect("UTF-8");
    let i = data
        .find("  \"corpusRoot\"")
        .unwrap_or_else(|| panic!("the registry records no corpusRoot:\n{data}"));
    let end = i + data[i..].find('\n').expect("a line") + 1;
    let line = &data[i..end];
    let conflicted = format!(
        "{}<<<<<<< HEAD\n{line}=======\n{}>>>>>>> main\n{}",
        &data[..i],
        line.replacen("\"c\"", "\"d\"", 1),
        &data[end..]
    );
    match peek(conflicted.as_bytes()) {
        Err(err)
            if err
                .find::<conflict::Error>()
                .is_some_and(|ce| ce.offset == i && ce.path.is_empty()) => {}
        got => panic!(
            "peek of a registry with conflict markers gives {got:?}; want a conflict::Error at byte {i}, with no path"
        ),
    }
    let fsys = view(&[
        ("c/x_test.go", b"package x\n".as_slice()),
        (
            "testdata/hypercase/go/c/registry.json",
            conflicted.as_bytes(),
        ),
    ]);
    let want = format!(
        "testdata/hypercase/go/c/registry.json has git's conflict markers at byte {i}. {}",
        conflict::PROCEDURE
    );
    match read_set(&fsys, &dir_at("c"), false) {
        Err(SetFailure::Refused(errs))
            if errs.len() == 1
                && errs[0].to_string() == want
                && !errs[0].why.unowned()
                && errs[0].lang == "go"
                && errs[0].package == dir_at("c") => {}
        got => panic!(
            "read_set of a registry with conflict markers gives {got:?}; want it refused as go's registry of c:\n{want}"
        ),
    }
}

/// A package's first update makes its harness directory with its registry
/// already in it, by [`tempwrite::unsynced_with_dir`], so [`read_set`],
/// reading the registries while writes may be in flight, as another
/// package's update reads them, finds the harness directory with its
/// registry or no harness directory, and refuses nothing, at the moment
/// before the rename too. With no write in flight, as in a normal run,
/// read_set refuses the temp directory, as a first update cut short at
/// that moment leaves it. Go: TestFirstRegistryWrite.
#[test]
fn test_first_registry_write() {
    // The packages a, whose registry is there, and b, whose first update
    // writes its registry, over the corpus root c.
    let a_reg = super::path_of("go", &dir_at("a"));
    let reg = at("c", GO_TESTS);
    let dir = disk(
        &[
            ("a/x_test.go", b"package x\n".as_slice()),
            ("b/x_test.go", b"package x\n".as_slice()),
            ("c/sheet/one.txtar", b"One sheet.\n".as_slice()),
            (a_reg.as_str(), reg.as_slice()),
        ],
        &[],
    );
    let top = dir.path().to_owned();
    let during: Rc<RefCell<Vec<String>>> = Rc::default();
    let normal: Rc<RefCell<Vec<String>>> = Rc::default();
    let (seen, refused) = (during.clone(), normal.clone());
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        if let Err(err) = read_set(&osfs::dir_fs(&top), &dir_at("c"), true) {
            seen.borrow_mut().push(format!("{err:?}"));
        } else {
            seen.borrow_mut().push(String::new());
        }
        let rel = tmp.strip_prefix(&format!("{top}/")).unwrap_or(tmp).to_owned();
        match read_set(&osfs::dir_fs(&top), &dir_at("c"), false) {
            Err(SetFailure::Refused(errs))
                if errs.len() == 1
                    && errs[0].path == rel
                    && matches!(&errs[0].why, Refusal::Unowned(err) if err.find::<TempError>().is_some()) => {}
            got => refused.borrow_mut().push(format!("{rel}: {got:?}")),
        }
        Ok(())
    })));
    let written =
        tempwrite::unsynced_with_dir(&dir.join(&super::path_of("go", &dir_at("b"))), &reg);
    hooks::AFTER_TEMP.set(None);
    written.expect("the write");
    let during = during.borrow();
    assert!(
        !during.is_empty(),
        "the write made no temp file or directory"
    );
    for err in during.iter().filter(|e| !e.is_empty()) {
        panic!("read_set, in flight, before the registry's rename, refuses the registries:\n{err}");
    }
    for err in normal.borrow().iter() {
        panic!(
            "read_set, with no write in flight, before the registry's rename, gives {err}; want the temp directory refused alone, as a temp file a write left"
        );
    }
    match read_set(&osfs::dir_fs(dir.path()), &dir_at("c"), false) {
        Ok(s) if s.regs.len() == 2 => {}
        got => panic!("read_set after the write gives {got:?}; want a's registry and b's"),
    }
}

/// TestReadSetLinks: read_set matches each package's test files within the
/// tree it reads, the repository's top, so a symbolic link to a test file
/// counts where it resolves within the repository, though into another
/// package's directory, and a link that leaves the repository counts for
/// no test file, though where it leads has one on disk. Each tree is on
/// disk.
#[test]
fn test_read_set_links() {
    let test: &[u8] = b"package x\n";
    let c_reg = at("c", GO_TESTS);
    type Files<'a> = Vec<(&'a str, &'a [u8])>;
    // Each tree's repository is w, which read_set reads. Each case's last
    // is the one registry read_set refuses, as stale, or "" for none.
    let cases: [(&str, Files<'_>, &[(&str, &str)], &str); 4] = [
        (
            "a link out of the repository",
            vec![
                ("w/testdata/hypercase/go/c/registry.json", &c_reg),
                ("shared/x_test.go", test),
            ],
            &[("w/c/x_test.go", "../../shared/x_test.go")],
            "testdata/hypercase/go/c/registry.json",
        ),
        (
            "a link out of the repository, from a package below the corpus root",
            vec![
                ("w/testdata/hypercase/go/c~a/registry.json", &c_reg),
                ("shared/x_test.go", test),
            ],
            &[("w/c/a/x_test.go", "../../../shared/x_test.go")],
            "testdata/hypercase/go/c~a/registry.json",
        ),
        (
            "a link out of the corpus root, into another package's directory",
            vec![
                ("w/testdata/hypercase/go/c/registry.json", &c_reg),
                ("w/g/x_test.go", test),
                ("w/testdata/hypercase/go/g/registry.json", &c_reg),
            ],
            &[("w/c/x_test.go", "../g/x_test.go")],
            "",
        ),
        (
            "a link within the corpus root",
            vec![
                ("w/c/shared/x_test.go", test),
                ("w/testdata/hypercase/go/c/registry.json", &c_reg),
            ],
            &[("w/c/x_test.go", "shared/x_test.go")],
            "",
        ),
    ];
    for (name, files, links, want_stale) in cases {
        let dir = disk(&files, links);
        let got = read_set(&osfs::dir_fs(&dir.join("w")), &dir_at("c"), false);
        let stale = match &got {
            Err(SetFailure::Refused(errs))
                if errs.len() == 1 && matches!(errs[0].why, Refusal::Stale(_)) =>
            {
                errs[0].path.as_str()
            }
            _ => "",
        };
        assert!(
            stale == want_stale && (!want_stale.is_empty() || got.is_ok()),
            "{name}: got {got:?}; want stale {want_stale:?}"
        );
    }
}

/// TestReadSetPackageLinks: a package whose path from the repository's top
/// goes through a symbolic link, its own directory or one above it, under
/// the corpus root or beside it, has its test files under the link on
/// disk, and none in a revision's tree, which has no files under a link.
/// So every reader refuses its registry alike, on disk, in the working
/// tree and in a commit, naming the link, as one no update writes. The
/// registry of the package by its real path, where the same test files
/// are, each takes.
#[test]
fn test_read_set_package_links() {
    let g = gittest::Repo::new();
    let reg = String::from_utf8(at("c", GO_TESTS)).expect("a registry is UTF-8");
    g.write(
        &[
            ("c/real/x_test.go", "package x\n".to_owned()),
            ("c/real/sub/x_test.go", "package x\n".to_owned()),
            ("testdata/hypercase/go/c~real/registry.json", reg.clone()),
            ("testdata/hypercase/go/c~link/registry.json", reg.clone()),
            (
                "testdata/hypercase/go/c~link~sub/registry.json",
                reg.clone(),
            ),
            ("testdata/hypercase/go/g/registry.json", reg),
        ]
        .into_iter()
        .map(|(p, data)| (p.to_owned(), data))
        .collect(),
    );
    for (link, target) in [("c/link", "real"), ("g", "c/real")] {
        if let Err(err) = osfs::symlink(target, &jenny::fs::join(&[g.dir.as_str(), link])) {
            eprintln!("skipped: no symbolic links here: {err}");
            return;
        }
    }
    let commit = g.commit("links");
    let repo =
        gitfs::Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
    let tree = repo.tree(&commit).unwrap_or_else(|err| panic!("{err}"));
    let why = ", and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files";
    let want = [
        format!(
            "testdata/hypercase/go/c~link/registry.json: its package's path, c/link, goes through the symbolic link c/link{why}"
        ),
        format!(
            "testdata/hypercase/go/c~link~sub/registry.json: its package's path, c/link/sub, goes through the symbolic link c/link{why}"
        ),
        format!(
            "testdata/hypercase/go/g/registry.json: its package's path, g, goes through the symbolic link g{why}"
        ),
    ];
    let trees: [(&str, &dyn Fs); 3] = [
        ("on disk", &osfs::dir_fs(&g.dir)),
        ("in the working tree", &gitfs::work_tree(&g.dir)),
        ("in a commit", &tree),
    ];
    for (name, fsys) in trees {
        let got = read_set(fsys, &dir_at("c"), false);
        let refused = match &got {
            Err(SetFailure::Refused(errs))
                if errs.iter().all(|e| match &e.why {
                    Refusal::Unowned(err) => err.find::<LinkError>().is_some(),
                    _ => false,
                }) =>
            {
                errs.iter().map(ToString::to_string).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        assert!(
            refused == want,
            "read_set {name} of a corpus root with packages through symbolic links gave {got:?}; want their registries refused alone, as ones no update writes:\n{}",
            want.join("\n")
        );
    }
    repo.close().unwrap_or_else(|err| panic!("{err}"));
}

/// TestReadSetNestedRepository: a package whose path from the repository's
/// top goes into a git repository nested in it, as a submodule is, its own
/// directory or one above it, has its test files on disk and in the working
/// tree, and none in a commit, which records only the nested repository's
/// commit. So every reader refuses its registry alike, on disk, in the
/// working tree and in a commit, naming the nested repository, as one no
/// update writes. A symbolic link in the nested repository is in no commit
/// either, and each reader names the repository, the first of the two on
/// the package's path.
#[test]
fn test_read_set_nested_repository() {
    let g = gittest::Repo::new();
    let reg = String::from_utf8(at(".", GO_TESTS)).expect("a registry is UTF-8");
    g.write(
        &[
            ("x_test.go", "package x\n".to_owned()),
            ("sub/x_test.go", "package x\n".to_owned()),
            ("sub/pkg/x_test.go", "package x\n".to_owned()),
            ("testdata/hypercase/go/_top/registry.json", reg.clone()),
            ("testdata/hypercase/go/sub/registry.json", reg.clone()),
            ("testdata/hypercase/go/sub~pkg/registry.json", reg.clone()),
            ("testdata/hypercase/go/sub~link/registry.json", reg),
        ]
        .into_iter()
        .map(|(p, data)| (p.to_owned(), data))
        .collect(),
    );
    if let Err(err) = osfs::symlink("pkg", &jenny::fs::join(&[g.dir.as_str(), "sub", "link"])) {
        eprintln!("skipped: no symbolic links here: {err}");
        return;
    }
    g.git(&[
        "-C",
        "sub",
        "init",
        "-q",
        "-b",
        "main",
        "--object-format=sha1",
    ]);
    g.git(&["-C", "sub", "add", "-A"]);
    g.git(&["-C", "sub", "commit", "-q", "-m", "sub"]);
    let commit = g.commit("a submodule");
    let repo =
        gitfs::Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
    let tree = repo.tree(&commit).unwrap_or_else(|err| panic!("{err}"));
    let why = ", is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files";
    let want = [
        format!("testdata/hypercase/go/sub/registry.json: its package's directory, sub{why}"),
        format!(
            "testdata/hypercase/go/sub~link/registry.json: its package's directory, sub/link{why}"
        ),
        format!(
            "testdata/hypercase/go/sub~pkg/registry.json: its package's directory, sub/pkg{why}"
        ),
    ];
    let trees: [(&str, &dyn Fs); 3] = [
        ("on disk", &osfs::dir_fs(&g.dir)),
        ("in the working tree", &gitfs::work_tree(&g.dir)),
        ("in a commit", &tree),
    ];
    for (name, fsys) in trees {
        let got = read_set(fsys, &top_dir(), false);
        let refused = match &got {
            Err(SetFailure::Refused(errs))
                if errs.iter().all(|e| match &e.why {
                    Refusal::Unowned(err) => err.find::<OutsideError>().is_some(),
                    _ => false,
                }) =>
            {
                errs.iter().map(ToString::to_string).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        assert!(
            refused == want,
            "read_set {name} of a repository with packages in a nested repository gave {got:?}; want their registries refused alone, as ones no update writes:\n{}",
            want.join("\n")
        );
    }
    repo.close().unwrap_or_else(|err| panic!("{err}"));
}

/// TestReadSetCorpusRoots: a registry whose corpus root's path from the
/// repository's top goes through a symbolic link has the corpus root's
/// inputs under the link on disk, and none in a revision's tree, which has
/// no files under a link; one whose corpus root is in a git repository
/// nested in the tree, as a submodule is, has them on disk and in the
/// working tree, and none in a commit. So every reader refuses each alike,
/// on disk, in the working tree and in a commit, naming the link or the
/// repository, as one no update writes. A registry whose corpus root is the
/// link's target each takes, and so one whose corpus root is gone: a
/// commit has no directory of a corpus root with no files, so every reader
/// finds no inputs there.
#[test]
fn test_read_set_corpus_roots() {
    let g = gittest::Repo::new();
    let reg = |c: &str| String::from_utf8(at(c, GO_TESTS)).expect("a registry is UTF-8");
    g.write(
        &[
            ("p/x_test.go", "package x\n".to_owned()),
            ("q/x_test.go", "package x\n".to_owned()),
            ("r/x_test.go", "package x\n".to_owned()),
            ("s/x_test.go", "package x\n".to_owned()),
            ("real/testdata/sheet/x.txtar", "An input.\n".to_owned()),
            ("sub/corp/testdata/sheet/x.txtar", "An input.\n".to_owned()),
            ("testdata/hypercase/go/p/registry.json", reg("real")),
            ("testdata/hypercase/go/q/registry.json", reg("link")),
            ("testdata/hypercase/go/r/registry.json", reg("sub/corp")),
            ("testdata/hypercase/go/s/registry.json", reg("gone")),
        ]
        .into_iter()
        .map(|(p, data)| (p.to_owned(), data))
        .collect(),
    );
    if let Err(err) = osfs::symlink("real", &jenny::fs::join(&[g.dir.as_str(), "link"])) {
        eprintln!("skipped: no symbolic links here: {err}");
        return;
    }
    g.git(&[
        "-C",
        "sub",
        "init",
        "-q",
        "-b",
        "main",
        "--object-format=sha1",
    ]);
    g.git(&["-C", "sub", "add", "-A"]);
    g.git(&["-C", "sub", "commit", "-q", "-m", "sub"]);
    let commit = g.commit("corpus roots");
    let repo =
        gitfs::Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
    let tree = repo.tree(&commit).unwrap_or_else(|err| panic!("{err}"));
    let want = [
        "testdata/hypercase/go/q/registry.json: its corpus root's path, link, goes through the symbolic link link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the corpus root's inputs",
        "testdata/hypercase/go/r/registry.json: its corpus root, sub/corp, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files",
    ];
    let trees: [(&str, &dyn Fs); 3] = [
        ("on disk", &osfs::dir_fs(&g.dir)),
        ("in the working tree", &gitfs::work_tree(&g.dir)),
        ("in a commit", &tree),
    ];
    for (name, fsys) in trees {
        let got = read_set(fsys, &dir_at("real"), false);
        let refused = match &got {
            Err(SetFailure::Refused(errs))
                if errs.iter().all(|e| match &e.why {
                    Refusal::Unowned(err) => err.find::<RootError>().is_some(),
                    _ => false,
                }) =>
            {
                errs.iter().map(ToString::to_string).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        assert!(
            refused == want,
            "read_set {name} of a repository with corpus roots through a symbolic link and in a nested repository gave {got:?}; want their registries refused alone, as ones no update writes:\n{}",
            want.join("\n")
        );
    }
    repo.close().unwrap_or_else(|err| panic!("{err}"));
}

/// TestReadSetFinderFiles records that a file the system leaves in a
/// directory, as Finder leaves .DS_Store, is no registry's file, in the
/// repository's testdata/hypercase/ and in a language's directory there,
/// so read_set refuses the set, on disk and in the working tree alike, and
/// every reader with it. A registry's file may start with a dot, as the
/// top's own package's, ..json, does, so read_set can't pass over a file
/// for its dot. How a registry's file is named waits on hypercase#246.
#[test]
fn test_read_set_finder_files() {
    let dir = disk(
        &[
            ("x_test.go", b"package x\n"),
            ("testdata/hypercase/go/_top/registry.json", &at(".", GO_TESTS)),
            ("testdata/hypercase/.DS_Store", b""),
            ("testdata/hypercase/go/.DS_Store", b""),
        ],
        &[],
    );
    let want = [
        "testdata/hypercase/.DS_Store: it is no registry's file: testdata/hypercase has a directory for each language, of its registries",
        "testdata/hypercase/go/.DS_Store: it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it",
    ];
    let trees: [(&str, &dyn Fs); 2] = [
        ("on disk", &osfs::dir_fs(dir.path())),
        ("in the working tree", &gitfs::work_tree(dir.path())),
    ];
    for (name, fsys) in trees {
        let got = read_set(fsys, &top_dir(), false);
        let refused = match &got {
            Err(SetFailure::Refused(errs)) if errs.iter().all(|e| e.why.unowned()) => {
                errs.iter().map(ToString::to_string).collect::<Vec<_>>()
            }
            _ => Vec::new(),
        };
        assert!(
            refused == want,
            "read_set {name} of a corpus root with .DS_Store files gave {got:?}; want the files refused as no registry's\n{}",
            want.join("\n")
        );
    }
}

/// A tree whose reads of `name`, by read_file, read_dir or stat, fail from
/// its `from`th on, as permission denied; its lstat is its stat. Go:
/// failing, whose Open of name fails so; Go's fs.ReadFile, fs.ReadDir and
/// fs.Stat each open the file, and fs.Lstat is fs.Stat of a tree that
/// can't read a link.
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

/// TestHasTestFile: a test file pattern matches a test file under the
/// package's directory, an element at a time, each by Go's path.Match,
/// through directories, as the directories list each entry, so no symbolic
/// link to a directory is followed on the way. A test file is a regular
/// file, or a symbolic link that resolves to one in the tree, as each
/// toolchain compiles it: not a link to a directory, to nothing, to an
/// absolute path, out of the tree, or in a loop. A * matches no slash, and
/// an escaped meta character matches itself. Go's patterns and Rust's are
/// matched by the same rule, with no knowledge of either toolchain. The
/// table is Go's. Each tree is on disk, and has the regular file shared/f
/// and the directory shared/d, which has a.rs and main.rs; beside it,
/// outside it, is the regular file f, which an absolute target names.
#[test]
fn test_has_test_file() {
    type Links = &'static [(&'static str, &'static str)];
    let table: [(&str, &[&str], Links, bool); 24] = [
        ("[^._]*_test.go", &["p/x_test.go"], &[], true),
        (
            "[^._]*_test.go",
            &[
                "p/_x_test.go",
                "p/.x_test.go",
                "p/x_test.go/a",
                "p/a/x_test.go",
                "p/x.go",
            ],
            &[],
            false,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "../shared/f")],
            true,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "y"), ("p/y", "../shared/f")],
            true,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "../d/a.rs"), ("d", "shared/d")],
            true,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "../shared/d")],
            false,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "../shared/missing")],
            false,
        ),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "../shared/f/")],
            false,
        ),
        ("[^._]*_test.go", &[], &[("p/x_test.go", "../../f")], false),
        ("[^._]*_test.go", &[], &[("p/x_test.go", "/f")], false),
        (
            "[^._]*_test.go",
            &[],
            &[("p/x_test.go", "y"), ("p/y", "x_test.go")],
            false,
        ),
        ("tests/[^.]*.rs", &["p/tests/a.rs"], &[], true),
        (
            "tests/[^.]*.rs",
            &[
                "p/tests/.a.rs",
                "p/tests/a.rs/x",
                "p/tests/b/a.rs",
                "p/a.rs",
            ],
            &[],
            false,
        ),
        (
            "tests/[^.]*.rs",
            &[],
            &[("p/tests/a.rs", "../../shared/f")],
            true,
        ),
        ("tests/[^.]*.rs", &[], &[("p/tests", "../shared/d")], false),
        ("tests/[^.]*/main.rs", &["p/tests/a/main.rs"], &[], true),
        (
            "tests/[^.]*/main.rs",
            &["p/tests/.a/main.rs", "p/tests/a/b/main.rs"],
            &[],
            false,
        ),
        (
            "tests/[^.]*/main.rs",
            &[],
            &[("p/tests/a", "../../shared/d")],
            false,
        ),
        ("*", &["p/a/b"], &[], false),
        ("*/*", &["p/a/b"], &[], true),
        ("src/t.rs", &["p/src/t.rs"], &[], true),
        (r"a\*.rs", &["p/a*.rs"], &[], true),
        (r"a\*.rs", &["p/ab.rs"], &[], false),
        ("test_*.py", &["p/test_x.py"], &[], true),
    ];
    let mut wrong = Vec::new();
    for (pattern, files, links, want) in table {
        let dir = TempDir::new();
        for f in [
            "f",
            "tree/shared/f",
            "tree/shared/d/a.rs",
            "tree/shared/d/main.rs",
        ] {
            write(&dir.join(f), b"");
        }
        for f in files {
            write(&dir.join(&format!("tree/{f}")), b"");
        }
        for (l, target) in links {
            let link = dir.join(&format!("tree/{l}"));
            let target = if target.starts_with('/') {
                format!("{}{target}", dir.path())
            } else {
                (*target).to_owned()
            };
            std::fs::create_dir_all(jenny::fs::dir(&link)).expect("the link's directory");
            std::os::unix::fs::symlink(&target, &link)
                .unwrap_or_else(|err| panic!("linking {l}: {err}"));
        }
        let fsys = osfs::dir_fs(&dir.join("tree"));
        match has_test_file(&fsys, "p", &strs(&[pattern])) {
            Ok(got) if got == want => {}
            got => wrong.push(format!(
                "{pattern} over {files:?} and the links {links:?}: got {:?}, want {want}",
                got.map_err(|e| e.to_string())
            )),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // One pattern that matches is enough.
    let fsys = view(&[("p/tests/a/main.rs", b""), ("f", b"")]);
    match has_test_file(&fsys, "p", &strs(TEST_FILES.rust)) {
        Ok(true) => {}
        got => panic!(
            "Rust's patterns over tests/a/main.rs: got {:?}, want true",
            got.map_err(|e| e.to_string())
        ),
    }
    // A harness's directory that is gone, or is a file, has no test file.
    for dir in ["gone", "f"] {
        match has_test_file(&fsys, dir, &strs(&["*"])) {
            Ok(false) => {}
            got => panic!(
                "the pattern * in {dir}: got {:?}, want false",
                got.map_err(|e| e.to_string())
            ),
        }
    }
    // A directory the tree can't read is the error.
    let failing = Failing {
        fs: &fsys,
        name: "p/tests",
        from: 1,
        reads: Cell::new(0),
    };
    match has_test_file(&failing, "p", &strs(&["tests/[^.]*.rs"])) {
        Err(err) if err.to_string() == "open p/tests: permission denied" => {}
        got => panic!(
            "a directory the tree can't read: got {:?}",
            got.map_err(|e| e.to_string())
        ),
    }
    // So is a link the tree can't read.
    let dir = TempDir::new();
    write(&dir.join("shared/f"), b"");
    std::fs::create_dir_all(dir.join("p")).expect("p");
    std::os::unix::fs::symlink("../shared/f", dir.join("p/x_test.go")).expect("the link");
    let linked = osfs::dir_fs(dir.path());
    let failing = Failing {
        fs: &linked,
        name: "p/x_test.go",
        from: 1,
        reads: Cell::new(0),
    };
    match has_test_file(&failing, "p", &strs(&["[^._]*_test.go"])) {
        Err(err) if err.to_string() == "open p/x_test.go: permission denied" => {}
        got => panic!(
            "a link the tree can't read: got {:?}",
            got.map_err(|e| e.to_string())
        ),
    }
}

/// The patterns a Rust run's registry records, by [`root::test_files`] of a
/// package's manifest, match a regular file of a package that has tests
/// where Cargo lists a test target of it, by the cargo that runs the test:
/// `cargo metadata` of a workspace with a package of each layout, each
/// with an edition of its own or the workspace's. They part where Cargo
/// lists a target whose file is missing or a directory, which it then
/// fails to build, so no test of it runs; and where a `[[test]]` path
/// leaves the package's directory, under which a reader matches the
/// patterns, or the package has no test target, so the run refuses the
/// manifest and writes no registry. Where the tests directory's targets
/// are off, by the `autotests` key or by a `[[test]]` table in the 2015
/// edition, a file of the directory that Cargo makes no target of matches
/// no pattern: of each package's files, those a pattern matches are the
/// files of its test targets. Go has no counterpart: a Go package's tests
/// are its `_test.go` files.
///
/// [`root::test_files`]: crate::internal::root::test_files
#[test]
fn test_test_files_as_cargo_finds_them() {
    let cargo = std::env::var("CARGO").expect("cargo sets CARGO for the tests it runs");
    const TABLE: &str = "\n[[test]]\nname = \"it\"\npath = \"check/it.rs\"\n";
    const NAMED: &str = "\n[[test]]\nname = \"it\"\n";
    const ED: &str = "edition = \"2021\"\n";
    const INHERIT: &str = "edition.workspace = true\n";
    // Each package's name, its edition key, what its manifest adds to its
    // package table, its files, whether Cargo lists a test target of it,
    // and whether one of the patterns its registry records matches a file.
    let table: [(&str, &str, &str, &[&str], bool, bool); 25] = [
        ("none", ED, "", &[], false, false),
        ("rsfile", ED, "", &["tests/a.rs"], true, true),
        ("dotfile", ED, "", &["tests/.z.rs"], false, false),
        ("underfile", ED, "", &["tests/_w.rs"], true, true),
        ("main", ED, "", &["tests/it/main.rs"], true, true),
        ("dotmain", ED, "", &["tests/.y/main.rs"], false, false),
        ("undermain", ED, "", &["tests/_x/main.rs"], true, true),
        ("helpers", ED, "", &["tests/sub/helper.rs"], false, false),
        ("notrs", ED, "", &["tests/notes.txt"], false, false),
        ("dirrs", ED, "", &["tests/a.rs/x"], false, false),
        ("dirmain", ED, "", &["tests/it/main.rs/x"], true, false),
        ("tabled", ED, TABLE, &["check/it.rs"], true, true),
        ("tablemissing", ED, TABLE, &[], true, false),
        ("tabledir", ED, TABLE, &["check/it.rs/x"], true, false),
        (
            "tableup",
            ED,
            "\n[[test]]\nname = \"it\"\npath = \"../shared/it.rs\"\n",
            &[],
            true,
            false,
        ),
        (
            "tableother",
            ED,
            "\n[[bench]]\nname = \"it\"\npath = \"check/it.rs\"\n",
            &["check/it.rs"],
            false,
            false,
        ),
        (
            "autotests",
            ED,
            "autotests = false\n",
            &["tests/a.rs"],
            false,
            false,
        ),
        (
            "autotabled",
            ED,
            "autotests = false\n[[test]]\nname = \"it\"\npath = \"check/it.rs\"\n",
            &["tests/a.rs"],
            true,
            false,
        ),
        (
            "autonamed",
            ED,
            "autotests = false\n[[test]]\nname = \"it\"\n",
            &["tests/it.rs"],
            true,
            true,
        ),
        (
            "autonamedmain",
            ED,
            "autotests = false\n[[test]]\nname = \"it\"\n",
            &["tests/it/main.rs"],
            true,
            true,
        ),
        (
            "ed2015",
            "edition = \"2015\"\n",
            TABLE,
            &["tests/a.rs"],
            true,
            false,
        ),
        ("noedition", "", TABLE, &["tests/a.rs"], true, false),
        ("noeditionnamed", "", NAMED, &["tests/it.rs"], true, true),
        ("inherited", INHERIT, TABLE, &["tests/a.rs"], true, true),
        ("inheritedalone", INHERIT, "", &["tests/a.rs"], true, true),
    ];
    let dir = TempDir::new();
    let members: Vec<String> = table.iter().map(|(n, ..)| quote(n)).collect();
    let workspace = format!(
        "[workspace]\nmembers = [{}]\n\n[workspace.package]\nedition = \"2021\"\n",
        members.join(", ")
    );
    write(&dir.join("Cargo.toml"), workspace.as_bytes());
    write(&dir.join("shared/it.rs"), b"");
    for (name, edition, extra, files, ..) in table {
        write(
            &dir.join(&format!("{name}/Cargo.toml")),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\n{edition}{extra}")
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
    let top = std::fs::canonicalize(dir.path()).expect("the workspace's real path");
    // The files of a package's test targets, by their paths from its
    // directory.
    let targets = |name: &str| -> Vec<String> {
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
            .filter(|t| {
                t["kind"]
                    .as_array()
                    .is_some_and(|k| k.iter().any(|k| k == "test"))
            })
            .map(|t| {
                let src = PathBuf::from(t["src_path"].as_str().expect("a target's src_path"));
                src.strip_prefix(top.join(name))
                    .unwrap_or_else(|_| panic!("{name}'s target {src:?} is outside it"))
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    };
    let fsys = osfs::dir_fs(dir.path());
    let mut wrong = Vec::new();
    for (name, _, _, files, lists, has) in table {
        let targets = targets(name);
        if !targets.is_empty() != lists {
            wrong.push(format!(
                "{name}: cargo lists a test target: {}, and the test expects {lists}",
                !lists
            ));
        }
        let manifest = fsys
            .read_file(&format!("{name}/Cargo.toml"))
            .unwrap_or_else(|err| panic!("{err}"));
        // tableup's [[test]] path leaves its directory, and autotests has
        // no test target, which the run refuses.
        let patterns = match (
            name,
            crate::internal::root::test_files(&manifest, workspace.as_bytes()),
        ) {
            ("tableup", Err(TestFilesError::Outside(err))) if err.path == "../shared/it.rs" => {
                continue;
            }
            ("autotests", Err(TestFilesError::NoTarget)) => continue,
            (_, Ok(ps)) if name != "tableup" && name != "autotests" => ps,
            (_, got) => {
                wrong.push(format!("test_files({name}) = {got:?}"));
                continue;
            }
        };
        match has_test_file(&fsys, name, &patterns) {
            Ok(got) if got == has => {}
            got => wrong.push(format!(
                "has_test_file({name}, {patterns:?}): got {:?}, want {has}",
                got.map_err(|e| e.to_string())
            )),
        }
        // Each of the package's files is a test target's where a pattern
        // matches its path.
        for f in files {
            let elems: Vec<&str> = f.split('/').collect();
            let matched = patterns.iter().any(|p| {
                let pe: Vec<&str> = p.split('/').collect();
                pe.len() == elems.len()
                    && pe
                        .iter()
                        .zip(&elems)
                        .all(|(p, e)| jenny::fs::r#match(p, e).unwrap_or(false))
            });
            if matched != targets.iter().any(|t| t == f) {
                wrong.push(format!(
                    "{name}/{f}: a pattern of {patterns:?} matches it: {matched}, and cargo's test targets are {targets:?}"
                ));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A suite over [`View`] records its input with the spelling [`RAW_INPUT`]
/// and the path [`type_name`] gives View, which [`raw_rust`] writes out, as
/// Go's records io/fs.FS's. No Rust type is spelled [`RAW_INPUT`]: the
/// spelling of a type keeps its module.
#[test]
fn test_raw_input() {
    assert_eq!(raw_rust().path, type_name::<View>());
    assert_ne!(crate::regfile::spelling(type_name::<View>()), RAW_INPUT);
}

/// A type as a registry records it, by its spelling and its path.
fn type_name_of(spelling: &str, path: &str) -> TypeName {
    TypeName {
        spelling: spelling.to_owned(),
        path: path.to_owned(),
    }
}

/// The raw input view as a Rust suite's input records it.
fn raw_rust() -> TypeName {
    type_name_of(RAW_INPUT, "hypercase::archive::fs::View")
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
