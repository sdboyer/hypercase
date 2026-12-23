// Ported from github.com/sdboyer/hypercase/names_test.go (14b8f25f), and
// the corpus testdata/names, which hypercase's own corpus runs in Go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::fmt::Write as _;

use jenny::quote::quote;

use super::{CaseId, InputId, Member, NameError, parse_case_id, parse_input, parse_member};

/// Which input `id` names, in a list's record. Go: inputWords.
fn input_words(id: &InputId) -> String {
    match id.kind() {
        None => "the base".to_owned(),
        Some(k) => format!("the {} {}", k.as_str(), id.name()),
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
    if !m.test().is_empty() {
        lines.push(format!("test: {}", m.test()));
    }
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

/// What the addresses list records of an address, and the address it
/// writes back. Go: the addresses entry of nameLists.
fn address_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let c = parse_case_id(name)?;
    let mut lines = vec![
        format!("corpus: {}", c.corpus()),
        format!("archive: {}", c.archive()),
        format!("input: {}", input_words(c.input())),
    ];
    if !c.test().is_empty() {
        lines.push(format!("test: {}", c.test()));
    }
    Ok((lines, c.to_string()))
}

type Parser = fn(&str) -> Result<(Vec<String>, String), NameError>;

/// Takes each name of a list apart with `parse`, and compares the record
/// with the one the corpus commits; each name the parser takes writes back
/// as itself. Go: namesSuite's Run, for one list.
fn check_list(what: &str, parse: Parser, (names, want): (&[&str], &str)) {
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
        InputId::perturbation("looped"),
    ];
    for id in &inputs {
        assert_eq!(parse_input(&id.to_string()).as_ref(), Ok(id), "{id}");
        let members: Vec<Member> = vec![
            id.r#in("sheet/A1"),
            id.out("calc", "stdout.txt"),
            id.via("parse", "sheet/A1"),
        ];
        for m in members {
            let back = parse_member(&m.to_string()).expect("a member written parses");
            assert_eq!(back, m, "{m}");
            assert_eq!(back.input(), id, "{m}");
        }
        for test in ["", "calc"] {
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
        "out/calc/stdout.txt",
        "out/calc/tables/a.csv",
        "out/calc/outcome",
        "via/parse/sheet/A1",
        "via/parse/sheet/sub/A1",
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
        "out//x",
        "via",
        "via/parse",
        "via/parse/A1",
        "via/parse/params/x",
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
"out/calc/stdout.txt"
  input: the base
  top: out
  test: calc
  path: stdout.txt
  update-written
"out/calc/tables/a.csv"
  input: the base
  top: out
  test: calc
  path: tables/a.csv
  update-written
"out/calc/outcome"
  input: the base
  top: out
  test: calc
  path: outcome
  update-written
"via/parse/sheet/A1"
  input: the base
  top: via
  test: parse
  path: sheet/A1
  update-written
"via/parse/sheet/sub/A1"
  input: the base
  top: via
  test: parse
  path: sheet/sub/A1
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
  refused: an output belongs under its test, as out/<test>/<file>
"out/calc"
  refused: an output belongs under its test, as out/<test>/<file>
"out//x"
  refused: the name is not a valid slash path
"via"
  refused: a product belongs under its converter, as via/<converter>/<tree>/<file>
"via/parse"
  refused: a product belongs under its converter, as via/<converter>/<tree>/<file>
"via/parse/A1"
  refused: a product's file belongs in a tree, as via/parse/<tree>/<file>
"via/parse/params/x"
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
        "perturbation/looped",
        "variant",
        "variant/",
        "variant/cycle/",
        "variant/cycle/about",
        "variant/Cycle",
        "perturbation/",
        "perturbation/looped/in/sheet/A1",
        "in/sheet/A1",
        "base",
    ],
    r#"""
  input: the base
  prefix: ""
"variant/cycle"
  input: the variant cycle
  prefix: "variant/cycle/"
"perturbation/looped"
  input: the perturbation looped
  prefix: "perturbation/looped/"
"variant"
  refused: "variant" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"variant/"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"variant/cycle/"
  refused: "variant/cycle/" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"variant/cycle/about"
  refused: "variant/cycle/about" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"variant/Cycle"
  refused: the variant's name, "Cycle", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/in/sheet/A1"
  refused: "perturbation/looped/in/sheet/A1" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"in/sheet/A1"
  refused: "in/sheet/A1" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"base"
  refused: "base" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"#,
);

/// The sections list of testdata/names/perturbations.txtar, and the sections.txt it records.
const PERTURBATIONS_SECTIONS: (&[&str], &str) = (
    &[
        "perturbation/looped/in/sheet/A1",
        "perturbation/looped/delete",
        "perturbation/looped/declined",
        "perturbation/looped/out/calc/stdout.txt",
        "perturbation/looped/via/parse/sheet/A1",
        "perturbation",
        "perturbation/looped",
        "perturbation/Looped/delete",
        "perturbation/looped/about",
        "perturbation/looped/flaws",
        "perturbation/looped/properties",
        "perturbation/looped/gaps",
        "perturbation/looped/declined/x",
        "perturbation/looped/in/A1",
        "perturbation/looped/out/calc",
        "perturbation/looped/via/parse/A1",
    ],
    r#""perturbation/looped/in/sheet/A1"
  input: the perturbation looped
  top: in
  path: sheet/A1
  update-written
"perturbation/looped/delete"
  input: the perturbation looped
  top: delete
  update-written
"perturbation/looped/declined"
  input: the perturbation looped
  top: declined
  update-written
"perturbation/looped/out/calc/stdout.txt"
  input: the perturbation looped
  top: out
  test: calc
  path: stdout.txt
  update-written
"perturbation/looped/via/parse/sheet/A1"
  input: the perturbation looped
  top: via
  test: parse
  path: sheet/A1
  update-written
"perturbation"
  refused: the variant's name, "", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped"
  refused: a variant's section belongs under its name, as perturbation/<name>/<section>
"perturbation/Looped/delete"
  refused: the variant's name, "Looped", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"perturbation/looped/about"
  refused: about is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/flaws"
  refused: flaws is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/properties"
  refused: properties is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/gaps"
  refused: gaps is not one of a perturbation's sections: in, delete, declined, via and out, none of them hand-written
"perturbation/looped/declined/x"
  refused: declined is one section, with nothing below it
"perturbation/looped/in/A1"
  refused: an input belongs in a tree, as perturbation/looped/in/<tree>/<file>
"perturbation/looped/out/calc"
  refused: an output belongs under its test, as perturbation/looped/out/<test>/<file>
"perturbation/looped/via/parse/A1"
  refused: a product's file belongs in a tree, as perturbation/looped/via/parse/<tree>/<file>
"#,
);

/// The sections list of testdata/names/variants.txtar, and the sections.txt it records.
const VARIANTS_SECTIONS: (&[&str], &str) = (
    &[
        "variant/cycle/about",
        "variant/cycle/delete",
        "variant/cycle/in/sheet/B1",
        "variant/cycle/out/calc/stdout.txt",
        "variant/cycle/via/parse/sheet/B1",
        "variant/cycle/flaws",
        "variant/cycle/properties",
        "variant/cycle/gaps",
        "variant",
        "variant/",
        "variant/cycle",
        "variant/Cycle/about",
        "variant/two words/about",
        "variant/cycle/declined",
        "variant/cycle/variant/x/about",
        "variant/cycle/about/x",
        "variant/cycle/delete/x",
        "variant/cycle/in/B1",
        "variant/cycle/in/params/x",
        "variant/cycle/out/calc",
        "variant/cycle/via/parse",
        "variant/cycle/via/parse/B1",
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
"variant/cycle/out/calc/stdout.txt"
  input: the variant cycle
  top: out
  test: calc
  path: stdout.txt
  update-written
"variant/cycle/via/parse/sheet/B1"
  input: the variant cycle
  top: via
  test: parse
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
  refused: an output belongs under its test, as variant/cycle/out/<test>/<file>
"variant/cycle/via/parse"
  refused: a product belongs under its converter, as variant/cycle/via/<converter>/<tree>/<file>
"variant/cycle/via/parse/B1"
  refused: a product's file belongs in a tree, as variant/cycle/via/parse/<tree>/<file>
"variant/cycle/in"
  refused: an input belongs in a tree, as variant/cycle/in/<tree>/<file>
"variant/cycle/out"
  refused: an output belongs under its test, as variant/cycle/out/<test>/<file>
"#,
);

/// The addresses list of testdata/names/addresses.txtar, and the addresses.txt it records.
const ADDRESSES_ADDRESSES: (&[&str], &str) = (
    &[
        "csv/prices#evaluate",
        "sheet/twice/variant/cycle#resolve",
        "sheet/twice/perturbation/looped#calc",
        "csv/prices",
        "sheet/twice/variant/cycle",
        "csv",
        "csv#evaluate",
        "Csv/prices#evaluate",
        "checks/prices#calc",
        "csv/prices#",
        "csv/prices#calc/x",
        "csv/prices/variant#evaluate",
        "csv/prices/variant/Cycle#evaluate",
        "csv/prices/in/sheet/A1#evaluate",
        "csv/prices/variant/cycle/about#evaluate",
        "sheet/a/",
        "sheet/a#.",
        "sheet/a#x#y",
        "sheet/a#variant",
        "sheet/a#Calc",
        "sheet/a/variant/cycle/#calc",
    ],
    r#""csv/prices#evaluate"
  corpus: csv
  archive: prices
  input: the base
  test: evaluate
"sheet/twice/variant/cycle#resolve"
  corpus: sheet
  archive: twice
  input: the variant cycle
  test: resolve
"sheet/twice/perturbation/looped#calc"
  corpus: sheet
  archive: twice
  input: the perturbation looped
  test: calc
"csv/prices"
  corpus: csv
  archive: prices
  input: the base
"sheet/twice/variant/cycle"
  corpus: sheet
  archive: twice
  input: the variant cycle
"csv"
  refused: "csv" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks
"csv#evaluate"
  refused: "csv#evaluate" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks
"Csv/prices#evaluate"
  refused: "Csv/prices#evaluate" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks
"checks/prices#calc"
  refused: "checks/prices#calc" is no case's address: an address starts with a corpus's directory and an archive's name, as <corpus>/<archive>, each lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, and no corpus's directory is checks
"csv/prices#"
  refused: "csv/prices#" is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"csv/prices#calc/x"
  refused: "csv/prices#calc/x" is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"csv/prices/variant#evaluate"
  refused: "csv/prices/variant#evaluate" is no case's address: "variant" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"csv/prices/variant/Cycle#evaluate"
  refused: "csv/prices/variant/Cycle#evaluate" is no case's address: the variant's name, "Cycle", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter
"csv/prices/in/sheet/A1#evaluate"
  refused: "csv/prices/in/sheet/A1#evaluate" is no case's address: "in/sheet/A1" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"csv/prices/variant/cycle/about#evaluate"
  refused: "csv/prices/variant/cycle/about#evaluate" is no case's address: "variant/cycle/about" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"sheet/a/"
  refused: "sheet/a/" is no case's address: the address of that case is "sheet/a"
"sheet/a#."
  refused: "sheet/a#." is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a#x#y"
  refused: "sheet/a#x#y" is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a#variant"
  refused: "sheet/a#variant" is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a#Calc"
  refused: "sheet/a#Calc" is no case's address: a test's name follows #, and a test's name is lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, other than variant and perturbation
"sheet/a/variant/cycle/#calc"
  refused: "sheet/a/variant/cycle/#calc" is no case's address: "variant/cycle/" names no input: an input is the base, named "", or a variant, named variant/<name> or perturbation/<name>
"#,
);
