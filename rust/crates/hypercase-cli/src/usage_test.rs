// Ported from github.com/sdboyer/hypercase/cmd/hypercase/usage_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use hypercase::internal::gittest::Repo;

use crate::main_test::{cases, fails, hypercase, module, revisions, temp_dir};

/// Go: TestUsage. A command line the command doesn't take exits 2, and a
/// revision that names no commit exits 1, each saying why. A range is no
/// commit, though git rev-parse prints the commits it names.
#[test]
fn test_usage() {
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), module(&[])]);
    let (c0, c1) = (c[0].as_str(), c[1].as_str());
    const USAGE: &str = "usage: hypercase report [-root dir] [-text] <a> <b>";
    let both = format!(
        "{USAGE}\n       hypercase strip [-root dir] [-column name] [-perturbation name] [-frozen]\n"
    );
    fails(&g, "", 2, &[], &[&both]);
    fails(
        &g,
        "",
        2,
        &["nope"],
        &[r#"hypercase: no command "nope""#, &both],
    );
    fails(
        &g,
        "",
        2,
        &["report", c0],
        &[
            "hypercase report takes two revisions, and was given 1.",
            USAGE,
        ],
    );
    fails(
        &g,
        "",
        2,
        &["report", "-nope", c0, c0],
        &["flag provided but not defined: -nope", USAGE],
    );
    fails(
        &g,
        "",
        1,
        &["report", c0, "nope"],
        &["hypercase report: nope names no commit in this repository\n"],
    );
    fails(
        &g,
        "",
        1,
        &["report", "--", "-x", c0],
        &["hypercase report: -x names no commit in this repository\n"],
    );
    fails(
        &g,
        "",
        1,
        &["report", "--", c0, "--all"],
        &["hypercase report: --all names no commit in this repository\n"],
    );
    // Flags end at the first revision, so an argument after it is one too.
    fails(
        &g,
        "",
        1,
        &["report", c0, "-x"],
        &["hypercase report: -x names no commit in this repository\n"],
    );
    fails(
        &g,
        "",
        2,
        &["report", "-x", c0],
        &["flag provided but not defined: -x", USAGE],
    );
    fails(
        &g,
        "",
        2,
        &["report", c0, "-text", c1],
        &[
            "hypercase report takes two revisions, and was given 3.",
            USAGE,
        ],
    );
    for r in [
        format!("{c0}..{c1}"),
        format!("{c0}...{c1}"),
        "main~1..main".to_owned(),
    ] {
        let want = format!("hypercase report: {r} names no commit in this repository\n");
        fails(&g, "", 1, &["report", &r, c1], &[&want]);
        fails(&g, "", 1, &["report", c0, &r], &[&want]);
    }
    let r = hypercase(&g, "", &["report", "-h"]);
    assert!(
        r.code == 0 && r.stdout.is_empty(),
        "report -h: exit {}, stdout {:?}",
        r.code,
        r.stdout
    );
    let outside = Repo { dir: temp_dir() };
    fails(
        &outside,
        "",
        1,
        &["report", "a", "b"],
        &["hypercase report: git rev-parse: fatal: not a git repository"],
    );
}

/// Go: TestMissingBlob. An archive whose blob the object store has lost
/// fails the report, naming the archive, the revision and the object, and
/// writes nothing on stdout.
#[test]
fn test_missing_blob() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[("x", "A case.\n-- out/calc/outcome --\npassed\n")]),
        ],
    );
    let hash = g
        .git(&["rev-parse", &format!("{}:testdata/sheet/x.txtar", c[1])])
        .trim()
        .to_owned();
    let obj = format!("{}/.git/objects/{}/{}", g.dir, &hash[..2], &hash[2..]);
    std::fs::remove_file(&obj).unwrap_or_else(|err| panic!("{obj}: {err}"));
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: reading testdata/sheet/x.txtar at {}: readfile testdata/sheet/x.txtar: git cat-file finds no object {hash} in the repository\n",
            c[1]
        )],
    );
}

