// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use super::{Standing, compare, is_pattern, pairs};

fn strings(s: &[&str]) -> Vec<String> {
    s.iter().map(|s| (*s).to_owned()).collect()
}

/// TestCompare: an input agrees when every test has a hypercase and the hypercases
/// commit the same files; it differs when a file's bytes differ or only
/// some hypercases have the file, and the detail lists those files, sorted; it is
/// unpaired when a test has no hypercase, and the detail lists those tests in the
/// cross-check's order. With a list of files to compare, a difference in any other
/// file doesn't count, and a listed file that no hypercase has is the same in all
/// of them.
#[test]
fn test_compare() {
    type Files = BTreeMap<String, Vec<u8>>;
    let f = |pairs: &[(&str, &str)]| -> Files {
        pairs
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
            .collect()
    };
    let tests = strings(&["a", "b", "c"]);
    let cases: Vec<(&str, Vec<(&str, Files)>, Vec<String>, Standing, Vec<String>)> = vec![
        (
            "the same files",
            vec![
                ("a", f(&[("x", "1"), ("y", "2")])),
                ("b", f(&[("x", "1"), ("y", "2")])),
                ("c", f(&[("x", "1"), ("y", "2")])),
            ],
            vec![],
            Standing::Agrees,
            vec![],
        ),
        (
            "no files at all",
            vec![("a", f(&[])), ("b", f(&[])), ("c", f(&[]))],
            vec![],
            Standing::Agrees,
            vec![],
        ),
        (
            "one file's bytes differ in the last test",
            vec![
                ("a", f(&[("x", "1"), ("y", "2")])),
                ("b", f(&[("x", "1"), ("y", "2")])),
                ("c", f(&[("x", "1"), ("y", "3")])),
            ],
            vec![],
            Standing::Differs,
            strings(&["y"]),
        ),
        (
            "two files differ",
            vec![
                ("a", f(&[("x", "1"), ("y", "2")])),
                ("b", f(&[("x", "0"), ("y", "0")])),
                ("c", f(&[("x", "1"), ("y", "2")])),
            ],
            vec![],
            Standing::Differs,
            strings(&["x", "y"]),
        ),
        (
            "only the first test has a file",
            vec![
                ("a", f(&[("x", "1"), ("z", "")])),
                ("b", f(&[("x", "1")])),
                ("c", f(&[("x", "1")])),
            ],
            vec![],
            Standing::Differs,
            strings(&["z"]),
        ),
        (
            "only a later test has a file",
            vec![
                ("a", f(&[("x", "1")])),
                ("b", f(&[("x", "1"), ("z", "")])),
                ("c", f(&[("x", "1")])),
            ],
            vec![],
            Standing::Differs,
            strings(&["z"]),
        ),
        (
            "one test has no hypercase",
            vec![("a", f(&[("x", "1")])), ("c", f(&[("x", "1")]))],
            vec![],
            Standing::Unpaired,
            strings(&["b"]),
        ),
        (
            "two tests have no hypercase",
            vec![("b", f(&[("x", "1")]))],
            vec![],
            Standing::Unpaired,
            strings(&["a", "c"]),
        ),
        (
            "a difference outside the listed files",
            vec![
                ("a", f(&[("x", "1"), ("y", "2")])),
                ("b", f(&[("x", "1"), ("y", "3")])),
                ("c", f(&[("x", "1")])),
            ],
            strings(&["x"]),
            Standing::Agrees,
            vec![],
        ),
        (
            "a difference in a listed file",
            vec![
                ("a", f(&[("x", "1"), ("y", "2")])),
                ("b", f(&[("x", "1"), ("y", "3")])),
                ("c", f(&[("x", "1"), ("y", "2")])),
            ],
            strings(&["y", "x"]),
            Standing::Differs,
            strings(&["y"]),
        ),
        (
            "a listed file that no hypercase has",
            vec![
                ("a", f(&[("x", "1")])),
                ("b", f(&[("x", "1")])),
                ("c", f(&[("x", "1")])),
            ],
            strings(&["w", "x"]),
            Standing::Agrees,
            vec![],
        ),
    ];
    for (name, files, only, standing, detail) in &cases {
        let files: BTreeMap<&str, &Files> = files.iter().map(|(t, f)| (*t, f)).collect();
        let got = compare(&tests, &files, only);
        assert_eq!(got, (*standing, detail.clone()), "{name}");
    }
}

/// TestIsPattern: a pattern is a test's name with * for one of its words,
/// first, last, in between, or alone; * inside a word, two of them, or
/// words that break the naming rule make no pattern, and nor does a name.
#[test]
fn test_is_pattern() {
    for (s, want) in [
        ("*", true),
        ("*-iterative", true),
        ("rs-*", true),
        ("go-*-test", true),
        ("evaluate", false),
        ("", false),
        ("ev*", false),
        ("*ate", false),
        ("*-*", false),
        ("**", false),
        ("-*", false),
        ("*-", false),
        ("Rs-*", false),
        ("rs--*", false),
        ("*-2x", true),
        ("2x-*", false),
    ] {
        assert_eq!(is_pattern(s), want, "is_pattern({s:?})");
    }
}

/// TestPairs: names make one group, as given. With patterns, each test the
/// first matches makes a group, with the names the others make of the same
/// words, whether or not a test has that name; the * stands for whole
/// words, one or more, so *-iterative matches no test named iterative and
/// nothing in which iterative is part of a word; the groups follow the order
/// of the tests; and a first pattern that matches no test makes no group.
#[test]
fn test_pairs() {
    let tests = strings(&[
        "a-iterative",
        "b-c-iterative",
        "evaluate",
        "evaluate-iterative",
        "iterative",
        "lone-iterative",
        "noniterative",
    ]);
    for (name, given, want) in [
        (
            "names",
            &["evaluate", "evaluate-iterative"][..],
            vec![strings(&["evaluate", "evaluate-iterative"])],
        ),
        (
            "names, in the order given",
            &["evaluate-iterative", "evaluate"],
            vec![strings(&["evaluate-iterative", "evaluate"])],
        ),
        (
            "a suffix pattern",
            &["*-iterative", "*"],
            vec![
                strings(&["a-iterative", "a"]),
                strings(&["b-c-iterative", "b-c"]),
                strings(&["evaluate-iterative", "evaluate"]),
                strings(&["lone-iterative", "lone"]),
            ],
        ),
        (
            "three patterns",
            &["*-iterative", "*", "go-*"],
            vec![
                strings(&["a-iterative", "a", "go-a"]),
                strings(&["b-c-iterative", "b-c", "go-b-c"]),
                strings(&["evaluate-iterative", "evaluate", "go-evaluate"]),
                strings(&["lone-iterative", "lone", "go-lone"]),
            ],
        ),
        ("a prefix pattern", &["rs-*", "*"], vec![]),
    ] {
        assert_eq!(
            pairs(&strings(given), &tests),
            want,
            "{name}: pairs({given:?})"
        );
    }
    // a-* and *-a name a-a twice, so a-a has no group: it would be
    // compared with itself.
    let swapped = strings(&["a-a", "a-b", "b-a"]);
    assert_eq!(
        pairs(&strings(&["a-*", "*-a"]), &swapped),
        vec![strings(&["a-b", "b-a"])],
        "pairs([a-* *-a], {swapped:?})"
    );
}
