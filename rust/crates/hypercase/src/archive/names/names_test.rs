// Ported from github.com/sdboyer/hypercase/names_test.go (14b8f25f), and
// the corpus testdata/names, which hypercase's own corpus runs in Go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fmt::Write as _;

use jenny::quote::quote;

use super::{
    CaseId, InputId, InputKind, Member, NameError, TestId, parse_case_id, parse_input,
    parse_member, parse_perturbation_id, parse_test_id,
};
use crate::archive::{PERTURBATION, VARIANT, valid_name};
use crate::toolchain::LANG;

/// Which input `id` names, in a list's record. Go: inputWords.
fn input_words(id: &InputId) -> String {
    match id.kind() {
        None => "the base".to_owned(),
        Some(InputKind::Perturbation) => format!(
            "the {} {}, made by the {} hypercase",
            InputKind::Perturbation.as_str(),
            id.name(),
            id.lang()
        ),
        Some(k) => format!("the {} {}", k.as_str(), id.name()),
    }
}

/// The lines a list records of a test, where there is one.
fn test_lines(lines: &mut Vec<String>, test: &TestId) {
    if !test.is_zero() {
        lines.push(format!("test: {}", test.name()));
        lines.push(format!("lang: {}", test.lang()));
    }
}

/// What the sections list records of a name the grammar takes, and the
/// name it writes back. Go: the sections entry of nameLists.
fn section_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let m = parse_member(name)?;
    let mut lines = vec![
        format!("input: {}", input_words(m.input())),
        format!("top: {}", m.top()),
    ];
    test_lines(&mut lines, m.test());
    if !m.path().is_empty() {
        lines.push(format!("path: {}", m.path()));
    }
    lines.push(
        if m.hand_written() {
            "hand-written"
        } else {
            "update-written"
        }
        .to_owned(),
    );
    Ok((lines, m.to_string()))
}

/// What the inputs list records of a name, and the name it writes back. Go:
/// the inputs entry of nameLists.
fn input_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let id = parse_input(name)?;
    let lines = vec![
        format!("input: {}", input_words(&id)),
        format!("prefix: {}", quote(&id.prefix())),
    ];
    Ok((lines, id.to_string()))
}

/// What the tests list records of a test, and the test it writes back. Go:
/// the tests entry of nameLists.
fn tests_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let t = parse_test_id(name)?;
    let lines = vec![format!("name: {}", t.name()), format!("lang: {}", t.lang())];
    Ok((lines, t.to_string()))
}

/// What the addresses list records of an address, and the address it
/// writes back. Go: the addresses entry of nameLists.
fn address_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let c = parse_case_id(name)?;
    let mut lines = vec![
        format!("corpus: {}", c.corpus()),
        format!("archive: {}", c.archive()),
        format!("input: {}", input_words(c.input())),
    ];
    test_lines(&mut lines, c.test());
    Ok((lines, c.to_string()))
}

type Parser = fn(&str) -> Result<(Vec<String>, String), NameError>;

/// Takes each name of a list apart with `parse`, and compares the record
/// with the one the corpus commits, where Go's refusal of a name that is no
/// test gives a test of Go's language as its example, and Rust's one of
/// Rust's; each name the parser takes writes back as itself. Go:
/// namesSuite's Run, for one list.
fn check_list(what: &str, parse: Parser, (names, want): (&[&str], &str)) {
    let want = want.replace("as evaluate/go\n", &format!("as evaluate/{}\n", LANG.rust));
    let mut b = String::new();
    for name in names {
        writeln!(b, "{}", quote(name)).unwrap();
        match parse(name) {
            Err(err) => writeln!(b, "  refused: {err}").unwrap(),
            Ok((lines, back)) => {
                for s in lines {
                    writeln!(b, "  {s}").unwrap();
                }
                assert_eq!(&back, name, "{what}: {name:?} writes back as {back:?}");
            }
        }
    }
    assert_eq!(b, want, "{what}");
}

/// Go: the names suite's sections.txt of testdata/names/base.txtar.
#[test]
fn test_names_base() {
    check_list("base", section_lines, BASE_SECTIONS);
}

