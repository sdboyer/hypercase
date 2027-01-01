// Ported from github.com/sdboyer/hypercase/cmd/hypercase/find_test.go (1b132d7c).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// The toy these tests read is Go's, as view_test's are: the Go tree's
// sheets toy, whose hypercases name the language go, so what find finds of it
// is what testdata/sheets-find.txt and testdata/sheets-find.json record.

use std::collections::BTreeMap;

use hypercase::internal::diff;
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::json;
use hypercase::internal::report::{self, ViewOptions};
use hypercase::internal::view::{
    Found, FoundGap, FoundHypercase, FoundInput, PERTURBATION_VARIANT, Problem, Query, Segment,
    Stated,
};
use hypercase::toolchain::LANG;
use jenny::fs;
use jenny::quote::quote;

use crate::find::{first_sentence, write_found};
use crate::main_test::{cases, fails, golden, hypercase, module, ok, temp_dir, write};
use crate::usage_test::usage_of;
use crate::view_test::{model, toy};

/// Go: TestFindGolden. What find finds of the code S101 in the sheets toy's
/// step 11, read from the working tree, is testdata/sheets-find.txt, and,
/// with --json, testdata/sheets-find.json: negative's gaps, the base's and
/// its variants', each with its issue, and the inputs whose parse or calc
/// records S101, each with those hypercases.
#[test]
fn test_find_golden() {
    let g = toy();
    golden(
        "sheets-find.txt",
        &ok(&g, "step11", &["find", "--code", "S101"]),
    );
    golden(
        "sheets-find.json",
        &ok(&g, "step11", &["find", "--json", "--code", "S101"]),
    );
}

/// What find found, as the JSON it writes. Go: found.
fn found_json(f: &Found) -> String {
    String::from_utf8(json::marshal_indent(f, "  ").expect("what find found encodes"))
        .expect("JSON is UTF-8")
}

/// Go: TestFindModel. find finds what Model::find finds in the model of
/// hypercase view, for each filter given once or more. A test given by its
/// name and language finds that test's hypercases.
#[test]
fn test_find_model() {
    let g = toy();
    let m = report::build_view(&ViewOptions {
        dir: fs::join(&[&g.dir, "step11"]),
        env: Some(gittest::env()),
        ..ViewOptions::default()
    })
    .unwrap_or_else(|err| panic!("{err}"));
    let strs = |s: &[&str]| -> Vec<String> { s.iter().map(|s| (*s).to_owned()).collect() };
    let table: Vec<(Vec<&str>, Query)> = vec![
        (
            vec!["--code", "S101", "--code", "S201"],
            Query {
                codes: strs(&["S101", "S201"]),
                ..Query::default()
            },
        ),
        (
            vec!["--issue", "sheets#3", "--test", "calc/go"],
            Query {
                issues: strs(&["sheets#3"]),
                tests: strs(&["calc/go"]),
                ..Query::default()
            },
        ),
        (
            vec!["--test", "parse/go", "--test", "resolve/go", "Cycle"],
            Query {
                tests: strs(&["parse/go", "resolve/go"]),
                words: strs(&["Cycle"]),
                ..Query::default()
            },
        ),
        (
            vec!["negative", "variant"],
            Query {
                words: strs(&["negative", "variant"]),
                ..Query::default()
            },
        ),
    ];
    for (args, q) in table {
        let line = [&["find", "--json"][..], &args].concat();
        let got: Found =
            serde_json::from_str(&ok(&g, "step11", &line)).unwrap_or_else(|err| panic!("{err}"));
        let want = m.find(&q);
        let (a, b) = (found_json(&got), found_json(&want));
        assert!(
            a == b,
            "find {} (-model's +find's):\n{}",
            args.join(" "),
            diff::lines(b.as_bytes(), a.as_bytes())
        );
        assert!(
            !want.gaps.is_empty() || !want.inputs.is_empty(),
            "find {} finds nothing in the toy, so it shows nothing of the filters",
            args.join(" ")
        );
    }
}

