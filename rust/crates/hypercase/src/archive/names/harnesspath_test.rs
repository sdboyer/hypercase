// Ported from github.com/sdboyer/hypercase/archive/harnesspath_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{parse_harness_path, parse_member};
use crate::archive::{Archive, Section};

/// Update-written members in every form the grammar has, with the path a
/// harness directory keeps each at: its name less each language. Go:
/// harnessPaths.
const HARNESS_PATHS: &[(&str, &str)] = &[
    ("out/evaluate/go/table.txt", "out/evaluate/table.txt"),
    ("out/evaluate/go/sub/x", "out/evaluate/sub/x"),
    ("out/evaluate/go/rust", "out/evaluate/rust"),
    ("via/parse/go/cells/A1", "via/parse/cells/A1"),
    (
        "variant/cycle/out/evaluate/go/error.txt",
        "variant/cycle/out/evaluate/error.txt",
    ),
    (
        "variant/cycle/via/parse/go/cells/A1",
        "variant/cycle/via/parse/cells/A1",
    ),
    (
        "perturbation/looped/go/in/sheet/A1",
        "perturbation/looped/in/sheet/A1",
    ),
    (
        "perturbation/looped/go/delete",
        "perturbation/looped/delete",
    ),
    (
        "perturbation/looped/go/declined",
        "perturbation/looped/declined",
    ),
    (
        "perturbation/looped/go/out/evaluate/go/error.txt",
        "perturbation/looped/out/evaluate/error.txt",
    ),
    (
        "perturbation/looped/go/via/parse/go/cells/A1",
        "perturbation/looped/via/parse/cells/A1",
    ),
];

/// Each update-written member's file is at its name less each language,
/// and that path parses back to the member, in each language. Go:
/// TestHarnessPath.
#[test]
fn test_harness_path() {
    for (name, path) in HARNESS_PATHS {
        for lang in ["go", "rust"] {
            let name = if lang == "go" {
                (*name).to_owned()
            } else {
                replace_lang(name, lang)
            };
            let m =
                parse_member(&name).unwrap_or_else(|err| panic!("parse_member({name:?}): {err}"));
            assert_eq!(m.harness_path(), *path, "where {name} keeps its file");
            match parse_harness_path(lang, path) {
                Ok(back) => assert_eq!(
                    back.to_string(),
                    name,
                    "parse_harness_path({lang:?}, {path:?})"
                ),
                Err(err) => panic!("parse_harness_path({lang:?}, {path:?}): {err}"),
            }
        }
    }
}

/// A name of Go's members, written as the same member of `lang`. Go:
/// replaceLang.
fn replace_lang(name: &str, lang: &str) -> String {
    name.split('/')
        .map(|part| if part == "go" { lang } else { part })
        .collect::<Vec<_>>()
        .join("/")
}

/// A path that is no update-written member's file is refused: one a person
/// writes, in the archive, and one the grammar has no place for. Go:
/// TestHarnessPathRefused.
#[test]
fn test_harness_path_refused() {
    for p in [
        "in/sheet/A1",
        "flaws",
        "gaps",
        "properties",
        "variant/cycle/about",
        "variant/cycle/in/sheet/A1",
        "variant/cycle/flaws",
        "variant/cycle/delete",
        "variant/cycle/perturbation/looped/delete",
        "perturbation/looped/flaws",
        "perturbation/looped",
        "perturbation/Looped/delete",
        "out/evaluate",
        "out",
        "via/parse/A1",
        "via/parse/params/x",
        "notes.txt",
        "registry.json",
        "",
        "out/evaluate/../x",
    ] {
        if let Ok(m) = parse_harness_path("go", p) {
            panic!("parse_harness_path(go, {p:?}) is {m}, and should be refused");
        }
    }
}

/// An archive has only what people write, so its check refuses every
/// section an update writes, in each place the grammar has one, and
/// check_with_written, the check of an archive merged with the files of
/// harness directories, refuses none. Go: TestCheckRefusesWritten.
#[test]
fn test_check_refuses_written() {
    for (name, _) in HARNESS_PATHS {
        let section = |name: &str, data: &str| Section {
            name: name.to_owned(),
            data: data.as_bytes().to_vec(),
        };
        let a = Archive {
            comment: b"A sheet.\n".to_vec(),
            sections: vec![
                section("in/sheet/A1", "1\n"),
                section("variant/cycle/about", "A cycle.\n"),
                section("variant/cycle/in/sheet/A1", "=A1\n"),
                section(name, "x\n"),
            ],
        };
        match a.check() {
            Err(ps)
                if ps.len() == 1
                    && ps[0].section == *name
                    && ps[0].msg.contains("it goes in a packed file in a harness directory") => {}
            got => panic!(
                "check of an archive with {name} gives {got:?}, want one problem of that section"
            ),
        }
        if name.starts_with("perturbation/") || name.contains("/cycle/") {
            continue;
        }
        if let Err(ps) = a.check_with_written() {
            panic!("check_with_written of an archive with {name} gives {ps:?}, want none");
        }
    }
}
