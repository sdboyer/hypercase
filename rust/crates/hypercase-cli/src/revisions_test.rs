// Ported from github.com/sdboyer/hypercase/cmd/hypercase/revisions_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{
    Check, Flaw, RAW_INPUT, Registry, Suite, Update, VERSION, path_of,
};
use hypercase::internal::view::Problem;
use hypercase::toolchain::{LANG, MANIFEST, RUN_HYPERCASE, TEST_COMMAND};
use regex::Regex;

use crate::fixture_test::{SHEET_DIR, sheets};
use crate::main_test::{
    WORKSPACE_MANIFEST, cases, consuming, dir_at, fails, hypercase, m_sheet, m_update, mapped,
    module, module_registry, ok, reg_in, reg_path, revisions, stale_why, suite, type_name, under,
    with_tests, write,
};
use crate::page_test::{holds, lacks, perturbation, registry_format, section};
use crate::view_test::model;

/// A map of slash paths to file contents, from pairs.
pub(crate) fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(p, data)| ((*p).to_owned(), (*data).to_owned()))
        .collect()
}

/// Go: TestObjectStore. The report reads both revisions from the
/// repository's object store, never the working tree. A working tree that
/// holds other archives and registries, or none, changes nothing.
#[test]
fn test_object_store() {
    let (g, a, b) = sheets();
    let want = ok(&g, "step09", &["report", "--format", "text", &a, &b]);
    write(
        &g,
        &files(&[
            (
                &format!("{SHEET_DIR}loop.txtar"),
                "Rewritten.\n-- out/calc/go/outcome --\npanicked\n",
            ),
            (
                &format!("{SHEET_DIR}new.txtar"),
                "Uncommitted.\n-- out/calc/go/outcome --\npassed\n",
            ),
            (&reg_path("step09"), r#"{"version": 99}"#),
            (&reg_path("step09/cli"), "not json"),
        ]),
    );
    g.remove(&[&format!("{SHEET_DIR}div.txtar"), "step09/print"]);
    let got = ok(&g, "step09", &["report", "--format", "text", &a, &b]);
    assert!(
        got == want,
        "with the working tree changed, the report is:\n{got}\nwant:\n{want}"
    );
    // HEAD is b, whatever the working tree holds.
    let got = ok(&g, "step09", &["report", "--format", "text", &a, "HEAD"]);
    assert!(got == want, "to HEAD, the report is:\n{got}\nwant:\n{want}");
}

/// Go: TestRoot. --root names the corpus root relative to the current
/// directory. Without it, the corpus root is the nearest directory at or
/// above the current one that a registry in the repository's
/// testdata/hypercase/ names as its corpus root, as every command finds it.
#[test]
fn test_root() {
    let (g, a, b) = sheets();
    let want = ok(&g, "step09", &["report", "--format", "text", &a, &b]);
    for (dir, root) in [
        ("", "step09"),
        ("step09", ""),
        ("step09", "."),
        ("step09/cli", ""),
        ("step09/testdata/sheet", ""),
        ("step09/print", ".."),
    ] {
        let mut args = vec!["report", "--format", "text"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        args.extend([a.as_str(), &b]);
        let got = ok(&g, dir, &args);
        assert!(
            got == want,
            "in {dir:?} with --root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
    }
    // No registry names a directory from the top of the repository, or from
    // docs below it, upward.
    std::fs::create_dir_all(jenny::fs::join(&[g.dir.as_str(), "docs"]))
        .unwrap_or_else(|err| panic!("{err}"));
    for dir in ["", "docs"] {
        let from = if dir.is_empty() { "." } else { dir };
        fails(
            &g,
            dir,
            1,
            &["report", &a, &b],
            &[&format!(
                "hypercase report: no registry in testdata/hypercase/ names a directory from {from} upward as its corpus root, at {a} or at {b}.\nName the corpus root with --root, relative to the current directory, or run the report inside one.\n"
            )],
        );
    }
    fails(
        &g,
        "step09",
        1,
        &["report", "--root", "cli", &a, &b],
        &[&format!(
            "hypercase report: no registry in testdata/hypercase/ names the corpus root step09/cli, at {a} or at {b}.\nName a corpus root with --root, relative to the current directory, or run the report inside one\n"
        )],
    );
    fails(
        &g,
        "step09",
        1,
        &["report", "--root", &g.dir, &a, &b],
        &["is an absolute path. Name the corpus root relative to the current directory"],
    );
    fails(
        &g,
        "step09",
        1,
        &["report", "--root", "../..", &a, &b],
        &["--root ../.. is outside the repository"],
    );
}

/// Go: TestRootOtherTop. A directory below the top with a
/// testdata/hypercase/ of its own, in a revision's tree, is the top of
/// another repository, or of a copy of one, as each of hypercase's fixtures
/// is. report run in it, or below it, refuses there, though the registry at
/// the top names the top as a corpus root, which would have the directory in
/// it, and the view does the same with the working tree.
#[test]
fn test_root_other_top() {
    let g = Repo::new();
    let mut fx = module(&[]);
    with_tests(&mut fx, "fx");
    fx.insert(
        format!("fx/{}", reg_path(".")),
        reg_in(".", &module_registry()),
    );
    let c = revisions(&g, &[fx.clone(), fx]);
    for dir in ["fx", "fx/testdata"] {
        fails(
            &g,
            dir,
            1,
            &["report", &c[0], &c[1]],
            &[&format!(
                "hypercase report: fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it, at {}.\nRun the report in that repository, or name a corpus root of this one with --root, relative to the current directory.\n",
                c[1]
            )],
        );
        fails(
            &g,
            dir,
            1,
            &["view"],
            &[
                "hypercase view: fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it, at the working tree.\nRun the view in that repository, or name a corpus root of this one with --root, relative to the current directory.\n",
            ],
        );
    }
}

/// Go: TestNestedModule. A corpus root in a workspace below the top of the
/// repository is found as any is, from a directory in it or by --root, and
/// from the top, which no registry names as its corpus root, none is.
#[test]
fn test_nested_module() {
    let g = Repo::new();
    let arch = [("x", "An input.\n-- out/calc/go/outcome --\npassed\n")];
    let c = revisions(
        &g,
        &[under("tools", &module(&[])), under("tools", &module(&arch))],
    );
    let want = "appeared\n  sheet/x calc/go: passed\n";
    for (dir, root) in [
        ("tools", ""),
        ("tools/testdata", ""),
        ("", "tools"),
        ("tools/testdata", ".."),
    ] {
        let mut args = vec!["report", "--format", "text"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        args.extend([c[0].as_str(), &c[1]]);
        let got = ok(&g, dir, &args);
        assert!(
            got == want,
            "in {dir:?} with --root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
    }
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[
            "hypercase report: no registry in testdata/hypercase/ names a directory from . upward as its corpus root",
        ],
    );
}

/// Go: TestSkippedDirectory. A directory where hypercase registers no
/// package, .x or testdata/p, is like any other to the report and the
/// view, which know no language's rules: run there, they find the corpus
/// root above it.
#[test]
fn test_skipped_directory() {
    let g = Repo::new();
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    with_tests(&mut files, ".x");
    with_tests(&mut files, "testdata/p");
    let c = revisions(&g, &[module(&[]), files]);
    let want = "appeared\n  sheet/x calc/go: passed\n";
    for dir in [".x", "testdata/p"] {
        let got = ok(&g, dir, &["report", "--format", "text", &c[0], &c[1]]);
        assert!(
            got == want,
            "in {dir:?}, the report is:\n{got}\nwant:\n{want}"
        );
        let root = model(&g, dir, &[]).root;
        assert!(
            root == ".",
            "in {dir:?}, the view shows the corpus root {root:?}, want ."
        );
    }
}

/// Go: TestNestedCorpusRoot. A corpus root inside a workspace nested in
/// its package's workspace is a corpus root like any other. Run in it, or
/// given it by --root, the report and the view read its registries, one of
/// a package above it, whose test files they find there.
#[test]
fn test_nested_corpus_root() {
    let g = Repo::new();
    let files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (
            format!("a/{}", MANIFEST.rust),
            "[package]\nname = \"a\"\n".to_owned(),
        ),
        ("a/tests/corpus.rs".to_owned(), String::new()),
        (
            format!("sub/{}", MANIFEST.rust),
            WORKSPACE_MANIFEST.to_owned(),
        ),
        (reg_path("a"), reg_in("sub/corp", &module_registry())),
    ]);
    let mut head = files.clone();
    head.insert(
        "sub/corp/testdata/sheet/x.txtar".to_owned(),
        mapped("An input.\n-- out/calc/go/outcome --\npassed\n"),
    );
    let c = revisions(&g, &[files, head]);
    let want = "appeared\n  sheet/x calc/go: passed\n";
    for (dir, root) in [("sub/corp", ""), ("", "sub/corp"), ("a", "../sub/corp")] {
        let mut args = vec!["report", "--format", "text"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        args.extend([c[0].as_str(), &c[1]]);
        let got = ok(&g, dir, &args);
        assert!(
            got == want,
            "in {dir:?} with --root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
    }
    let root = model(&g, "sub/corp", &[]).root;
    assert!(
        root == "sub/corp",
        "in sub/corp, the view shows the corpus root {root:?}, want sub/corp"
    );
}

/// Go: TestLinkedTestFile. A test file that is a symbolic link to a
/// regular file in the workspace is a test file to the report and the
/// view, as to the toolchain, read from a commit and from the working
/// tree, so the package's registry is no stale one. The workspace is below
/// the top of the repository, so each reads it as a subtree of the
/// revision's.
#[test]
fn test_linked_test_file() {
    let g = Repo::new();
    let mut c = revisions(&g, &[under("tools", &module(&[]))]);
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    let test = files.remove("tests/x.rs").expect("the package's test file");
    files.insert("shared/x.rs".to_owned(), test);
    g.remove(&["tools/tests/x.rs"]);
    let link = format!("{}/tools/tests/x.rs", g.dir);
    if let Err(err) = std::os::unix::fs::symlink("../shared/x.rs", &link) {
        eprintln!("skipped: no symbolic links here: {err}");
        return;
    }
    write(&g, &under("tools", &files));
    c.push(g.commit("a linked test file"));
    let want = "appeared\n  sheet/x calc/go: passed\n";
    let got = ok(&g, "tools", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(got == want, "the report is:\n{got}\nwant:\n{want}");
    for args in [&[][..], &["--rev", c[1].as_str()][..]] {
        let root = model(&g, "tools", args).root;
        assert!(
            root == "tools",
            "the view {args:?} shows the corpus root {root:?}, want tools"
        );
    }
}

/// Go: TestRecordedHarness. A registry of today's version that records its
/// harness, as older versions did, is no registry, since its path gives its
/// package: the report and the view can't read it, and say why. Serde names
/// the fields it expects after the unknown one, where Go's encoding/json
/// doesn't.
#[test]
fn test_recorded_harness() {
    let g = Repo::new();
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    let recorded = files[&reg_path(".")].replacen(
        r#""corpusRoot": ".","#,
        r#""corpusRoot": ".", "harness": ".","#,
        1,
    );
    assert!(
        recorded != files[&reg_path(".")],
        "the registry records no corpus root to put a harness beside:\n{recorded}"
    );
    files.insert(reg_path("."), recorded);
    let c = revisions(&g, &[files.clone(), files]);
    let refused = |rev: &str| {
        format!(
            "testdata/hypercase/go/_top/registry.json at {rev} can't be read: it is not a registry: unknown field `harness`, expected one of"
        )
    };
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!("hypercase report: {}", refused(&c[1]))],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!("hypercase view: {}", refused("the working tree"))],
    );
}

/// Go: TestUnreadBase. Where a registry at <a> is of a version this
/// hypercase doesn't read, older or newer, report reads nothing else at
/// <a>, so an archive there that it can't read fails nothing. It says so in
/// every format, shows no change, only the corpus at <b>, and exits 0. view
/// --base shows <b> alone, with a problem that says so. What either says of
/// <b> is what it says of a revision it compares with none.
#[test]
fn test_unread_base() {
    let today = reg_in(".", &module_registry());
    let older = today.replacen(
        &format!(r#""version": {VERSION}"#),
        &format!(r#""version": {}"#, VERSION - 1),
        1,
    );
    assert!(
        older != today,
        "the registry gives no version {VERSION} to replace:\n{today}"
    );
    // An archive the base has that no hypercase reads, which a report that
    // read the base would fail on.
    let broken = [("x", "An input.\n-- out/calc/go/outcome --\nfine\n")];
    let arch = [
        (
            "x",
            "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n",
        ),
        (
            "y",
            "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
        ),
    ];
    let newer = format!(
        "{{\"version\": {}, \"corpusRoot\": \".\", \"a field of a later hypercase\": {{}}}}\n",
        VERSION + 1
    );
    let table = [
        ("older", older.clone(), VERSION - 1, reg_path(".")),
        ("newer", newer, VERSION + 1, reg_path(".")),
        // A base of the layout before harness directories, whose registry
        // is a file in its language's directory.
        (
            "older layout",
            older,
            VERSION - 1,
            "testdata/hypercase/go/..json".to_owned(),
        ),
    ];
    cases(table.into_iter().map(|(name, base, version, path)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let mut files = module(&broken);
            files.remove(&reg_path("."));
            files.insert(path.clone(), base);
            // A check with no findings file, of which the report says what
            // it says at a revision it compares with none.
            let mut head = module(&arch);
            let mut reg = module_registry();
            reg.checks = Some(vec![Check {
                name: "missing".to_owned(),
                description: "Checks nothing it can find.".to_owned(),
                ..Check::default()
            }]);
            head.insert(reg_path("."), reg_in(".", &reg));
            let c = revisions(&g, &[files, head]);
            let says = |cmd: &str, head: &str| {
                format!(
                    "{path} at {} has registry version {version}, and this hypercase reads version {VERSION}. The {cmd} shows no change since {}, only the corpus at {head}.",
                    c[0], c[0]
                )
            };
            let missing = "testdata/hypercase/go/_top/registry.json lists the corpus check missing, and the package has no findings file for it, which an update writes for each check it lists. So the report shows none of its findings here.";
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            let want = format!(
                "{}\nproblems\n  at {}\n    testdata/hypercase/go/_top/checks/missing.txt: {missing}\n",
                says("report", &c[1]),
                c[1]
            );
            assert!(got == want, "the text report is:\n{got}\nwant:\n{want}");
            let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
            // Markdown prose escapes every ASCII punctuation character.
            let escaped = Regex::new("[[:punct:]]")
                .expect("a regexp")
                .replace_all(&says("report", &c[1]), r"\$0")
                .into_owned();
            holds(
                "the Markdown report",
                &md,
                &[
                    &format!(
                        "### hypercase report\n\n**1 hypercase fails** · no change shown · 1 problem\n\n{escaped}\n\n"
                    ),
                    "- `sheet/y` `calc/go`: `failed`\n",
                ],
            );
            let page = ok(&g, "", &["report", &c[0], &c[1]]);
            holds(
                "the page",
                &page,
                &[
                    &format!(
                        r#"<p class="unread">{}</p>"#,
                        html_escape(&says("report", &c[1]))
                    ),
                    r#"<td class="hypercase s-failed fails">"#,
                ],
            );
            assert!(
                !page.contains("No hypercase changed."),
                "the page says no hypercase changed, though it read nothing at the base:\n{page}"
            );
            let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
            assert!(
                m.changes.is_none(),
                "the view has changes since a base it can't read: {:?}",
                m.changes
            );
            let want = Problem {
                r#where: path.clone(),
                msg: says("view", &c[1]),
                ..Problem::default()
            };
            assert!(
                m.problems.first() == Some(&want),
                "the view's problems are {:?}, want first {want:?}",
                m.problems
            );
            ok(&g, "", &["view", "--base", &c[0], "--rev", &c[1]]);
        });
        (name.to_owned(), f)
    }));
}

/// Where the registries that disagree record different updates, here the
/// root package's of the workspace at the top and pkg's of a workspace of
/// its own in pkg, the fix names each registry's own update, in report,
/// view at a commit and at the working tree, and find. Go:
/// TestRegistriesDisagreeUpdates.
/// Go: TestUnreadBaseBeforeVersion25. A registry written before registry
/// version 25 records its version as "format" and its formats as "types".
/// The report reads such a base's registry as no registry, not as one of
/// an older version, and says so. That is today's behavior, and
/// hypercase#341 waits on what the report should say.
#[test]
fn test_unread_base_before_version_25() {
    let today = reg_in(".", &module_registry());
    let before = today
        .replace(&format!(r#""version": {VERSION}"#), r#""format": 24"#)
        .replace(r#""formats":"#, r#""types":"#);
    assert!(
        before.contains(r#""format": 24"#),
        "the registry gives no version {VERSION} to replace:\n{today}"
    );
    let g = Repo::new();
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\nfine\n")]);
    files.insert(reg_path("."), before);
    let head = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    let c = revisions(&g, &[files, head]);
    let want = format!(
        "{} at {} can't be read: it is not a registry: it records no version. The report shows no change since {}, only the corpus at {}.\n",
        reg_path("."),
        c[0],
        c[0],
        c[1]
    );
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(got == want, "the text report is:\n{got}\nwant:\n{want}");
}

#[test]
fn test_registries_disagree_updates() {
    let arch = [("x", "An input.\n-- out/calc/go/outcome --\npassed\n")];
    let other = Registry {
        update: Update {
            dir: dir_at("pkg"),
            command: format!("PKG_UPDATE_GOLDEN=1 {}", TEST_COMMAND.rust),
        },
        flaws: vec![Flaw {
            name: "circular".to_owned(),
            description: "Another loop.".to_owned(),
        }],
        ..Registry::default()
    };
    let mut disagreeing = module(&arch);
    with_tests(&mut disagreeing, "pkg");
    disagreeing.insert(reg_path("pkg"), reg_in(".", &other));
    let disagree = format!(
        " disagree: the flaw circular has two different entries:\n  . in go: \"A loop.\"\n  ./pkg in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 {cmd} at the repository's top and PKG_UPDATE_GOLDEN=1 {cmd} in pkg.\n",
        cmd = TEST_COMMAND.rust
    );

    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), disagreeing]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: the registries at {}{disagree}",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--rev", &c[1]],
        &[&format!(
            "hypercase view: the registries at {}{disagree}",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!(
            "hypercase view: the registries at the working tree{disagree}"
        )],
    );
    fails(
        &g,
        "",
        1,
        &["find", "loop"],
        &[&format!(
            "hypercase find: the registries at the working tree{disagree}"
        )],
    );
}

/// Registries that disagree, here two packages that each own calc as a
/// suite, fail report at <b>, and view at the revision it shows, a commit
/// or the working tree, saying the disagreement, then how to end it. At
/// <a>, which can't be changed, report reads nothing more: it says the
/// disagreement in every format, with no fix, shows no change, only the
/// corpus at <b>, and exits 0. view --base shows <b> alone, with a problem
/// that says so. Go: TestRegistriesDisagree.
#[test]
fn test_registries_disagree() {
    let arch = [
        ("x", "An input.\n-- out/calc/go/outcome --\npassed\n"),
        (
            "y",
            "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
        ),
    ];
    let other = Registry {
        update: m_update(),
        suites: vec![suite(
            "calc",
            "Runs calc, as another package says.",
            "sheet",
        )],
        ..Registry::default()
    };
    let mut disagreeing = module(&arch);
    with_tests(&mut disagreeing, "pkg");
    disagreeing.insert(reg_path("pkg"), reg_in(".", &other));
    const FACT: &str = "the test calc/go is owned by . and ./pkg, each as a suite. Test names are unique per language per corpus root, and one package owns each test.";
    const FIX: &str = "Rename one of the suites, or remove one.";

    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), disagreeing.clone()]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: the registries at {} disagree: {FACT}\n{FIX}\n",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--rev", &c[1]],
        &[&format!(
            "hypercase view: the registries at {} disagree: {FACT}\n{FIX}\n",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!(
            "hypercase view: the registries at the working tree disagree: {FACT}\n{FIX}\n"
        )],
    );

    let g = Repo::new();
    let c = revisions(&g, &[disagreeing, module(&arch)]);
    let says = |cmd: &str| {
        format!(
            "the registries at {} disagree: {FACT}\nThe {cmd} shows no change since {}, only the corpus at {}.",
            c[0], c[0], c[1]
        )
    };
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = format!("{}\n", says("report"));
    assert!(got == want, "the text report is:\n{got}\nwant:\n{want}");
    let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    // Markdown prose escapes every ASCII punctuation character, and is one
    // line.
    let escaped = Regex::new("[[:punct:]]")
        .expect("a regexp")
        .replace_all(&says("report").replace('\n', " "), r"\$0")
        .into_owned();
    holds(
        "the Markdown report",
        &md,
        &[
            &format!(
                "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n{escaped}\n\n"
            ),
            "- `sheet/y` `calc/go`: `failed`\n",
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    holds(
        "the page",
        &page,
        &[
            &format!(r#"<p class="unread">{}</p>"#, html_escape(&says("report"))),
            r#"<td class="hypercase s-failed fails">"#,
        ],
    );
    lacks("the page", &page, &[FIX]);
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    assert!(
        m.changes.is_none(),
        "the view has changes since a base it can't read: {:?}",
        m.changes
    );
    let want = Problem {
        msg: says("view"),
        ..Problem::default()
    };
    assert!(
        m.problems.first() == Some(&want),
        "the view's problems are {:?}, want first {want:?}",
        m.problems
    );
    ok(&g, "", &["view", "--base", &c[0], "--rev", &c[1]]);
}

/// Go: html.EscapeString, which escapes <, >, &, ' and ".
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('\'', "&#39;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&#34;")
}

/// Registries in which suites of one name run over the raw input views of
/// different corpora, here Go's calc over those of testdata/sheet/ and
/// Rust's over those of testdata/grid/, disagree, as a name relates no raw
/// input views, and the two would be two tests of the view's matrix. They
/// fail report at <b>, view at the revision it shows, a commit or the
/// working tree, find and strip, each saying the disagreement, which names
/// the suite and the corpora of each language's, then how to end it. Go:
/// TestRegistriesDisagreeRawViews.
#[test]
fn test_registries_disagree_raw_views() {
    let arch = [("x", "An input.\n-- out/calc/go/outcome --\npassed\n")];
    let other = Registry {
        update: m_update(),
        root_package: true,
        suites: vec![Suite {
            consumes: type_name(RAW_INPUT, "hypercase::archive::fs::View"),
            probe: Some(true),
            ..suite("calc", "Runs calc.", "grid")
        }],
        ..Registry::default()
    };
    let mut disagreeing = module(&arch);
    disagreeing.insert(path_of(LANG.rust, &dir_at(".")), reg_in(".", &other));
    let disagree = format!(
        " disagree: the suite calc runs over the raw input views of different corpora in different languages:\n  . in go: testdata/sheet/\n  . in rust: testdata/grid/\nA test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.\nMake the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 {} at the repository's top.\n",
        TEST_COMMAND.rust
    );

    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), disagreeing]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: the registries at {}{disagree}",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--rev", &c[1]],
        &[&format!(
            "hypercase view: the registries at {}{disagree}",
            c[1]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!(
            "hypercase view: the registries at the working tree{disagree}"
        )],
    );
    fails(
        &g,
        "",
        1,
        &["find", "calc"],
        &[&format!(
            "hypercase find: the registries at the working tree{disagree}"
        )],
    );
    fails(
        &g,
        "",
        1,
        &["strip"],
        &[&format!(
            "hypercase strip: the registries of the corpus root .{disagree}Nothing was removed. End each disagreement as it says, then run hypercase strip again.\n"
        )],
    );
}

