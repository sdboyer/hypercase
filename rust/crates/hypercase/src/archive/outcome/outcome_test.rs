// Ported from github.com/sdboyer/hypercase/archive/outcome_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use super::{Code, Detail, Outcome, parse_outcome};
use crate::archive::Name;

fn codes(cs: &[&str]) -> BTreeSet<Code> {
    cs.iter().map(|c| Code::parse(c).expect("a code")).collect()
}

fn reads(rs: &[&str]) -> BTreeSet<Name> {
    rs.iter().map(|r| Name::parse(r).expect("a name")).collect()
}

fn detail(d: &str) -> Detail {
    Detail::parse(d).expect("a detail")
}

fn passed(d: Option<&str>, cs: &[&str], rs: &[&str]) -> Outcome {
    Outcome::Passed {
        detail: d.map(detail),
        codes: codes(cs),
        reads: reads(rs),
    }
}

fn failed(d: Option<&str>, cs: &[&str], rs: &[&str]) -> Outcome {
    Outcome::Failed {
        detail: d.map(detail),
        codes: codes(cs),
        reads: reads(rs),
    }
}

/// Every outcome an outcome file holds reads back as itself, and format
/// writes it again byte for byte. Go: TestOutcomeFormat.
#[test]
fn test_outcome_format() {
    for (data, want) in [
        ("passed\n", passed(None, &[], &[])),
        ("passed div-zero\n", passed(Some("div-zero"), &[], &[])),
        (
            "passed two words, and more\n",
            passed(Some("two words, and more"), &[], &[]),
        ),
        ("failed\n", failed(None, &[], &[])),
        ("failed div-zero\n", failed(Some("div-zero"), &[], &[])),
        ("passed\ncodes S201\n", passed(None, &["S201"], &[])),
        (
            "passed\ncodes S101 S201\n",
            passed(None, &["S101", "S201"], &[]),
        ),
        (
            "failed div-zero\ncodes S201\n",
            failed(Some("div-zero"), &["S201"], &[]),
        ),
        ("passed\nreads circular\n", passed(None, &[], &["circular"])),
        (
            "passed\ncodes S201\nreads circular dangling\n",
            passed(None, &["S201"], &["circular", "dangling"]),
        ),
        (
            "panicked\n",
            Outcome::Panicked {
                reads: BTreeSet::new(),
            },
        ),
        (
            "panicked\nreads circular\n",
            Outcome::Panicked {
                reads: reads(&["circular"]),
            },
        ),
        (
            "stopped resolve\n",
            Outcome::Stopped {
                converter: Name::new("resolve"),
            },
        ),
        (
            "skipped no formulas\n",
            Outcome::Skipped {
                reason: detail("no formulas"),
            },
        ),
    ] {
        let got = parse_outcome(data.as_bytes())
            .unwrap_or_else(|err| panic!("parse_outcome({data:?}): {err}"));
        assert_eq!(got, want, "parse_outcome({data:?})");
        assert_eq!(
            String::from_utf8_lossy(&want.format()),
            data,
            "format of {want:?}"
        );
    }
}

/// An outcome on one line joins its lines. Go: TestOutcomeLine.
#[test]
fn test_outcome_line() {
    let o = passed(Some("div-zero"), &["S201"], &["circular"]);
    assert_eq!(
        String::from_utf8_lossy(&o.line()),
        "passed div-zero; codes S201; reads circular"
    );
    assert_eq!(
        String::from_utf8_lossy(&passed(None, &[], &[]).line()),
        "passed"
    );
}

