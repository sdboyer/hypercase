// Ported from github.com/sdboyer/hypercase/cmd/hypercase/view_test.go (6451ff87).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// The toy these tests read is Go's: the Go tree's sheets toy, whose model
// and page the Go tree's goldens, testdata/sheets-view.json and
// testdata/sheets-view.html, record. Its scratch repository has a workspace
// manifest at its top in place of the toy's go.mod, and each of the toy's
// Go test files, which the test file patterns its registries record match.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use hypercase::archive::{self, InputId, OUTCOME_FILE, TestId};
use hypercase::internal::brand::ICON_LINK;
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry::{
    self, INPUTS_ALL, Morphism, Output, Path, Registry, Suite, TypeName,
};
use hypercase::internal::view::{self, Model, Rev, page};
use hypercase::internal::{base64, diff, osfs, revmap, root, rootlock};
use hypercase::toolchain::{LANG, MANIFEST, RUN_HYPERCASE, TEST_FILES, WORKSPACE};
use jenny::fs::{OsError, Step};
use jenny::quote::quote;
use regex::Regex;

use crate::findings_test::{check, findings_module};
use crate::fixture_test::{SHEETS_LINK, sheets, strings};
use crate::main_test::{
    WORKSPACE_MANIFEST, cases, consuming, dir_at, fails, golden, harness_file, hypercase, m_sheet,
    m_update, mapped, module, module_registry, ok, read_member, reg_in, reg_path, remove_member,
    revisions, temp_dir, type_name, with_tests, write,
};
use crate::page_test::{holds, lacks, registry_format};
use crate::revisions_test::files;
use crate::strip_test::{filtered, go_module, go_test};
use crate::usage_test::usage_of;

/// The Go tree's sheets toy. Go: toyDir.
fn toy_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../walkthrough/sheets")
}

/// The top of this repository's working tree, whose testdata/hypercase/ has
/// the toy's registries. Go: hcTop.
fn hc_top() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// The Go tree's toy's module, by its slash path from the top of this
/// repository. Go: toyAt.
const TOY_AT: &str = "walkthrough/sheets";

/// The file of the Go tree's toy at the slash path `p` under it.
pub(crate) fn toy_file(p: &str) -> String {
    let path = toy_dir().join(p);
    std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("{}: {err}", path.display()))
}

/// The last element of a slash path. Go: path.Base, for a path that
/// doesn't end with a slash.
fn base_name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// A slash path less its last element, or "." for a path of one. Go:
/// path.Dir, for a clean path.
fn dir_name(p: &str) -> &str {
    p.rsplit_once('/').map_or(".", |(dir, _)| dir)
}

/// A scratch repository with what hypercase view reads of the Go tree's
/// sheets toy at step 11: each archive, findings file and Go test file
/// under step11/, and the registry of each package there, as the Go tree's
/// working tree has them, uncommitted, with the toy's module root the
/// scratch repository's top, and a workspace manifest there. So the view's
/// model moves when Go's toy does, and never with where this repository is
/// checked out. Go: toy.
pub(crate) fn toy() -> Repo {
    let mut found = BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]);
    let mut dirs = vec!["step11".to_owned()];
    while let Some(dir) = dirs.pop() {
        let full = toy_dir().join(&dir);
        let entries =
            std::fs::read_dir(&full).unwrap_or_else(|err| panic!("{}: {err}", full.display()));
        for e in entries {
            let e = e.unwrap_or_else(|err| panic!("{}: {err}", full.display()));
            let name = e
                .file_name()
                .into_string()
                .expect("the toy's names are UTF-8");
            let p = format!("{dir}/{name}");
            let ty = e.file_type().unwrap_or_else(|err| panic!("{p}: {err}"));
            if ty.is_dir() {
                dirs.push(p);
                continue;
            }
            if TEST_FILES
                .go
                .iter()
                .any(|t| jenny::fs::r#match(t, &name).unwrap_or(false))
                || (name.ends_with(".txtar") && base_name(dir_name(&dir)) == "testdata")
                || (name.ends_with(".txt") && base_name(&dir) == "checks")
            {
                let data = toy_file(&p);
                found.insert(p, data);
            }
        }
    }
    found.extend(toy_registries("step11"));
    let g = Repo::new();
    write(&g, &found);
    g
}

/// The files of the harness directories, in this repository's working
/// tree, of the toy's packages in `dir` or below it, a slash path from the
/// toy's module root, each as it is in a repository whose top is the toy's
/// module root: in the harness directory that names its package from
/// there, a registry recording its corpus root's path from there. Go:
/// toyRegistries.
fn toy_registries(dir: &str) -> BTreeMap<String, String> {
    // `p`, a slash path from this repository's top, from the toy's module
    // root, if it is there or below it.
    let from_toy = |p: &str| -> Option<String> {
        if p == TOY_AT {
            return Some(".".to_owned());
        }
        p.strip_prefix(&format!("{TOY_AT}/")).map(str::to_owned)
    };
    let mut files = BTreeMap::new();
    let top = hc_top();
    let top = top.to_str().expect("this repository's path is UTF-8");
    let regs = jenny::fs::join(&[top, root::REGISTRIES]);
    let read_dir = |d: &str| -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(d)
            .unwrap_or_else(|err| panic!("{d}: {err}"))
            .map(|e| {
                e.unwrap_or_else(|err| panic!("{d}: {err}"))
                    .file_name()
                    .into_string()
                    .expect("a harness directory's name is UTF-8")
            })
            .collect();
        names.sort();
        names
    };
    for l in read_dir(&regs) {
        for name in read_dir(&jenny::fs::join(&[&regs, &l])) {
            let Some(pkg) = root::package_of_harness_dir(&name) else {
                continue;
            };
            let Some(rel) = from_toy(pkg.dir()) else {
                continue;
            };
            if rel != dir && !rel.starts_with(&format!("{dir}/")) {
                continue;
            }
            let from = jenny::fs::join(&[root::REGISTRIES, &l, &name]);
            let to = registry::dir_of(&l, &dir_at(&rel));
            jenny::fs::walk_dir(&osfs::dir_fs(top), &from, &mut |p, d, err| {
                if let Some(err) = err {
                    return Err(err);
                }
                if d.is_some_and(|d| d.is_dir()) {
                    return Ok(Step::Continue);
                }
                let data = osfs::read_file(&jenny::fs::join(&[top, p]))?;
                let rest = p.strip_prefix(&format!("{from}/")).unwrap_or(p);
                if rest != root::REGISTRY_FILE {
                    let data = String::from_utf8(data).expect("the toy's files are UTF-8");
                    files.insert(format!("{to}/{rest}"), data);
                    return Ok(Step::Continue);
                }
                let mut g = registry::parse(&data)
                    .map_err(|err| jenny::Error::new(format!("the registry {p}: {err}")))?;
                let Some(c) = from_toy(g.corpus_root.dir()) else {
                    return Err(jenny::Error::new(format!(
                        "the registry {p} names the corpus root {}, outside the toy",
                        g.corpus_root
                    )));
                };
                g.corpus_root = dir_at(&c);
                files.insert(
                    format!("{to}/{rest}"),
                    String::from_utf8(g.marshal()).expect("a registry is UTF-8"),
                );
                Ok(Step::Continue)
            })
            .unwrap_or_else(|err| panic!("{err}"));
        }
    }
    assert!(
        !files.is_empty(),
        "no registry of this repository is of a package of the toy's {dir}"
    );
    files
}

/// Runs hypercase view --json, with `args` after it, and decodes the model
/// it writes. Go: model.
#[track_caller]
pub(crate) fn model(g: &Repo, dir: &str, args: &[&str]) -> Model {
    let line = [&["view", "--json"][..], args].concat();
    serde_json::from_str(&ok(g, dir, &line)).unwrap_or_else(|err| panic!("{err}"))
}

/// Go: TestViewModel. The model of the sheets toy's step 11, read from the
/// working tree, is testdata/sheets-view.json. Committed and read from the
/// commit, it is the same model, but for the revision it names.
#[test]
fn test_view_model() {
    let g = toy();
    golden("sheets-view.json", &ok(&g, "step11", &["view", "--json"]));
    let tree = model(&g, "step11", &[]);
    let working = Rev {
        name: "the working tree".to_owned(),
        ..Rev::default()
    };
    assert!(
        tree.rev == working,
        "the working tree's model names the revision {:?}",
        tree.rev
    );
    let commit = g.commit("the toy");
    let mut head = model(&g, "step11", &["--rev", "HEAD"]);
    let want = Rev {
        name: "HEAD".to_owned(),
        commit: commit.clone(),
        subject: "the toy".to_owned(),
    };
    assert!(
        head.rev == want,
        "HEAD's model names the revision {:?}, want HEAD at {commit}, with its subject",
        head.rev
    );
    head.rev = tree.rev.clone();
    assert!(
        head == tree,
        "HEAD's model differs from the working tree's, which HEAD commits"
    );
}

/// The extension of the last element of a slash path, from its last dot,
/// or "" for none. Go: path.Ext.
fn ext(name: &str) -> &str {
    let base = base_name(name);
    base.rfind('.').map_or("", |i| &base[i..])
}