/// Registries of a language none of which records the root-package check,
/// here rust's, beside a root package of go that records it, fail report at
/// <b>, and view at the revision it shows, a commit or the working tree,
/// naming the language, then how to end it. At <a>, which can't be changed,
/// report reads nothing more: it says so in every format, with no fix,
/// shows no change, only the corpus at <b>, and exits 0. view --base shows
/// <b> alone, with a problem that says so. Go: TestRegistriesUnchecked.
#[test]
fn test_registries_unchecked() {
    let arch = [
        ("x", "An input.\n-- out/calc/go/outcome --\npassed\n"),
        (
            "y",
            "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
        ),
    ];
    let other = Registry {
        update: m_update(),
        ..Registry::default()
    };
    let mut unchecked = module(&arch);
    unchecked.insert(
        "r/tests/corpus.rs".to_owned(),
        "// A rust package.\n".to_owned(),
    );
    unchecked.insert(path_of(LANG.rust, &dir_at("r")), reg_in(".", &other));
    const WHY: &str = "no rust registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it";
    const FIX: &str = "Register the root-package check in one rust package over the corpus root, then run that package's update, which records the check in its registry.";

    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), unchecked.clone()]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!("hypercase report: at {}, {WHY}.\n{FIX}\n", c[1])],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--rev", &c[1]],
        &[&format!("hypercase view: at {}, {WHY}.\n{FIX}\n", c[1])],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!(
            "hypercase view: at the working tree, {WHY}.\n{FIX}\n"
        )],
    );

    let g = Repo::new();
    let c = revisions(&g, &[unchecked, module(&arch)]);
    let says = |cmd: &str| {
        format!(
            "at {}, {WHY}.\nThe {cmd} shows no change since {}, only the corpus at {}.",
            c[0], c[0], c[1]
        )
    };
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = format!("{}\n", says("report"));
    assert!(got == want, "the text report is:\n{got}\nwant:\n{want}");
    let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    // Markdown prose escapes every ASCII punctuation character, and is one
    // line.
    let escaped = Regex::new("[[:punct:]]")
        .expect("a regexp")
        .replace_all(&says("report").replace('\n', " "), r"\$0")
        .into_owned();
    holds(
        "the Markdown report",
        &md,
        &[
            &format!(
                "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n{escaped}\n\n"
            ),
            "- `sheet/y` `calc/go`: `failed`\n",
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    holds(
        "the page",
        &page,
        &[
            &format!(r#"<p class="unread">{}</p>"#, html_escape(&says("report"))),
            r#"<td class="hypercase s-failed fails">"#,
        ],
    );
    lacks("the page", &page, &[FIX]);
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    assert!(
        m.changes.is_none(),
        "the view has changes since a base it can't read: {:?}",
        m.changes
    );
    let want = Problem {
        msg: says("view"),
        ..Problem::default()
    };
    assert!(
        m.problems.first() == Some(&want),
        "the view's problems are {:?}, want first {want:?}",
        m.problems
    );
    ok(&g, "", &["view", "--base", &c[0], "--rev", &c[1]]);
}

/// Go: TestCorpusEntryRefused. An entry of a corpus's directory that is no
/// input, notes.md beside the archives, fails report at <b>, and view at
/// the revision it shows, a commit or the working tree. At <a>, which can't
/// be changed, report reads nothing more: it says so in every format, shows
/// no change, only the corpus at <b>, and exits 0. view --base shows <b>
/// alone, with a problem that says so.
#[test]
fn test_corpus_entry_refused() {
    let arch = [
        ("x", "An input.\n-- out/calc/go/outcome --\npassed\n"),
        (
            "y",
            "Another input.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
        ),
    ];
    let mut refused = module(&arch);
    refused.insert(
        "testdata/sheet/notes.md".to_owned(),
        "Notes on the sheets.\n".to_owned(),
    );
    let what = |rev: &str| {
        format!(
            "testdata/sheet/notes.md at {rev} is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't"
        )
    };
    const FIX: &str = "If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.";

    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), refused.clone()]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!("hypercase report: {}.\n{FIX}\n", what(&c[1]))],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--rev", &c[1]],
        &[&format!("hypercase view: {}.\n{FIX}\n", what(&c[1]))],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!(
            "hypercase view: {}.\n{FIX}\n",
            what("the working tree")
        )],
    );

    let g = Repo::new();
    let c = revisions(&g, &[refused, module(&arch)]);
    let says = |cmd: &str| {
        format!(
            "{}, so the {cmd} shows no change since {}, only the corpus at {}.",
            what(&c[0]),
            c[0],
            c[1]
        )
    };
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    let want = format!("{}\n", says("report"));
    assert!(got == want, "the text report is:\n{got}\nwant:\n{want}");
    let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    // Markdown prose escapes every ASCII punctuation character.
    let escaped = Regex::new("[[:punct:]]")
        .expect("a regexp")
        .replace_all(&says("report"), r"\$0")
        .into_owned();
    holds(
        "the Markdown report",
        &md,
        &[
            &format!(
                "### hypercase report\n\n**1 hypercase fails** · no change shown\n\n{escaped}\n\n"
            ),
            "- `sheet/y` `calc/go`: `failed`\n",
        ],
    );
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    holds(
        "the page",
        &page,
        &[
            &format!(r#"<p class="unread">{}</p>"#, html_escape(&says("report"))),
            r#"<td class="hypercase s-failed fails">"#,
        ],
    );
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    assert!(
        m.changes.is_none(),
        "the view has changes since a base it can't read: {:?}",
        m.changes
    );
    let want = Problem {
        r#where: "testdata/sheet/notes.md".to_owned(),
        msg: says("view"),
        ..Problem::default()
    };
    assert!(
        m.problems.first() == Some(&want),
        "the view's problems are {:?}, want first {want:?}",
        m.problems
    );
    ok(&g, "", &["view", "--base", &c[0], "--rev", &c[1]]);
}