/// A model read back from hypercase view --json, whose hypercases name their
/// tests and carry no test of the loader's, finds by its test the gaps and
/// inputs that find finds, as Go's Model.Find does on any model, since it
/// matches a hypercase's test by its name. The JSON has no row's id and no
/// perturbation's language, so a perturbation's variant read back finds no
/// description; the test leaves those out. Go has no such test.
#[test]
fn test_find_model_from_json() {
    let g = toy();
    let m = model(&g, "step11", &[]);
    let want: Found =
        serde_json::from_str(&ok(&g, "step11", &["find", "--json", "--test", "calc/go"]))
            .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        !want.gaps.is_empty() && !want.inputs.is_empty(),
        "find --test calc/go finds no gap or no input in the toy, so it shows nothing of a model read back"
    );
    let got = m.find(&Query {
        tests: vec!["calc/go".to_owned()],
        ..Query::default()
    });
    let undescribed = |mut f: Found| {
        for i in &mut f.inputs {
            if i.kind == PERTURBATION_VARIANT {
                i.description.clear();
                i.issues.clear();
            }
        }
        found_json(&f)
    };
    let (a, b) = (undescribed(got), undescribed(want));
    assert!(
        a == b,
        "the model read back finds another answer than find --test calc/go (-find's +model's):\n{}",
        diff::lines(b.as_bytes(), a.as_bytes())
    );
}

/// Go: TestFindNothing. Where nothing matches, find writes both headings,
/// each with none under it, and exits 0; with --json, empty lists.
#[test]
fn test_find_nothing() {
    let g = toy();
    let got = ok(&g, "step11", &["find", "--code", "S999"]);
    assert_eq!(got, "gaps\n  none\ninputs\n  none\n", "find --code S999");
    let got = ok(&g, "step11", &["find", "--json", "--code", "S999"]);
    assert_eq!(
        got,
        "{\n  \"root\": \"step11\",\n  \"gaps\": [],\n  \"inputs\": [],\n  \"problems\": []\n}\n",
        "find --json --code S999"
    );
}

/// Go: TestFindWorkingTree. find reads the working tree, as it is on disk,
/// committed or not.
#[test]
fn test_find_working_tree() {
    let g = toy();
    g.commit("the toy");
    const P: &str = "step11/testdata/sheet/negative.txtar";
    let path = fs::join(&[&g.dir, P]);
    let data = std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{path}: {err}"));
    const WAS: &str = "Waits on sheets#3.";
    const IS: &str = "Waits on sheets#4.";
    assert!(data.contains(WAS), "{P} has no gap that says {WAS:?}");
    write(&g, &BTreeMap::from([(P.to_owned(), data.replace(WAS, IS))]));
    let got = ok(&g, "step11", &["find", "--issue", "sheets#4"]);
    let want = format!(
        "  sheet/negative#parse/go: failed; codes S101\n    A negative number is valid, and evaluates to itself. {IS}\n    issue sheets#4: https://example.com/sheets/issues/4\n"
    );
    assert!(
        got.contains(&want),
        "find --issue sheets#4 doesn't find the gap the working tree changed:\n{got}"
    );
    let got = ok(&g, "step11", &["find", "--issue", "sheets#3"]);
    assert!(
        got.starts_with("gaps\n  none\n"),
        "find --issue sheets#3 finds a gap that only the commit has:\n{got}"
    );
}

