// Ported from github.com/sdboyer/hypercase/internal/conflict/conflict_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{Error, PROCEDURE, find};

/// [`find`] finds the first line of git's conflict markers, in the style a
/// merge writes by default and in diff3's, and nothing in a file without
/// all three lines, in order. Go: TestFind.
#[test]
fn test_find() {
    let cases: &[(&str, &str, Option<usize>)] = &[
        (
            "merge",
            "== a 2 ==\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> main\n\n",
            Some(10),
        ),
        (
            "diff3",
            "{\n<<<<<<< ours\n  \"a\": 1\n||||||| base\n  \"a\": 0\n=======\n  \"a\": 2\n>>>>>>> theirs\n}\n",
            Some(2),
        ),
        ("at the end", "<<<<<<< HEAD\n=======\n>>>>>>> main", Some(0)),
        ("none", "== out/echo/outcome 7 ==\npassed\n\n", None),
        ("middle alone", "a\n=======\nb\n", None),
        (
            "out of order",
            ">>>>>>> main\n=======\n<<<<<<< HEAD\n",
            None,
        ),
        (
            "no space after the marker",
            "<<<<<<<HEAD\n=======\n>>>>>>>main\n",
            None,
        ),
        (
            "middle with more",
            "<<<<<<< HEAD\n======= x\n>>>>>>> main\n",
            None,
        ),
    ];
    for (name, data, want) in cases {
        assert_eq!(find(data.as_bytes()), *want, "{name}");
    }
}

/// The message names the file and the byte, and gives the procedure, in
/// Go's words. Go: TestError, which checks them against AGENTS.md's rule
/// 8.
#[test]
fn test_error() {
    let e = Error {
        path: "testdata/hypercase/rust/_top/sheet/twice.hypercase".into(),
        offset: 10,
    };
    assert_eq!(
        e.to_string(),
        format!(
            "testdata/hypercase/rust/_top/sheet/twice.hypercase has git's conflict markers at byte 10. {PROCEDURE}"
        )
    );
    assert_eq!(
        PROCEDURE,
        "An update writes every file under testdata/hypercase/, and no one merges them by hand: take the main branch's side of every file under testdata/hypercase/, run each language's update until it changes nothing, then run the tests normally."
    );
}