/// Go: TestViewPageGolden. The page of the sheets toy's step 11, read from
/// the working tree, is the same on every run, and testdata/sheets-view.html
/// records it. The golden has the markup of the CSV lexer, for a .csv file,
/// and of the plaintext lexer, for a .txt file or a file without an
/// extension, and no file of the page fell back to plain text.
#[test]
fn test_view_page_golden() {
    let g = toy();
    let got = ok(&g, "step11", &["view"]);
    assert!(
        ok(&g, "step11", &["view"]) == got,
        "two runs over the same working tree wrote different pages"
    );
    golden("sheets-view.html", &got);
    let open = format!(
        r#"<script type="application/json" id="{}">"#,
        page::FILES_ID
    );
    let (_, embedded) = got.split_once(&open).expect("the page has no files");
    let embedded = embedded
        .split_once("</script>")
        .map_or(embedded, |(e, _)| e);
    let shown: BTreeMap<String, BTreeMap<String, page::File>> = serde_json::from_str(embedded)
        .unwrap_or_else(|err| panic!("the page's files don't decode: {err}"));
    let mut data = BTreeMap::new();
    for a in model(&g, "step11", &[]).archives {
        for s in a.sections {
            data.insert((a.path.clone(), s.name), s.data);
        }
    }
    let (mut csv, mut plaintext) = (false, false);
    let mut errs = Vec::new();
    for (archive, sections) in &shown {
        for (name, f) in sections {
            if !f.plain.is_empty() {
                errs.push(format!(
                    "{archive}: {name} shows as plain text: {}",
                    f.plain
                ));
            }
            let Some(d) = data.get(&(archive.clone(), name.clone())) else {
                errs.push(format!(
                    "{archive}: the model has no section {name}, which the page shows"
                ));
                continue;
            };
            // The plaintext lexer highlights a name without an extension.
            let plain = page::highlight("plain", d).unwrap_or_else(|err| panic!("{err}"));
            match ext(name) {
                ".csv" if f.html != plain.html => csv = true,
                ".txt" | "" if f.html == plain.html => plaintext = true,
                _ => {}
            }
        }
    }
    if !csv {
        errs.push("no .csv file of the page has markup other than the plaintext lexer's, so the golden lacks the CSV lexer's markup".to_owned());
    }
    if !plaintext {
        errs.push("no .txt file or file without an extension of the page has the plaintext lexer's markup, so the golden lacks it".to_owned());
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Go: TestViewWorkingTree. Without --rev, the view reads the working
/// tree, what is uncommitted included; with it, the revision, whatever the
/// working tree has.
#[test]
fn test_view_working_tree() {
    let g = toy();
    g.commit("the toy");
    write(
        &g,
        &files(&[(
            "step11/testdata/sheet/fresh.txtar",
            "Not committed.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
        )]),
    );
    let has = |m: &Model| {
        m.corpora
            .iter()
            .any(|c| c.rows.iter().any(|r| r.input == "sheet/fresh"))
    };
    assert!(
        has(&model(&g, "step11", &[])),
        "the working tree's model lacks sheet/fresh, which only the working tree has"
    );
    assert!(
        !has(&model(&g, "step11", &["--rev", "HEAD"])),
        "HEAD's model has sheet/fresh, which HEAD doesn't commit"
    );
}

/// Go: TestViewBase. With --base, the model has what changed in each
/// Case since that revision, naming it: an input only the working tree has
/// gives its Case a hypercase that appears, and is its row
/// group's one changed input, first. Without --base, the model has no
/// changes, and the page's title names one revision.
#[test]
fn test_view_base() {
    let g = toy();
    let commit = g.commit("the toy");
    write(
        &g,
        &files(&[(
            "step11/testdata/sheet/fresh.txtar",
            "Not committed.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- via/parse/go/sheet/A1 --\n1\n",
        )]),
    );
    // The view compares the revisions only with --base, and its problems
    // say so only then.
    const COMPARES: &str = ", and doesn't compare its hypercase's product. ";
    let said = |m: &Model| m.problems.iter().any(|p| p.msg.contains(COMPARES));
    let m = model(&g, "step11", &[]);
    assert!(
        m.changes.is_none() && !said(&m),
        "without --base, the model has changes {:?}, or a problem says {COMPARES:?}: {:?}",
        m.changes,
        m.problems
    );
    let m = model(&g, "step11", &["--base", "HEAD"]);
    let Some(ch) = &m.changes else {
        panic!("with --base, the model has no changes");
    };
    assert!(
        said(&m),
        "with --base, no problem says {COMPARES:?}: {:?}",
        m.problems
    );
    let want = Rev {
        name: "HEAD".to_owned(),
        commit,
        subject: "the toy".to_owned(),
    };
    assert!(
        ch.base == want,
        "the changes' base is {:?}, want {want:?}",
        ch.base
    );
    let found = ch
        .cases
        .iter()
        .filter(|h| h.archive == "step11/testdata/sheet/fresh.txtar" && h.test == go_test("calc"))
        .flat_map(|h| &h.members)
        .filter(|mc| mc.input == "sheet/fresh")
        .last();
    assert!(
        found.is_some_and(|f| f.from == view::STAND_NONE
            && f.to == view::STAND_HYPERCASE
            && f.to_outcome == "passed"
            && f.kinds == [view::KIND_APPEARED]),
        "fresh × calc's change is {found:?}, want sheet/fresh appearing as a passed hypercase"
    );
    let want = strings(&["step11/testdata/sheet/fresh.txtar"]);
    assert!(
        ch.new_inputs == want,
        "the inputs only the working tree has {:?}, want {want:?}",
        ch.new_inputs
    );
    let first = &ch.rows[0];
    assert!(
        first
            .inputs
            .first()
            .is_some_and(|i| i.archive == "step11/testdata/sheet/fresh.txtar")
            && first.changed == 1,
        "the first row group {first:?}, want fresh, alone changed, first"
    );
    let page = ok(&g, "step11", &["view", "--base", "HEAD"]);
    assert!(
        page.contains("<title>hypercase view: HEAD to the files on disk</title>"),
        "the page's title doesn't name both revisions:\n{}",
        head(&page, 400)
    );
}

/// Go: TestViewBaseNoModule. A base with no workspace manifest at the
/// corpus root, from before the workspace was created, has no registries
/// and no corpus, so every hypercase of the revision shown appears since it.
#[test]
fn test_view_base_no_module() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            files(&[("README", "No module yet.\n")]),
            module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]),
        ],
    );
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    let Some(ch) = &m.changes else {
        panic!("with --base, the model has no changes");
    };
    assert!(
        ch.base.commit == c[0],
        "the changes' base is {:?}, want the commit {}",
        ch.base,
        c[0]
    );
    let found = ch
        .cases
        .iter()
        .filter(|h| h.archive == "testdata/sheet/x.txtar" && h.test == go_test("calc"))
        .flat_map(|h| &h.members)
        .filter(|mc| mc.input == "sheet/x")
        .last();
    assert!(
        found.is_some_and(|f| f.from == view::STAND_NONE
            && f.to == view::STAND_HYPERCASE
            && f.to_outcome == "passed"
            && f.kinds == [view::KIND_APPEARED]),
        "x × calc's change is {found:?}, want sheet/x appearing as a passed hypercase"
    );
    let want = strings(&["testdata/sheet/x.txtar"]);
    assert!(
        ch.new_inputs == want,
        "the inputs only the revision shown has {:?}, want {want:?}",
        ch.new_inputs
    );
    ok(&g, "", &["view", "--base", &c[0], "--rev", &c[1]]);
}

/// Go: TestViewOutputUnderVia. An output of an input's hypercase that sits in a
/// directory named via/ in its test's out/ directory is the hypercase's output,
/// not a file of a product, so its change's section is in out/, whatever
/// its path: under via/ and the test's name too, as a product's is. A file
/// of a morphism's product is in via/.
#[test]
fn test_view_output_under_via() {
    let g = toy();
    const FRESH: &str = "step11/testdata/sheet/fresh.txtar";
    const PRICES: &str = "step11/testdata/csv/prices.txtar";
    let arc = |v: &str| {
        format!(
            "A fresh sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/via/notes.txt --\n{v}\n-- out/calc/go/via/calc/x --\n{v}\n"
        )
    };
    write(&g, &files(&[(FRESH, &arc("a"))]));
    g.commit("fresh");
    let a1 = harness_file(&g, PRICES, "via/import/go/sheet/A1");
    let data = read_member(&g, &a1);
    assert!(
        data.as_deref().is_ok_and(|d| d == b"4\n"),
        "prices × import's product has no A1 of 4: {data:?}"
    );
    write(&g, &files(&[(FRESH, &arc("b")), (&a1, "5\n")]));
    let m = model(&g, "step11", &["--base", "HEAD"]);
    let ch = m
        .changes
        .as_ref()
        .expect("with --base, the model has changes");
    let sections = |archive: &str, test: &str, c: &str| -> BTreeMap<String, String> {
        let mut got = BTreeMap::new();
        for h in &ch.cases {
            for mc in &h.members {
                if h.archive == archive && h.test == test && mc.input == c {
                    for f in &mc.files {
                        got.insert(f.path.clone(), f.section.clone());
                    }
                }
            }
        }
        got
    };
    let want = files(&[
        ("via/notes.txt", "out/calc/go/via/notes.txt"),
        ("via/calc/x", "out/calc/go/via/calc/x"),
    ]);
    let got = sections(FRESH, &go_test("calc"), "sheet/fresh");
    assert!(
        got == want,
        "fresh × calc's changed files, by path, have sections {got:?}, want {want:?}"
    );
    let want = files(&[("via/import/sheet/A1", "via/import/go/sheet/A1")]);
    let got = sections(PRICES, &go_test("import"), "csv/prices");
    assert!(
        got == want,
        "prices × import's changed files, by path, have sections {got:?}, want {want:?}"
    );
}

/// Go: TestViewRoot. The view finds the corpus root as the report does:
/// --root, relative to the current directory, or the nearest directory,
/// from the current one upward, that a registry names as its corpus root.
/// With none, it asks for --root.
#[test]
fn test_view_root() {
    let g = toy();
    let want = ok(&g, "step11", &["view", "--json"]);
    for (dir, root) in [("", "step11"), ("step11/cli", ""), ("step11/print", "..")] {
        let mut args = vec!["view", "--json"];
        if !root.is_empty() {
            args.extend(["--root", root]);
        }
        assert!(
            ok(&g, dir, &args) == want,
            "in {dir:?} with --root {root:?}, the model differs from step11's"
        );
    }
    fails(
        &g,
        "",
        1,
        &["view"],
        &[
            "hypercase view: no registry in testdata/hypercase/ names a directory from . upward as its corpus root, at the working tree.\nName the corpus root with --root, relative to the current directory, or run the view inside one.\n",
        ],
    );
}