/// Go: TestFindUsage. A command line find doesn't take exits 2, saying
/// why, and so does one that asks for nothing. find exits 1 where it can't
/// build the model, as view does. A test not written `<name>/<lang>` is
/// refused with an example in the language of the hypercase that refuses
/// it, `rust` where Go's says `go`.
#[test]
fn test_find_usage() {
    let g = toy();
    const USAGE: &str = "\nusage: hypercase find [--root dir] [--code code]... [--issue ref]... [--test name/lang]... [--json] [word...]\n";
    const NOTHING: &str =
        "hypercase find: find needs something to find: a --code, an --issue, a --test or a word.";
    const BLANK: &str = "hypercase find: a word to find is empty, or only white space.";
    let cobra_usage = usage_of(&["find"]);
    let table: Vec<(Vec<&str>, String)> = vec![
        (vec![], format!("{NOTHING}{USAGE}")),
        (vec!["--json"], format!("{NOTHING}{USAGE}")),
        (vec!["--root", "step11"], format!("{NOTHING}{USAGE}")),
        (vec![""], format!("{BLANK}{USAGE}")),
        (vec!["negative", " \t"], format!("{BLANK}{USAGE}")),
        (
            vec!["--code", "", "negative"],
            format!(
                "hypercase find: --code names an error code, and was given an empty name, or only white space.{USAGE}"
            ),
        ),
        (
            vec!["--issue", "", "negative"],
            format!(
                "hypercase find: --issue names an issue, and was given an empty name, or only white space.{USAGE}"
            ),
        ),
        (
            vec!["--test", "", "negative"],
            format!(
                "hypercase find: --test names a test, and was given an empty name, or only white space.{USAGE}"
            ),
        ),
        (
            vec!["--issue", " ", "negative"],
            format!(
                "hypercase find: --issue names an issue, and was given an empty name, or only white space.{USAGE}"
            ),
        ),
        (
            vec!["--code", " S101"],
            format!(
                "hypercase find: --code names an error code, and was given \" S101\", with white space around it.{USAGE}"
            ),
        ),
        (
            vec!["--issue", "sheets#3\n"],
            format!(
                "hypercase find: --issue names an issue, and was given \"sheets#3\\n\", with white space around it.{USAGE}"
            ),
        ),
        (
            vec!["--test", "parse/go "],
            format!(
                "hypercase find: --test names a test, and was given \"parse/go \", with white space around it.{USAGE}"
            ),
        ),
        (
            vec!["--root", "", "negative"],
            format!(
                "hypercase find: --root names the corpus root, and was given an empty name.{USAGE}"
            ),
        ),
        (
            vec!["--test", "calc", "negative"],
            format!(
                "hypercase find: --test \"calc\" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/{} or evaluate/{}.{USAGE}",
                LANG.go, LANG.rust
            ),
        ),
        (
            vec!["--test", "calc/go", "--test", "variant/go"],
            "hypercase find: --test \"variant/go\" names no test: a test's name is".to_owned(),
        ),
        (
            vec!["--root", "step11", "--root", "step11", "negative"],
            format!(
                "hypercase find: --root is given twice, and each flag may be given once\n{cobra_usage}"
            ),
        ),
        (
            vec!["--json", "--json", "negative"],
            format!(
                "hypercase find: --json is given twice, and each flag may be given once\n{cobra_usage}"
            ),
        ),
        (
            vec!["--code"],
            format!("hypercase find: flag needs an argument: --code\n{cobra_usage}"),
        ),
        (
            vec!["--nope", "negative"],
            format!("hypercase find: unknown flag: --nope\n{cobra_usage}"),
        ),
    ];
    cases(table.into_iter().map(|(args, want)| {
        let name = format!("{args:?}");
        let g = &g;
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let line = [&["find"][..], &args].concat();
            let r = hypercase(g, "step11", &line);
            assert!(
                r.code == 2 && r.stdout.is_empty() && r.stderr.starts_with(&want),
                "hypercase find {}: exit {}, stdout {:?}, stderr (-want +got):\n{}",
                args.join(" "),
                r.code,
                r.stdout,
                diff::lines(want.as_bytes(), r.stderr.as_bytes())
            );
        });
        (name, f)
    }));
    // Flags end at the first word, so find refuses a word after it that
    // starts with a dash, as a flag would, but after a -- that comes
    // before the first word. A -- after it is a word too.
    let dash: [(&[&str], &str); 5] = [
        (&["negative", "--code", "S101"], "--code"),
        (&["S101", "--json"], "--json"),
        (&["negative", "-3"], "-3"),
        (&["negative", "--", "-3"], "--"),
        (&["--code", "S101", "negative", "-"], "-"),
    ];
    for (args, word) in dash {
        let want = format!(
            "hypercase find: find reads flags only before its first word, and {}, after it, starts with a dash. Give flags before the words, and words that start with a dash after --, as in hypercase find -- -3.{USAGE}",
            quote(word)
        );
        let line = [&["find"][..], args].concat();
        let r = hypercase(&g, "step11", &line);
        assert!(
            r.code == 2 && r.stdout.is_empty() && r.stderr == want,
            "hypercase find {}: exit {}, stdout {:?}, stderr (-want +got):\n{}",
            args.join(" "),
            r.code,
            r.stdout,
            diff::lines(want.as_bytes(), r.stderr.as_bytes())
        );
    }
    let r = hypercase(&g, "step11", &["find", "-3"]);
    assert!(
        r.code == 2
            && r.stderr
                .starts_with("hypercase find: unknown shorthand flag: '3' in -3\n"),
        "find -3: exit {}, stderr {:?}, want the usage error of an unknown flag",
        r.code,
        r.stderr
    );
    let got = ok(&g, "step11", &["find", "--", "-quote"]);
    assert!(
        got.contains("\ninputs\n  csv/open-quote: "),
        "find -- -quote doesn't find the input open-quote:\n{got}"
    );
    // find fails as view does, saying so in view's words, which name the
    // view: a known gap, hypercase#230.
    fails(
        &g,
        "step11",
        1,
        &["find", "--root", "nope", "negative"],
        &[
            "hypercase find: no registry in testdata/hypercase/ names the corpus root step11/nope at the working tree.\nName a corpus root with --root, relative to the current directory, or run the view inside one\n",
        ],
    );
    let outside = Repo { dir: temp_dir() };
    fails(
        &outside,
        "",
        1,
        &["find", "negative"],
        &["hypercase find: git rev-parse: fatal: not a git repository"],
    );
}

