// Ported from github.com/sdboyer/hypercase/cmd/hypercase/revisions_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{FORMAT, OLDEST, Registry};
use hypercase::toolchain::{MANIFEST, RUN_HYPERCASE};

use crate::fixture_test::{SHEET_DIR, sheets};
use crate::main_test::{
    WORKSPACE_MANIFEST, fails, hypercase, marshal, module, module_registry, ok, revisions,
};
use crate::page_test::{corpus_type, lacks, perturbation, section};

/// A map of slash paths to file contents, from pairs.
fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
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
    g.write(&files(&[
        (
            &format!("{SHEET_DIR}loop.txtar"),
            "Rewritten.\n-- out/calc/outcome --\npanicked\n",
        ),
        (
            &format!("{SHEET_DIR}new.txtar"),
            "Uncommitted.\n-- out/calc/outcome --\npassed\n",
        ),
        ("step09/testdata/hypercase.json", r#"{"format": 99}"#),
        ("step09/cli/testdata/hypercase.json", "not json"),
    ]));
    g.remove(&[&format!("{SHEET_DIR}div.txtar"), "step09/format"]);
    let got = ok(&g, "step09", &["report", "--format", "text", &a, &b]);
    assert!(
        got == want,
        "with the working tree changed, the report is:\n{got}\nwant:\n{want}"
    );
    // HEAD is b, whatever the working tree holds.
    let got = ok(&g, "step09", &["report", "--format", "text", &a, "HEAD"]);
    assert!(got == want, "to HEAD, the report is:\n{got}\nwant:\n{want}");
}

/// Go: TestRoot. -root names the corpus root relative to the current
/// directory. Without it, the corpus root is found as a test finds it: the
/// one that the registry of the package in the current directory records,
/// or else the workspace root.
#[test]
fn test_root() {
    let (g, a, b) = sheets();
    let want = ok(&g, "step09", &["report", "--format", "text", &a, &b]);
    for (dir, root) in [
        ("", "step09"),
        ("step09", ""),
        ("step09", "."),
        ("step09/cli", ""),
        ("step09/format", ".."),
    ] {
        let mut args = vec!["report", "--format", "text"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        args.extend([a.as_str(), &b]);
        let got = ok(&g, dir, &args);
        assert!(
            got == want,
            "in {dir:?} with -root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
    }
    // The workspace root holds no registry over itself.
    std::fs::create_dir_all(jenny::fs::join(&[g.dir.as_str(), "docs"]))
        .unwrap_or_else(|err| panic!("{err}"));
    for dir in ["", "docs"] {
        fails(
            &g,
            dir,
            1,
            &["report", &a, &b],
            &[&format!(
                "no registry records the corpus root ., at {a} or at {b}."
            )],
        );
    }
    fails(
        &g,
        "step09",
        1,
        &["report", "--root", "cli", &a, &b],
        &["no registry records the corpus root step09/cli,"],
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
        &["-root ../.. is outside the repository"],
    );
}

/// Go: TestNestedModule. A workspace below the top of the repository has
/// its own workspace root, which its registries' corpus roots are relative
/// to.
#[test]
fn test_nested_module() {
    let g = Repo::new();
    let arch = [("x", "A case.\n-- out/calc/outcome --\npassed\n")];
    let nest = |files: BTreeMap<String, String>| {
        let mut out = BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]);
        for (p, data) in files {
            out.insert(format!("tools/{p}"), data);
        }
        out
    };
    let c = revisions(&g, &[nest(module(&[])), nest(module(&arch))]);
    let want = "appeared\n  sheet/x calc: passed\n";
    for (dir, root) in [("tools", ""), ("", "tools"), ("tools/testdata", "..")] {
        let mut args = vec!["report", "--format", "text"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        args.extend([c[0].as_str(), &c[1]]);
        let got = ok(&g, dir, &args);
        assert!(
            got == want,
            "in {dir:?} with -root {root:?}, the report is:\n{got}\nwant:\n{want}"
        );
    }
    // From the top, the workspace root is the top's, and its corpus has no
    // registry.
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &["no registry records the corpus root .,"],
    );
}