/// Each code Code::parse accepts and each detail Detail::parse accepts,
/// whatever byte it holds, makes an outcome that reads back as itself. Any
/// other is refused before it is written. Go: TestOutcomeBytes, whose
/// Check of each outcome has no counterpart: every Outcome is one an
/// outcome file holds.
#[test]
fn test_outcome_bytes() {
    for b in 0..=u8::MAX {
        let s = [b'a', b, b'z'];
        let mut outcomes = Vec::new();
        if let Ok(c) = Code::parse(s) {
            outcomes.push(Outcome::Passed {
                detail: None,
                codes: BTreeSet::from([c.clone()]),
                reads: BTreeSet::new(),
            });
            outcomes.push(Outcome::Failed {
                detail: Some(detail("d")),
                codes: BTreeSet::from([c]),
                reads: BTreeSet::new(),
            });
        }
        if let Ok(d) = Detail::parse(s) {
            outcomes.push(Outcome::Passed {
                detail: Some(d.clone()),
                codes: BTreeSet::new(),
                reads: BTreeSet::new(),
            });
            outcomes.push(Outcome::Failed {
                detail: Some(d.clone()),
                codes: codes(&["S1"]),
                reads: BTreeSet::new(),
            });
            outcomes.push(Outcome::Skipped { reason: d });
        }
        for o in outcomes {
            let data = o.format();
            match parse_outcome(&data) {
                Ok(got) => assert_eq!(got, o, "parse_outcome({data:?})"),
                Err(err) => panic!("parse_outcome({data:?}), as format writes {o:?}: {err}"),
            }
        }
    }
    for code in ["", "a b", "a;b", "a\nb", "a\rb"] {
        assert!(
            Code::parse(code).is_err(),
            "Code::parse({code:?}) accepts it"
        );
    }
}

/// An outcome file holds one form of each outcome, and nothing else. Go:
/// TestOutcomeRefused, whose skipped outcome with codes no Outcome holds:
/// the compile_fail example of [`Outcome`] shows it.
#[test]
fn test_outcome_refused() {
    for (data, want) in [
        ("passed", "each ending with a newline"),
        ("passed\r\n", "no carriage return"),
        (
            "passed\nfailed\n",
            r#"the outcome line "failed" is not one an outcome file holds"#,
        ),
        ("passed\n\n", r#"the outcome line "" is not one"#),
        (
            "\n",
            r#"one of passed, failed, panicked, stopped, skipped, not """#,
        ),
        ("accepted\n", r#"not "accepted""#),
        ("rejected S201\n", r#"not "rejected""#),
        ("Passed\n", r#"not "Passed""#),
        ("passed \n", r#"it reads as "passed""#),
        ("passed  two\n", r#"" two" can't be held in an outcome"#),
        ("passed two \n", r#""two " can't be held in an outcome"#),
        // A detail with a semicolon would make the outcome's line one that
        // another outcome, with a codes line, has too.
        (
            "passed x; codes S1\n",
            r#""x; codes S1" can't be an outcome's detail: it has a semicolon, which joins an outcome's lines when it is shown on one"#,
        ),
        ("passed\ncodes S201 S101\n", "S101 follows S201"),
        ("passed\ncodes S201 S201\n", "S201 follows S201"),
        ("passed\ncodes  S201\n", r#"the code "" can't be held"#),
        ("passed\ncodes\n", r#"the code "" can't be held"#),
        ("passed\ncodes S201;\n", r#"the code "S201;" can't be held"#),
        (
            "passed\ncodes S1\ncodes S2\n",
            r#"the outcome line "codes S2" is not one"#,
        ),
        (
            "passed\nreads circular\ncodes S1\n",
            r#"the outcome line "codes S1" is not one"#,
        ),
        (
            "passed\nreads dangling circular\n",
            "circular follows dangling",
        ),
        (
            "passed\nreads Circular\n",
            r#""Circular" is no flaw's name"#,
        ),
        ("passed\nreads\n", r#""" is no flaw's name"#),
        (
            "passed\nnotes x\n",
            r#"the outcome line "notes x" is not one"#,
        ),
        ("panicked now\n", "panicked has no detail"),
        (
            "panicked\ncodes S1\n",
            "only a passed or a failed outcome has codes",
        ),
        (
            "stopped parse\nreads circular\n",
            "only a passed, a failed or a panicked outcome has reads",
        ),
        (
            "stopped\n",
            "stopped is followed by the converter where converting stopped",
        ),
        ("stopped Resolve\n", r#""Resolve" is no converter's name"#),
        (
            "stopped resolve parse\n",
            r#""resolve parse" is no converter's name"#,
        ),
        ("blocked resolve\n", r#"not "blocked""#),
        ("skipped\n", "skipped is followed by the probe's reason"),
    ] {
        match parse_outcome(data.as_bytes()) {
            Err(err) if err.to_string().contains(want) => {}
            got => panic!("parse_outcome({data:?}) = {got:?}, want an error holding {want:?}"),
        }
    }
}
