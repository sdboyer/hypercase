// Ported from github.com/sdboyer/hypercase/cmd/hypercase/inputs_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::archive::{OUTCOME_FILE, TestId, split_input};
use hypercase::internal::gittest::Repo;
use hypercase::internal::revmap::{self, File, Range};
use hypercase::toolchain::{LANG, MANIFEST};

use crate::main_test::{WORKSPACE_MANIFEST, ok, reg_in, reg_path, revisions, with_tests};
use crate::page_test::{change, holds, lacks, perturbation};
use crate::ranks_test::product_registry;
use crate::strip_test::go_test;

/// The sections of a case of the Go test named `test`, under the input
/// prefix given: its inputs file, with the maps given, its outcome, and its
/// files. Go: caseOf.
pub(crate) fn case_of(
    prefix: &str,
    test: &str,
    outcome: &str,
    files: &[(&str, &str)],
    maps: &[File],
) -> String {
    let (input, _) = split_input(prefix);
    let id = TestId::new(test, LANG.go);
    let mut s = format!(
        "-- {} --\n{}-- {} --\n{outcome}\n",
        input.out(&id, revmap::NAME),
        String::from_utf8(revmap::format(maps)).expect("UTF-8 paths"),
        input.out(&id, OUTCOME_FILE)
    );
    for (name, data) in files {
        s += &format!("-- {} --\n{data}", input.out(&id, name));
    }
    s
}

/// The range of a section's lines from start to end, or the whole section
/// where both are 0. Go: lines.
pub(crate) fn lines(section: &str, start: usize, end: usize) -> Range {
    Range {
        section: section.as_bytes().to_vec(),
        start,
        end,
    }
}

/// A file's map, by its path and ranges.
pub(crate) fn file_map(path: &str, ranges: Vec<Range>) -> File {
    File {
        path: path.as_bytes().to_vec(),
        ranges,
        ..File::default()
    }
}