/// Go: TestFirstSentence. An input's line gives its description up to the
/// first full stop, question mark or exclamation mark, with the closing
/// quotes and brackets that follow it, that ends the text or that white
/// space follows, on one line.
#[test]
fn test_first_sentence() {
    for (s, want) in [
        ("A1 is a negative number.", "A1 is a negative number."),
        (
            "A1 is a negative number. B1 is empty.",
            "A1 is a negative number.",
        ),
        (
            "A books API with a tip at\n0.1, which cuts. Its lineages are book.",
            "A books API with a tip at 0.1, which cuts.",
        ),
        ("Is A1 negative?\tYes.", "Is A1 negative?"),
        ("A1 is -3!\nB1 is 4.", "A1 is -3!"),
        (
            "See example.com/a.b for the rule",
            "See example.com/a.b for the rule",
        ),
        // An abbreviation's full stop that white space follows ends the
        // sentence too.
        ("A sheet, e.g. A1, that has -3.", "A sheet, e.g."),
        // The closing quotes and brackets after the mark are the
        // sentence's.
        (
            "A1 is negative (see sheets#3.) B1 is empty.",
            "A1 is negative (see sheets#3.)",
        ),
        ("It says \"no.\" Then more.", "It says \"no.\""),
        ("It says “no.” Then more.", "It says “no.”"),
        ("A1 has \"x.\"y", "A1 has \"x.\"y"),
        ("  A1 is\n\n  a number  ", "A1 is a number"),
        ("", ""),
    ] {
        assert_eq!(first_sentence(s), want, "first_sentence({s:?})");
    }
}