/// Go: the names suite's inputs.txt of testdata/names/inputs.txtar.
#[test]
fn test_names_inputs() {
    check_list("inputs", input_lines, INPUTS_INPUTS);
}

/// Go: the names suite's sections.txt of
/// testdata/names/perturbations.txtar.
#[test]
fn test_names_perturbations() {
    check_list("perturbations", section_lines, PERTURBATIONS_SECTIONS);
}

/// Go: the names suite's sections.txt of testdata/names/variants.txtar.
#[test]
fn test_names_variants() {
    check_list("variants", section_lines, VARIANTS_SECTIONS);
}

/// Go: the names suite's tests.txt of testdata/names/tests.txtar.
#[test]
fn test_names_tests() {
    check_list("tests", tests_lines, TESTS_TESTS);
}

/// Go: the names suite's addresses.txt of testdata/names/addresses.txtar.
#[test]
fn test_names_addresses() {
    check_list("addresses", address_lines, ADDRESSES_ADDRESSES);
}

/// Calls `f` with every string of up to `max` tokens, each pair joined by
/// one of `seps`.
fn each_string(tokens: &[&str], seps: &[&str], max: usize, f: &mut dyn FnMut(&str)) {
    fn grow(
        s: &mut String,
        n: usize,
        tokens: &[&str],
        seps: &[&str],
        max: usize,
        f: &mut dyn FnMut(&str),
    ) {
        f(s);
        if n == max {
            return;
        }
        let joins: &[&str] = if n == 0 { &[""] } else { seps };
        for j in joins {
            for t in tokens {
                let len = s.len();
                s.push_str(j);
                s.push_str(t);
                grow(s, n + 1, tokens, seps, max, f);
                s.truncate(len);
            }
        }
    }
    grow(&mut String::new(), 0, tokens, seps, max, f);
}

/// Every section name [`parse_member`] takes writes back as itself, and
/// parses again to the same Member: over every name of up to six segments
/// drawn from the grammar's words, names it refuses, and the empty segment.
#[test]
fn test_member_round_trip() {
    let tokens = [
        "in",
        "out",
        "via",
        "variant",
        "perturbation",
        "gaps",
        "delete",
        "x",
        "X",
        "",
    ];
    let mut taken = 0;
    each_string(&tokens, &["/"], 6, &mut |s| {
        if let Ok(m) = parse_member(s) {
            taken += 1;
            assert_eq!(m.to_string(), s, "parse_member({s:?}) writes back");
            assert_eq!(parse_member(&m.to_string()).as_ref(), Ok(&m), "{s:?}");
        }
    });
    assert!(taken > 0, "the grammar took no name");
}

/// Every section name [`parse_member`] takes under a perturbation's prefix
/// writes back as itself: the out/ and via/ sections of a perturbation's
/// variant name a test and a language after the variant's own name and
/// language, more segments than [`test_member_round_trip`] reaches.
#[test]
fn test_perturbation_member_round_trip() {
    let tokens = ["in", "out", "via", "declined", "delete", "x", "X", ""];
    let mut taken = 0;
    each_string(&tokens, &["/"], 5, &mut |s| {
        let s = format!("{PERTURBATION}/x/x/{s}");
        if let Ok(m) = parse_member(&s) {
            taken += 1;
            assert_eq!(m.to_string(), s, "parse_member({s:?}) writes back");
            assert_eq!(parse_member(&m.to_string()).as_ref(), Ok(&m), "{s:?}");
        }
    });
    assert!(taken > 0, "the grammar took no name");
}

/// Every test [`parse_test_id`] takes writes back as itself.
#[test]
fn test_test_id_round_trip() {
    let tokens = ["a", "variant", "perturbation", "A", "a-b", ""];
    let mut taken = 0;
    each_string(&tokens, &["/"], 3, &mut |s| {
        if let Ok(t) = parse_test_id(s) {
            taken += 1;
            assert_eq!(t.to_string(), s, "parse_test_id({s:?}) writes back");
        }
    });
    assert!(taken > 0, "no test was taken");
}

