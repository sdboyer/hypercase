// Ported from github.com/sdboyer/hypercase/cmd/hypercase/ranges_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::archive::TestId;
use hypercase::internal::gittest::Repo;
use hypercase::toolchain::{LANG, MANIFEST};

use crate::main_test::{
    WORKSPACE_MANIFEST, cases, module_registry, ok, reg_in, reg_path, revisions, with_tests,
};
use crate::page_test::{change, holds, lacks, matrix_row, section};
use crate::ranks_test::problems_text;

/// A workspace as [`module`](crate::main_test::module) makes one, with the
/// archives as they are given: a hypercase has the inputs file it is given, or
/// none. Go: rangesModule.
pub(crate) fn ranges_module(archives: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (reg_path("."), reg_in(".", &module_registry())),
    ]);
    with_tests(&mut files, ".");
    for (name, data) in archives {
        files.insert(format!("testdata/sheet/{name}.txtar"), (*data).to_owned());
    }
    files
}

/// Go: TestRangesRank. A hypercase whose files are the same and whose inputs
/// file differs, byte for byte, ranks ranges changed, after bytes changed.
/// Under a file both revisions map, the lines of its map that only one has
/// are listed, A's marked - and B's +, whether its bytes changed or not,
/// and in a hypercase of any rank; an added or removed file lists none. The
/// inputs file is never listed as a file. What the report can't read is a
/// problem at its revision: an inputs file that doesn't parse, whose hypercase
/// ranks on its bytes and lists no ranges; a hypercase that ran with none; one
/// beside a hypercase that didn't run, whose maps it shows none of; a file it
/// maps that the hypercase lacks; and a file of the hypercase it doesn't map, but its
/// failure file, which no inputs file maps. A product the report leaves out
/// is a problem, and its maps are neither files the hypercase lacks nor
/// compared: a change to them alone ranks no hypercase.
#[test]
fn test_ranges_rank() {
    const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
    let inputs = |data: &str| format!("-- out/calc/go/inputs --\n{data}");
    let passed = |stdout: &str| {
        format!("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n{stdout}\n")
    };
    // A known gap's files, whose failure file no inputs file maps.
    const FAILED: &str = "-- out/calc/go/failure --\nthe sum is wrong\n-- out/calc/go/outcome --\nfailed\n-- out/calc/go/stdout.txt --\n1\n";
    const X: &str = "testdata/sheet/x.txtar, out/calc/";
    let no_inputs = |state: &str| {
        format!(
            "{X}: the hypercase is {state}, and has no inputs file, which every hypercase that ran has. So the report shows no ranges for its files."
        )
    };
    // A product of calc, which no registry declares a file morphism, in
    // the harness directory, where no update writes it.
    const PRODUCT: &str = "-- via/calc/go/sheet/A1 --\n4\n";
    const LEFT_OUT: &str = "testdata/hypercase/go/_top/sheet/x.hypercase/via/calc/sheet/A1: no update writes the member, by what the registries say, so the report leaves it out, and doesn't compare its hypercase's product. Delete it, or run hypercase strip, which removes it.";
    let product_map = |stdout: &str, via: &str| {
        inputs(&format!(
            "stdout.txt\n  {stdout}\nvia/calc/sheet/A1\n  {via}\n"
        ))
    };
    struct Case {
        name: &'static str,
        a: String,
        b: String,
        want: &'static str,
        // The problem the text format writes at a and at b, if any.
        text: [String; 2],
    }
    let none = || [String::new(), String::new()];
    let case = |name, a: String, b: String, want| Case {
        name,
        a,
        b,
        want,
        text: none(),
    };
    let didnt_run = format!(
        "{X}inputs: the hypercase is skipped, and a hypercase that didn't run has no inputs file, so the report shows no ranges from it."
    );
    let no_hypercase = format!(
        "{X}: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here."
    );
    let table = vec![
        case(
            "ranges alone",
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1:1-1\n") + &passed("1"),
            "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
        ),
        case(
            "ranges and another file, ranked bytes changed",
            HEAD.to_owned()
                + &inputs("stderr.txt\nstdout.txt\n  in/sheet/A1\n")
                + "-- out/calc/go/stderr.txt --\nw\n"
                + &passed("1"),
            HEAD.to_owned()
                + &inputs("stderr.txt\nstdout.txt\n  in/sheet/A1:1-1\n")
                + "-- out/calc/go/stderr.txt --\nw2\n"
                + &passed("1"),
            "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt changed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
        ),
        case(
            "a changed file's ranges, less the lines both maps hold",
            HEAD.to_owned()
                + "-- in/sheet/B1 --\n2\n-- in/sheet/C1 --\n3\n"
                + &inputs("stdout.txt\n  in/sheet/A1:1-1\n  in/sheet/B1\n")
                + &passed("1"),
            HEAD.to_owned()
                + "-- in/sheet/B1 --\n2\n-- in/sheet/C1 --\n3\n"
                + &inputs("stdout.txt\n  in/sheet/A1:1-1\n  in/sheet/C1\n")
                + &passed("2"),
            "bytes changed\n  sheet/x calc/go: passed\n    stdout.txt changed\n      - in/sheet/B1\n      + in/sheet/C1\n",
        ),
        case(
            "all inputs",
            HEAD.to_owned() + &inputs("stdout.txt\n  all inputs\n") + &passed("1"),
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
            "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - all inputs\n      + in/sheet/A1\n",
        ),
        case(
            "ranges under a changed outcome",
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
            HEAD.to_owned()
                + &inputs("stdout.txt\n  in/sheet/A1:1-1\n")
                + "-- out/calc/go/outcome --\nfailed\n-- out/calc/go/stdout.txt --\n1\n",
            "outcome changed\n  sheet/x calc/go: passed -> failed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
        ),
        Case {
            text: [LEFT_OUT.to_owned(), LEFT_OUT.to_owned()],
            ..case(
                "a left-out product's map alone",
                HEAD.to_owned()
                    + &product_map("in/sheet/A1", "in/sheet/A1")
                    + &passed("1")
                    + PRODUCT,
                HEAD.to_owned()
                    + &product_map("in/sheet/A1", "in/sheet/A1:1-1")
                    + &passed("1")
                    + PRODUCT,
                "",
            )
        },
        Case {
            text: [LEFT_OUT.to_owned(), LEFT_OUT.to_owned()],
            ..case(
                "a left-out product's map and a file's",
                HEAD.to_owned()
                    + &product_map("in/sheet/A1", "in/sheet/A1")
                    + &passed("1")
                    + PRODUCT,
                HEAD.to_owned()
                    + &product_map("in/sheet/A1:1-1", "in/sheet/A1:1-1")
                    + &passed("1")
                    + PRODUCT,
                "ranges changed\n  sheet/x calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
            )
        },
        case(
            "an added and a removed file list no ranges",
            HEAD.to_owned()
                + &inputs("stderr.txt\n  in/sheet/A1\n")
                + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stderr.txt --\nw\n",
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
            "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt removed\n    stdout.txt added\n",
        ),
        Case {
            text: [no_inputs("passed"), String::new()],
            ..case(
                "an inputs file at b only",
                HEAD.to_owned() + &passed("1"),
                HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
                "ranges changed\n  sheet/x calc/go: passed\n",
            )
        },
        Case {
            text: [no_inputs("passed"), String::new()],
            ..case(
                "an empty inputs file added",
                HEAD.to_owned() + "-- out/calc/go/outcome --\npassed\n",
                HEAD.to_owned() + &inputs("") + "-- out/calc/go/outcome --\npassed\n",
                "ranges changed\n  sheet/x calc/go: passed\n",
            )
        },
        Case {
            text: [
                String::new(),
                format!(
                    "{X}inputs: the inputs file can't be read: it isn't as Format writes it: its files, or a file's ranges, are out of order, or two of a file's ranges are one. So the report shows no ranges for the hypercase's files."
                ),
            ],
            ..case(
                "an inputs file that doesn't parse",
                HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
                HEAD.to_owned()
                    + &inputs("stdout.txt\n  in/sheet/B1\n  in/sheet/A1\n")
                    + &passed("1"),
                "ranges changed\n  sheet/x calc/go: passed\n",
            )
        },
        Case {
            text: [
                String::new(),
                format!(
                    "{X}inputs: the inputs file maps values.txt, and the hypercase has no such file."
                ),
            ],
            ..case(
                "a file the map names and the hypercase lacks",
                HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
                HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\nvalues.txt\n") + &passed("1"),
                "ranges changed\n  sheet/x calc/go: passed\n",
            )
        },
        Case {
            text: [
                String::new(),
                format!(
                    "{X}inputs: the inputs file doesn't map stdout.txt, a file of the hypercase, so the report shows no ranges for it."
                ),
            ],
            ..case(
                "a file of the hypercase the map doesn't name",
                HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + &passed("1"),
                HEAD.to_owned() + &inputs("") + &passed("2"),
                "bytes changed\n  sheet/x calc/go: passed\n    stdout.txt changed\n",
            )
        },
        case(
            "a failure file, which the map doesn't name",
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1\n") + FAILED,
            HEAD.to_owned() + &inputs("stdout.txt\n  in/sheet/A1:1-1\n") + FAILED,
            "ranges changed\n  sheet/x calc/go: failed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
        ),
        Case {
            text: [didnt_run.clone(), didnt_run],
            ..case(
                "an inputs file beside a hypercase that didn't run",
                HEAD.to_owned()
                    + &inputs("stdout.txt\n  in/sheet/A1\n")
                    + "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n1\n",
                HEAD.to_owned()
                    + &inputs("stdout.txt\n  in/sheet/A1:1-1\n")
                    + "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n1\n",
                "ranges changed\n  sheet/x calc/go: skipped no formulas\n",
            )
        },
        Case {
            text: [no_hypercase.clone(), no_hypercase],
            ..case(
                "an inputs file with no outcome file is no hypercase's",
                HEAD.to_owned() + &inputs(""),
                HEAD.to_owned() + &inputs("stdout.txt\n"),
                "",
            )
        },
    ];
    cases(table.into_iter().map(|tt| {
        let name = tt.name.to_owned();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let c = revisions(
                &g,
                &[
                    ranges_module(&[("x", &tt.a)]),
                    ranges_module(&[("x", &tt.b)]),
                ],
            );
            let want = problems_text(&c, &tt.text) + tt.want;
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(got == want, "got:\n{got}\nwant:\n{want}");
            let page = ok(&g, "", &["report", &c[0], &c[1]]);
            lacks(
                "the changes",
                section(&page, r#"<section id="changes">"#, "</section>"),
                &[r#"<p class="note">"#],
            );
        });
        (name, f)
    }));
}

