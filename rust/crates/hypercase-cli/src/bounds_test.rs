// Ported from github.com/sdboyer/hypercase/cmd/hypercase/bounds_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::report::{MAX_FILE_LINES, MAX_RANGE_LINES};
use hypercase::internal::revmap::Range;
use hypercase::toolchain::MANIFEST;
use regex::Regex;

use crate::inputs_test::{case_of, file_map, lines};
use crate::main_test::{WORKSPACE_MANIFEST, module_registry, ok, reg_at, revisions, with_tests};
use crate::page_test::{change, holds, lacks};

/// Go: TestInputBounds. The page's input lines stay within their caps, over
/// a generated corpus whose changed outputs each map long sections that
/// changed. Each archive's one case has one or two outputs, each mapping
/// the first l lines of each of k sections, where l is about
/// MAX_RANGE_LINES or three times it, and k such ranges hold fewer lines
/// than MAX_FILE_LINES, as many, or more.
///
/// Each range shows its first MAX_RANGE_LINES lines, then a line saying how
/// many more it leaves out. Each file shows its first MAX_FILE_LINES lines,
/// then a note of how many more its ranges hold, of how many sections, and
/// how many of those sections' diffs it leaves out. A section's diff is
/// shown once per change, under its first file, and the other files say
/// where. Two runs give the same bytes.
///
/// Beside the generated cases, three by hand. A section's diff that another
/// file of the change shows is none of the diffs a file's note counts,
/// whichever file comes first. And where a file's cap falls just after the
/// line that says what a range leaves out, the file's note counts those
/// lines in place of that line.
#[test]
fn test_input_bounds() {
    let (m, f) = (MAX_RANGE_LINES, MAX_FILE_LINES);
    let n = 3 * m; // each section's lines
    #[derive(Clone, Copy)]
    struct Case {
        k: usize,
        l: usize,
        outs: usize,
    }
    let mut cases = Vec::new();
    for k in [1, f / m, f / m + 1, 2 * f / m] {
        for l in [m - 1, m, m + 1, n] {
            for outs in [1, 2] {
                cases.push(Case { k, l, outs });
            }
        }
    }
    let name = |c: Case| format!("k{}-l{}-o{}", c.k, c.l, c.outs);
    let outputs = ["one.txt", "two.txt"];
    let mut revs: [BTreeMap<String, String>; 2] = Default::default();
    for (i, rev) in revs.iter_mut().enumerate() {
        rev.insert(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned());
        with_tests(rev, ".");
        rev.insert(
            "testdata/hypercase.json".to_owned(),
            reg_at(".", &module_registry()),
        );
        let v = format!("{i}\n");
        for &c in &cases {
            let mut s = "An input.\n".to_owned();
            let mut ranges = Vec::new();
            for sec in 1..=c.k {
                s += &format!("-- in/sheet/S{sec} --\n");
                for line in 1..=n {
                    s += &format!("S{sec} line {line}");
                    if i == 1 && line == n {
                        s += " at b";
                    }
                    s += "\n";
                }
                ranges.push(lines(&format!("in/sheet/S{sec}"), 1, c.l));
            }
            let mut files = Vec::new();
            let mut maps = Vec::new();
            for o in &outputs[..c.outs] {
                files.push((*o, v.as_str()));
                maps.push(file_map(o, ranges.clone()));
            }
            rev.insert(
                format!("testdata/sheet/{}.txtar", name(c)),
                s + &case_of("", "calc", "passed", &files, &maps),
            );
        }
        // Sections A to E of m lines each, of which E changed, and a file
        // mapping all their lines beside one mapping E's first.
        let mut five = "An input.\n".to_owned();
        let mut all: Vec<Range> = Vec::new();
        for sec in ["A", "B", "C", "D", "E"] {
            five += &format!("-- in/sheet/{sec} --\n");
            for line in 1..=m {
                five += &format!("{sec} line {line}");
                if i == 1 && sec == "E" && line == m {
                    five += " at b";
                }
                five += "\n";
            }
            all.push(lines(&format!("in/sheet/{sec}"), 1, m));
        }
        let e = vec![lines("in/sheet/E", 1, 1)];
        let both = [("one.txt", v.as_str()), ("two.txt", v.as_str())];
        rev.insert(
            "testdata/sheet/shared-first.txtar".to_owned(),
            five.clone()
                + &case_of(
                    "",
                    "calc",
                    "passed",
                    &both,
                    &[
                        file_map("one.txt", e.clone()),
                        file_map("two.txt", all.clone()),
                    ],
                ),
        );
        rev.insert(
            "testdata/sheet/shared-last.txtar".to_owned(),
            five + &case_of(
                "",
                "calc",
                "passed",
                &both,
                &[file_map("one.txt", all), file_map("two.txt", e)],
            ),
        );
        // One section, whose ranges' first f lines end where the last of
        // them leaves out lines past its first m.
        let mut s = "An input.\n-- in/sheet/S --\n".to_owned();
        for line in 1..=5 * m + 10 {
            s += &format!("S line {line}\n");
        }
        let ranges = vec![
            lines("in/sheet/S", 1, m),
            lines("in/sheet/S", m + 6, 2 * m + 5),
            lines("in/sheet/S", 2 * m + 11, 3 * m + 10),
            lines("in/sheet/S", 3 * m + 16, 4 * m + 20),
            lines("in/sheet/S", 4 * m + 25, 4 * m + 26),
        ];
        rev.insert(
            "testdata/sheet/cut-at-cap.txtar".to_owned(),
            s + &case_of(
                "",
                "calc",
                "passed",
                &[("one.txt", v.as_str())],
                &[file_map("one.txt", ranges)],
            ),
        );
    }
    let g = Repo::new();
    let c = revisions(&g, &revs);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let again = ok(&g, "", &["report", &c[0], &c[1]]);
    assert!(
        again == page,
        "two runs over the same revisions wrote different pages"
    );

    let numbered = Regex::new(r#"<span class="ctx">\s*(\d+)  "#).expect("a regexp");
    let pres = Regex::new(r#"<pre class="lines">(.*?)</pre>"#).expect("a regexp");
    let cut_note = |left: usize| {
        format!(
            r#"<p class="note">The page shows the first {f} lines the file&#39;s ranges hold, and leaves out {left} more, of 1 section.</p>"#
        )
    };
    const E_DIFF: &str = r#"<code>in/sheet/E</code> changed <span class="stat">"#;
    for (cl_name, cl_all, cl_e) in [
        ("shared-first", "two.txt", "one.txt"),
        ("shared-last", "one.txt", "two.txt"),
    ] {
        let entry = change(&page, &format!("sheet/{cl_name}"), "calc");
        let files: Vec<&str> = entry.split(r#"<li class="changed">"#).skip(1).collect();
        assert!(
            files.len() == 2,
            "{cl_name} calc's change lists {} changed files, want 2",
            files.len()
        );
        let file = |name: &str| {
            if name == "one.txt" {
                files[0]
            } else {
                files[1]
            }
        };
        let what = format!("{cl_name} calc's change, ");
        holds(&format!("{what}{cl_all},"), file(cl_all), &[&cut_note(m)]);
        lacks(
            &format!("{what}{cl_all},"),
            file(cl_all),
            &[E_DIFF, "is shown under"],
        );
        holds(&format!("{what}{cl_e},"), file(cl_e), &[E_DIFF]);
    }
    let cut = change(&page, "sheet/cut-at-cap", "calc");
    holds(
        "cut-at-cap calc's change",
        cut,
        &[
            &format!(
                r#"<span class="ctx">  {}  S line {}</span></pre>"#,
                4 * m + 15,
                4 * m + 15
            ),
            &cut_note(2 + 5),
        ],
    );
    lacks("cut-at-cap calc's change", cut, &["past the first"]);
    for &cl in &cases {
        let entry = change(&page, &format!("sheet/{}", name(cl)), "calc");
        let what = format!("{} calc's change", name(cl));
        let shown = cl.l.min(m); // each range's lines
        let total = cl.k * shown;
        let (q, j) = (f / shown, f % shown); // past the cap: the excerpt it falls in, and its lines shown
        let mut excerpts = cl.k;
        if total > f {
            excerpts = q;
            if j > 0 {
                excerpts += 1;
            }
        }
        let files: Vec<&str> = entry.split(r#"<li class="changed">"#).skip(1).collect();
        assert!(
            files.len() == cl.outs,
            "{what} lists {} changed files, want {}:\n{entry}",
            files.len(),
            cl.outs
        );
        for (fi, file) in files.iter().enumerate() {
            let fwhat = format!("{what}, {},", outputs[fi]);
            let mut got = 0;
            for pre in pres.captures_iter(file) {
                got += numbered.captures_iter(&pre[1]).count();
            }
            let want = total.min(f);
            assert!(
                got == want,
                "{fwhat} shows {got} input lines, want {want}:\n{file}"
            );
            let got = file.matches(r#"<div class="excerpt">"#).count();
            assert!(
                got == excerpts,
                "{fwhat} shows {got} excerpts, want {excerpts}:\n{file}"
            );
            // Each excerpt shown whole has the line that says what its
            // range leaves out, where it leaves out any.
            let mut whole = excerpts;
            if total > f && j > 0 {
                whole -= 1;
            }
            let past = if cl.l - shown == 1 {
                "1 line".to_owned()
            } else {
                format!("{} lines", cl.l - shown)
            };
            let marker = format!(
                r#"<span class="skip">  ... left out: {past} past the first {m} of a range</span>"#
            );
            let want = if cl.l > m { whole } else { 0 };
            let got = file.matches(&marker).count();
            assert!(
                got == want,
                "{fwhat} holds {marker:?} {got} times, want {want}:\n{file}"
            );
            let note = "The page shows the first ";
            if total <= f {
                lacks(&fwhat, file, &[note]);
            } else {
                let left = (cl.k - q) * cl.l - j;
                let diffs = cl.k - excerpts;
                let mut want = format!(
                    "{note}{f} lines the file&#39;s ranges hold, and leaves out {left} more, of {} section",
                    cl.k - q
                );
                if cl.k - q != 1 {
                    want += "s";
                }
                if diffs > 0 {
                    want += &format!(", and what changed in {diffs} of them");
                }
                holds(&fwhat, file, &[&format!(r#"<p class="note">{want}.</p>"#)]);
            }
            // The first file shows each section's diff, and the second
            // says where it is.
            let diffs = file
                .matches(r#"</code> changed <span class="stat">"#)
                .count();
            let pointers = file
                .matches(r#"is shown under <code>one.txt</code>.</p>"#)
                .count();
            let (want_diffs, want_pointers) = if fi == 0 {
                (excerpts + 1, 0)
            } else {
                (1, excerpts)
            };
            assert!(
                diffs == want_diffs && pointers == want_pointers,
                "{fwhat} shows {diffs} diffs and {pointers} pointers to one.txt's, want {want_diffs} and {want_pointers}:\n{file}"
            );
        }
    }
}