/// Every perturbation's variant [`parse_perturbation_id`] takes writes back
/// as itself.
#[test]
fn test_perturbation_id_round_trip() {
    let tokens = ["a", "variant", "perturbation", "A", "a-b", ""];
    let mut taken = 0;
    each_string(&tokens, &["/"], 3, &mut |s| {
        if let Ok(id) = parse_perturbation_id(s) {
            taken += 1;
            assert_eq!(
                id.name_and_lang(),
                s,
                "parse_perturbation_id({s:?}) writes back"
            );
        }
    });
    assert!(taken > 0, "no variant was taken");
}

/// A TestId is valid exactly when [`parse_test_id`] takes back what its
/// Display writes, over each pair of a name and a language drawn from
/// names the naming rule accepts, names it refuses, and the two words a
/// test's name can't be. Go: TestTestIDValid.
#[test]
fn test_test_id_valid() {
    let words = [
        "evaluate",
        "evaluate-iterative",
        "go",
        "rust",
        "Go",
        "my test",
        "",
        "a/b",
        VARIANT,
        PERTURBATION,
    ];
    for name in words {
        for l in words {
            let id = TestId::new(name, l);
            let parsed = parse_test_id(&id.to_string());
            let want = parsed.as_ref() == Ok(&id);
            assert_eq!(
                id.valid(),
                want,
                "TestId::new({name:?}, {l:?}).valid(), and parse_test_id({:?}) gives {parsed:?}",
                id.to_string()
            );
        }
    }
}

/// [`parse_perturbation_id`] takes exactly the `<name>/<lang>` whose name
/// and language the naming rule accepts, and gives back the variant
/// [`InputId::name_and_lang`] writes it from, over each pair of a name and
/// a language drawn from names the rule accepts and names it refuses; and
/// it refuses text with no language, or more after it. Go:
/// TestParsePerturbationID.
#[test]
fn test_parse_perturbation_id() {
    let words = [
        "looped",
        "upper-case",
        "go",
        "rust",
        "Go",
        "my name",
        "",
        VARIANT,
        PERTURBATION,
    ];
    for name in words {
        for l in words {
            let id = InputId::perturbation(name, l);
            let s = id.name_and_lang();
            let parsed = parse_perturbation_id(&s);
            let valid = valid_name(name) && valid_name(l);
            assert_eq!(
                parsed.is_ok(),
                valid,
                "parse_perturbation_id({s:?}) gives {parsed:?}, and the naming rule accepts both parts: {valid}"
            );
            if let Ok(p) = parsed {
                assert_eq!(p, id, "parse_perturbation_id({s:?})");
                assert_eq!(
                    p.name_and_lang(),
                    s,
                    "parse_perturbation_id({s:?}) writes back"
                );
            }
        }
    }
    for s in [
        "looped",
        "looped/go/x",
        "looped/",
        "/go",
        "perturbation/looped/go",
    ] {
        let got = parse_perturbation_id(s);
        assert!(
            got.is_err(),
            "parse_perturbation_id({s:?}) = {got:?}, and should fail"
        );
    }
    for id in [InputId::BASE, InputId::variant("doubled")] {
        assert_eq!(
            id.name_and_lang(),
            "",
            "{id}.name_and_lang(): only a perturbation's variant has one"
        );
    }
}

/// Every name [`parse_input`] takes writes back as itself.
#[test]
fn test_input_round_trip() {
    let tokens = ["variant", "perturbation", "in", "a", "A", ""];
    let mut taken = 0;
    each_string(&tokens, &["/"], 5, &mut |s| {
        if let Ok(id) = parse_input(s) {
            taken += 1;
            assert_eq!(id.to_string(), s, "parse_input({s:?}) writes back");
        }
    });
    assert!(taken > 0, "no name was taken");
}

/// Every address [`parse_case_id`] takes writes back as itself.
#[test]
fn test_case_id_round_trip() {
    let tokens = ["a", "variant", "perturbation", "checks", "A", ""];
    let mut taken = 0;
    each_string(&tokens, &["/", "#"], 5, &mut |s| {
        if let Ok(c) = parse_case_id(s) {
            taken += 1;
            assert_eq!(c.to_string(), s, "parse_case_id({s:?}) writes back");
        }
    });
    assert!(taken > 0, "no address was taken");
}