/// Go: TestCorpusDirLink. A corpus's directory that is a symbolic link, to
/// a directory of archives elsewhere in the repository, fails the report at
/// <b> and the view of the working tree, as the run's listing refuses it,
/// rather than showing the corpus with no archives.
#[test]
fn test_corpus_dir_link() {
    let g = Repo::new();
    write(
        &g,
        &module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]),
    );
    let base = g.commit("the workspace");
    let sheet = format!("{}/testdata/sheet", g.dir);
    std::fs::rename(&sheet, format!("{}/shared", g.dir)).unwrap_or_else(|err| panic!("{err}"));
    std::os::unix::fs::symlink("../shared", &sheet).unwrap_or_else(|err| panic!("{err}"));
    let head = g.commit("the corpus's directory, moved, and a link in its place");
    let what = |rev: &str| {
        format!(
            "testdata/ holds no symbolic links: testdata/sheet at {rev} is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n"
        )
    };
    fails(
        &g,
        "",
        1,
        &["report", &base, &head],
        &[&format!("hypercase report: {}", what(&head))],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!("hypercase view: {}", what("the working tree"))],
    );
}

/// Go: TestUntestedRegistry. A registry of the corpus root of a package
/// with no tests fails the report at <b>, and the view of the working tree,
/// naming it, as any registry they refuse does.
/// [`test_unread_base_refused`] has one at <a>.
#[test]
fn test_untested_registry() {
    let mut z = module_registry();
    z.root_package = false;
    z.suites = Vec::new();
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    files.insert(reg_path("z"), reg_in(".", &z));
    let g = Repo::new();
    let c = revisions(&g, &[module(&[]), files]);
    let refused = |rev: &str| {
        format!(
            "testdata/hypercase/go/z/registry.json at {rev} is a registry, and {}.\n",
            stale_why()
        )
    };
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!("hypercase report: {}", refused(&c[1]))],
    );
    fails(
        &g,
        "",
        1,
        &["view"],
        &[&format!("hypercase view: {}", refused("the working tree"))],
    );
}

