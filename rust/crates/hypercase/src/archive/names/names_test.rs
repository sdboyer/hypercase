// Ported from github.com/sdboyer/hypercase/archive/archive_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use super::{
    HypercaseId, InputId, Member, TestId, parse_hypercase_id, parse_input, parse_member,
    parse_perturbation_id, parse_test_id,
};
use crate::archive::{PERTURBATION, VARIANT, valid_name};
use crate::toolchain::LANG;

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

/// Every address [`parse_hypercase_id`] takes writes back as itself.
#[test]
fn test_hypercase_id_round_trip() {
    let tokens = ["a", "variant", "perturbation", "checks", "A", ""];
    let mut taken = 0;
    each_string(&tokens, &["/", "#"], 5, &mut |s| {
        if let Ok(c) = parse_hypercase_id(s) {
            taken += 1;
            assert_eq!(c.to_string(), s, "parse_hypercase_id({s:?}) writes back");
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
            let c = HypercaseId::new("sheet", "twice", id, test);
            assert_eq!(parse_hypercase_id(&c.to_string()).as_ref(), Ok(&c), "{c}");
        }
    }
}