/// Each value the constructors make writes as a name its parser takes back
/// to the same value.
#[test]
fn test_written_names_parse() {
    let inputs = [
        InputId::BASE,
        InputId::variant("cycle"),
        InputId::perturbation("looped", LANG.rust),
    ];
    let calc = TestId::new("calc", LANG.rust);
    let parse = TestId::new("parse", LANG.rust);
    for id in &inputs {
        assert_eq!(parse_input(&id.to_string()).as_ref(), Ok(id), "{id}");
        let members: Vec<Member> = vec![
            id.r#in("sheet/A1"),
            id.out(&calc, "stdout.txt"),
            id.via(&parse, "sheet/A1"),
        ];
        for m in members {
            let back = parse_member(&m.to_string()).expect("a member written parses");
            assert_eq!(back, m, "{m}");
            assert_eq!(back.input(), id, "{m}");
        }
        for test in [&TestId::ZERO, &calc] {
            let c = CaseId::new("sheet", "twice", id, test);
            assert_eq!(parse_case_id(&c.to_string()).as_ref(), Ok(&c), "{c}");
        }
    }
}

/// The sections list of testdata/names/base.txtar, and the sections.txt it records.
const BASE_SECTIONS: (&[&str], &str) = (
    &[
        "in/sheet/A1",
        "in/sheet/sub/A1",
        "out/calc/go/stdout.txt",
        "out/calc/go/tables/a.csv",
        "out/calc/rust/outcome",
        "via/parse/go/sheet/A1",
        "via/parse/go/sheet/sub/A1",
        "via/parse/rust/sheet/A1",
        "flaws",
        "properties",
        "gaps",
        "",
        ".",
        "in//sheet/A1",
        "./in/sheet/A1",
        "in/sheet/",
        "/in/sheet/A1",
        "about",
        "delete",
        "sheet/A1",
        "in",
        "in/A1",
        "in/params/x",
        "out",
        "out/calc",
        "out/calc/go",
        "out/calc/stdout.txt",
        "out/calc/Go/stdout.txt",
        "out//x",
        "via",
        "via/parse",
        "via/parse/go",
        "via/parse/go/A1",
        "via/parse/sheet/A1",
        "via/parse/Go/sheet/A1",
        "via/parse/go/params/x",
        "flaws/x",
        "gaps/x",
    ],
    r#""in/sheet/A1"
  input: the base
  top: in
  path: sheet/A1
  hand-written
"in/sheet/sub/A1"
  input: the base
  top: in
  path: sheet/sub/A1
  hand-written
"out/calc/go/stdout.txt"
  input: the base
  top: out
  test: calc
  lang: go
  path: stdout.txt
  update-written
"out/calc/go/tables/a.csv"
  input: the base
  top: out
  test: calc
  lang: go
  path: tables/a.csv
  update-written
"out/calc/rust/outcome"
  input: the base
  top: out
  test: calc
  lang: rust
  path: outcome
  update-written
"via/parse/go/sheet/A1"
  input: the base
  top: via
  test: parse
  lang: go
  path: sheet/A1
  update-written
"via/parse/go/sheet/sub/A1"
  input: the base
  top: via
  test: parse
  lang: go
  path: sheet/sub/A1
  update-written
"via/parse/rust/sheet/A1"
  input: the base
  top: via
  test: parse
  lang: rust
  path: sheet/A1
  update-written
"flaws"
  input: the base
  top: flaws
  hand-written
"properties"
  input: the base
  top: properties
  hand-written
"gaps"
  input: the base
  top: gaps
  hand-written
""
  refused: the name is not a valid slash path
"."
  refused: the name is not a valid slash path
"in//sheet/A1"
  refused: the name is not a valid slash path
"./in/sheet/A1"
  refused: the name is not a valid slash path
"in/sheet/"
  refused: the name is not a valid slash path
"/in/sheet/A1"
  refused: the name is not a valid slash path
"about"
  refused: about is not one of the framework's top-level names (flaws, gaps, in, out, perturbation, properties, variant, via)
"delete"
  refused: delete is not one of the framework's top-level names (flaws, gaps, in, out, perturbation, properties, variant, via)
"sheet/A1"
  refused: sheet is not one of the framework's top-level names (flaws, gaps, in, out, perturbation, properties, variant, via)
"in"
  refused: an input belongs in a tree, as in/<tree>/<file>
"in/A1"
  refused: an input belongs in a tree, as in/<tree>/<file>
"in/params/x"
  refused: the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none
"out"
  refused: an output belongs under its test and the language of the hypercase that ran it, as out/<test>/<lang>/<file>
"out/calc"
  refused: an output belongs under its test and the language of the hypercase that ran it, as out/<test>/<lang>/<file>
"out/calc/go"
  refused: an output belongs under its test and the language of the hypercase that ran it, as out/<test>/<lang>/<file>
"out/calc/stdout.txt"
  refused: an output belongs under its test and the language of the hypercase that ran it, as out/<test>/<lang>/<file>
"out/calc/Go/stdout.txt"
  refused: the language, "Go", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"out//x"
  refused: the name is not a valid slash path
"via"
  refused: a product belongs under its converter and the language of the hypercase that ran it, as via/<converter>/<lang>/<tree>/<file>
"via/parse"
  refused: a product belongs under its converter and the language of the hypercase that ran it, as via/<converter>/<lang>/<tree>/<file>
"via/parse/go"
  refused: a product belongs under its converter and the language of the hypercase that ran it, as via/<converter>/<lang>/<tree>/<file>
"via/parse/go/A1"
  refused: a product's file belongs in a tree, as via/parse/go/<tree>/<file>
"via/parse/sheet/A1"
  refused: a product's file belongs in a tree, as via/parse/sheet/<tree>/<file>
"via/parse/Go/sheet/A1"
  refused: the language, "Go", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"via/parse/go/params/x"
  refused: the tree name params is reserved in every input view, a product's included
"flaws/x"
  refused: flaws is one section, with nothing below it
"gaps/x"
  refused: gaps is one section, with nothing below it
"#,
);