/// Go: TestInputLines. Beside each changed file, folded under "input
/// lines", the page shows the lines its ranges point at, each numbered as
/// its revision's section numbers it, with a line that stands for those
/// left out between two lines apart: over B's map for a file at B, and over
/// A's for a file only at A. Where the file's map changed, it shows both
/// revisions' ranges, one excerpt marking whose ranges hold each line where
/// the section and its note are the same at both, and each revision's over
/// its own lines where they aren't. A section whose bytes changed shows its
/// line diff, folded, after its last excerpt. A map of all inputs, or of no
/// ranges, is shown as such. Ranges are shown into a hand variant's
/// overlay, a perturbation's variant's own inputs, a file converter's
/// product and a variant's product.
///
/// Lines that may not be the ones the case read carry a note: past a file
/// converter whose case a gap marks while it has committed files, in
/// the base, a variant or a perturbation's variant, and in the own inputs
/// of a perturbation's variant no registry lists, which no package owns,
/// and which is a problem at each revision. A gap that marks a converter's
/// case the revision doesn't have gives no note. A range into a section the
/// archive doesn't contain, or past its last line, is a problem at its
/// revision, and the page shows no lines of it. The text list shows no
/// lines.
#[test]
fn test_input_lines() {
    let mut reg = product_registry();
    reg.types[0].perturbations = vec![perturbation("t", "Owned.", &[], &[])];
    reg.types[1].perturbations = vec![perturbation("t", "Owned.", &[], &[])];
    const W4: &str = "-- in/sheet/A1 --\nw\nx\ny\nz\n";
    let out = |data: &'static str| [("stdout.txt", data)];
    let std = |rs: Vec<Range>| file_map("stdout.txt", rs);
    let a1 = |start, end| lines("in/sheet/A1", start, end);
    // An archive at each revision, with V replaced by 1 at A and 2 at B.
    let both = |s: String| [s.replace('V', "1"), s.replace('V', "2")];
    let all = |path: &str| File {
        path: path.as_bytes().to_vec(),
        all: true,
        ..File::default()
    };
    let sheet: Vec<(&str, [String; 2])> = vec![
        (
            "later",
            both(format!(
                "An input.\n{W4}{}",
                case_of(
                    "",
                    "calc",
                    "passed",
                    &out("V\n"),
                    &[std(vec![a1(1, 1), a1(3, 3)])]
                )
            )),
        ),
        (
            "gone",
            [
                format!(
                    "An input.\n{W4}{}",
                    case_of(
                        "",
                        "calc",
                        "passed",
                        &[("stderr.txt", "w\n"), ("stdout.txt", "1\n")],
                        &[file_map("stderr.txt", vec![a1(2, 2)]), std(vec![])]
                    )
                ),
                format!(
                    "An input.\n{W4}{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![])])
                ),
            ],
        ),
        (
            "edited",
            [
                format!(
                    "An input.\n-- in/sheet/A1 --\n1\n2\n{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(0, 0)])])
                ),
                format!(
                    "An input.\n-- in/sheet/A1 --\n1\n3\n{}",
                    case_of("", "calc", "passed", &out("2\n"), &[std(vec![a1(0, 0)])])
                ),
            ],
        ),
        (
            "marked",
            [
                format!(
                    "An input.\n{W4}{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(1, 2)])])
                ),
                format!(
                    "An input.\n{W4}{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(2, 3)])])
                ),
            ],
        ),
        (
            "shifted",
            [
                format!(
                    "An input.\n-- in/sheet/A1 --\nw\nx\n{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(2, 2)])])
                ),
                format!(
                    "An input.\n-- in/sheet/A1 --\nv\nw\nx\n{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(3, 3)])])
                ),
            ],
        ),
        (
            "all",
            both(format!(
                "An input.\n{W4}{}",
                case_of("", "calc", "passed", &out("V\n"), &[all("stdout.txt")])
            )),
        ),
        (
            "allerr",
            both(format!(
                "An input.\n{W4}{}",
                case_of(
                    "",
                    "calc",
                    "failed\ncodes S201",
                    &[("error.txt", "V\n")],
                    &[all("error.txt")]
                )
            )),
        ),
        (
            "none",
            both(format!(
                "An input.\n{W4}{}",
                case_of("", "calc", "passed", &out("V\n"), &[std(vec![])])
            )),
        ),
        (
            "overlay",
            both(format!(
                "An input.\n-- in/sheet/A1 --\n1\n{}-- variant/v/about --\nA variant.\n-- variant/v/in/sheet/A1 --\n2\n{}",
                case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(0, 0)])]),
                case_of(
                    "variant/v/",
                    "calc",
                    "passed",
                    &out("V\n"),
                    &[std(vec![lines("variant/v/in/sheet/A1", 0, 0)])]
                )
            )),
        ),
        (
            "owned",
            both(format!(
                "An input.\n-- in/sheet/A1 --\n1\n{}-- perturbation/t/go/in/sheet/A1 --\n=A1\n{}",
                case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(0, 0)])]),
                case_of(
                    "perturbation/t/go/",
                    "calc",
                    "passed",
                    &out("V\n"),
                    &[std(vec![lines("perturbation/t/in/sheet/A1", 0, 0)])]
                )
            )),
        ),
        (
            "unowned",
            both(format!(
                "An input.\n-- in/sheet/A1 --\n1\n{}-- perturbation/u/go/in/sheet/A1 --\n=A1\n{}",
                case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(0, 0)])]),
                case_of(
                    "perturbation/u/go/",
                    "calc",
                    "passed",
                    &out("V\n"),
                    &[std(vec![lines("perturbation/u/in/sheet/A1", 0, 0)])]
                )
            )),
        ),
        (
            "bad",
            [
                format!(
                    "An input.\n{W4}{}",
                    case_of("", "calc", "passed", &out("1\n"), &[std(vec![a1(1, 1)])])
                ),
                format!(
                    "An input.\n{W4}{}",
                    case_of(
                        "",
                        "calc",
                        "passed",
                        &out("2\n"),
                        &[std(vec![a1(1, 1), a1(3, 9), lines("in/sheet/Z9", 0, 0)])]
                    )
                ),
            ],
        ),
    ];
    // A CSV's case past its import reads the product import makes, which
    // its inputs file names without the language.
    let csv = |prefix: &str, gap: &str| {
        let (input, _) = split_input(prefix);
        let via = format!("{prefix}via/import/go/sheet/A1");
        format!(
            "-- {prefix}in/csv/data --\na\n{gap}{}-- {via} --\n4\n{}",
            case_of(
                prefix,
                "import",
                "passed",
                &[],
                &[file_map("via/import/sheet/A1", vec![])]
            ),
            case_of(
                prefix,
                "calc",
                "passed",
                &out("V\n"),
                &[std(vec![lines(
                    &revmap::product(&input, "import", "sheet/A1"),
                    0,
                    0
                )])]
            )
        )
    };
    const VARIANT: &str = "-- variant/v/about --\nA variant.\n";
    let csvs: Vec<(&str, [String; 2])> = vec![
        ("via", both(format!("A CSV.\n{}", csv("", "")))),
        (
            "gapped",
            both(format!(
                "A CSV.\n{}",
                csv("", "-- gaps --\nimport/go Waits on sheets#4.\n")
            )),
        ),
        (
            "vgapped",
            both(format!(
                "A CSV.\n{}{VARIANT}{}",
                csv("", ""),
                csv(
                    "variant/v/",
                    "-- variant/v/gaps --\nimport/go Waits on sheets#4.\n"
                )
            )),
        ),
        (
            "vproduct",
            both(format!(
                "A CSV.\n{}{VARIANT}{}",
                csv("", ""),
                csv("variant/v/", "")
            )),
        ),
        // A gap of the base marks import in perturbation t's variant.
        (
            "tgapped",
            both(format!(
                "A CSV.\n{}{}",
                csv(
                    "",
                    "-- gaps --\nperturbation/t/go import/go Waits on sheets#4.\n"
                ),
                csv("perturbation/t/go/", "")
            )),
        ),
        // A gap marks import's case, and the archive has its product
        // but no outcome, so no such case.
        (
            "unborn",
            both(format!(
                "A CSV.\n-- in/csv/data --\na\n-- gaps --\nimport/go Waits on sheets#4.\n-- via/import/go/sheet/A1 --\n4\n{}",
                case_of(
                    "",
                    "calc",
                    "passed",
                    &out("V\n"),
                    &[std(vec![lines("via/import/sheet/A1", 0, 0)])]
                )
            )),
        ),
        // A gap marks import at B alone, and calc's map changes.
        (
            "newgap",
            [
                both(format!("A CSV.\n{}", csv("", "")))[0].clone(),
                both(format!(
                    "A CSV.\n{}",
                    csv("", "-- gaps --\nimport/go Waits on sheets#4.\n")
                ))[1]
                    .replacen("  via/import/sheet/A1\n", "  via/import/sheet/A1:1-1\n", 1),
            ],
        ),
    ];
    let mut revs: [BTreeMap<String, String>; 2] = Default::default();
    for (i, rev) in revs.iter_mut().enumerate() {
        rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
        with_tests(rev, ".");
        rev.insert(reg_path("."), reg_in(".", &reg));
        for (name, a) in &sheet {
            rev.insert(format!("testdata/sheet/{name}.txtar"), a[i].clone());
        }
        for (name, a) in &csvs {
            rev.insert(format!("testdata/csv/{name}.txtar"), a[i].clone());
        }
    }
    let g = Repo::new();
    let c = revisions(&g, &revs);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let at = |i: usize| format!(r#"<span class="rev">{}</span>"#, c[i]);
    let excerpt = |section: &str, revs: &[usize]| {
        let mut s = format!(
            r#"<div class="excerpt"><code>{section}</code> at {}"#,
            at(revs[0])
        );
        for &i in &revs[1..] {
            s += &format!(" and {}", at(i));
        }
        s + "\n" + r#"<pre class="lines">"#
    };
    const FOLD: &str = r#"<details class="inputs"><summary>input lines</summary>"#;

    let later = change(&page, "sheet/later", "calc");
    holds(
        "later calc's change",
        later,
        &[&format!(
            "{FOLD}\n{}{}\n</details></li>",
            excerpt("in/sheet/A1", &[1]),
            r#"<span class="ctx">   1  w</span><span class="skip">  ...</span><span class="ctx">   3  y</span></pre></div>"#
        )],
    );
    lacks("later calc's change", later, &[&at(0)]);

    holds(
        "gone calc's change",
        change(&page, "sheet/gone", "calc"),
        &[
            r#"<li class="removed">"#,
            &format!(
                "{}{}",
                excerpt("in/sheet/A1", &[0]),
                r#"<span class="ctx">   2  x</span></pre></div>"#
            ),
        ],
    );

    let edited = change(&page, "sheet/edited", "calc");
    holds(
        "edited calc's change",
        edited,
        &[&format!(
            "{}{}\n{}\n{}",
            excerpt("in/sheet/A1", &[1]),
            r#"<span class="ctx">   1  1</span><span class="ctx">   2  3</span></pre>"#,
            r#"<details><summary><code>in/sheet/A1</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-1</span></span></summary>"#,
            r#"<pre class="diff"><span class="ctx">  1</span><span class="del">- 2</span><span class="add">&#43; 3</span></pre></details></div>"#
        )],
    );
    lacks(
        "edited calc's change",
        edited,
        &[&excerpt("in/sheet/A1", &[0])],
    );

    holds(
        "marked calc's change",
        change(&page, "sheet/marked", "calc"),
        &[
            r#"<li class="ranges-changed">"#,
            &format!(
                "{}{}",
                excerpt("in/sheet/A1", &[0, 1]),
                r#"<span class="del">-    1  w</span><span class="ctx">     2  x</span><span class="add">&#43;    3  y</span></pre></div>"#
            ),
        ],
    );
    let shifted = change(&page, "sheet/shifted", "calc");
    holds(
        "shifted calc's change",
        shifted,
        &[&format!(
            "{}{}\n{}{}\n{}",
            excerpt("in/sheet/A1", &[0]),
            r#"<span class="ctx">   2  x</span></pre></div>"#,
            excerpt("in/sheet/A1", &[1]),
            r#"<span class="ctx">   3  x</span></pre>"#,
            r#"<details><summary><code>in/sheet/A1</code> changed <span class="stat"><span class="add">+1</span> <span class="del">-0</span></span></summary>"#
        )],
    );

    holds(
        "all calc's change",
        change(&page, "sheet/all", "calc"),
        &[&format!(
            "{FOLD}\n<p class=\"map\">At {}: all inputs.</p>\n</details>",
            at(1)
        )],
    );
    holds(
        "allerr calc's change",
        change(&page, "sheet/allerr", "calc"),
        &[
            "<code>error.txt</code> changed",
            &format!("<p class=\"map\">At {}: all inputs.</p>", at(1)),
        ],
    );
    holds(
        "none calc's change",
        change(&page, "sheet/none", "calc"),
        &[&format!(
            "{FOLD}\n<p class=\"map\">At {}: no ranges.</p>\n</details>",
            at(1)
        )],
    );

    holds(
        "overlay calc's change",
        change(&page, "sheet/overlay/variant/v", "calc"),
        &[&format!(
            "{}{}",
            excerpt("variant/v/in/sheet/A1", &[1]),
            r#"<span class="ctx">   1  2</span></pre></div>"#
        )],
    );
    let owned = change(&page, "sheet/owned/perturbation/t/go", "calc");
    holds(
        "owned calc's change",
        owned,
        &[&format!(
            "{}{}",
            excerpt("perturbation/t/go/in/sheet/A1", &[1]),
            r#"<span class="ctx">   1  =A1</span></pre></div>"#
        )],
    );
    lacks("owned calc's change", owned, &[r#"<p class="note">"#]);
    holds(
        "unowned calc's change",
        change(&page, "sheet/unowned/perturbation/u/go", "calc"),
        &[&format!(
            "{}{}\n{}",
            excerpt("perturbation/u/go/in/sheet/A1", &[1]),
            r#"<span class="ctx">   1  =A1</span></pre>"#,
            format!(
                r#"<p class="note">No {} registry owns the perturbation u, so no update writes its variant&#39;s own inputs, and these may not be the lines the case read.</p></div>"#,
                LANG.go
            )
        )],
    );

    let gap_note = |converter: &str| {
        format!(
            r#"<p class="note">The case of {converter} that makes these lines has committed files, and a gap marks it, so they stay as committed while the cases past it run on what {converter} makes now, and they may not be the lines this case read.</p></div>"#
        )
    };
    let one4 = r#"<span class="ctx">   1  4</span></pre>"#;
    let via = change(&page, "csv/via", "calc");
    holds(
        "via calc's change",
        via,
        &[&format!(
            "{}{one4}</div>",
            excerpt("via/import/go/sheet/A1", &[1])
        )],
    );
    lacks("via calc's change", via, &[r#"<p class="note">"#]);
    holds(
        "gapped calc's change",
        change(&page, "csv/gapped", "calc"),
        &[&format!(
            "{}{one4}\n{}",
            excerpt("via/import/go/sheet/A1", &[1]),
            gap_note(&go_test("import"))
        )],
    );
    let vproduct = change(&page, "csv/vproduct/variant/v", "calc");
    holds(
        "vproduct's variant's calc's change",
        vproduct,
        &[&format!(
            "{}{one4}</div>",
            excerpt("variant/v/via/import/go/sheet/A1", &[1])
        )],
    );
    lacks(
        "vproduct's variant's calc's change",
        vproduct,
        &[r#"<p class="note">"#],
    );
    holds(
        "vgapped's variant's calc's change",
        change(&page, "csv/vgapped/variant/v", "calc"),
        &[&format!(
            "{}{one4}\n{}",
            excerpt("variant/v/via/import/go/sheet/A1", &[1]),
            gap_note(&go_test("import"))
        )],
    );
    lacks(
        "vgapped calc's change",
        change(&page, "csv/vgapped", "calc"),
        &[r#"<p class="note">"#],
    );
    holds(
        "tgapped's perturbation's calc's change",
        change(&page, "csv/tgapped/perturbation/t/go", "calc"),
        &[&format!(
            "{}{one4}\n{}",
            excerpt("perturbation/t/go/via/import/go/sheet/A1", &[1]),
            gap_note(&go_test("import"))
        )],
    );
    lacks(
        "tgapped calc's change",
        change(&page, "csv/tgapped", "calc"),
        &[r#"<p class="note">"#],
    );
    let unborn = change(&page, "csv/unborn", "calc");
    holds(
        "unborn calc's change",
        unborn,
        &[&format!(
            "{}{one4}</div>",
            excerpt("via/import/go/sheet/A1", &[1])
        )],
    );
    lacks("unborn calc's change", unborn, &[r#"<p class="note">"#]);
    holds(
        "newgap calc's change",
        change(&page, "csv/newgap", "calc"),
        &[&format!(
            "{}{one4}</div>\n{}{one4}\n{}",
            excerpt("via/import/go/sheet/A1", &[0]),
            excerpt("via/import/go/sheet/A1", &[1]),
            gap_note(&go_test("import"))
        )],
    );

    let bad = change(&page, "sheet/bad", "calc");
    holds(
        "bad calc's change",
        bad,
        &[&format!(
            "{}{}",
            excerpt("in/sheet/A1", &[0, 1]),
            r#"<span class="ctx">     1  w</span></pre></div>"#
        )],
    );
    lacks(
        "bad calc's change",
        bad,
        &["<code>in/sheet/Z9</code>", "  3  y"],
    );
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    const X: &str =
        "testdata/sheet/bad.txtar, out/calc/go/inputs: the inputs file maps stdout.txt to ";
    const UNBORN_CASE: &str = "    testdata/csv/unborn.txtar, via/import/go/: the case has its product and no outcome file. A case exists where its outcome file does, so the report shows no case here.\n";
    let unlisted = format!(
        "    testdata/sheet/unowned.txtar, perturbation/u/go/: no corpus type of testdata/sheet/ in a {} registry lists the perturbation u, so the report can't say what its variant states.\n",
        LANG.go
    );
    let want = format!(
        "problems\n  at {}\n{UNBORN_CASE}    {X}in/sheet/A1:3-9, and in/sheet/A1 has 4 lines, so the report shows no lines of the range.\n    {X}in/sheet/Z9, and the archive holds no section in/sheet/Z9, so the report shows no lines of the range.\n{unlisted}  at {}\n{UNBORN_CASE}{unlisted}",
        c[1], c[0]
    );
    assert!(
        text.starts_with(&format!("{want}bytes changed\n")),
        "the text list is\n{text}\nwant it to start with\n{want}"
    );
    lacks("the text list", &text, &["   1  w", "input lines"]);
}

/// Go: TestInputsOutputUnderVia. An output of a test that is no file
/// converter, at a path under via/ and its test's name, as a file of a
/// product is, is the case's output, and its inputs file maps it by that
/// path: the report finds no problem in the map, and shows the output's
/// ranges. No test registers such an output, but an archive may commit one
/// from before hypercase refused it.
#[test]
fn test_inputs_output_under_via() {
    let arc = |v: &str| {
        format!(
            "A sheet.\n-- in/sheet/A1 --\nw\nx\n{}",
            case_of(
                "",
                "calc",
                "passed",
                &[("via/calc/x", &format!("{v}\n"))],
                &[file_map("via/calc/x", vec![lines("in/sheet/A1", 1, 1)])]
            )
        )
    };
    let revs: Vec<BTreeMap<String, String>> = ["1", "2"]
        .iter()
        .map(|v| {
            let mut rev = BTreeMap::new();
            rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
            with_tests(&mut rev, ".");
            rev.insert(reg_path("."), reg_in(".", &product_registry()));
            rev.insert("testdata/sheet/x.txtar".to_owned(), arc(v));
            rev
        })
        .collect();
    let g = Repo::new();
    let c = revisions(&g, &revs);
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = "bytes changed\n  sheet/x calc/go: passed\n    via/calc/x changed\n";
    assert_eq!(text, want, "the text list");
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    holds(
        "x calc's change",
        change(&page, "sheet/x", "calc"),
        &[
            "<code>via/calc/x</code> changed",
            &format!(
                "<div class=\"excerpt\"><code>in/sheet/A1</code> at <span class=\"rev\">{}</span>\n<pre class=\"lines\"><span class=\"ctx\">   1  w</span></pre></div>",
                c[1]
            ),
        ],
    );
}

/// Go: TestInputsNamedTwoWays. A product with a top-level directory named
/// as a language, go/, has files whose names an inputs file writes as
/// names of other files of the product were written before registry format
/// 22: via/import/go/sheet/A1 names go/sheet/A1 now, and named sheet/A1
/// then. The report reads such a name only as it is written now, as a file
/// of the case and as a range's section alike, and finds no problem in it.
#[test]
fn test_inputs_named_two_ways() {
    let mut reg = product_registry();
    reg.converters[0]
        .product_files
        .push(hypercase::internal::registry::Output {
            pattern: "go/sheet/*".to_owned(),
            description: "One file per cell, under go/.".to_owned(),
            inputs: hypercase::internal::registry::INPUTS_FUNC.to_owned(),
        });
    let out = [("stdout.txt", "4\n")];
    let arc = |product: Range, calc: Range| {
        format!(
            "A CSV.\n-- in/csv/data --\na\n{}-- via/import/go/go/sheet/A1 --\n5\n-- via/import/go/sheet/A1 --\n4\n{}",
            case_of(
                "",
                "import",
                "passed",
                &[],
                &[
                    file_map("via/import/go/sheet/A1", vec![product]),
                    file_map("via/import/sheet/A1", vec![lines("in/csv/data", 1, 1)]),
                ]
            ),
            case_of(
                "",
                "calc",
                "passed",
                &out,
                &[file_map("stdout.txt", vec![calc])]
            )
        )
    };
    let revs: Vec<BTreeMap<String, String>> = [
        arc(
            lines("in/csv/data", 1, 1),
            lines("via/import/go/sheet/A1", 0, 0),
        ),
        arc(
            lines("in/csv/data", 0, 0),
            lines("via/import/go/sheet/A1", 1, 1),
        ),
    ]
    .into_iter()
    .map(|a| {
        let mut rev = BTreeMap::new();
        rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
        with_tests(&mut rev, ".");
        rev.insert(reg_path("."), reg_in(".", &reg));
        rev.insert("testdata/csv/x.txtar".to_owned(), a);
        rev
    })
    .collect();
    let g = Repo::new();
    let c = revisions(&g, &revs);
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = "ranges changed\n  \
                csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/go/go/sheet/A1\n      + via/import/go/go/sheet/A1:1-1\n  \
                csv/x import/go: passed\n    via/import/go/go/sheet/A1 ranges changed\n      - in/csv/data:1-1\n      + in/csv/data\n";
    assert_eq!(text, want, "the text list");
}

/// Go: TestInputsNamedTwoWaysPastEnd. A range into a product with a
/// top-level directory named as a language, go/, whose section is written
/// as the name of another of the product's files was written before
/// registry format 22, and which runs past the end of the section it names
/// now, is a range past a section's end, as any other is: its problem says
/// so, and not that the inputs file names the section as it did before.
#[test]
fn test_inputs_named_two_ways_past_end() {
    let mut reg = product_registry();
    reg.converters[0]
        .product_files
        .push(hypercase::internal::registry::Output {
            pattern: "go/sheet/*".to_owned(),
            description: "One file per cell, under go/.".to_owned(),
            inputs: hypercase::internal::registry::INPUTS_FUNC.to_owned(),
        });
    let out = [("stdout.txt", "4\n")];
    let arc = format!(
        "A CSV.\n-- in/csv/data --\na\n{}-- via/import/go/go/sheet/A1 --\n5\n-- via/import/go/sheet/A1 --\n4\n4\n{}",
        case_of(
            "",
            "import",
            "passed",
            &[],
            &[
                file_map("via/import/go/sheet/A1", vec![lines("in/csv/data", 1, 1)]),
                file_map("via/import/sheet/A1", vec![lines("in/csv/data", 1, 1)]),
            ]
        ),
        case_of(
            "",
            "calc",
            "passed",
            &out,
            &[file_map(
                "stdout.txt",
                vec![lines("via/import/go/sheet/A1", 2, 2)]
            )]
        )
    );
    let revs: Vec<BTreeMap<String, String>> = (0..2)
        .map(|i| {
            let mut rev = BTreeMap::new();
            rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
            with_tests(&mut rev, ".");
            rev.insert("tests/x.rs".to_owned(), format!("// Revision {i}.\n"));
            rev.insert(reg_path("."), reg_in(".", &reg));
            rev.insert("testdata/csv/x.txtar".to_owned(), arc.clone());
            rev
        })
        .collect();
    let g = Repo::new();
    let c = revisions(&g, &revs);
    const PROBLEM: &str = "    testdata/csv/x.txtar, out/calc/go/inputs: the inputs file maps stdout.txt to via/import/go/go/sheet/A1:2-2, and via/import/go/go/sheet/A1 has 1 line, so the report shows no lines of the range.\n";
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = format!("problems\n  at {}\n{PROBLEM}  at {}\n{PROBLEM}", c[1], c[0]);
    assert_eq!(text, want, "the text list");
}

/// Go: TestInputsNamedWithLanguage. A case a gap marks keeps its inputs
/// file, as no update rewrites it, and one written before registry format
/// 22 names sections with a language in the name: a file of the case's own
/// product, a range into a product, in the base and in a perturbation's
/// variant, and a range into a perturbation's variant's own inputs. Each
/// such name is a problem at its revision, which says so, and how to name
/// it, and the case's file it names is no second problem.
#[test]
fn test_inputs_named_with_language() {
    let mut reg = product_registry();
    reg.types[0].perturbations = vec![perturbation("t", "Owned.", &[], &[])];
    reg.types[1].perturbations = vec![perturbation("t", "Owned.", &[], &[])];
    let out = [("stdout.txt", "4\n")];
    let std = |section: &str| file_map("stdout.txt", vec![lines(section, 0, 0)]);
    let arc = format!(
        "A CSV.\n-- in/csv/data --\na\n-- gaps --\nimport/go Waits on sheets#4.\ncalc/go Waits on sheets#5.\nperturbation/t/go import/go Waits on sheets#4.\nperturbation/t/go calc/go Waits on sheets#5.\n{}-- via/import/go/sheet/A1 --\n4\n{}-- perturbation/t/go/in/csv/data --\nb\n{}-- perturbation/t/go/via/import/go/sheet/A1 --\n4\n{}",
        case_of(
            "",
            "import",
            "passed",
            &[],
            &[file_map("via/import/go/sheet/A1", vec![])]
        ),
        case_of("", "calc", "passed", &out, &[std("via/import/go/sheet/A1")]),
        case_of(
            "perturbation/t/go/",
            "import",
            "passed",
            &[],
            &[file_map(
                "via/import/sheet/A1",
                vec![lines("perturbation/t/go/in/csv/data", 1, 1)]
            )]
        ),
        case_of(
            "perturbation/t/go/",
            "calc",
            "passed",
            &out,
            &[std("perturbation/t/go/via/import/go/sheet/A1")]
        )
    );
    let revs: Vec<BTreeMap<String, String>> = (0..2)
        .map(|i| {
            let mut rev = BTreeMap::new();
            rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
            with_tests(&mut rev, ".");
            rev.insert("tests/x.rs".to_owned(), format!("// Revision {i}.\n"));
            rev.insert(reg_path("."), reg_in(".", &reg));
            rev.insert("testdata/csv/x.txtar".to_owned(), arc.clone());
            rev
        })
        .collect();
    let g = Repo::new();
    let c = revisions(&g, &revs);
    const FIX: &str = " An update doesn't rewrite the inputs file of a case a gap marks: in the inputs file, name the ";
    const X: &str = "    testdata/csv/x.txtar, ";
    let problems = format!(
        "{X}out/import/go/inputs: the inputs file maps via/import/go/sheet/A1, which names the case's file as inputs files did before registry format 22, with a language in the name, so the report shows no ranges for it.{FIX}file via/import/sheet/A1.\n\
         {X}out/calc/go/inputs: the inputs file maps stdout.txt to via/import/go/sheet/A1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range.{FIX}section via/import/sheet/A1.\n\
         {X}perturbation/t/go/out/import/go/inputs: the inputs file maps via/import/go/sheet/A1 to perturbation/t/go/in/csv/data:1-1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range.{FIX}section perturbation/t/in/csv/data.\n\
         {X}perturbation/t/go/out/calc/go/inputs: the inputs file maps stdout.txt to perturbation/t/go/via/import/go/sheet/A1, which names its section as inputs files did before registry format 22, with a language in the name, so the report shows no lines of the range.{FIX}section perturbation/t/via/import/sheet/A1.\n"
    );
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = format!(
        "problems\n  at {}\n{problems}  at {}\n{problems}",
        c[1], c[0]
    );
    assert_eq!(text, want, "the text list");
}