/// Go: TestArchiveForm. The report fails on a section it places, and whose
/// form it can't read, naming the archive, the revision and the section. A
/// section it can't place is a problem instead (test_problems).
#[test]
fn test_archive_form() {
    const HEAD: &str = "A case.\n-- in/sheet/A1 --\n1\n";
    let table: &[(&str, &str, &str)] = &[
        (
            "empty",
            "-- out/calc/outcome --\n-- out/calc/stdout.txt --\n1\n",
            "out/calc/outcome: an outcome is lines, each ending with a newline, with no carriage return",
        ),
        (
            "two states",
            "-- out/calc/outcome --\npassed\npassed\n",
            r#"out/calc/outcome: the outcome line "passed" is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once"#,
        ),
        (
            "no state",
            "-- out/calc/outcome --\nfine\n",
            r#"out/calc/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "fine""#,
        ),
        (
            "the word blocked, which no outcome states",
            "-- out/calc/outcome --\nblocked parse\n",
            r#"out/calc/outcome: an outcome starts with its state, one of passed, failed, panicked, stopped, skipped, not "blocked""#,
        ),
        (
            "panicked with detail",
            "-- out/calc/outcome --\npanicked boom\n",
            "out/calc/outcome: panicked has no detail",
        ),
        (
            "stopped at nothing",
            "-- out/calc/outcome --\nstopped\n",
            "out/calc/outcome: stopped is followed by the lift where lifting stopped",
        ),
        (
            "skipped for no reason",
            "-- out/calc/outcome --\nskipped\n",
            "out/calc/outcome: skipped is followed by the probe's reason",
        ),
        (
            "codes out of order",
            "-- out/calc/outcome --\nfailed\ncodes S2 S1\n",
            "out/calc/outcome: an outcome's codes are sorted byte by byte, each once, and S1 follows S2",
        ),
        (
            "a detail with a space at its end",
            "-- out/calc/outcome --\npassed div-zero \n",
            r#"out/calc/outcome: "div-zero " can't be held in an outcome: it is one line, not empty, with no space at either end"#,
        ),
        (
            "a variant's outcome",
            "-- variant/v/out/calc/outcome --\npassed \n",
            "variant/v/out/calc/outcome: ",
        ),
        (
            "a section twice",
            "-- out/calc/outcome --\npassed\n-- out/calc/outcome --\npassed\n",
            "out/calc/outcome: the section appears twice",
        ),
        (
            "a blank properties line",
            "-- properties --\ncircular\n\n",
            "properties, line 2: the line is blank",
        ),
        (
            "a gaps line with no text",
            "-- gaps --\ncalc Waits on sheets#1.\nevaluate\n",
            "gaps, line 2: the line names evaluate and has no text",
        ),
        (
            "two gaps lines for one cell",
            "-- gaps --\ncalc Waits on sheets#1.\ncalc Waits on sheets#2.\n",
            "gaps, line 2: lines 1 and 2 both mark the cell of calc",
        ),
        (
            "a perturbation's gaps line with no column",
            "-- gaps --\nperturbation/t Waits.\n",
            r#"gaps, line 1: the line names perturbation/t, then "Waits.", which is not a column's name"#,
        ),
        (
            "a perturbation's line in a variant's gaps",
            "-- variant/v/gaps --\nperturbation/t calc Waits.\n",
            "variant/v/gaps, line 1: the line starts with perturbation/t, and a hand-written variant's gaps mark its own cells",
        ),
        (
            "a blank line in a variant's properties",
            "-- variant/v/properties --\ncircular\n\n",
            "variant/v/properties, line 2: the line is blank",
        ),
    ];
    cases(table.iter().map(|&(name, body, want)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let archive = format!("{HEAD}{body}");
            let c = revisions(&g, &[module(&[]), module(&[("x", &archive)])]);
            fails(
                &g,
                "",
                1,
                &["report", &c[0], &c[1]],
                &[&format!(
                    "hypercase report: testdata/sheet/x.txtar at {}: {want}",
                    c[1]
                )],
            );
        });
        (name.to_owned(), f)
    }));
}