/// Go: TestViewUsage. A command line view doesn't take exits 2, and a
/// revision that names no commit, a directory outside a repository, a
/// registry of a newer version, one of an older version, and an archive
/// whose outcome file has no outcome each exit 1, saying why. Go's advice
/// for the newer version runs go run with GOWORK=off; the port's runs
/// cargo, as RUN_HYPERCASE says.
#[test]
fn test_view_usage() {
    let g = toy();
    const USAGE: &str = "usage: hypercase view [--root dir] [--base rev] [--rev rev] [--json]\n";
    const NO_ARGS: &str =
        "name the revision to compare with --base, or the one to show with --rev.";
    fails(
        &g,
        "step11",
        2,
        &["view", "HEAD"],
        &[&format!(
            "hypercase view takes no arguments, and was given 1; {NO_ARGS}\n{USAGE}"
        )],
    );
    fails(
        &g,
        "step11",
        2,
        &["view", "HEAD", "--json"],
        &[&format!(
            "hypercase view takes no arguments, and was given 2; {NO_ARGS}\n{USAGE}"
        )],
    );
    fails(
        &g,
        "step11",
        2,
        &["view", "--nope"],
        &[&format!(
            "hypercase view: unknown flag: --nope\n{}",
            usage_of(&["view"])
        )],
    );
    fails(
        &g,
        "step11",
        2,
        &["view", "--json=maybe"],
        &[r#"hypercase view: invalid argument "maybe" for "--json" flag: "#],
    );
    for (args, rev) in [
        (["view", "--rev", "nope"], "nope"),
        (["view", "--rev", "--all"], "--all"),
        (["view", "--base", "nope"], "nope"),
    ] {
        fails(
            &g,
            "step11",
            1,
            &args,
            &[&format!(
                "hypercase view: {rev} names no commit in this repository\n"
            )],
        );
    }
    let r = hypercase(&g, "step11", &["view", "-h"]);
    assert!(
        r.code == 0
            && r.stderr.is_empty()
            && r.stdout
                .contains("hypercase view [--root dir] [--base rev] [--rev rev] [--json]"),
        "view -h: exit {}, stdout {:?}, stderr {:?}",
        r.code,
        r.stdout,
        r.stderr
    );
    let outside = Repo { dir: temp_dir() };
    fails(
        &outside,
        "",
        1,
        &["view"],
        &["hypercase view: git rev-parse: fatal: not a git repository"],
    );
    write(
        &g,
        &files(&[(
            &reg_path("step11"),
            &format!(
                "{{\"version\": {}, \"corpusRoot\": \"step11\"}}\n",
                registry::VERSION + 1
            ),
        )]),
    );
    fails(
        &g,
        "step11",
        1,
        &["view"],
        &[&format!(
            "hypercase view: testdata/hypercase/go/step11/registry.json at the working tree has registry version {}, and this hypercase reads version {}.\nRun the view with the hypercase its {} requires, which reads it: run the same command as {}.\n",
            registry::VERSION + 1,
            registry::VERSION,
            WORKSPACE.rust,
            RUN_HYPERCASE.rust
        )],
    );
    let older = toy();
    older.write(&files(&[(
        &reg_path("step11"),
        &format!(
            "{{\"version\": {}, \"harness\": \".\"}}\n",
            registry::VERSION - 1
        ),
    )]));
    fails(
        &older,
        "step11",
        1,
        &["view"],
        &[&format!(
            "hypercase view: testdata/hypercase/go/step11/registry.json at the working tree has registry version {}, and this hypercase reads version {}.\n",
            registry::VERSION - 1,
            registry::VERSION
        )],
    );
    let bad = Repo::new();
    write(
        &bad,
        &module(&[(
            "bad",
            "An input whose hypercase's outcome file holds no outcome.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nbogus\n",
        )]),
    );
    fails(
        &bad,
        "",
        1,
        &["view"],
        &[
            "hypercase view: testdata/sheet/bad.txtar at the working tree: out/calc/go/outcome: an outcome starts with its state",
        ],
    );
    g.commit("a newer registry");
    fails(
        &g,
        "step11",
        1,
        &["view", "--rev", "HEAD"],
        &[
            "Run the view from HEAD's hypercase, which reads it: in a checkout of HEAD, run the same command",
        ],
    );
}

/// Go: TestViewCorpusDirRefused. A registry that names a corpus's directory
/// registration refuses, as a suite's corpus or a format's directory,
/// can't be read, and the view says so, though an archive is there for it
/// to show. The names checks and hypercase are reserved.
#[test]
fn test_view_corpus_dir_refused() {
    type Edit = fn(&mut Registry, &str);
    let table: [(&str, Edit, &str); 4] = [
        (
            "Sheet",
            |r, dir| {
                r.suites[0].corpora = strings(&[dir]);
                r.suites[0].paths = vec![Path {
                    corpus: dir.to_owned(),
                    ..Path::default()
                }];
            },
            r#"the suite calc runs over the corpus "Sheet", where a corpus's directory has a name that follows the naming rule"#,
        ),
        (
            "Sheet",
            |r, dir| r.formats = vec![registry_format(dir, "A sheet.", m_sheet(), Vec::new())],
            r#"the format m.Sheet (example.com/m.Sheet) declares the directory "Sheet", where a corpus's directory has a name that follows the naming rule"#,
        ),
        (
            "checks",
            |r, dir| r.formats = vec![registry_format(dir, "A sheet.", m_sheet(), Vec::new())],
            r#"the format m.Sheet (example.com/m.Sheet) declares the directory "checks", where"#,
        ),
        (
            "hypercase",
            |r, dir| r.formats = vec![registry_format(dir, "A sheet.", m_sheet(), Vec::new())],
            r#"the format m.Sheet (example.com/m.Sheet) declares the directory "hypercase", where"#,
        ),
    ];
    for (dir, edit, want) in table {
        let mut reg = module_registry();
        edit(&mut reg, dir);
        let mut tree = BTreeMap::from([
            (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
            (reg_path("."), reg_in(".", &reg)),
        ]);
        // testdata/hypercase/ is the registries' directory, where no
        // archive is.
        if dir != archive::REGISTRIES_DIR {
            tree.insert(
                format!("testdata/{dir}/x.txtar"),
                "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n".to_owned(),
            );
        }
        with_tests(&mut tree, ".");
        let g = Repo::new();
        write(&g, &tree);
        fails(
            &g,
            "",
            1,
            &["view"],
            &[&format!(
                "hypercase view: testdata/hypercase/go/_top/registry.json at the working tree can't be read: {want}"
            )],
        );
    }
}

/// Go: TestViewLock. The view of the working tree, find, which reads it as
/// the view does, and sections read each archive's files in the harness
/// directories under the corpus root's lock, shared, so each waits while an
/// update, which takes it exclusively, writes them: while the test has the
/// lock exclusively, each is still running a second later, and finishes
/// once the test releases it. A view of a commit, whose files no update
/// writes, takes no lock, and finishes while the test has it.
#[test]
fn test_view_lock() {
    let g = Repo::new();
    write(
        &g,
        &module(&[(
            "x",
            "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
        )]),
    );
    g.commit("x");
    let lock = root::lock_in(&g.dir);
    // Runs hypercase with args on a thread of its own while the test has
    // the lock exclusively, and returns its result if it ends within
    // `wait`, or else its result once the test has released the lock.
    let under_lock = |args: &[&str], wait: Duration| {
        let taken = rootlock::exclusive(&lock).unwrap_or_else(|err| panic!("{err}"));
        std::thread::scope(|s| {
            let (done, finished) = mpsc::channel();
            let g = &g;
            s.spawn(move || {
                let _ = done.send(hypercase(g, "", args));
            });
            let early = finished.recv_timeout(wait).ok();
            drop(taken);
            let late = match early {
                None => finished.recv().ok(),
                Some(_) => None,
            };
            (early, late)
        })
    };
    for args in [
        &["view", "--json"][..],
        &["find", "sheet/x"],
        &["sections", "testdata/sheet/x.txtar"],
    ] {
        let (early, late) = under_lock(args, Duration::from_secs(1));
        if let Some(r) = early {
            panic!(
                "hypercase {} ran to its end while the test had the lock exclusively: exit {}\n{}",
                args.join(" "),
                r.code,
                r.stderr
            );
        }
        let r = late.expect("the command's result");
        assert!(
            r.code == 0,
            "hypercase {} failed once the test released the lock: exit {}\n{}",
            args.join(" "),
            r.code,
            r.stderr
        );
    }
    let (early, _) = under_lock(
        &["view", "--json", "--rev", "HEAD"],
        Duration::from_secs(60),
    );
    let Some(r) = early else {
        panic!("hypercase view --rev HEAD waited a minute for the lock the test has");
    };
    assert!(
        r.code == 0,
        "hypercase view --rev HEAD failed: exit {}\n{}",
        r.code,
        r.stderr
    );
}

/// Go: TestViewDeterministic. One revision gives the same model and the
/// same page, byte for byte, however often it is read. The odd module's is
/// read ten times, since what map order would move there, the depths of a
/// cycle of morphisms, could come out the same a few times by chance.
#[test]
fn test_view_deterministic() {
    let (g, odd) = (toy(), odd_module());
    for (g, dir, times) in [(&g, "step11", 3), (&odd, "", 10)] {
        for args in [&["view", "--json"][..], &["view"]] {
            let first = ok(g, dir, args);
            for _ in 1..times {
                assert!(
                    ok(g, dir, args) == first,
                    "hypercase {} gave other bytes the second time",
                    args.join(" ")
                );
            }
        }
    }
}

/// The types of the odd module: its format's, and the two stages a
/// cycle of morphisms goes between. Go: oddSheet, oddA and oddB, Go types.
fn odd_sheet() -> TypeName {
    type_name("m.Sheet", "sheets.example.com/m.Sheet")
}

/// Go: oddA.
fn odd_a() -> TypeName {
    type_name("m.A", "example.com/m.A")
}

/// Go: oddB.
fn odd_b() -> TypeName {
    type_name("m.B", "example.com/m.B")
}

/// The ID of the type node of a Go type that no name relates to another
/// language's type. Go: goNode.
fn go_node(t: &TypeName) -> String {
    format!("go:{}", t.path)
}

/// Writes `data` at the slash path `p` of the working tree, as it is:
/// bytes that aren't UTF-8, which [`Repo::write`] can't take, among them.
fn write_bytes(g: &Repo, p: &str, data: &[u8]) {
    let full = format!("{}/{p}", g.dir);
    std::fs::write(&full, data).unwrap_or_else(|err| panic!("{full}: {err}"));
}

/// A repository whose corpus has what the registries don't account for,
/// and what the model must have as it is: a hypercase's files of a test no
/// registry declares, in a harness directory; a gap naming a test none has;
/// a section no input or hypercase has; a section that isn't UTF-8; text that would end a script element, or open an HTML
/// comment, if it weren't escaped; hypercases whose outcomes contradict what
/// their inputs state, both ways, and one a gap marks; an inputs file's
/// range past its section's end; a hypercase with no outcome file, and one its
/// suite's probe skipped with an inputs file; and a cycle of morphisms, ab
/// and ba, which a run refuses but a registry records. Its suites have
/// probes, so a hypercase whose outcome says skipped ran nothing. Go: oddModule.
fn odd_module() -> Repo {
    let mut reg = module_registry();
    reg.formats = vec![registry_format("sheet", "A sheet.", odd_sheet(), Vec::new())];
    reg = consuming(reg, &odd_sheet());
    reg.suites[0].probe = Some(true);
    reg.suites[1].probe = Some(true);
    let morphism = |name: &str, from: TypeName, to: TypeName, before: &[&str]| Morphism {
        name: name.to_owned(),
        description: format!("Morphisms {}.", from.path),
        input: from,
        product: to,
        owned: true,
        corpora: strings(&["sheet"]),
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            morphisms: strings(before),
        }],
        outputs: Vec::new(),
        product_files: Vec::new(),
        ..Morphism::default()
    };
    reg.morphisms = vec![
        morphism("parse", odd_sheet(), odd_a(), &[]),
        morphism("ab", odd_a(), odd_b(), &["parse"]),
        morphism("ba", odd_b(), odd_a(), &["ab", "parse"]),
    ];
    // binary's input is the bytes ff fe, which stand in for this text
    // until the archive is written.
    const NOT_UTF8: &str = "NOT-UTF-8";
    let mut found = module(&[
        (
            "ghost",
            "An input with a test nobody declares.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/ghost/go/outcome --\nfailed\ncodes X1\n",
        ),
        (
            "gaps",
            "An input whose gap names no test.\n-- in/sheet/A1 --\n1\n-- gaps --\nnowhere/go Waits on sheets#9.\n-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\nskipped no formulas\n",
        ),
        (
            "html",
            "</script><script>alert(1)</script> and <!-- in a description.\n-- in/sheet/A1 --\n</script>\n-- nowhere/x --\n</style><!--\n-- out/calc/go/outcome --\npassed\n",
        ),
        (
            "binary",
            &format!(
                "An input that isn't UTF-8.\n-- in/sheet/A1 --\n{NOT_UTF8}\n-- out/calc/go/outcome --\npassed\n"
            ),
        ),
        (
            "loop",
            "A loop calc errs on, and passes.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- out/calc/go/outcome --\npassed\ncodes X2\nreads circular\n",
        ),
        (
            "loop-taken",
            "A loop calc evaluates, and fails on.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- out/calc/go/outcome --\nfailed\nreads circular\n",
        ),
        (
            "refused",
            "An input calc errs on and fails, though it states nothing.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nfailed\ncodes X3\n",
        ),
        (
            "loop-known",
            "A loop calc evaluates and fails on, as a known gap.\n-- in/sheet/A1 --\n=A1\n-- flaws --\ncircular\n-- gaps --\ncalc/go Errs on a loop. Waits on sheets#9.\n-- out/calc/go/failure --\nevaluated a loop\n-- out/calc/go/outcome --\nfailed\nreads circular\n",
        ),
        (
            "past-end",
            "An inputs file whose range ends past its section's last line.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1:1-90\n",
        ),
        (
            "no-outcome",
            "An input with a file and no outcome file.\n-- in/sheet/A1 --\n1\n-- out/calc/go/stdout.txt --\n1\n",
        ),
        (
            "idle",
            "An input the probe skipped, with an inputs file.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/inputs --\n",
        ),
    ]);
    found.insert(reg_path("."), reg_in(".", &reg));
    let g = Repo::new();
    write(&g, &found);
    // binary's archive, as write leaves it, with the stand-in.
    let binary = std::fs::read_to_string(format!("{}/testdata/sheet/binary.txtar", g.dir))
        .unwrap_or_else(|err| panic!("{err}"));
    let (before, after) = binary.split_once(NOT_UTF8).expect("binary's stand-in");
    write_bytes(
        &g,
        "testdata/sheet/binary.txtar",
        &[before.as_bytes(), b"\xff\xfe", after.as_bytes()].concat(),
    );
    g
}