/// The inputs list of testdata/names/inputs.txtar, and the inputs.txt it records.
const INPUTS_INPUTS: (&[&str], &str) = (
    &[
        "",
        "variant/cycle",
        "perturbation/looped/go",
        "perturbation/looped/rust",
        "variant",
        "variant/",
        "variant/cycle/",
        "variant/cycle/about",
        "variant/Cycle",
        "variant/cycle/go",
        "perturbation/",
        "perturbation/looped",
        "perturbation/looped/",
        "perturbation/looped/Go",
        "perturbation/looped/go/in/sheet/A1",
        "in/sheet/A1",
        "base",
    ],
    r#"""
  input: the base
  prefix: ""
"variant/cycle"
  input: the variant cycle
  prefix: "variant/cycle/"
"perturbation/looped/go"
  input: the perturbation looped, made by the go hypercase
  prefix: "perturbation/looped/go/"
"perturbation/looped/rust"
  input: the perturbation looped, made by the rust hypercase
  prefix: "perturbation/looped/rust/"
"variant"
  refused: "variant" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"variant/"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/cycle/"
  refused: "variant/cycle/" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"variant/cycle/about"
  refused: "variant/cycle/about" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"variant/Cycle"
  refused: the variant's name, "Cycle", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/cycle/go"
  refused: "variant/cycle/go" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"perturbation/"
  refused: "perturbation/" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"perturbation/looped"
  refused: "perturbation/looped" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"perturbation/looped/"
  refused: the variant's language, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/Go"
  refused: the variant's language, "Go", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/go/in/sheet/A1"
  refused: "perturbation/looped/go/in/sheet/A1" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"in/sheet/A1"
  refused: "in/sheet/A1" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"base"
  refused: "base" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"#,
);