/// Go: TestUnreadBaseRefused. Any registry at <a> that the registry set
/// refuses leaves the whole of <a> unread, so a hypercase whose outcome differs
/// there shows no change, and the report says why of each, in path order:
/// one of a version this hypercase doesn't read, older beside others, or
/// either recording no corpus root; one that is no registry; and one whose
/// package has no tests.
#[test]
fn test_unread_base_refused() {
    let today = reg_in(".", &module_registry());
    let older = today.replacen(
        &format!(r#""version": {VERSION}"#),
        &format!(r#""version": {}"#, VERSION - 1),
        1,
    );
    assert!(
        older != today,
        "the registry gives no version {VERSION} to replace:\n{today}"
    );
    // A second registry of the corpus root, in package z, of a version this
    // hypercase doesn't read.
    let mut z = module_registry();
    z.root_package = false;
    z.suites = Vec::new();
    let z_today = reg_in(".", &z);
    let z_older = z_today.replacen(
        &format!(r#""version": {VERSION}"#),
        &format!(r#""version": {}"#, VERSION - 1),
        1,
    );
    assert!(
        z_older != z_today,
        "z's registry gives no version {VERSION} to replace:\n{z_today}"
    );
    let arch = [(
        "x",
        "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n",
    )];
    // The base: the module's files, with the registries given, and z's
    // tests where `z_tested`.
    let at = |registries: &[(&str, &str)], z_tested: bool| {
        let mut files = module(&arch);
        for (p, data) in registries {
            files.insert((*p).to_owned(), (*data).to_owned());
        }
        if z_tested {
            with_tests(&mut files, "z");
        }
        files
    };
    let older1 = format!(
        "has registry version {}, and this hypercase reads version {VERSION}",
        VERSION - 1
    );
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (invalid character 'o' in literal null (expecting 'u')).
    const NOT_JSON: &str = "it is not a registry: expected ident at line 1 column 2";
    let older_rootless = format!("{{\"version\": {}, \"suites\": []}}\n", VERSION - 1);
    let newer_rootless = format!("{{\"version\": {}}}\n", VERSION + 1);
    let (root_reg, z_reg, sib_reg) = (reg_path("."), reg_path("z"), reg_path("sib"));
    // Each base's registries, whether z has tests, and what the report
    // says, with {a} for the base's commit.
    let table: Vec<(&str, Vec<(&str, &str)>, bool, String)> = vec![
        (
            "one of several",
            vec![
                (z_reg.as_str(), z_older.as_str()),
                (
                    "testdata/sheet/x.txtar",
                    "An input about sheets#4.\n-- out/calc/go/error.txt --\nboom\n-- out/calc/go/outcome --\nfailed\n",
                ),
            ],
            true,
            format!("testdata/hypercase/go/z/registry.json at {{a}} {older1}. The"),
        ),
        (
            "older, of no corpus root",
            vec![(root_reg.as_str(), older_rootless.as_str())],
            false,
            format!("testdata/hypercase/go/_top/registry.json at {{a}} {older1}. The"),
        ),
        (
            "no registry",
            vec![(root_reg.as_str(), "not json\n")],
            false,
            format!(
                "testdata/hypercase/go/_top/registry.json at {{a}} can't be read: {NOT_JSON}. The"
            ),
        ),
        (
            "no registry after",
            vec![
                (root_reg.as_str(), older.as_str()),
                (z_reg.as_str(), "not json\n"),
            ],
            true,
            format!(
                "testdata/hypercase/go/_top/registry.json at {{a}} {older1}; testdata/hypercase/go/z/registry.json at {{a}} can't be read: it is not a registry"
            ),
        ),
        (
            "no registry before",
            vec![
                (root_reg.as_str(), "not json\n"),
                (z_reg.as_str(), z_older.as_str()),
            ],
            true,
            format!(
                "testdata/hypercase/go/_top/registry.json at {{a}} can't be read: {NOT_JSON}; testdata/hypercase/go/z/registry.json at {{a}} {older1}. The"
            ),
        ),
        (
            "newer, of no corpus root",
            vec![(sib_reg.as_str(), newer_rootless.as_str())],
            false,
            format!(
                "testdata/hypercase/go/sib/registry.json at {{a}} has registry version {}, and this hypercase reads version {VERSION}. The",
                VERSION + 1
            ),
        ),
        (
            "untested",
            vec![(z_reg.as_str(), z_today.as_str())],
            false,
            format!(
                "testdata/hypercase/go/z/registry.json at {{a}} is a registry, and {}. The",
                stale_why()
            ),
        ),
    ];
    cases(table.into_iter().map(|(name, base, z_tested, want)| {
        let files = at(&base, z_tested);
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            let c = revisions(&g, &[files, module(&arch)]);
            let want = want.replace("{a}", &c[0]);
            let r = hypercase(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(
                r.code == 0 && r.stdout.contains(&want),
                "exit {}, stdout:\n{}\nstderr:\n{}\nwant exit 0, and {want:?}",
                r.code,
                r.stdout,
                r.stderr
            );
            // The base's outcome differs from the head's, and the report,
            // reading nothing at the base, shows no change.
            assert!(
                !r.stdout.contains("outcome changed"),
                "the report shows a change since a base it left unread:\n{}",
                r.stdout
            );
        });
        (name.to_owned(), f)
    }));
}

/// Go: TestVersions. The report reads [`VERSION`] alone, and refuses another
/// at <b>, giving the revision's version and the one this hypercase reads,
/// and, for a newer one, saying to run the report from that revision's
/// hypercase. It reads both revisions' registries before anything else, so
/// an archive it can't read never hides the refusal. [`test_unread_base`]
/// has such a registry at <a>. A registry of another corpus root is taken
/// by that corpus root's readers alone, and checked as every registry of
/// the repository is, so one of another version fails the report too. A
/// registry that is none, that records no corpus root, or that the update
/// couldn't have written, is refused by name.
#[test]
fn test_versions() {
    let arch = [(
        "x",
        "An input about sheets#4.\n-- out/calc/go/outcome --\npassed\n",
    )];
    let v1 = concat!(
        r#"{"version": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true,"#,
        r#" "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}"#,
        "\n"
    );
    let with_registry = |mut files: BTreeMap<String, String>, data: &str| {
        files.insert(reg_path("."), data.to_owned());
        files
    };
    let later = VERSION + 1;
    // A registry as today's update writes it, at the version before the one
    // the report reads.
    let today = reg_in(".", &module_registry());
    let before = today.replacen(
        &format!(r#""version": {VERSION}"#),
        &format!(r#""version": {}"#, VERSION - 1),
        1,
    );
    assert!(
        before != today,
        "the registry gives no version {VERSION} to replace:\n{today}"
    );

    // Gives files the registry data of the package sib, whose corpus root
    // is sib.
    let sibling = |mut files: BTreeMap<String, String>, data: &str| {
        with_tests(&mut files, "sib");
        files.insert(reg_path("sib"), data.to_owned());
        files
    };
    let sib = reg_in(
        "sib",
        &Registry {
            update: m_update(),
            ..Registry::default()
        },
    );
    let g = Repo::new();
    let c = revisions(
        &g,
        &[sibling(module(&[]), &sib), sibling(module(&arch), &sib)],
    );
    let (got, want) = (
        ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]),
        "appeared\n  sheet/x calc/go: passed\n",
    );
    assert!(
        got == want,
        "beside another corpus root's registry, the report is:\n{got}\nwant:\n{want}"
    );
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            sibling(module(&[]), &sib),
            sibling(
                module(&arch),
                &format!(
                    "{{\"version\": {later}, \"corpusRoot\": \"sib\", \"a field of a later hypercase\": {{}}}}\n"
                ),
            ),
        ],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: testdata/hypercase/go/sib/registry.json at {} has registry version {later}, and this hypercase reads version {VERSION}.\n",
            c[1]
        )],
    );

    // An archive the report can't read, which it never reaches.
    let broken = [("x", "An input.\n-- out/calc/go/outcome --\nfine\n")];
    for (version, data) in [
        (1, v1.to_owned()),
        (VERSION - 1, before),
        (
            later,
            format!(
                "{{\"version\": {later}, \"issueLinks\": \"a field this hypercase doesn't know\"}}\n"
            ),
        ),
        (
            later,
            format!(
                "{{\"version\": {later}, \"corpusRoot\": \".\", \"issueLinks\": \"a field this hypercase doesn't know\"}}\n"
            ),
        ),
    ] {
        let g = Repo::new();
        let c = revisions(&g, &[module(&broken), with_registry(module(&arch), &data)]);
        // A newer version is read by the revision's own hypercase.
        let mut want = format!(
            "hypercase report: testdata/hypercase/go/_top/registry.json at {} has registry version {version}, and this hypercase reads version {VERSION}.\n",
            c[1]
        );
        if version > VERSION {
            want += &format!(
                "Run the report from {}'s hypercase, which reads it: in a checkout of {}, run the same command as {}.\n",
                c[1], c[1], RUN_HYPERCASE.rust
            );
        }
        for args in [
            ["report", c[0].as_str(), &c[1]].as_slice(),
            ["report", "--format", "text", &c[0], &c[1]].as_slice(),
        ] {
            let r = hypercase(&g, "", args);
            assert!(
                r.code == 1 && r.stdout.is_empty() && r.stderr == want,
                "hypercase {}: exit {}, stdout {:?}, stderr:\n{}\nwant exit 1, no stdout, and:\n{want}",
                args.join(" "),
                r.code,
                r.stdout,
                r.stderr
            );
        }
    }
    // A registry that is no registry fails by name, and so does one the
    // update couldn't have written.
    let g = Repo::new();
    let c = revisions(
        &g,
        &[module(&[]), with_registry(module(&arch), "not json\n")],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "testdata/hypercase/go/_top/registry.json at {} can't be read: it is not a registry",
            c[1]
        )],
    );
    let mut stale = module_registry();
    stale.suites[0].paths = Vec::new();
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            with_registry(module(&arch), &reg_in(".", &stale)),
        ],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "testdata/hypercase/go/_top/registry.json at {} can't be read: the suite calc runs over testdata/sheet/, and has paths from none,",
            c[1]
        )],
    );

    // A registry that records no corpus root is refused, not read as any
    // corpus root's.
    let rootless = sib.replacen(r#""corpusRoot": "sib","#, "", 1);
    assert!(
        !rootless.contains("corpusRoot"),
        "the registry still records a corpus root:\n{rootless}"
    );
    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), sibling(module(&arch), &rootless)]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: testdata/hypercase/go/sib/registry.json at {} can't be read: it is not a registry: it records no corpus root, where a registry records its package's corpus root, from the repository's top",
            c[1]
        )],
    );
}