/// Go: TestFormats. The report reads each registry format from
/// [`OLDEST`] to its own, and refuses another: an older one giving the
/// revision's format and the oldest this hypercase reads, and a newer one
/// saying to run the report from that revision's hypercase. It reads both
/// revisions' registries before anything else, so an archive it can't read
/// never hides the refusal. A registry of another corpus root is left
/// unread, whatever its format. A registry that is none, that names no
/// corpus root, or that the update couldn't have written, is refused by
/// name.
#[test]
fn test_formats() {
    let arch = [(
        "x",
        "A case about sheets#4.\n-- out/calc/outcome --\npassed\n",
    )];
    let v1 = concat!(
        r#"{"format": 1, "updateVar": "M_UPDATE_GOLDEN", "corpusRoot": ".", "rootPackage": true, "properties": [],"#,
        r#" "suites": [{"name": "calc", "description": "Runs calc.", "corpus": "sheet", "outputs": [], "rejects": []}]}"#,
        "\n"
    );
    let with_registry = |mut files: BTreeMap<String, String>, data: &str| {
        files.insert("testdata/hypercase.json".to_owned(), data.to_owned());
        files
    };
    let later = FORMAT + 1;
    // A registry as today's update writes it, at the format before the
    // oldest the report reads.
    let today = marshal(&module_registry());
    let before = today.replacen(
        &format!(r#""format": {FORMAT}"#),
        &format!(r#""format": {}"#, OLDEST - 1),
        1,
    );
    assert!(
        before != today,
        "the registry gives no format {FORMAT} to replace:\n{today}"
    );

    let sibling = |mut files: BTreeMap<String, String>, data: String| {
        files.insert("sib/testdata/hypercase.json".to_owned(), data);
        files
    };
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            sibling(
                module(&[]),
                v1.replacen(r#""corpusRoot": ".""#, r#""corpusRoot": "sib""#, 1),
            ),
            sibling(
                module(&arch),
                format!(
                    "{{\"format\": {later}, \"corpusRoot\": \"sib\", \"a field of a later hypercase\": {{}}}}\n"
                ),
            ),
        ],
    );
    let (got, want) = (
        ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]),
        "appeared\n  sheet/x calc: passed\n",
    );
    assert!(
        got == want,
        "beside another corpus root's registries, the report is:\n{got}\nwant:\n{want}"
    );

    // An archive the report can't read, which it never reaches.
    let broken = [("x", "A case.\n-- out/calc/outcome --\nfine\n")];
    for (format, data) in [
        (1, v1.to_owned()),
        (OLDEST - 1, before),
        (
            later,
            format!(
                "{{\"format\": {later}, \"issueLinks\": \"a field this hypercase doesn't know\"}}\n"
            ),
        ),
        (
            later,
            format!(
                "{{\"format\": {later}, \"corpusRoot\": \".\", \"issueLinks\": \"a field this hypercase doesn't know\"}}\n"
            ),
        ),
    ] {
        let g = Repo::new();
        let c = revisions(&g, &[module(&broken), with_registry(module(&arch), &data)]);
        // A newer format is read by the revision's own hypercase. An older
        // one than the report reads is given with the oldest it reads.
        let mut want = format!(
            "hypercase report: testdata/hypercase.json at {} has registry format {format}, and the newest format this hypercase reads is {FORMAT}.\nRun the report from {}'s hypercase, which reads it: in a checkout of {}, run the same command as {}.\n",
            c[1], c[1], c[1], RUN_HYPERCASE.rust
        );
        if format < OLDEST {
            want = format!(
                "hypercase report: testdata/hypercase.json at {} has registry format {format}, and the oldest format this hypercase reads is {OLDEST}.\n",
                c[1]
            );
        }
        for args in [
            ["report", c[0].as_str(), &c[1]].as_slice(),
            ["report", "--format", "text", &c[1], &c[0]].as_slice(),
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
            "testdata/hypercase.json at {} can't be read: it is not a registry",
            c[1]
        )],
    );
    let mut stale = module_registry();
    stale.suites[0].paths = Vec::new();
    let g = Repo::new();
    let c = revisions(
        &g,
        &[module(&[]), with_registry(module(&arch), &marshal(&stale))],
    );
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "testdata/hypercase.json at {} can't be read: the suite calc runs over testdata/sheet/, and has paths from none,",
            c[1]
        )],
    );

    // A registry that names no corpus root is refused, not read as the
    // report's corpus root's, wherever it is.
    let rootless = marshal(&Registry {
        update_var: "S_UPDATE_GOLDEN".to_owned(),
        ..Registry::default()
    })
    .replacen(r#""corpusRoot": "","#, "", 1);
    assert!(
        !rootless.contains("corpusRoot"),
        "the registry still names a corpus root:\n{rootless}"
    );
    let g = Repo::new();
    let c = revisions(&g, &[module(&arch), sibling(module(&arch), rootless)]);
    fails(
        &g,
        "",
        1,
        &["report", &c[0], &c[1]],
        &[&format!(
            "hypercase report: sib/testdata/hypercase.json at {} can't be read: it is not a registry: it names no corpus root",
            c[1]
        )],
    );
}

/// Go: TestDeclinedSection. A perturbation's declined section says the
/// perturbation makes no variant of the base, so the report places it in
/// no case, shows no row for the variant, and finds no problem, unless no
/// corpus type lists the perturbation.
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
    reg.types = vec![corpus_type(
        "sheet",
        "A sheet.",
        "example.com/m.Sheet",
        vec![looped],
    )];
    let at = |archives: &[(&str, &str)]| {
        let mut files = module(archives);
        files.insert("testdata/hypercase.json".to_owned(), marshal(&reg));
        files
    };
    let arch = [(
        "x",
        "A case.\n-- out/calc/outcome --\npassed\n-- perturbation/looped/declined --\nthe base's first cell already refers to itself\n",
    )];
    let gone = [(
        "x",
        "A case.\n-- out/calc/outcome --\npassed\n-- perturbation/gone/declined --\nthe base is too small\n",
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
        &["perturbation/looped"],
    );
    let want = format!(
        "problems\n  at {}\n    testdata/sheet/x.txtar, perturbation/gone/: no corpus type of testdata/sheet/ lists the perturbation gone, and the archive records that it declines the base.\n",
        c[1]
    );
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(
        got == want,
        "with a declined section of a perturbation no corpus type lists, the report is:\n{got}\nwant:\n{want}"
    );
}