/// Go: TestRangesNoProbeSkipped. A hypercase whose outcome says skipped, in a
/// test that skips no hypercase (evaluate, whose suite records no probe), is one
/// the run runs, so the report reads its inputs file as a hypercase's that ran,
/// and shows its ranges, and records a problem where it has none, saying
/// why the run runs it.
#[test]
fn test_ranges_no_probe_skipped() {
    const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
    let skipped = |inputs: &str, stdout: &str| {
        let inputs = if inputs.is_empty() {
            String::new()
        } else {
            format!("-- out/evaluate/go/inputs --\nstdout.txt\n  {inputs}\n")
        };
        format!(
            "{HEAD}{inputs}-- out/evaluate/go/outcome --\nskipped no formulas\n-- out/evaluate/go/stdout.txt --\n{stdout}\n"
        )
    };
    const NONE: &str = "testdata/sheet/x.txtar, out/evaluate/: the hypercase is skipped, under a test that skips no input, so a run runs it, and it has no inputs file, which every hypercase a run runs has. So the report shows no ranges for its files.";
    let table = [
        (
            "its inputs file, read",
            skipped("in/sheet/A1", "1"),
            skipped("in/sheet/A1:1-1", "1"),
            "ranges changed\n  sheet/x evaluate/go: skipped no formulas\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
            [String::new(), String::new()],
        ),
        (
            "no inputs file",
            skipped("", "1"),
            skipped("", "2"),
            "bytes changed\n  sheet/x evaluate/go: skipped no formulas\n    stdout.txt changed\n",
            [NONE.to_owned(), NONE.to_owned()],
        ),
    ];
    cases(table.into_iter().map(|(name, a, b, want, text)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let c = revisions(
                &g,
                &[ranges_module(&[("x", &a)]), ranges_module(&[("x", &b)])],
            );
            let want = problems_text(&c, &text) + want;
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(got == want, "got:\n{got}\nwant:\n{want}");
        });
        (name.to_owned(), f)
    }));
}