/// Go: TestDeclinedSection. A perturbation's declined file says the
/// perturbation makes no variant of the base, so the report places it in
/// no input, shows no row for the variant, and finds no problem, unless no
/// format lists the perturbation, when no update writes the file.
#[test]
fn test_declined_section() {
    let mut reg = module_registry();
    let mut looped = perturbation(
        "looped",
        "Makes the first cell refer to itself.",
        &["circular"],
        &[],
    );
    looped.probe = true;
    reg.formats = vec![registry_format("sheet", "A sheet.", m_sheet(), vec![looped])];
    let reg = consuming(reg, &m_sheet());
    let at = |archives: &[(&str, &str)]| {
        let mut files = module(archives);
        files.insert(reg_path("."), reg_in(".", &reg));
        files
    };
    let arch = [(
        "x",
        "An input.\n-- out/calc/go/outcome --\npassed\n-- perturbation/looped/go/declined --\nthe base's first cell already refers to itself\n",
    )];
    let gone = [(
        "x",
        "An input.\n-- out/calc/go/outcome --\npassed\n-- perturbation/gone/go/declined --\nthe base is too small\n",
    )];
    let g = Repo::new();
    let c = revisions(&g, &[at(&arch), at(&gone)]);
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[0]]);
    assert!(
        got.is_empty(),
        "with a declined section, the report is:\n{got}\nwant nothing"
    );
    let page = ok(&g, "", &["report", &c[0], &c[0]]);
    lacks(
        "the matrix",
        section(
            &page,
            r#"<section class="matrix" id="corpus-sheet">"#,
            "</section>",
        ),
        &["perturbation/looped/go"],
    );
    let want = format!(
        "problems\n  at {}\n    testdata/hypercase/go/_top/sheet/x.hypercase/perturbation/gone/declined: no update writes the member, by what the registries say, so the report leaves it out. Delete it, or run hypercase strip, which removes it.\n",
        c[1]
    );
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(
        got == want,
        "with a declined section of a perturbation no format lists, the report is:\n{got}\nwant:\n{want}"
    );
}