/// The sections list of testdata/names/perturbations.txtar, and the sections.txt it records.
const PERTURBATIONS_SECTIONS: (&[&str], &str) = (
    &[
        "perturbation/looped/go/in/sheet/A1",
        "perturbation/looped/go/delete",
        "perturbation/looped/go/declined",
        "perturbation/looped/go/out/calc/go/stdout.txt",
        "perturbation/looped/go/via/parse/go/sheet/A1",
        "perturbation/looped/rust/delete",
        "perturbation",
        "perturbation/looped",
        "perturbation/looped/go",
        "perturbation/looped/delete",
        "perturbation/looped/in/sheet/A1",
        "perturbation/looped/Go/delete",
        "perturbation/Looped/go/delete",
        "perturbation/looped/go/about",
        "perturbation/looped/go/flaws",
        "perturbation/looped/go/properties",
        "perturbation/looped/go/gaps",
        "perturbation/looped/go/declined/x",
        "perturbation/looped/go/in/A1",
        "perturbation/looped/go/out/calc/go",
        "perturbation/looped/go/via/parse/go/A1",
        "perturbation/looped/go/out/calc/rust/stdout.txt",
        "perturbation/looped/rust/via/parse/go/sheet/A1",
    ],
    r#""perturbation/looped/go/in/sheet/A1"
  input: the perturbation looped, made by the go hypercase
  top: in
  path: sheet/A1
  update-written
"perturbation/looped/go/delete"
  input: the perturbation looped, made by the go hypercase
  top: delete
  update-written
"perturbation/looped/go/declined"
  input: the perturbation looped, made by the go hypercase
  top: declined
  update-written
"perturbation/looped/go/out/calc/go/stdout.txt"
  input: the perturbation looped, made by the go hypercase
  top: out
  test: calc
  lang: go
  path: stdout.txt
  update-written
"perturbation/looped/go/via/parse/go/sheet/A1"
  input: the perturbation looped, made by the go hypercase
  top: via
  test: parse
  lang: go
  path: sheet/A1
  update-written
"perturbation/looped/rust/delete"
  input: the perturbation looped, made by the rust hypercase
  top: delete
  update-written
"perturbation"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped"
  refused: a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as perturbation/<name>/<lang>/<section>, and the language, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/go"
  refused: a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as perturbation/<name>/<lang>/<section>
"perturbation/looped/delete"
  refused: a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as perturbation/<name>/<lang>/<section>
"perturbation/looped/in/sheet/A1"
  refused: sheet is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/Go/delete"
  refused: a perturbation's variant's section belongs under its name and the language of the hypercase that made it, as perturbation/<name>/<lang>/<section>, and the language, "Go", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/Looped/go/delete"
  refused: the variant's name, "Looped", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/go/about"
  refused: about is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/go/flaws"
  refused: flaws is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/go/properties"
  refused: properties is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/go/gaps"
  refused: gaps is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/go/declined/x"
  refused: declined is one section, with nothing below it
"perturbation/looped/go/in/A1"
  refused: an input belongs in a tree, as perturbation/looped/go/in/<tree>/<file>
"perturbation/looped/go/out/calc/go"
  refused: an output belongs under its test and the language of the hypercase that ran it, as perturbation/looped/go/out/<test>/<lang>/<file>
"perturbation/looped/go/via/parse/go/A1"
  refused: a product's file belongs in a tree, as perturbation/looped/go/via/parse/go/<tree>/<file>
"perturbation/looped/go/out/calc/rust/stdout.txt"
  refused: the hypercase that makes a perturbation's variant runs its cases, so a section under perturbation/looped/go/ belongs to a test of go, not of rust
"perturbation/looped/rust/via/parse/go/sheet/A1"
  refused: the hypercase that makes a perturbation's variant runs its cases, so a section under perturbation/looped/rust/ belongs to a test of rust, not of go
"#,
);

