// Ported from github.com/sdboyer/hypercase/internal/crosscheck/crosscheck_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{is_pattern, r#match};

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

/// Rust-only, as Go tests match through Pairs, which isn't ported yet: the
/// * stands for whole words, one or more, so *-iterative matches no test
/// named iterative and nothing in which iterative is part of a word, and
/// the words are those of the name the * stands for.
#[test]
fn test_match() {
    for (pattern, name, want) in [
        ("*-iterative", "a-iterative", Some("a")),
        ("*-iterative", "b-c-iterative", Some("b-c")),
        ("*-iterative", "iterative", None),
        ("*-iterative", "noniterative", None),
        ("*-iterative", "evaluate", None),
        ("rs-*", "rs-evaluate", Some("evaluate")),
        ("rs-*", "rs-", None),
        ("go-*-test", "go-a-b-test", Some("a-b")),
        ("go-*-test", "go-test", None),
        ("*", "evaluate", Some("evaluate")),
    ] {
        assert_eq!(r#match(pattern, name), want, "match({pattern:?}, {name:?})");
    }
}