/// Go: TestWriteFound. Each part of the text find writes. A closed and a
/// misplaced gap say so, as does a gap the run fails, and a hypercase with no
/// outcome. A gap that marks a perturbation's variant says it marks the
/// variant, and says so where it is a closed gap or the archive doesn't
/// record the variant. The problems come last, each with its place where
/// it has one. A link whose text is its URL shows once. An input's issues
/// come before its flaws, a flaw a perturbation gives or keeps says so, and
/// an input with no description shows its name alone.
#[test]
fn test_write_found() {
    let issue = Segment {
        text: "sheets#3".to_owned(),
        url: "https://example.com/sheets/issues/3".to_owned(),
    };
    let bare = Segment {
        text: "https://example.com/sheets/issues/4".to_owned(),
        url: "https://example.com/sheets/issues/4".to_owned(),
    };
    let gap = |address: &str, outcome: &str, gap: &str| FoundGap {
        address: address.to_owned(),
        outcome: outcome.to_owned(),
        gap: gap.to_owned(),
        ..FoundGap::default()
    };
    let stated = |name: &str, how: &str| Stated {
        name: name.to_owned(),
        how: how.to_owned(),
    };
    let f = Found {
        gaps: vec![
            gap(
                "sheet/negative#parse/go",
                "failed; codes S101",
                "A negative number is valid.",
            ),
            FoundGap {
                closed: true,
                ..gap("sheet/closed#calc/go", "passed", "calc fails on closed.")
            },
            FoundGap {
                misplaced: true,
                ..gap(
                    "sheet/stopped#calc/go",
                    "stopped parse",
                    "calc fails on stopped.",
                )
            },
            gap("sheet/wide#calc/go", "", "calc fails on wide."),
            FoundGap {
                fails: true,
                ..gap(
                    "sheet/blank#evaluate/go",
                    "skipped no formulas",
                    "evaluate runs on every sheet.",
                )
            },
            FoundGap {
                issues: vec![issue.clone(), bare],
                shared: true,
                ..gap(
                    "sheet/negative/variant/doubled#parse/go",
                    "failed; codes S101",
                    "Waits on sheets#3, or https://example.com/sheets/issues/4.",
                )
            },
            FoundGap {
                issues: vec![issue.clone()],
                variant: true,
                known_gap: true,
                ..gap(
                    "sheet/twice/perturbation/looped/go",
                    "",
                    "looped declines a sheet of one formula. Waits on sheets#3.",
                )
            },
            FoundGap {
                variant: true,
                fails: true,
                closed: true,
                ..gap(
                    "sheet/twice/perturbation/upper/go",
                    "",
                    "upper makes A1 SIX.",
                )
            },
            FoundGap {
                variant: true,
                unrecorded: true,
                ..gap(
                    "sheet/twice/perturbation/renamed/go",
                    "",
                    "renamed keeps A1.",
                )
            },
        ],
        inputs: vec![
            FoundInput {
                input: "sheet/twice/variant/cycle".to_owned(),
                description:
                    "B1 refers back to A1,\nso the sheet has a cycle; see sheets#3. B1 is empty."
                        .to_owned(),
                issues: vec![issue],
                flaws: vec![stated("circular", ""), stated("dangling", "")],
                ..FoundInput::default()
            },
            FoundInput {
                input: "sheet/twice/perturbation/renamed/go".to_owned(),
                flaws: vec![stated("circular", "kept")],
                hypercases: vec![
                    FoundHypercase {
                        test: "parse/go".to_owned(),
                        outcome: "passed".to_owned(),
                        ..FoundHypercase::default()
                    },
                    FoundHypercase {
                        test: "calc/go".to_owned(),
                        ..FoundHypercase::default()
                    },
                ],
                ..FoundInput::default()
            },
        ],
        problems: vec![
            Problem {
                r#where: "testdata/sheet/x.txtar, gaps, line 1".to_owned(),
                msg: "the line names nope/go.".to_owned(),
                ..Problem::default()
            },
            Problem {
                msg: "a problem of the corpus root.".to_owned(),
                ..Problem::default()
            },
        ],
        ..Found::default()
    };
    let mut b = Vec::new();
    write_found(&mut b, &f).unwrap_or_else(|err| panic!("{err}"));
    let want = "gaps
  sheet/negative#parse/go: failed; codes S101
    A negative number is valid.
  sheet/closed#calc/go: passed, a closed gap
    calc fails on closed.
  sheet/stopped#calc/go: stopped parse, a misplaced gap
    calc fails on stopped.
  sheet/wide#calc/go: no outcome
    calc fails on wide.
  sheet/blank#evaluate/go: skipped no formulas, which the run fails
    evaluate runs on every sheet.
  sheet/negative/variant/doubled#parse/go: failed; codes S101
    the base's variant/* line: Waits on sheets#3, or https://example.com/sheets/issues/4.
    issue sheets#3: https://example.com/sheets/issues/3
    issue https://example.com/sheets/issues/4
  sheet/twice/perturbation/looped/go: the variant
    looped declines a sheet of one formula. Waits on sheets#3.
    issue sheets#3: https://example.com/sheets/issues/3
  sheet/twice/perturbation/upper/go: the variant, a closed gap
    upper makes A1 SIX.
  sheet/twice/perturbation/renamed/go: the variant, which the archive doesn't record
    renamed keeps A1.
inputs
  sheet/twice/variant/cycle: B1 refers back to A1, so the sheet has a cycle; see sheets#3.
    issue sheets#3: https://example.com/sheets/issues/3
    flaws: circular, dangling
  sheet/twice/perturbation/renamed/go
    flaws: circular (kept)
    parse/go: passed
    calc/go: no outcome
problems
  testdata/sheet/x.txtar, gaps, line 1: the line names nope/go.
  a problem of the corpus root.
";
    let got = String::from_utf8(b).expect("UTF-8");
    assert!(
        got == want,
        "write_found wrote (-want +got):\n{}",
        diff::lines(want.as_bytes(), got.as_bytes())
    );
}

/// Go: TestFindProblems. find lists the problems the loader found, whatever
/// it is asked, after the items: here, that a gap names a test no registry
/// claims, which find lists as a gap on a hypercase with no outcome.
#[test]
fn test_find_problems() {
    let g = Repo::new();
    write(
        &g,
        &module(&[(
            "x",
            "An input.\n-- gaps --\nnope/go The input is valid. Waits on sheets#1.\n-- out/calc/go/outcome --\npassed\n",
        )]),
    );
    const PROBLEMS: &str = "problems\n  testdata/sheet/x.txtar, gaps, line 1: the line names the test nope/go, and no go registry claims a test named nope over testdata/sheet/.\n";
    let want = format!(
        "gaps\n  sheet/x#nope/go: no outcome\n    The input is valid. Waits on sheets#1.\n    issue sheets#1: https://example.com/sheets/issues/1\ninputs\n  none\n{PROBLEMS}"
    );
    let got = ok(&g, "", &["find", "--issue", "sheets#1"]);
    assert!(
        got == want,
        "find --issue sheets#1 wrote (-want +got):\n{}",
        diff::lines(want.as_bytes(), got.as_bytes())
    );
    let got = ok(&g, "", &["find", "--code", "S999"]);
    assert!(
        got.ends_with(PROBLEMS),
        "find --code S999 doesn't list the problem, which no item shows:\n{got}"
    );
}