/// The sections list of testdata/names/variants.txtar, and the sections.txt it records.
const VARIANTS_SECTIONS: (&[&str], &str) = (
    &[
        "variant/cycle/about",
        "variant/cycle/delete",
        "variant/cycle/in/sheet/B1",
        "variant/cycle/out/calc/go/stdout.txt",
        "variant/cycle/via/parse/go/sheet/B1",
        "variant/cycle/flaws",
        "variant/cycle/properties",
        "variant/cycle/gaps",
        "variant",
        "variant/",
        "variant/cycle",
        "variant/Cycle/about",
        "variant/two words/about",
        "variant/cycle/go/about",
        "variant/cycle/declined",
        "variant/cycle/variant/x/about",
        "variant/cycle/about/x",
        "variant/cycle/delete/x",
        "variant/cycle/in/B1",
        "variant/cycle/in/params/x",
        "variant/cycle/out/calc",
        "variant/cycle/out/calc/go",
        "variant/cycle/via/parse",
        "variant/cycle/via/parse/go",
        "variant/cycle/via/parse/go/B1",
        "variant/cycle/in",
        "variant/cycle/out",
    ],
    r#""variant/cycle/about"
  input: the variant cycle
  top: about
  hand-written
"variant/cycle/delete"
  input: the variant cycle
  top: delete
  hand-written
"variant/cycle/in/sheet/B1"
  input: the variant cycle
  top: in
  path: sheet/B1
  hand-written
"variant/cycle/out/calc/go/stdout.txt"
  input: the variant cycle
  top: out
  test: calc
  lang: go
  path: stdout.txt
  update-written
"variant/cycle/via/parse/go/sheet/B1"
  input: the variant cycle
  top: via
  test: parse
  lang: go
  path: sheet/B1
  update-written
"variant/cycle/flaws"
  input: the variant cycle
  top: flaws
  hand-written
"variant/cycle/properties"
  input: the variant cycle
  top: properties
  hand-written
"variant/cycle/gaps"
  input: the variant cycle
  top: gaps
  hand-written
"variant"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/"
  refused: the name is not a valid slash path
"variant/cycle"
  refused: a variant's section belongs under its name, as variant/<name>/<section>
"variant/Cycle/about"
  refused: the variant's name, "Cycle", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/two words/about"
  refused: the variant's name, "two words", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/cycle/go/about"
  refused: go is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out
"variant/cycle/declined"
  refused: declined is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out
"variant/cycle/variant/x/about"
  refused: variant is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out
"variant/cycle/about/x"
  refused: about is one section, with nothing below it
"variant/cycle/delete/x"
  refused: delete is one section, with nothing below it
"variant/cycle/in/B1"
  refused: an input belongs in a tree, as variant/cycle/in/<tree>/<file>
"variant/cycle/in/params/x"
  refused: the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none
"variant/cycle/out/calc"
  refused: an output belongs under its test and the language of the hypercase that ran it, as variant/cycle/out/<test>/<lang>/<file>
"variant/cycle/out/calc/go"
  refused: an output belongs under its test and the language of the hypercase that ran it, as variant/cycle/out/<test>/<lang>/<file>
"variant/cycle/via/parse"
  refused: a product belongs under its converter and the language of the hypercase that ran it, as variant/cycle/via/<converter>/<lang>/<tree>/<file>
"variant/cycle/via/parse/go"
  refused: a product belongs under its converter and the language of the hypercase that ran it, as variant/cycle/via/<converter>/<lang>/<tree>/<file>
"variant/cycle/via/parse/go/B1"
  refused: a product's file belongs in a tree, as variant/cycle/via/parse/go/<tree>/<file>
"variant/cycle/in"
  refused: an input belongs in a tree, as variant/cycle/in/<tree>/<file>
"variant/cycle/out"
  refused: an output belongs under its test and the language of the hypercase that ran it, as variant/cycle/out/<test>/<lang>/<file>
"#,
);

/// The tests list of testdata/names/tests.txtar, and the tests.txt it records.
const TESTS_TESTS: (&[&str], &str) = (
    &[
        "evaluate/go",
        "evaluate-iterative/rust",
        "evaluate",
        "evaluate/",
        "/go",
        "Evaluate/go",
        "evaluate/Go",
        "evaluate/go/x",
        "variant/go",
        "perturbation/go",
        "evaluate//go",
    ],
    r#""evaluate/go"
  name: evaluate
  lang: go
"evaluate-iterative/rust"
  name: evaluate-iterative
  lang: rust
"evaluate"
  refused: "evaluate" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go
"evaluate/"
  refused: "evaluate/" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"/go"
  refused: "/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"Evaluate/go"
  refused: "Evaluate/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"evaluate/Go"
  refused: "evaluate/Go" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"evaluate/go/x"
  refused: "evaluate/go/x" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/go"
  refused: "variant/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"perturbation/go"
  refused: "perturbation/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"evaluate//go"
  refused: "evaluate//go" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"#,
);