/// The hypercase's inputs file's maps, or none.
fn maps(c: &view::Hypercase) -> &[view::Map] {
    c.inputs.as_deref().unwrap_or_default()
}

/// The model's problems, each as `<where>: <msg>`.
fn problem_lines(m: &Model) -> Vec<String> {
    m.problems
        .iter()
        .map(|p| format!("{}: {}", p.r#where, p.msg))
        .collect()
}

/// Go: TestViewOdd. The odd module's model has what its registries and
/// archives have, as they have it. The corpus's type is its format's,
/// not the raw input view calc consumes. On the cycle of morphisms, a
/// type's depth is what the walk from each type in turn, by ID, gives it.
/// The run fails a hypercase whose test's verdict says failed, but where a gap
/// marks it. A file of a test no registry declares is one no update
/// writes, so the view leaves it out, and the test has no hypercase. A section
/// that isn't UTF-8 is its bytes' base64, and those the loader
/// leaves out are dropped: one it can't place, a hypercase's with no outcome
/// file, and the inputs file of a hypercase that didn't run. A range past its
/// section's end says why it shows no lines. A problem says it is the
/// view's.
#[test]
fn test_view_odd() {
    let m = model(&odd_module(), "", &[]);
    assert!(
        m.corpora.len() == 1 && m.corpora[0].r#type == go_node(&odd_sheet()),
        "the corpora are {:?}, want one, sheet, of the type {}",
        m.corpora,
        go_node(&odd_sheet())
    );
    let depths: BTreeMap<String, usize> = m.types.iter().map(|t| (t.id.clone(), t.depth)).collect();
    let want = BTreeMap::from([
        (go_node(&odd_a()), 2),
        (go_node(&odd_b()), 1),
        (go_node(&odd_sheet()), 0),
    ]);
    assert!(
        depths == want,
        "the types' depths are {depths:?}, want {want:?}"
    );
    let mut failing = BTreeSet::new();
    for r in &m.corpora[0].rows {
        for c in &r.hypercases {
            if c.fails {
                failing.insert(format!("{} {}", r.input, c.test));
            }
        }
    }
    let want = BTreeSet::from([
        format!("sheet/loop-taken {}", go_test("calc")),
        format!("sheet/refused {}", go_test("calc")),
    ]);
    assert!(
        failing == want,
        "the hypercases the run fails are {failing:?}, want {want:?}"
    );
    let dropped = [
        ("html", "nowhere/x"),
        ("no-outcome", "out/calc/go/stdout.txt"),
        ("idle", "out/calc/go/inputs"),
    ];
    let mut errs = Vec::new();
    for a in &m.archives {
        for sec in &a.sections {
            let data = if sec.base64 {
                base64::decode(&sec.data)
                    .unwrap_or_else(|| panic!("{}'s {} isn't base64", a.name, sec.name))
            } else {
                sec.data.as_bytes().to_vec()
            };
            if a.name == "binary"
                && sec.name == "in/sheet/A1"
                && (!sec.base64 || data != b"\xff\xfe\n")
            {
                errs.push(format!(
                    "binary's in/sheet/A1 is {sec:?}, want the base64 of its bytes"
                ));
            }
            if sec.base64 && std::str::from_utf8(&data).is_ok() {
                errs.push(format!(
                    "{}'s {} is base64, and its bytes are UTF-8",
                    a.name, sec.name
                ));
            }
            let want = dropped.contains(&(a.name.as_str(), sec.name.as_str()));
            if sec.dropped != want {
                errs.push(format!(
                    "{}'s {} is dropped: {}, want {want}",
                    a.name, sec.name, sec.dropped
                ));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    let mut bad = Vec::new();
    for r in &m.corpora[0].rows {
        for c in &r.hypercases {
            for mp in maps(c) {
                for rg in &mp.ranges {
                    if !rg.bad.is_empty() {
                        bad.push(format!("{} {} {}: {}", r.input, c.test, mp.path, rg.bad));
                    }
                }
            }
        }
    }
    let want = vec![format!(
        "sheet/past-end {} stdout.txt: in/sheet/A1 has 1 line",
        go_test("calc")
    )];
    assert!(bad == want, "the bad ranges are {bad:?}, want {want:?}");
    holds(
        "the problems",
        &problem_lines(&m).join("\n"),
        &[
            "testdata/hypercase/go/_top/sheet/ghost.hypercase/out/ghost/outcome: no update writes the member, by what the registries say, so the view leaves it out.",
            "testdata/sheet/html.txtar, nowhere/x: the view can't place the section in an input or a hypercase, and leaves it out.",
            "testdata/sheet/past-end.txtar, out/calc/inputs: the inputs file maps stdout.txt to in/sheet/A1:1-90, and in/sheet/A1 has 1 line, so the view shows no lines of the range.",
        ],
    );
}

/// Go: TestViewOneTypeTwoCorpora. Two packages' registries that give one
/// type as the type of two corpora's formats, which no package's own
/// registration can, give one type node, of the corpus first by directory,
/// here sheet, and the other corpus no type. Today's behavior: such
/// registries should be refused (hypercase#59), and until then the view
/// can't show both.
#[test]
fn test_view_one_type_two_corpora() {
    let mut reg = module_registry();
    reg.formats = vec![registry_format("sheet", "A sheet.", odd_sheet(), Vec::new())];
    reg = consuming(reg, &odd_sheet());
    let mut other = module_registry();
    other.root_package = false;
    other.formats = vec![registry_format(
        "sheet2",
        "Another sheet.",
        odd_sheet(),
        Vec::new(),
    )];
    other.suites = vec![Suite {
        name: "count".to_owned(),
        description: "Counts.".to_owned(),
        consumes: odd_sheet(),
        corpora: strings(&["sheet2"]),
        paths: vec![Path {
            corpus: "sheet2".to_owned(),
            morphisms: Vec::new(),
        }],
        probe: Some(false),
        outputs: Vec::new(),
        ..Suite::default()
    }];
    let mut found = module(&[(
        "one",
        "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
    )]);
    found.insert(reg_path("."), reg_in(".", &reg));
    with_tests(&mut found, "b");
    found.insert(reg_path("b"), reg_in(".", &other));
    found.insert(
        "testdata/sheet2/two.txtar".to_owned(),
        mapped("Another sheet.\n-- in/sheet2/A1 --\n1\n-- out/count/go/outcome --\npassed\n"),
    );
    let g = Repo::new();
    write(&g, &found);
    let m = model(&g, "", &[]);
    let types: Vec<String> = m
        .types
        .iter()
        .map(|t| format!("{} of {}", t.id, t.corpus))
        .collect();
    let corpora: Vec<String> = m
        .corpora
        .iter()
        .map(|c| format!("{} of {}", c.name, c.r#type))
        .collect();
    let want = vec![format!("{} of sheet", go_node(&odd_sheet()))];
    assert!(types == want, "the types are {types:?}, want {want:?}");
    let want = vec![
        format!("sheet of {}", go_node(&odd_sheet())),
        "sheet2 of ".to_owned(),
    ];
    assert!(
        corpora == want,
        "the corpora are {corpora:?}, want {want:?}"
    );
    check_references(&m);
}

/// Go: TestViewFlawTwoLanguages. A flaw that a Go and a Rust package of one
/// directory, the workspace's root, both register gives that directory
/// once among its packages, as the view gives packages by directory.
#[test]
fn test_view_flaw_two_languages() {
    let mut files = module(&[("x", "An input.\n-- out/calc/go/outcome --\npassed\n")]);
    let other = Registry {
        update: m_update(),
        root_package: true,
        flaws: module_registry().flaws,
        ..Registry::default()
    };
    files.insert(
        registry::path_of(LANG.rust, &dir_at(".")),
        reg_in(".", &other),
    );
    let g = Repo::new();
    write(&g, &files);
    let m = model(&g, "", &[]);
    assert!(
        m.flaws.len() == 1 && m.flaws[0].name == "circular" && m.flaws[0].packages == ["."],
        "the flaws are {:?}, want circular, of the package . alone",
        m.flaws
    );
    check_references(&m);
}

/// Go: TestViewReferences. Every hypercase of the model is of a test the model
/// has and its corpus shows, in the corpus's test order, and its outcome
/// file, its files, its product's, its inputs file and the sections its
/// ranges point into are sections of its archive; every morphism goes
/// between types the model has, every suite consumes one, and every path
/// names morphisms; every owner and user is a package; and each test's
/// end states count each of its hypercases once. It is true of the toy, the
/// report's sheets fixture, and a corpus with what no registry accounts
/// for.
#[test]
fn test_view_references() {
    let (fixture, _, b) = sheets();
    let models = [
        ("toy", model(&toy(), "step11", &[])),
        ("fixture", model(&fixture, "step09", &["--rev", &b])),
        ("odd", model(&odd_module(), "", &[])),
    ];
    cases(models.iter().map(|(name, m)| {
        let f: Box<dyn FnOnce()> = Box::new(move || check_references(m));
        ((*name).to_owned(), f)
    }));
}

/// Fails the test unless the model's references are sound, as
/// [`test_view_references`] says. Go: checkReferences.
#[track_caller]
fn check_references(m: &Model) {
    let types: BTreeSet<&str> = m.types.iter().map(|t| t.id.as_str()).collect();
    let pkgs: BTreeSet<&str> = m.packages.iter().map(|p| p.dir.as_str()).collect();
    let decls: BTreeMap<&str, &view::Test> = m.tests.iter().map(|c| (c.name.as_str(), c)).collect();
    let sections: BTreeMap<&str, BTreeSet<&str>> = m
        .archives
        .iter()
        .map(|a| {
            (
                a.path.as_str(),
                a.sections.iter().map(|s| s.name.as_str()).collect(),
            )
        })
        .collect();
    let mut errs = Vec::new();
    let is_pkg = |errs: &mut Vec<String>, what: String, dir: &str| {
        if !dir.is_empty() && !pkgs.contains(dir) {
            errs.push(format!("{what} is {dir}, which is no package of the model"));
        }
    };
    let mut present: BTreeMap<&str, usize> = BTreeMap::new(); // test → its hypercases that exist
    let empty = BTreeSet::new();
    for cp in &m.corpora {
        if !cp.r#type.is_empty() && !types.contains(cp.r#type.as_str()) {
            errs.push(format!(
                "corpus {} is of the type {}, which the model doesn't have",
                cp.name, cp.r#type
            ));
        }
        for tr in &cp.perturbations {
            is_pkg(
                &mut errs,
                format!("perturbation {}'s owner", tr.name),
                &tr.owner,
            );
        }
        let mut at = BTreeMap::new();
        for (i, n) in cp.tests.iter().enumerate() {
            at.insert(n.as_str(), i);
            if !decls.contains_key(n.as_str()) {
                errs.push(format!(
                    "corpus {} shows the test {n}, which the model doesn't have",
                    cp.name
                ));
            }
        }
        for r in &cp.rows {
            let secs = match sections.get(r.archive.as_str()) {
                Some(s) => s,
                None => {
                    errs.push(format!(
                        "input {} is in {}, which the model has no archive of",
                        r.input, r.archive
                    ));
                    &empty
                }
            };
            let mut last: Option<usize> = None;
            for hc in &r.hypercases {
                let i = at.get(hc.test.as_str()).copied();
                match i {
                    None => errs.push(format!(
                        "hypercase {} {} is of a test corpus {} doesn't show",
                        r.input, hc.test, cp.name
                    )),
                    Some(i) if last.is_some_and(|l| i <= l) => errs.push(format!(
                        "hypercase {} {} is out of its corpus's test order",
                        r.input, hc.test
                    )),
                    Some(_) => {}
                }
                // Go's index of a test the corpus doesn't show is 0.
                last = Some(i.unwrap_or(0));
                if !hc.present {
                    continue;
                }
                *present.entry(hc.test.as_str()).or_default() += 1;
                let out = format!("{}out/{}/", r.prefix, hc.test);
                let mut want = vec![format!("{out}{OUTCOME_FILE}")];
                for f in &hc.files {
                    want.push(format!("{out}{f}"));
                }
                for f in &hc.product {
                    want.push(format!("{}via/{}/{f}", r.prefix, hc.test));
                }
                if hc.inputs.is_some() {
                    want.push(format!("{out}{}", revmap::NAME));
                }
                for mp in maps(hc) {
                    for rg in &mp.ranges {
                        want.push(rg.section.clone());
                    }
                }
                for s in &want {
                    if !secs.contains(s.as_str()) {
                        errs.push(format!(
                            "hypercase {} {} names the section {s}, which {} doesn't have",
                            r.input, hc.test, r.archive
                        ));
                    }
                }
            }
        }
    }
    for c in &m.tests {
        if !c.from.is_empty()
            && (!types.contains(c.from.as_str()) || !types.contains(c.to.as_str()))
        {
            errs.push(format!(
                "morphism {} goes from {} to {}, which the model doesn't have both of",
                c.name, c.from, c.to
            ));
        }
        if c.kind == view::MORPHISM && c.from.is_empty() {
            errs.push(format!("morphism {} goes from no type", c.name));
        }
        if c.kind == view::SUITE && !types.contains(c.consumes.as_str()) {
            errs.push(format!(
                "suite {} consumes {}, which the model doesn't have",
                c.name,
                quote(&c.consumes)
            ));
        }
        is_pkg(&mut errs, format!("test {}'s owner", c.name), &c.owner);
        for u in &c.users {
            is_pkg(&mut errs, format!("a user of {}", c.name), u);
        }
        let corpora = &c.corpora;
        for p in c.paths.as_deref().unwrap_or_default() {
            if !corpora.contains(&p.corpus) {
                errs.push(format!(
                    "test {} has a path from {}, which it doesn't run over",
                    c.name, p.corpus
                ));
            }
            for l in &p.morphisms {
                if decls
                    .get(l.as_str())
                    .is_none_or(|d| d.kind != view::MORPHISM)
                {
                    errs.push(format!(
                        "test {}'s path from {} names {l}, which is no morphism of the model",
                        c.name, p.corpus
                    ));
                }
            }
        }
        let n: usize = c.end_states.iter().map(|es| es.hypercases).sum();
        let has = present.get(c.name.as_str()).copied().unwrap_or(0);
        if n != has {
            errs.push(format!(
                "test {}'s end states count {n} hypercases, and it has {has}",
                c.name
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Go: TestViewPage. The page is one HTML document whose elements all
/// close, which has the model as JSON, decoding to what --json writes, and
/// loads nothing: its one link is its icon, hypercase's mark as a data URL,
/// and no url() but one of a fragment of the page. Text that would end the
/// element the model is in, or open a comment, is escaped in it.
#[test]
fn test_view_page() {
    let repos = [("toy", toy(), "step11"), ("odd", odd_module(), "")];
    cases(repos.iter().map(|(name, g, dir)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let page = ok(g, dir, &["view"]);
            assert!(
                page.starts_with("<!doctype html>\n") && page.ends_with("</html>\n"),
                "the page is not one HTML document:\n{}",
                head(&page, 300)
            );
            let (n, m) = (
                page.matches("</script>").count(),
                page.matches("</style>").count(),
            );
            assert!(
                n == 3 && m == 1,
                "the page ends {n} script elements and {m} style elements, and has 3 and 1"
            );
            let n = page.matches(ICON_LINK.as_str()).count();
            assert!(n == 1, "the page has its icon link {n} times, want once");
            let rest = page.replacen(ICON_LINK.as_str(), "", 1);
            lacks(
                "the page",
                &rest,
                &[
                    " src=",
                    "<link",
                    "@import",
                    "fetch(",
                    "XMLHttpRequest",
                    "<iframe",
                    "<!--",
                ],
            );
            let url = Regex::new(r#"url\(\s*['"]?[^#'"\s]"#).expect("a regexp");
            if let Some(u) = url.find(&rest) {
                panic!(
                    "the page loads through {:?}; a url() names only a fragment of the page",
                    u.as_str()
                );
            }
            const OPEN: &str = r#"<script type="application/json" id="model">"#;
            let (_, embedded) = page.split_once(OPEN).expect("the page has no model");
            let embedded = &embedded[..embedded.find("</script>").expect("the model ends")];
            let from_page: serde_json::Value = serde_json::from_str(embedded)
                .unwrap_or_else(|err| panic!("the page's model doesn't decode: {err}"));
            let from_json: serde_json::Value =
                serde_json::from_str(&ok(g, dir, &["view", "--json"]))
                    .unwrap_or_else(|err| panic!("{err}"));
            assert!(
                from_page == from_json,
                "the page's model differs from what view --json writes"
            );
            check_elements(&page);
        });
        ((*name).to_owned(), f)
    }));
}

/// The index in a tag, from just after its `<`, of the `>` that ends it,
/// outside a quoted attribute value.
fn tag_end(tag: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in tag.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '>') => return Some(i),
            (None, _) => {}
        }
    }
    None
}

/// The attributes of a start tag, after its name: each name, with its
/// value, quoted or not, or "" for none.
fn attributes(mut s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    loop {
        s = s.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '/');
        if s.is_empty() {
            return out;
        }
        let end = s
            .find(|c: char| c.is_ascii_whitespace() || c == '=' || c == '/')
            .unwrap_or(s.len());
        let name = &s[..end];
        s = s[end..].trim_start();
        let Some(rest) = s.strip_prefix('=') else {
            out.push((name, ""));
            continue;
        };
        let rest = rest.trim_start();
        let value;
        match rest.chars().next() {
            Some(q @ ('"' | '\'')) => {
                let close = rest[1..].find(q).map_or(rest.len(), |i| i + 1);
                value = &rest[1..close];
                s = rest.get(close + 1..).unwrap_or("");
            }
            _ => {
                let end = rest
                    .find(|c: char| c.is_ascii_whitespace())
                    .unwrap_or(rest.len());
                value = &rest[..end];
                s = &rest[end..];
            }
        }
        out.push((name, value));
    }
}

/// Reads a page's elements, with its scripts' and style sheets' text left
/// out, and fails unless each closes in order and the page has the
/// elements its script renders into. Go reads the page with encoding/xml,
/// in its HTML mode; this reads its tags alone, which is as much of it as
/// the test needs, as hypercase takes no HTML parser as a dependency for
/// one test. Go: checkElements.
#[track_caller]
fn check_elements(page: &str) {
    let body = Regex::new(r"(?s)(<(script|style)[^>]*>).*?(</(script|style)>)")
        .expect("a regexp")
        .replace_all(page, "$1$3");
    const VOID: [&str; 4] = ["meta", "link", "br", "input"];
    let mut stack: Vec<&str> = Vec::new();
    let mut ids = BTreeSet::new();
    let mut rest: &str = &body;
    while let Some(i) = rest.find('<') {
        rest = &rest[i + 1..];
        let end = tag_end(rest).unwrap_or_else(|| {
            panic!(
                "the page doesn't parse: a tag doesn't end: {}",
                head(rest, 80)
            )
        });
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with('!') || tag.starts_with('?') {
            continue; // the doctype
        }
        if let Some(name) = tag.strip_prefix('/') {
            let name = name.trim();
            if stack.last() != Some(&name) {
                panic!("the page closes {name} where {stack:?} is open");
            }
            stack.pop();
            continue;
        }
        let split = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag.len());
        let (name, attrs) = tag.split_at(split);
        for (k, v) in attributes(attrs) {
            if k == "id" {
                ids.insert(v.to_owned());
            }
        }
        if !VOID.contains(&name) {
            stack.push(name);
        }
        // <x/> opens and closes x, as encoding/xml reads it, so a void
        // element written so closes what it never opened.
        if tag.ends_with('/') {
            if stack.last() != Some(&name) {
                panic!("the page closes {name} where {stack:?} is open");
            }
            stack.pop();
        }
    }
    assert!(stack.is_empty(), "the page leaves {stack:?} open");
    let missing: Vec<&str> = [
        "top",
        "controls",
        "matrix",
        "legend",
        "hypercase",
        "hypercase-body",
        "pop",
        "model",
        "files",
    ]
    .into_iter()
    .filter(|id| !ids.contains(*id))
    .collect();
    assert!(
        missing.is_empty(),
        "the page has no element with the ids {missing:?}"
    );
}

/// check_elements fails a void element written `<link/>`, as Go's
/// encoding/xml check does: the slash closes an element the page never
/// opened.
#[test]
#[should_panic(expected = "the page closes link where [\"html\", \"head\"] is open")]
fn test_check_elements_void_closed() {
    check_elements("<html><head><link rel=\"icon\"/></head></html>");
}

/// check_elements names a tag that doesn't end by the 80 characters after
/// its `<`, though the 80th byte falls inside a character.
#[test]
#[should_panic(expected = "the page doesn't parse: a tag doesn't end: div aaa")]
fn test_check_elements_tag_unended() {
    check_elements(&format!("<div {}\u{b7}", "a".repeat(75)));
}

/// Go: TestViewChecks. A package's checks are those its registry lists,
/// each with its committed findings. One whose findings file the loader
/// can't parse is unread, with the problem that says why in the view's
/// words.
#[test]
fn test_view_checks() {
    let g = Repo::new();
    write(
        &g,
        &findings_module(
            &[
                check("codes", "Counts codes."),
                check("loops", "Counts loops."),
            ],
            &[
                ("codes".to_owned(), "X1\nX2\n".to_owned()),
                ("loops".to_owned(), "X2\nX1\n".to_owned()),
            ],
        ),
    );
    let m = model(&g, "", &[]);
    assert!(
        m.packages.len() == 1,
        "the packages are {:?}, want one",
        m.packages
    );
    let got: Vec<(&str, Option<&[String]>, bool)> = m.packages[0]
        .checks
        .iter()
        .map(|c| (c.name.as_str(), c.findings.as_deref(), c.read))
        .collect();
    let codes = strings(&["X1", "X2"]);
    let want = vec![("codes", Some(&codes[..]), true), ("loops", None, false)];
    assert!(
        got == want,
        "the package's checks are {got:?}, want {want:?}"
    );
    let want = view::Problem {
        r#where: "testdata/hypercase/go/_top/checks/loops.txt".to_owned(),
        msg: "the findings file isn't as an update writes it: line 2 sorts before line 1. So the view shows none of the check's findings here.".to_owned(),
        ..view::Problem::default()
    };
    assert!(m.problems == [want], "the problems are {:?}", m.problems);
}

/// Go: TestViewLockFile. An editor's lock file in the working tree, a
/// dangling link named .#<name>.txtar, and a copy of a file's metadata,
/// ._<name>.txtar, have names Go ignores, so the view passes over them, as
/// the run does, and shows the one archive.
#[test]
fn test_view_lock_file() {
    let g = Repo::new();
    write(
        &g,
        &module(&[(
            "loop",
            "A loop.\n-- in/sheet/A1 --\n=A1\n-- out/calc/go/outcome --\npassed\n",
        )]),
    );
    let link = format!("{}/testdata/sheet/.#loop.txtar", g.dir);
    std::os::unix::fs::symlink("someone@host.1234:1700000000", &link)
        .unwrap_or_else(|err| panic!("{link}: {err}"));
    write(
        &g,
        &files(&[(
            "testdata/sheet/._loop.txtar",
            "Metadata.\n-- out/calc/go/outcome --\nfailed\n",
        )]),
    );
    let m = model(&g, "", &[]);
    let paths: Vec<&str> = m.archives.iter().map(|a| a.path.as_str()).collect();
    let want = ["testdata/sheet/loop.txtar"];
    assert!(
        paths == want && m.problems.is_empty(),
        "the view shows the archives {paths:?}, with the problems {:?}; want {want:?}, and none",
        m.problems
    );
}

/// Go has no counterpart. The view of a workspace that is a Go module too,
/// by [`go_module`], takes Go's registry as any other: Go's test file
/// matches its patterns, so it is no stale registry. The view shows its
/// package, and no problem.
#[test]
fn test_view_go_module() {
    let g = Repo::new();
    write(&g, &go_module());
    let m = model(&g, "", &[]);
    let got: Vec<(&str, &str)> = m
        .packages
        .iter()
        .map(|p| (p.dir.as_str(), p.registry.as_str()))
        .collect();
    let want = [(".", "testdata/hypercase/go/_top/registry.json")];
    assert!(
        got == want && m.problems.is_empty(),
        "the view shows the packages {got:?}, with the problems {:?}; want {want:?}, and none",
        m.problems
    );
}

/// The text of linked text, less its links. Go: plainText, and plainGap,
/// the same function, for a gap's text.
fn plain_text(t: &view::Text) -> String {
    t.0.iter().map(|s| s.text.as_str()).collect()
}

/// Go: TestViewUsedMorphism. A morphism no registry owns, which two
/// packages use, each over its own corpus, runs over both, with both
/// packages' paths, and its users, in their packages' order, list the rest
/// of its declaration alike. A package runs, writes and judges only the
/// tests it owns, so no update writes such a morphism's hypercases: it has
/// none, and the view predicts each end state it could reach with no hypercase
/// of it, stopped at the morphism before it on one package's path among
/// them.
#[test]
fn test_view_used_morphism() {
    let sheet2 = type_name("m.Sheet2", "example.com/m.Sheet2");
    let used = |corpus: &str, before: &[&str]| Morphism {
        name: "resolve".to_owned(),
        description: "Resolves a sheet.".to_owned(),
        input: odd_sheet(),
        product: odd_a(),
        corpora: strings(&[corpus]),
        paths: vec![Path {
            corpus: corpus.to_owned(),
            morphisms: strings(before),
        }],
        outputs: Vec::new(),
        product_files: Vec::new(),
        ..Morphism::default()
    };
    let mut reg = module_registry();
    reg.formats = vec![registry_format("sheet", "A sheet.", odd_sheet(), Vec::new())];
    reg.morphisms = vec![used("sheet", &[])];
    reg = consuming(reg, &odd_sheet());
    let mut other = module_registry();
    other.root_package = false;
    other.formats = vec![registry_format(
        "sheet2",
        "Another sheet.",
        sheet2.clone(),
        Vec::new(),
    )];
    other.suites = Vec::new();
    other.morphisms = vec![
        Morphism {
            name: "convert".to_owned(),
            description: "Converts.".to_owned(),
            input: sheet2,
            product: odd_sheet(),
            owned: true,
            corpora: strings(&["sheet2"]),
            paths: vec![Path {
                corpus: "sheet2".to_owned(),
                morphisms: Vec::new(),
            }],
            outputs: vec![Output {
                pattern: "error.txt".to_owned(),
                description: "Why not.".to_owned(),
                inputs: INPUTS_ALL.to_owned(),
            }],
            product_files: Vec::new(),
            ..Morphism::default()
        },
        used("sheet2", &["convert"]),
    ];
    let mut found = module(&[(
        "one",
        "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
    )]);
    found.insert(reg_path("."), reg_in(".", &reg));
    with_tests(&mut found, "b");
    found.insert(reg_path("b"), reg_in(".", &other));
    found.insert(
        "testdata/sheet2/two.txtar".to_owned(),
        mapped(
            "Another sheet.\n-- in/sheet2/A1 --\nx\n-- out/convert/go/error.txt --\nno\n-- out/convert/go/outcome --\npassed\n",
        ),
    );
    let g = Repo::new();
    write(&g, &found);
    let m = model(&g, "", &[]);
    check_references(&m);
    let c = m
        .tests
        .iter()
        .find(|c| c.name == go_test("resolve"))
        .expect("the model has no test resolve");
    let want = strings(&["sheet", "sheet2"]);
    assert!(
        c.corpora == want,
        "resolve runs over {:?}, want {want:?}",
        c.corpora
    );
    let want = vec![
        view::Path {
            corpus: "sheet".to_owned(),
            morphisms: Vec::new(),
        },
        view::Path {
            corpus: "sheet2".to_owned(),
            morphisms: vec![go_test("convert")],
        },
    ];
    assert!(
        c.paths.as_ref() == Some(&want),
        "resolve's paths are {:?}, want {want:?}",
        c.paths
    );
    let want = strings(&[".", "b"]);
    assert!(
        c.owner.is_empty() && c.users == want,
        "resolve's owner is {:?} and its users {:?}, want none and {want:?}",
        c.owner,
        c.users
    );
    let got = plain_text(&c.description);
    assert!(
        got == "Resolves a sheet.",
        "resolve's description is {got:?}, want its users'"
    );
    assert!(
        m.problems.is_empty(),
        "the problems are {:?}, want none",
        m.problems
    );
    for corpus in &m.corpora {
        for row in &corpus.rows {
            for hc in &row.hypercases {
                assert!(
                    !(hc.test == go_test("resolve") && hc.present),
                    "{} has a hypercase of resolve, which no update writes: {hc:?}",
                    row.input
                );
            }
        }
    }
    let stopped = c
        .end_states
        .iter()
        .find(|es| es.state == "stopped" && es.morphism == go_test("convert"));
    assert!(
        stopped.is_some_and(|es| es.basis == view::POSSIBLE && es.hypercases == 0),
        "resolve's end states are {:?}, want stopped convert possible, with no hypercase",
        c.end_states
    );
}

/// Go: TestViewStrayGap. A gap naming a test no registry lists, as a
/// mistyped name does, gives its test the corpus the gap lies in, and
/// reaches its own input alone; the corpus's other inputs are unreached,
/// as by a test that doesn't run over it.
#[test]
fn test_view_stray_gap() {
    let g = toy();
    const DIVIDE: &str = "step11/testdata/sheet/divide.txtar";
    let data = std::fs::read_to_string(jenny::fs::join(&[g.dir.as_str(), DIVIDE]))
        .unwrap_or_else(|err| panic!("{err}"));
    assert!(
        !data.contains("-- gaps --"),
        "divide.txtar has gaps already"
    );
    write(
        &g,
        &files(&[(
            DIVIDE,
            &format!("{data}-- gaps --\nevalute/go Waits on sheets#7.\n"),
        )]),
    );
    let m = model(&g, "step11", &[]);
    let evalute = go_test("evalute");
    let found = m.tests.iter().find(|c| c.name == evalute);
    assert!(
        found.is_some_and(|c| c.kind.is_empty() && c.corpora == strings(&["sheet"])),
        "the model's tests {:?}, want evalute, which no registry lists, over sheet",
        m.tests
    );
    let matrix = m.matrix.as_ref().expect("the model has a matrix");
    let at = matrix
        .tests
        .iter()
        .position(|t| *t == evalute)
        .expect("the matrix has evalute");
    let mut errs = Vec::new();
    for rg in &matrix.rows {
        for input in &rg.inputs {
            if input.corpus != "sheet" {
                continue;
            }
            let want = if input.archive == DIVIDE {
                ""
            } else {
                view::NOT_RUN
            };
            let got = &input.cases[at].unreached;
            if got != want {
                errs.push(format!(
                    "{} × evalute: unreached {got:?}, want {want:?}",
                    input.name
                ));
            }
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Go: TestViewUnownedMorphismNoCorpus. A morphism no package owns,
/// which every registry that uses it lists over no corpus, is a test over a
/// list of no corpora, not over none, as the page reads it.
#[test]
fn test_view_unowned_morphism_no_corpus() {
    let g = toy();
    let mut edits = BTreeMap::new();
    for p in [
        reg_path("step11"),
        reg_path("step11/cli"),
        reg_path("step11/print"),
    ] {
        let data = std::fs::read_to_string(jenny::fs::join(&[g.dir.as_str(), &p]))
            .unwrap_or_else(|err| panic!("{p}: {err}"));
        let mut reg: serde_json::Value =
            serde_json::from_str(&data).unwrap_or_else(|err| panic!("{p}: {err}"));
        let mut found = false;
        let morphisms = reg["morphisms"]
            .as_array_mut()
            .expect("a registry's morphisms");
        for l in morphisms.iter_mut() {
            if l["name"] == "import" {
                l["owned"] = serde_json::Value::Bool(false);
                l["corpora"] = serde_json::Value::Array(Vec::new());
                l["paths"] = serde_json::Value::Array(Vec::new());
                found = true;
            }
        }
        assert!(found, "{p} lists no morphism import");
        edits.insert(p, serde_json::to_string(&reg).expect("JSON"));
    }
    write(&g, &edits);
    let m = model(&g, "step11", &[]);
    let found = m.tests.iter().find(|c| c.name == go_test("import"));
    assert!(
        found.is_some_and(|c| c.owner.is_empty() && c.corpora.is_empty()),
        "the model's tests {:?}, want import, which no package owns, over a list of no corpora",
        m.tests
    );
}

/// The hypercases of the matrix's test `test`, of each input of the
/// archive `archive`.
fn cases_of<'m>(m: &'m Model, archive: &str, test: &str) -> Vec<&'m view::Case> {
    let matrix = m.matrix.as_ref().expect("the model has a matrix");
    let Some(at) = matrix.tests.iter().position(|t| t == test) else {
        return Vec::new();
    };
    matrix
        .rows
        .iter()
        .flat_map(|rg| &rg.inputs)
        .filter(|i| i.archive == archive)
        .map(|i| &i.cases[at])
        .collect()
}

/// Go: TestViewNotRunInputs. An inputs file an earlier run left beside a
/// hypercase that didn't run is among the hypercase's files, which the run fails, so
/// the page opens the hypercase to show it.
#[test]
fn test_view_not_run_inputs() {
    let g = toy();
    const OPEN_QUOTE: &str = "step11/testdata/csv/open-quote.txtar";
    let outcome = harness_file(&g, OPEN_QUOTE, "out/calc/go/outcome");
    if let Err(err) = read_member(&g, &outcome) {
        panic!("open-quote × calc has no outcome file to put an inputs file beside: {err}");
    }
    write(&g, &files(&[(
        &harness_file(&g, OPEN_QUOTE, "out/calc/go/inputs"),
        "",
    )]));
    let m = model(&g, "step11", &[]);
    let calc = go_test("calc");
    for c in &m.corpora {
        for r in &c.rows {
            if r.input != "csv/open-quote" {
                continue;
            }
            for hc in &r.hypercases {
                assert!(
                    hc.test != calc || hc.files.iter().any(|f| f == revmap::NAME),
                    "open-quote × calc's files {:?}, want its inputs file among them",
                    hc.files
                );
            }
        }
    }
    for h in cases_of(&m, OPEN_QUOTE, &calc) {
        let mb = h.members[0].as_ref().expect("a member of the base");
        assert!(
            mb.opens && mb.standing == view::STAND_STOPPED,
            "open-quote × calc's base {mb:?}, want stopped, and opened"
        );
    }
}

/// Go: TestViewNoProbeSkippedNoInputs. A hypercase whose outcome says skipped,
/// in a test that skips no hypercase, and that has no inputs file, is reported
/// as one a run runs, which has one, with why the run runs it.
#[test]
fn test_view_no_probe_skipped_no_inputs() {
    let g = toy();
    const LOOP: &str = "step11/testdata/csv/loop.txtar";
    let outcome = harness_file(&g, LOOP, "out/import/go/outcome");
    let inputs = harness_file(&g, LOOP, "out/import/go/inputs");
    let data = read_member(&g, &outcome);
    let has_inputs = read_member(&g, &inputs).is_ok();
    assert!(
        data.as_deref().is_ok_and(|d| d == b"passed\n") && has_inputs,
        "csv/loop × import's outcome isn't passed, or it has no inputs file"
    );
    write(&g, &files(&[(&outcome, "skipped no formulas\n")]));
    remove_member(&g, &inputs);
    let m = model(&g, "step11", &[]);
    const WANT: &str = "the hypercase is skipped, under a test that skips no input, so a run runs it, and it has no inputs file, which every hypercase a run runs has. So the view shows no ranges for its files.";
    let r#where = format!("{LOOP}, out/import/");
    assert!(
        m.problems
            .iter()
            .any(|p| p.r#where == r#where && p.msg == WANT),
        "no problem {WANT:?} of csv/loop × import among {:?}",
        m.problems
    );
}

/// Go: TestViewNoProbeSkipped. An outcome that says skipped in a test with
/// no probe, a morphism or a suite whose registry records none, is one the
/// run runs and fails: the hypercase is one the run fails, its member a hypercase,
/// and its inputs file one the run reads, not a file it fails, whose maps
/// the model has, and of which the loader records no problem.
#[test]
fn test_view_no_probe_skipped() {
    let table = [
        ("step11/testdata/csv/loop.txtar", "import", "passed"),
        ("step11/testdata/sheet/prices.txtar", "evaluate", "passed"),
    ];
    cases(table.into_iter().map(|(archive, test, from)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = toy();
            let id = TestId::new(test, LANG.go);
            let outcome = harness_file(
                &g,
                archive,
                &InputId::BASE.out(&id, OUTCOME_FILE).to_string(),
            );
            let inputs = InputId::BASE.out(&id, revmap::NAME).to_string();
            let data = read_member(&g, &outcome).unwrap_or_else(|err| panic!("{err}"));
            assert!(
                data == format!("{from}\n").as_bytes(),
                "{archive}'s {test} outcome isn't {}",
                quote(from)
            );
            write(&g, &files(&[(&outcome, "skipped no formulas\n")]));
            let m = model(&g, "step11", &[]);
            let mut found = false;
            for c in &m.corpora {
                for r in &c.rows {
                    for hc in &r.hypercases {
                        if r.archive == archive && r.prefix.is_empty() && hc.test == id.to_string()
                        {
                            found = true;
                            assert!(
                                hc.state == "skipped"
                                    && hc.fails
                                    && !hc.files.iter().any(|f| f == "inputs")
                                    && hc.inputs.is_some(),
                                "{hc:?}, want skipped, failed by the run, no inputs file among its files, and its inputs file's maps"
                            );
                        }
                    }
                }
            }
            assert!(found, "no such hypercase");
            for p in &m.problems {
                assert!(
                    !(p.r#where.starts_with(&format!("{archive}, "))
                        && p.r#where.contains(&inputs)),
                    "the loader records a problem of the hypercase's inputs file: {p:?}"
                );
            }
            for a in &m.archives {
                for sec in &a.sections {
                    assert!(
                        !(a.path == archive && sec.name == inputs && sec.dropped),
                        "the loader drops the hypercase's inputs file"
                    );
                }
            }
            for h in cases_of(&m, archive, &id.to_string()) {
                assert!(
                    h.members[0].as_ref().is_some_and(|mb| mb.standing == view::STAND_HYPERCASE)
                        && h.failed == 1
                        && h.na == 0,
                    "its hypercase {h:?}, want a hypercase the run fails"
                );
            }
        });
        (test.to_owned(), f)
    }));
}

/// A base whose gap under calc a `variant/*` line marks in its
/// hand-written variants: doubled commits the base's failure, and moved
/// another, with no line of its own. Go: sharedNegative.
const SHARED_NEGATIVE: &str = concat!(
    "A1 is a negative number.\n-- in/sheet/A1 --\n=-3\n",
    "-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n",
    "-- out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nfailed\n",
    "-- variant/doubled/about --\nB1 doubles A1.\n-- variant/doubled/in/sheet/B1 --\n=A1*2\n",
    "-- variant/doubled/out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\nfailed\n",
    "-- variant/moved/about --\nThe number is in B1.\n-- variant/moved/in/sheet/B1 --\n=-3\n-- variant/moved/delete --\nsheet/A1\n",
    "-- variant/moved/out/calc/go/failure --\ncalc failed: B1: unexpected \"-\"\n-- variant/moved/out/calc/go/inputs --\n-- variant/moved/out/calc/go/outcome --\nfailed\n",
);

/// Go: TestViewSharedGaps. The model shows a hand-written variant's hypercase
/// that a `variant/*` line of the base's marks as a known gap, with the
/// line's text, and the line the base's; one whose failure differs it shows
/// failing, with no gap; and a `variant/*` line that marks no hypercase, which
/// the run fails, is a problem, saying why: no variant commits the base's
/// failure, or the base commits none, its hypercase passing. A variant's hypercase
/// the model leaves out, with files and no outcome, shows no gap, and the
/// line that marks it by its failure isn't one that marks none.
#[test]
fn test_view_shared_gaps() {
    let dropped = filtered(
        SHARED_NEGATIVE,
        "^variant/moved/|^variant/doubled/out/calc/go/outcome$",
    );
    // doubled commits the base's failure, and an outcome that says
    // panicked, which the line doesn't mark.
    let burst = filtered(SHARED_NEGATIVE, "^variant/moved/").replacen(
        "-- variant/doubled/out/calc/go/outcome --\nfailed\n",
        "-- variant/doubled/out/calc/go/outcome --\npanicked\n",
        1,
    );
    // Today a variant's own line still shows its gap on a hypercase left out:
    // #161.
    let owned = dropped.replacen(
        "-- variant/doubled/about --",
        "-- variant/doubled/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --",
        1,
    );
    let g = Repo::new();
    write(
        &g,
        &module(&[
            ("negative", SHARED_NEGATIVE),
            (
                "lonely",
                "A1 is a negative number, with no variant.\n-- in/sheet/A1 --\n=-3\n-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n-- out/calc/go/failure --\ncalc failed: A1: unexpected \"-\"\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\nfailed\n",
            ),
            (
                "fixed",
                concat!(
                    "A1 is a positive number, which calc evaluates.\n-- in/sheet/A1 --\n3\n-- gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\nvariant/* calc/go A negative number is valid. Waits on sheets#3.\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n",
                    "-- variant/doubled/about --\nB1 doubles A1.\n-- variant/doubled/in/sheet/B1 --\n=A1*2\n-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\npassed\n",
                ),
            ),
            ("dropped", &dropped),
            ("burst", &burst),
            ("owned", &owned),
        ]),
    );
    let m = model(&g, "", &[]);
    let calc = go_test("calc");
    let mut got = BTreeMap::new();
    for r in &m.corpora[0].rows {
        for c in &r.hypercases {
            if c.test == calc {
                got.insert(
                    r.input.clone(),
                    format!(
                        "gap {} knownGap {} shared {} fails {}",
                        quote(&plain_text(&c.gap)),
                        c.known_gap,
                        c.shared,
                        c.fails
                    ),
                );
            }
        }
    }
    let text = quote("A negative number is valid. Waits on sheets#3.");
    let gap = |known: bool| format!("gap {text} knownGap {known} shared false fails {}", !known);
    let want: BTreeMap<String, String> = [
        ("sheet/burst", gap(true)),
        (
            "sheet/burst/variant/doubled",
            r#"gap "" knownGap false shared false fails true"#.to_owned(),
        ),
        ("sheet/dropped", gap(true)),
        (
            "sheet/fixed",
            format!("gap {text} knownGap false shared false fails true"),
        ),
        (
            "sheet/fixed/variant/doubled",
            r#"gap "" knownGap false shared false fails false"#.to_owned(),
        ),
        ("sheet/lonely", gap(true)),
        ("sheet/negative", gap(true)),
        (
            "sheet/negative/variant/doubled",
            format!("gap {text} knownGap true shared true fails false"),
        ),
        (
            "sheet/negative/variant/moved",
            r#"gap "" knownGap false shared false fails true"#.to_owned(),
        ),
        ("sheet/owned", gap(true)),
        (
            "sheet/owned/variant/doubled",
            r#"gap "A negative number in B1 is valid. Waits on sheets#3." knownGap false shared false fails false"#.to_owned(),
        ),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v))
    .collect();
    assert!(got == want, "the calc hypercases are {got:?}, want {want:?}");
    let want = strings(&[
        "testdata/sheet/burst.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: each hand-written variant's hypercase of calc/go that commits the base's failure, and that the variant's own gaps don't mark, commits an outcome that says panicked, which the line doesn't mark. The run fails such a line.",
        "testdata/sheet/dropped.txtar, variant/doubled/out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the view shows no hypercase here.",
        "testdata/sheet/fixed.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: the base's hypercase of calc/go commits no failure. The run fails such a line.",
        "testdata/sheet/lonely.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark commits the base's failure. The run fails such a line.",
        "testdata/sheet/owned.txtar, variant/doubled/out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the view shows no hypercase here.",
        "testdata/sheet/owned.txtar, gaps, line 2: the line marks the hypercase of calc/go in each hand-written variant whose failure is the base's, and it marks none: no hand-written variant's hypercase of calc/go that the variant's own gaps don't mark commits the base's failure. The run fails such a line.",
    ]);
    let problems = problem_lines(&m);
    assert!(
        problems == want,
        "the problems are {problems:?}, want {want:?}"
    );
}

/// Go: TestSharedGapMove. A gap that moves between a hand-written variant's
/// own line and the base's `variant/*` line, with the same text, is the
/// same gap, so the view counts no change to the hypercase, either way; a change
/// to the gap's text it counts. The report's list of changes has no notion
/// of a change to a gap: it doesn't name the hypercase even where the text
/// changes.
#[test]
fn test_shared_gap_move() {
    let g = Repo::new();
    const SHARED: &str = "variant/* calc/go A negative number is valid. Waits on sheets#3.\n";
    // moved fails otherwise, and no line marks it, so it is left out.
    let negative = filtered(SHARED_NEGATIVE, "^variant/moved/");
    let own = negative.replacen(SHARED, "", 1).replacen(
        "-- variant/doubled/about --",
        "-- variant/doubled/gaps --\ncalc/go A negative number is valid. Waits on sheets#3.\n-- variant/doubled/about --",
        1,
    );
    write(&g, &module(&[("negative", &own)]));
    let a = g.commit("doubled's own line marks its hypercase");
    write(&g, &module(&[("negative", &negative)]));
    let b = g.commit("the base's variant/* line marks it");
    write(
        &g,
        &module(&[(
            "negative",
            &negative.replacen(
                SHARED,
                "variant/* calc/go A negative number is valid. Waits on sheets#4.\n",
                1,
            ),
        )]),
    );
    let c = g.commit("the variant/* line's text changes");
    let calc = go_test("calc");
    let doubled = |base: &str, rev: &str| -> Option<view::MemberChange> {
        let m = model(&g, "", &["--base", base, "--rev", rev]);
        let ch = m
            .changes
            .unwrap_or_else(|| panic!("the model from {base} to {rev} has no changes"));
        ch.cases
            .into_iter()
            .filter(|h| h.test == calc)
            .flat_map(|h| h.members)
            .find(|mc| mc.input == "sheet/negative/variant/doubled")
    };
    let mc = doubled(&a, &b);
    assert!(
        mc.is_none(),
        "the view counts doubled's hypercase of calc as changed, though its gap only moved to the base's variant/* line: {mc:?}"
    );
    let mc = doubled(&b, &a);
    assert!(
        mc.is_none(),
        "the view counts doubled's hypercase of calc as changed, though its gap only moved to its own line: {mc:?}"
    );
    let mc = doubled(&b, &c);
    assert!(
        mc.as_ref()
            .is_some_and(|mc| mc.kinds.iter().any(|k| k == view::KIND_GAP)),
        "the view doesn't count the change to doubled's gap's text: {mc:?}"
    );
    let md = ok(&g, "", &["report", "--format", "markdown", &b, &c]);
    assert!(
        !md.contains("sheet/negative/variant/doubled"),
        "the Markdown report names doubled, whose hypercase changed only in its gap's text:\n{md}"
    );
}

/// A writer whose every write fails, as one to a closed file descriptor
/// does.
struct Closed;

impl io::Write for Closed {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        // EBADF, on Linux and on macOS.
        Err(io::Error::from_raw_os_error(9))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A write of the page or the model that fails fails the view: it exits 1,
/// with the cause on stderr. Go has no such test.
#[test]
fn test_view_write_fails() {
    let g = Repo::new();
    write(
        &g,
        &module(&[("x", "An input.\n-- out/evaluate/go/outcome --\npassed\n")]),
    );
    for args in [&["view"][..], &["view", "--json"]] {
        let line: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        let (env, mut stderr) = (gittest::env(), Vec::new());
        let code = crate::run(&g.dir, Some(&env), &line, &mut Closed, &mut stderr);
        let stderr = String::from_utf8(stderr).expect("stderr is UTF-8");
        let want = format!(
            "hypercase view: writing the view: {}\n",
            OsError(io::Error::from_raw_os_error(9))
        );
        assert!(
            code == 1 && stderr == want,
            "hypercase {}: exit {code}, stderr {stderr:?}, want exit 1 and stderr {want:?}",
            args.join(" ")
        );
    }
}

/// The first `n` characters of `s`, as Go's `%.ns` prints them, for a
/// message.
fn head(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// The page's text from the first match of `at`, or from its start where
/// none matches, up to `len` bytes, for a message.
fn excerpt<'a>(page: &'a str, at: &str, len: usize) -> &'a str {
    let i = page.find(at).unwrap_or(0);
    let end = page.len().min(i + len);
    // Go slices bytes; this backs off to a character's boundary.
    let end = (i..=end)
        .rev()
        .find(|&e| page.is_char_boundary(e))
        .unwrap_or(i);
    &page[i..end]
}

/// Go: TestReportSharedGap. The report shows a changed hypercase of a
/// hand-written variant that a `variant/*` line of the base's marks as a
/// known gap, by the base's line, in Markdown and on its page, and the
/// gap's closing by the same line when the hypercase passes; and, in Markdown's
/// list of failing hypercases, a hypercase the line marks whose committed outcome
/// says passed.
#[test]
fn test_report_shared_gap() {
    let g = Repo::new();
    let moved_line = "-- variant/moved/gaps --\ncalc/go A negative number in B1 is valid. Waits on sheets#3.\n-- variant/doubled/about --";
    let without = filtered(
        &SHARED_NEGATIVE.replacen("-- variant/doubled/about --", moved_line, 1),
        "^variant/doubled/",
    );
    write(&g, &module(&[("negative", &without)]));
    let a = g.commit("a");
    let marked = SHARED_NEGATIVE.replacen("-- variant/doubled/about --", moved_line, 1);
    write(&g, &module(&[("negative", &marked)]));
    let b = g.commit("b");
    let md = ok(&g, "", &["report", "--format", "markdown", &a, &b]);
    let want = format!(
        "- `sheet/negative/variant/doubled` `calc/go`: `failed`, known gap (the base's `variant/*` line): A negative number is valid\\. Waits on [sheets\\#3](<{}>)\\.",
        SHEETS_LINK.replacen("$1", "3", 1)
    );
    assert!(
        md.contains(&want),
        "the Markdown report lacks {want:?}:\n{md}"
    );
    assert!(
        md.matches("(the base's `variant/*` line)").count() == 1,
        "the Markdown report labels other than doubled's hypercase by the base's variant/* line:\n{md}"
    );
    let page = ok(&g, "", &["report", &a, &b]);
    assert!(
        page.contains(r#"<span class="badge">known gap</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#),
        "the report's page doesn't label doubled's known gap by the base's variant/* line:\n{}",
        excerpt(&page, r#"class="gap""#, 400)
    );
    // The matrix labels doubled's hypercase alone: the base's hypercase is marked by
    // its own line, and moved's by moved's.
    const MATRIX_GAP: &str = r#"<div class="gap"><span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#;
    assert!(
        page.matches(MATRIX_GAP).count() == 1,
        "the report's matrix labels other than doubled's hypercase by the base's variant/* line, or not doubled's:\n{}",
        excerpt(&page, "<table", page.len())
    );

    // At c, doubled's hypercase passes, so the base's line no longer marks it.
    let passes = filtered(&marked, "^variant/doubled/out/calc/").replacen(
        "-- variant/doubled/in/sheet/B1 --",
        "-- variant/doubled/out/calc/go/inputs --\n-- variant/doubled/out/calc/go/outcome --\npassed\n-- variant/doubled/in/sheet/B1 --",
        1,
    );
    write(&g, &module(&[("negative", &passes)]));
    let c = g.commit("c");
    let md = ok(&g, "", &["report", "--format", "markdown", &b, &c]);
    for want in [
        "Known gap closed (the base's `variant/*` line): A negative number is valid\\.",
        "- `sheet/negative/variant/doubled` `calc/go`: the base's `variant/*` line: A negative number is valid\\.",
    ] {
        assert!(
            md.contains(want),
            "the Markdown report lacks {want:?}:\n{md}"
        );
    }
    let page = ok(&g, "", &["report", &b, &c]);
    const CLOSED: &str = r#"<span class="badge">known gap closed</span> <span class="note">the base's <code>variant/*</code> line:</span> A negative number is valid."#;
    assert!(
        page.contains(CLOSED),
        "the report's page doesn't label the closed gap by the base's variant/* line:\n{}",
        excerpt(&page, "known gap closed", 400)
    );

    // At d, doubled's outcome says passed beside the base's failure, so the
    // line marks a hypercase whose test passed, which fails.
    write(
        &g,
        &module(&[(
            "negative",
            &marked.replacen(
                "-- variant/doubled/out/calc/go/outcome --\nfailed\n",
                "-- variant/doubled/out/calc/go/outcome --\npassed\n",
                1,
            ),
        )]),
    );
    let d = g.commit("d");
    let md = ok(&g, "", &["report", "--format", "markdown", &b, &d]);
    const WANT: &str = "- `sheet/negative/variant/doubled` `calc/go`: `passed`, closed gap (the base's `variant/*` line): A negative number is valid\\.";
    assert!(
        md.contains(WANT),
        "the Markdown report lacks {WANT:?}:\n{md}"
    );
}

/// The help of view, as this command's doc says it, and as the Go command's,
/// in cmd/hypercase/main.go, says it. Each says it a paragraph at a time, a
/// paragraph's lines joined and the backticks of this doc's code spans
/// dropped. The two are one text, but where the port says something in its
/// own words, as `OWN_WORDS` lists, each in the Go command's words and in
/// this one's.
const OWN_WORDS: [(&str, &str); 3] = [
    (
        "as its product is a Go value.",
        "as its product is a Rust value.",
    ),
    (
        "Each file is highlighted, or plain text, marked so, where its lexer fails on it",
        "Each file is highlighted, a .txt file or one without an extension by a plaintext lexer and a .csv file by a CSV lexer, as the Go implementation highlights them, or else is plain text, marked so, with why: it has another extension, or its lexer fails on it",
    ),
    (
        "and an entry of a corpus's directory at --base that is no archive.",
        "and an entry of a corpus's directory at --base that is no archive. view exits 1 too where it can't write the page or the model.",
    ),
];

/// The paragraphs of the comment lines of `src` that start with `prefix`,
/// from the first that starts with `from`, after `prefix`, up to the first
/// after it that is `to`, or the end of the comment: each paragraph's lines
/// joined, with no backticks.
fn help_paragraphs(src: &str, prefix: &str, from: &str, to: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let mut on = false;
    for line in src.lines() {
        let Some(text) = line.strip_prefix(prefix) else {
            if on {
                break;
            }
            continue;
        };
        let text = text.strip_prefix(' ').unwrap_or(text);
        if !on && text.starts_with(from) {
            on = true;
        } else if text == to && on {
            break;
        }
        if !on {
            continue;
        }
        if text.is_empty() {
            if !lines.is_empty() {
                paragraphs.push(lines.join(" ").replace('`', ""));
                lines.clear();
            }
        } else {
            lines.push(text);
        }
    }
    if !lines.is_empty() {
        paragraphs.push(lines.join(" ").replace('`', ""));
    }
    paragraphs
}

/// This command's help of view is the Go command's, but for `OWN_WORDS`, each
/// of which the Go command's help has once. Not in Go's tests.
#[test]
fn test_view_help_as_go() {
    let main_go = hc_top().join("cmd/hypercase/main.go");
    let go = std::fs::read_to_string(&main_go)
        .unwrap_or_else(|err| panic!("{}: {err}", main_go.display()));
    const START: &str = "view writes one HTML page on stdout";
    let mut want = help_paragraphs(&go, "//", START, "package main").join("\n\n");
    assert!(
        !want.is_empty(),
        "cmd/hypercase/main.go has no help of view"
    );
    for (go_words, own) in OWN_WORDS {
        let n = want.matches(go_words).count();
        assert_eq!(
            n, 1,
            "the Go command's help of view says {go_words:?} {n} times, want once"
        );
        want = want.replacen(go_words, own, 1);
    }
    let got = help_paragraphs(include_str!("main.rs"), "//!", START, "# Exit codes").join("\n\n");
    let sentences = |s: &str| s.replace(". ", ".\n");
    assert!(
        got == want,
        "this command's help of view differs from the Go command's (-Go's, in this command's words +this command's):\n{}",
        diff::lines(sentences(&want).as_bytes(), sentences(&got).as_bytes())
    );
}