/// Go: TestRangesPage. The page ranks a change to ranges alone under its
/// own heading, marks the hypercase so in the matrix, and lists under each file
/// what changed in its map, after the file's diff where its bytes changed
/// too.
#[test]
fn test_ranges_page() {
    const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
    let hc = |lines: &str, stdout: &str| {
        format!(
            "{HEAD}-- out/calc/go/inputs --\nstdout.txt\n{lines}-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n{stdout}\n"
        )
    };
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            ranges_module(&[
                ("r", &hc("  in/sheet/A1\n", "1")),
                ("s", &hc("  in/sheet/A1\n", "1")),
            ]),
            ranges_module(&[
                ("r", &hc("  in/sheet/A1:1-1\n", "1")),
                ("s", &hc("  all inputs\n", "2")),
            ]),
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let changes = section(&page, r#"<section id="changes">"#, "</section>");
    holds(
        "the changes",
        changes,
        &[r#"<h3 class="rank ranges-changed">ranges changed <span class="count">1</span></h3>"#],
    );
    holds(
        "r calc's change",
        change(&page, "sheet/r", "calc"),
        &[concat!(
            r#"<li class="ranges-changed"><code>stdout.txt</code> ranges changed"#,
            "\n",
            r#"<pre class="ranges"><span class="del">- in/sheet/A1</span><span class="add">&#43; in/sheet/A1:1-1</span></pre>"#,
            "\n",
            r#"<details class="inputs">"#
        )],
    );
    holds(
        "s calc's change",
        change(&page, "sheet/s", "calc"),
        &[concat!(
            r#"<pre class="diff"><span class="del">- 1</span><span class="add">&#43; 2</span></pre></details>"#,
            "\n",
            r#"<pre class="ranges"><span class="del">- in/sheet/A1</span><span class="add">&#43; all inputs</span></pre>"#,
            "\n",
            r#"<details class="inputs">"#
        )],
    );
    let (_, hypercases) = matrix_row(&page, "sheet", "sheet/r");
    holds(
        "r's calc",
        hypercases[0],
        &[
            r#"class="hypercase s-passed ranges-changed""#,
            r#"<span class="badge">ranges changed</span>"#,
        ],
    );
    lacks("the page", &page, &["<code>inputs</code>"]);
}

/// Go: TestRangesGenerated. Over every pair of generated states of a hypercase,
/// each an outcome, its one file's bytes and that file's reverse map, the
/// hypercase ranks outcome changed where its outcome differs, bytes changed
/// where only its file does, ranges changed where only its inputs file
/// does, and is no change otherwise; and its file lists the lines of its
/// map that only one revision's holds, A's marked - and B's +, whenever
/// both differ, which every rank shows. Each pair is reported both ways.
#[test]
fn test_ranges_generated() {
    #[derive(Clone)]
    struct State {
        outcome: &'static str,
        stdout: &'static str,
        // The map's lines, as the inputs file writes them.
        ranges: &'static [&'static str],
    }
    let calc = TestId::new("calc", LANG.go);
    let mut states = Vec::new();
    for o in ["passed", "failed"] {
        for out in ["1", "2"] {
            let maps: [&'static [&'static str]; 5] = [
                &[],
                &["in/sheet/A1"],
                &["in/sheet/A1:1-1"],
                &["in/sheet/A1:1-1", "in/sheet/B1"],
                &["all inputs"],
            ];
            for m in maps {
                states.push(State {
                    outcome: o,
                    stdout: out,
                    ranges: m,
                });
            }
        }
    }
    let archive = |s: &State| {
        let mut a = "An input.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n2\n-- out/calc/go/inputs --\nstdout.txt\n"
            .to_owned();
        for r in s.ranges {
            a += &format!("  {r}\n");
        }
        a + &format!(
            "-- out/calc/go/outcome --\n{}\n-- out/calc/go/stdout.txt --\n{}\n",
            s.outcome, s.stdout
        )
    };
    // The text of the changes from x to y, each a revision's states by
    // archive, in name order.
    let want = |names: &[String], x: &BTreeMap<String, State>, y: &BTreeMap<String, State>| {
        let mut ranks: [Vec<String>; 5] = Default::default();
        for n in names {
            let (sx, sy) = (&x[n], &y[n]);
            let differ = sx.ranges != sy.ranges;
            let mut lines = Vec::new();
            if differ {
                for r in sx.ranges {
                    if !sy.ranges.contains(r) {
                        lines.push(format!("      - {r}"));
                    }
                }
                for r in sy.ranges {
                    if !sx.ranges.contains(r) {
                        lines.push(format!("      + {r}"));
                    }
                }
            }
            let mut file = "    stdout.txt ranges changed";
            if sx.stdout != sy.stdout {
                file = "    stdout.txt changed";
            }
            if sx.stdout != sy.stdout || differ {
                lines.insert(0, file.to_owned());
            }
            let head = format!("  sheet/{n} {calc}: ");
            if sx.outcome != sy.outcome {
                ranks[0].push(format!("{head}{} -> {}", sx.outcome, sy.outcome));
                ranks[0].extend(lines);
            } else if sx.stdout != sy.stdout {
                ranks[3].push(format!("{head}{}", sy.outcome));
                ranks[3].extend(lines);
            } else if differ {
                ranks[4].push(format!("{head}{}", sy.outcome));
                ranks[4].extend(lines);
            }
        }
        let mut b = String::new();
        for (i, heading) in [
            "outcome changed",
            "appeared",
            "disappeared",
            "bytes changed",
            "ranges changed",
        ]
        .iter()
        .enumerate()
        {
            if !ranks[i].is_empty() {
                b += &format!("{heading}\n{}\n", ranks[i].join("\n"));
            }
        }
        b
    };
    let mut at: [BTreeMap<String, State>; 2] = Default::default();
    let mut arch: [Vec<(String, String)>; 2] = Default::default();
    let mut names = Vec::new();
    for (i, sa) in states.iter().enumerate() {
        for (j, sb) in states.iter().enumerate() {
            let n = format!("p{i:02}-{j:02}");
            names.push(n.clone());
            at[0].insert(n.clone(), sa.clone());
            at[1].insert(n.clone(), sb.clone());
            arch[0].push((n.clone(), archive(sa)));
            arch[1].push((n, archive(sb)));
        }
    }
    fn pairs(v: &[(String, String)]) -> Vec<(&str, &str)> {
        v.iter().map(|(n, d)| (n.as_str(), d.as_str())).collect()
    }
    let (a0, a1) = (pairs(&arch[0]), pairs(&arch[1]));
    let g = Repo::new();
    let c = revisions(&g, &[ranges_module(&a0), ranges_module(&a1)]);
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let w = want(&names, &at[0], &at[1]);
    assert!(got == w, "from a to b, the report is:\n{got}\nwant:\n{w}");
    let got = ok(&g, "", &["report", "--format", "text", &c[1], &c[0]]);
    let w = want(&names, &at[1], &at[0]);
    assert!(got == w, "from b to a, the report is:\n{got}\nwant:\n{w}");
}
