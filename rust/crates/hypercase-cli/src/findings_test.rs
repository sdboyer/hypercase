// Ported from github.com/sdboyer/hypercase/cmd/hypercase/findings_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::Check;

use crate::main_test::{module, module_registry, ok, reg_in, reg_path, revisions, with_tests};
use crate::page_test::{holds, lacks, section};

/// A workspace as [`module`] makes one, with a registry listing the checks
/// given, and the findings files given, by check name, in the checks/ of
/// the harness directory of the package at the workspace root. Go:
/// findingsModule.
pub(crate) fn findings_module(
    checks: &[Check],
    findings: &[(String, String)],
) -> BTreeMap<String, String> {
    let mut reg = module_registry();
    reg.checks = Some(checks.to_vec());
    let mut files = module(&[]);
    files.insert(reg_path("."), reg_in(".", &reg));
    for (name, data) in findings {
        files.insert(
            format!("testdata/hypercase/go/_top/checks/{name}.txt"),
            data.clone(),
        );
    }
    files
}

/// A corpus check, by name and description.
pub(crate) fn check(name: &str, description: &str) -> Check {
    Check {
        name: name.to_owned(),
        description: description.to_owned(),
        ..Check::default()
    }
}

/// Go: TestFindingsGenerated. Over every pair of sets drawn from three
/// findings, each the findings of one check at A and at B, the report
/// lists, under findings changed, each check whose findings differ, by
/// package and check, with the findings only at A marked -, then those only
/// at B marked +, each in order, and with the check's description on the
/// page; and no check whose findings are the same.
#[test]
fn test_findings_generated() {
    let all = ["A1 counts 1", "B1 counts 2", "C1 counts 3"];
    let mut sets: Vec<Vec<&str>> = Vec::new();
    for mask in 0..1 << all.len() {
        let mut s = Vec::new();
        for (i, f) in all.iter().enumerate() {
            if mask & (1 << i) != 0 {
                s.push(*f);
            }
        }
        sets.push(s);
    }
    let file = |s: &[&str]| {
        if s.is_empty() {
            return String::new();
        }
        s.join("\n") + "\n"
    };
    struct Pair<'s> {
        name: String,
        a: &'s [&'s str],
        b: &'s [&'s str],
    }
    let mut pairs = Vec::new();
    for (i, a) in sets.iter().enumerate() {
        for (j, b) in sets.iter().enumerate() {
            pairs.push(Pair {
                name: format!("c-{i}-{j}"),
                a,
                b,
            });
        }
    }
    let mut checks = Vec::new();
    let mut files: [Vec<(String, String)>; 2] = Default::default();
    for p in &pairs {
        checks.push(check(&p.name, &format!("Counts, as {} does.", p.name)));
        files[0].push((p.name.clone(), file(p.a)));
        files[1].push((p.name.clone(), file(p.b)));
    }
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            findings_module(&checks, &files[0]),
            findings_module(&checks, &files[1]),
        ],
    );
    let mut want = String::new();
    for p in &pairs {
        let mut lines = Vec::new();
        for f in p.a {
            if !p.b.contains(f) {
                lines.push(format!("    - {f}"));
            }
        }
        for f in p.b {
            if !p.a.contains(f) {
                lines.push(format!("    + {f}"));
            }
        }
        if !lines.is_empty() {
            want += &format!("  . {}\n{}\n", p.name, lines.join("\n"));
        }
    }
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let w = format!("findings changed\n{want}");
    assert!(text == w, "got:\n{text}\nwant:\n{w}");
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let findings = section(&page, r#"<h3 class="rank findings-changed">"#, "</ul>");
    holds(
        "the findings",
        findings,
        &[concat!(
            r#"<span class="pkg">.</span> <span class="check">c-0-7</span>: Counts, as c-0-7 does.</div>"#,
            "\n",
            r#"<pre class="findings"><span class="add">&#43; A1 counts 1</span><span class="add">&#43; B1 counts 2</span><span class="add">&#43; C1 counts 3</span></pre>"#
        )],
    );
    lacks(
        "the findings",
        findings,
        &[r#"<span class="check">c-0-0</span>"#],
    );
    holds(
        "the findings",
        findings,
        &[concat!(
            r#"<span class="check">c-1-2</span>: Counts, as c-1-2 does.</div>"#,
            "\n",
            r#"<pre class="findings"><span class="del">- A1 counts 1</span><span class="add">&#43; B1 counts 2</span></pre>"#
        )],
    );
    lacks(
        "the findings",
        findings,
        &[r#"<span class="check">c-7-7</span>"#],
    );
}

/// Go: TestFindingsProblems. What the report can't read of a revision's
/// findings is a problem there, and the check shows no change: a check the
/// registry lists with no findings file, one whose findings file's name
/// names a directory, and a findings file not as an update writes it, out
/// of order, with a line twice or empty, or with no final newline. Each
/// other file in the package's checks/, the findings of no check the registry
/// lists, is a problem too, left out. A revision's problems are listed by
/// path. Two packages' checks of one name stay apart, and a check that only
/// A's registry lists shows A's description. A finding with a carriage
/// return is shown quoted, as a diff shows a line.
#[test]
fn test_findings_problems() {
    let check = |name: &str| check(name, &format!("Checks {name}."));
    // Each bad findings file's name, its content, and why the report can't
    // read it. Go: the maps bad and whys, by name.
    let bad = [
        ("unsorted", "b\na\n", "line 2 sorts before line 1"),
        ("repeated", "a\na\n", "line 2 repeats line 1"),
        ("empty-line", "a\n\nb\n", "line 2 is empty"),
        ("no-newline", "a", "its last line has no newline"),
    ];
    let bad_checks: Vec<Check> = bad.iter().map(|(name, _, _)| check(name)).collect();
    let owned = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(n, d)| ((*n).to_owned(), (*d).to_owned()))
            .collect()
    };
    let mut checks_a: Vec<Check> = ["missing", "dir", "cr", "gone", "shared"]
        .iter()
        .map(|n| check(n))
        .collect();
    checks_a.extend(bad_checks.iter().cloned());
    let mut a = findings_module(
        &checks_a,
        &owned(&[("cr", ""), ("gone", "x\n"), ("shared", "root\n")]),
    );
    let mut checks_b: Vec<Check> = ["missing", "dir", "cr", "shared"]
        .iter()
        .map(|n| check(n))
        .collect();
    checks_b.extend(bad_checks.iter().cloned());
    let mut b = findings_module(
        &checks_b,
        &owned(&[
            ("cr", "a\rb\n"),
            ("shared", "root\nroot 2\n"),
            ("orphan", "o\n"),
        ]),
    );
    // A directory where dir's findings file would be.
    a.insert(
        "testdata/hypercase/go/_top/checks/dir.txt/x".to_owned(),
        "x\n".to_owned(),
    );
    b.insert(
        "testdata/hypercase/go/_top/checks/dir.txt/x".to_owned(),
        "y\n".to_owned(),
    );
    for (name, data, _) in bad {
        a.insert(
            format!("testdata/hypercase/go/_top/checks/{name}.txt"),
            data.to_owned(),
        );
        b.insert(
            format!("testdata/hypercase/go/_top/checks/{name}.txt"),
            "z\n".to_owned(),
        ); // a change the report can't show
    }
    b.insert(
        "testdata/hypercase/go/_top/checks/README".to_owned(),
        "Not findings.\n".to_owned(),
    );
    // Another package, with a check of one name, and its findings changed.
    let mut pkg = module_registry();
    pkg.root_package = false;
    pkg.suites = Vec::new();
    pkg.checks = Some(vec![check("shared")]);
    for (i, files) in [&mut a, &mut b].into_iter().enumerate() {
        with_tests(files, "p");
        files.insert(reg_path("p"), reg_in(".", &pkg));
        files.insert(
            "testdata/hypercase/go/p/checks/shared.txt".to_owned(),
            ["p\n", "p\np 2\n"][i].to_owned(),
        );
    }
    let g = Repo::new();
    let c = revisions(&g, &[a, b]);
    let text = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);

    const MISSING: &str = "testdata/hypercase/go/_top/registry.json lists the corpus check missing, and the package has no findings file for it, which an update writes for each check it lists. So the report shows no change in its findings here.";
    const ORPHAN: &str = "the file is the findings of no corpus check testdata/hypercase/go/_top/registry.json lists, so the report leaves it out.";
    const DIR: &str = "testdata/hypercase/go/_top/registry.json lists the corpus check dir, and this isn't a regular file, as the findings file an update writes for it is. So the report shows no change in its findings here.";
    let mut problems: [Vec<(String, String)>; 2] = [
        owned(&[
            ("testdata/hypercase/go/_top/checks/missing.txt", MISSING),
            ("testdata/hypercase/go/_top/checks/dir.txt", DIR),
        ]),
        owned(&[
            ("testdata/hypercase/go/_top/checks/missing.txt", MISSING),
            ("testdata/hypercase/go/_top/checks/dir.txt", DIR),
            ("testdata/hypercase/go/_top/checks/orphan.txt", ORPHAN),
            ("testdata/hypercase/go/_top/checks/README", ORPHAN),
        ]),
    ];
    for (name, _, why) in bad {
        problems[0].push((
            format!("testdata/hypercase/go/_top/checks/{name}.txt"),
            format!(
                "the findings file isn't as an update writes it: {why}. So the report shows no change in the check's findings here."
            ),
        ));
    }
    let mut want = "problems\n".to_owned();
    for i in [1, 0] {
        problems[i].sort_by(|x, y| x.0.cmp(&y.0));
        want += &format!("  at {}\n", c[i]);
        for (path, problem) in &problems[i] {
            want += &format!("    {path}: {problem}\n");
        }
    }
    want += concat!(
        "findings changed\n",
        "  . cr\n    + \"a\\rb\"\n",
        "  . gone\n    - x\n",
        "  . shared\n    + root 2\n",
        "  p shared\n    + p 2\n",
    );
    assert!(text == want, "got:\n{text}\nwant:\n{want}");
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    holds(
        "the findings",
        section(&page, r#"<h3 class="rank findings-changed">"#, "</ul>"),
        &[
            r#"<span class="pkg">.</span> <span class="check">gone</span>: Checks gone.</div>"#,
            concat!(
                r#"<span class="pkg">.</span> <span class="check">cr</span>: Checks cr.</div>"#,
                "\n",
                r#"<pre class="findings"><span class="add">&#43; &#34;a\rb&#34;</span></pre>"#
            ),
        ],
    );
}