/// The addresses list of testdata/names/addresses.txtar, and the addresses.txt it records.
const ADDRESSES_ADDRESSES: (&[&str], &str) = (
    &[
        "csv/prices#evaluate/go",
        "sheet/twice/variant/cycle#resolve/go",
        "sheet/twice/perturbation/looped/go#calc/rust",
        "csv/prices",
        "sheet/twice/variant/cycle",
        "sheet/twice/perturbation/looped/go",
        "csv",
        "csv#evaluate/go",
        "Csv/prices#evaluate/go",
        "checks/prices#calc/go",
        "csv/prices#",
        "csv/prices#evaluate",
        "csv/prices#calc/Go",
        "csv/prices#calc/go/x",
        "sheet/twice/perturbation/looped#calc/go",
        "csv/prices/variant#evaluate/go",
        "csv/prices/variant/Cycle#evaluate/go",
        "csv/prices/in/sheet/A1#evaluate/go",
        "csv/prices/variant/cycle/about#evaluate/go",
        "sheet/a/",
        "sheet/a#.",
        "sheet/a#x#y",
        "sheet/a#variant/go",
        "sheet/a#Calc/go",
        "sheet/a/variant/cycle/#calc/go",
    ],
    r#""csv/prices#evaluate/go"
  corpus: csv
  archive: prices
  input: the base
  test: evaluate
  lang: go
"sheet/twice/variant/cycle#resolve/go"
  corpus: sheet
  archive: twice
  input: the variant cycle
  test: resolve
  lang: go
"sheet/twice/perturbation/looped/go#calc/rust"
  corpus: sheet
  archive: twice
  input: the perturbation looped, made by the go hypercase
  test: calc
  lang: rust
"csv/prices"
  corpus: csv
  archive: prices
  input: the base
"sheet/twice/variant/cycle"
  corpus: sheet
  archive: twice
  input: the variant cycle
"sheet/twice/perturbation/looped/go"
  corpus: sheet
  archive: twice
  input: the perturbation looped, made by the go hypercase
"csv"
  refused: "csv" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks or hypercase
"csv#evaluate/go"
  refused: "csv#evaluate/go" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks or hypercase
"Csv/prices#evaluate/go"
  refused: "Csv/prices#evaluate/go" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks or hypercase
"checks/prices#calc/go"
  refused: "checks/prices#calc/go" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks or hypercase
"csv/prices#"
  refused: "csv/prices#" is no case's address: a test follows #, and "" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go
"csv/prices#evaluate"
  refused: "csv/prices#evaluate" is no case's address: a test follows #, and "evaluate" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go
"csv/prices#calc/Go"
  refused: "csv/prices#calc/Go" is no case's address: a test follows #, and "calc/Go" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"csv/prices#calc/go/x"
  refused: "csv/prices#calc/go/x" is no case's address: a test follows #, and "calc/go/x" names no test: the language after its name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"sheet/twice/perturbation/looped#calc/go"
  refused: "sheet/twice/perturbation/looped#calc/go" is no case's address: "perturbation/looped" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"csv/prices/variant#evaluate/go"
  refused: "csv/prices/variant#evaluate/go" is no case's address: "variant" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"csv/prices/variant/Cycle#evaluate/go"
  refused: "csv/prices/variant/Cycle#evaluate/go" is no case's address: the variant's name, "Cycle", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"csv/prices/in/sheet/A1#evaluate/go"
  refused: "csv/prices/in/sheet/A1#evaluate/go" is no case's address: "in/sheet/A1" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"csv/prices/variant/cycle/about#evaluate/go"
  refused: "csv/prices/variant/cycle/about#evaluate/go" is no case's address: "variant/cycle/about" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"sheet/a/"
  refused: "sheet/a/" is no case's address: the address of that case is "sheet/a"
"sheet/a#."
  refused: "sheet/a#." is no case's address: a test follows #, and "." names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go
"sheet/a#x#y"
  refused: "sheet/a#x#y" is no case's address: a test follows #, and "x#y" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/go
"sheet/a#variant/go"
  refused: "sheet/a#variant/go" is no case's address: a test follows #, and "variant/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a#Calc/go"
  refused: "sheet/a#Calc/go" is no case's address: a test follows #, and "Calc/go" names no test: a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a/variant/cycle/#calc/go"
  refused: "sheet/a/variant/cycle/#calc/go" is no case's address: "variant/cycle/" names no input: an input is the base, named "", a hand-written variant, named variant/<name>, or a perturbation's variant, named perturbation/<name>/<lang>
"#,
);
