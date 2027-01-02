// Ported from github.com/sdboyer/hypercase/snapshot_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The snapshot primitives, with the runner: what create writes is an input
//! the runner reads as any other.
//!
//! create and rewrite_inputs refuse while the fixtures' update variable is
//! set, and these tests call them in this process. Go's tests clear the
//! variable with t.Setenv, which keeps them from running in parallel; a
//! Rust test can't change its process's environment safely, so each checks
//! the variable is unset instead ([`update_var_unset`]). create writes only
//! under a corpus root a registry records, so each test's first update
//! writes the package's registry before it creates an input.

mod common;

use std::collections::BTreeMap;
use std::rc::Rc;

use common::*;
use hypercase::archive::{Section, View};
use hypercase::internal::root as introot;
use hypercase::internal::{hooks, osfs, registry, tempwrite};
use hypercase::root::{self, Corpus};
use hypercase::snapshot;
use hypercase::toolchain::LANG;
use hypercase_selftest::fixtures::morphisms::grid_format;
use hypercase_selftest::fixtures::{FIXTURE_UPDATE, project, script_format};
use hypercase_selftest::sandbox::{PACKAGE_TEST_PATH, insert, rust_harness, rust_registry};
use jenny::fs::Fs;

/// Fails the test when the fixtures' update variable is set in this
/// process, where create and rewrite_inputs refuse to write. Go: each
/// test's t.Setenv(fixtureUpdate, "").
fn update_var_unset() {
    if std::env::var_os(FIXTURE_UPDATE).is_some_and(|v| !v.is_empty()) {
        panic!(
            "{FIXTURE_UPDATE} is set, and the snapshot self-tests call create in this process, which refuses while it is: run them without it"
        );
    }
}

/// A tree of files, by their slash paths: Go's fstest.MapFS.
fn tree(files: &[(&str, &str)]) -> View {
    View::new(
        files
            .iter()
            .map(|(p, d)| (p.to_string(), d.as_bytes().to_vec()))
            .collect(),
    )
}

/// The sandbox's directory, as a string.
fn dir(s: &Sandbox) -> String {
    s.dir().to_str().expect("a UTF-8 sandbox").to_owned()
}

/// The sandbox's workspace-root corpus. Go: moduleCorpus.
fn module_corpus(s: &Sandbox) -> Corpus {
    root::find(&dir(s), ".").unwrap_or_else(|e| panic!("{e}"))
}

/// Writes an input into the sandbox's workspace-root corpus with
/// snapshot::create, as a project's command would, and notes it. Go:
/// create.
fn create(s: &mut Sandbox, name: &str, trees: &[(&str, &View)]) -> String {
    let corpus = module_corpus(s);
    create_at(s, &corpus, name, trees)
}

/// The slash path of `path`, under the sandbox.
fn rel_to(s: &Sandbox, path: &str) -> String {
    osfs::rel(&dir(s), path).unwrap_or_else(|e| panic!("{e}"))
}

/// Writes an input under a corpus root of the sandbox with snapshot::create,
/// and notes it. Go: createAt.
fn create_at(s: &mut Sandbox, corpus: &Corpus, name: &str, trees: &[(&str, &View)]) -> String {
    let path = snapshot::create(corpus, &project(), &script_format(), name, &serialize(trees))
        .unwrap_or_else(|e| panic!("{e}"));
    let rel = rel_to(s, &path);
    s.note(&format!("snapshot.Create wrote {rel}"));
    s.cat(&rel);
    rel
}

/// Go: serialize.
fn serialize(trees: &[(&str, &View)]) -> Vec<Section> {
    let trees: BTreeMap<String, &dyn Fs> = trees
        .iter()
        .map(|(name, t)| (name.to_string(), *t as &dyn Fs))
        .collect();
    snapshot::serialize(&trees).unwrap_or_else(|e| panic!("{e}"))
}

/// Runs the first update of a registration of the workspace's root package
/// over a corpus root, which writes the package's registry at the top of
/// the repository, the workspace root, and notes it. With no input yet, the
/// update fails on each suite, which applies to no input, and writes the
/// registry still. Go: registers.
fn registers(s: &mut Sandbox, registration: &str) {
    s.note("the first update writes the package's registry, which names the corpus root Create writes under, and fails, since no suite has an input yet");
    let r = s.update(registration, &[]);
    s.fails(&r, &["applies to no input: its corpus, "]);
    if !s.exists(&registry::path_of(LANG.rust, &introot::top_dir())) {
        panic!("the first update wrote no registry");
    }
}

/// An error's text with the sandbox's paths as `$SANDBOX`, less its final
/// newline, as a note gives it.
fn shown(s: &Sandbox, err: &jenny::Error) -> String {
    let text = s.sandboxed(&err.to_string());
    text.strip_suffix('\n').unwrap_or(&text).to_owned()
}

/// An input that create wrote from a script whose resolve/ tree makes
/// resolve err, as a sheet with a cycle does, states no flaw.
/// resolve's test finds an error on an input that states none of the
/// flaws it reads, so the hypercase fails, and the update writes nothing
/// for it. Once a person adds a flaws section stating circular, the
/// update writes the hypercase, and it passes.
#[test]
fn test_snapshot_flaws() {
    run("TestSnapshotFlaws", || {
        update_var_unset();
        let mut s = sandbox("TestSnapshotFlaws", "");
        registers(&mut s, "ladder");
        let resolve = tree(&[("error", "A1 -> B1 -> A1: cycle\n")]);
        let rel = create(&mut s, "cycle", &[("resolve", &resolve)]);
        let failed = "resolve failed:\n  an error, and the input states none of circular, dangling: A1 -> B1 -> A1: cycle\nFix the code or the test. An update writes nothing for this hypercase.";
        let r = s.update("ladder", &[]);
        s.fails(&r, &[failed]);
        s.cat_input(&rel);
        if s.merged(&rel).section("out/resolve/rust/outcome").is_some() {
            let text = String::from_utf8_lossy(&s.read(&rel)).into_owned();
            s.error(format!(
                "the update wrote resolve's outcome, for a hypercase whose test fails:\n{text}"
            ));
        }
        s.edit(&rel, "a person describes the input", |a| {
            a.comment = b"resolve meets a cycle.\n".to_vec();
        });
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[failed]);
        s.result(&r, "script/cycle/resolve", Status::Fail);
        s.edit(
            &rel,
            "a person states circular",
            insert("flaws", "circular\n", "out/"),
        );
        let r = s.update("ladder", &[]);
        s.passes(&r);
        s.has_sections(
            &rel,
            &[("out/resolve/rust/error.txt", "A1 -> B1 -> A1: cycle\n")],
            &[],
        );
        let r = s.normal("ladder", &[]);
        s.passes(&r);
        s.result(&r, "script/cycle/resolve", Status::Pass);
        s.done();
    });
}

/// An input that create wrote has an empty comment. An update writes its
/// outputs, and the root-package check fails on it, naming the missing
/// description.
#[test]
fn test_snapshot_description() {
    run("TestSnapshotDescription", || {
        update_var_unset();
        let mut s = sandbox("TestSnapshotDescription", "");
        registers(&mut s, "ladder");
        let calc = tree(&[("out/values.txt", "6\n")]);
        let rel = create(&mut s, "six", &[("calc", &calc)]);
        let r = s.update("ladder", &[]);
        s.passes(&r);
        s.cat_input(&rel);
        s.has_sections(&rel, &[("out/calc/rust/values.txt", "6\n")], &[]);
        let r = s.normal("ladder", &[]);
        s.fails(
            &r,
            &[&format!("{rel}: the archive has no description: its comment, the text before the first section, is empty\nWrite the input's description, in prose, as the archive's comment, the text before its first section.")],
        );
        s.done();
    });
}

/// A command loads an input that create wrote, an update in another process
/// writes the hypercase's outputs, then the command's rewrite_inputs runs: the
/// update's sections survive beside the replaced input, and the next normal
/// run compares the output against it.
#[test]
fn test_snapshot_rewrite_after_update() {
    run("TestSnapshotRewriteAfterUpdate", || {
        update_var_unset();
        let mut s = sandbox("TestSnapshotRewriteAfterUpdate", "");
        registers(&mut s, "ladder");
        let calc = tree(&[("out/values.txt", "6\n")]);
        let rel = create(&mut s, "six", &[("calc", &calc)]);
        s.edit(&rel, "a person describes the input", |a| {
            a.comment = b"calc gives 6.\n".to_vec();
        });
        let path = s.path(&rel).to_str().expect("a UTF-8 path").to_owned();
        if let Err(e) = snapshot::load(&script_format(), &path) {
            panic!("{e}");
        }
        s.note(&format!("snapshot.Load read {rel}"));
        let r = s.update("ladder", &[]);
        s.passes(&r);
        let sections = [Section {
            name: "in/calc/out/values.txt".to_owned(),
            data: b"7\n".to_vec(),
        }];
        if let Err(e) =
            snapshot::rewrite_inputs(&module_corpus(&s), &project(), &path, "", &sections)
        {
            panic!("{e}");
        }
        s.note(&format!(
            "snapshot.RewriteInputs replaced in/calc/out/values.txt in {rel}"
        ));
        s.cat_input(&rel);
        s.has_sections(
            &rel,
            &[
                ("in/calc/out/values.txt", "7\n"),
                ("out/calc/rust/values.txt", "6\n"),
            ],
            &[],
        );
        let r = s.normal("ladder", &[]);
        s.fails(&r, &["out/calc/values.txt differs"]);
        s.done();
    });
}

/// One case of TestSnapshotCorpusRoot: the corpus root a package passes,
/// the other one, the registration, the test that runs on the input, the
/// case's trees, and the outputs an update writes.
struct CorpusRootCase {
    name: &'static str,
    rel: &'static str,
    other: &'static str,
    registration: &'static str,
    test: &'static str,
    trees: (&'static str, &'static [(&'static str, &'static str)]),
    out: &'static [(&'static str, &'static str)],
}

/// A command finds the corpus root with root::find, from its own
/// directory, and create under that root writes where a run reads: the
/// workspace root, for a package that passes no hypercase::root, and corp
/// under it, for one that passes root("corp"). create under the other
/// root, which the package's registry doesn't record, is refused, and
/// writes nothing. Go: TestSnapshotCorpusRoot, whose subtests are module
/// and corp.
fn snapshot_corpus_root(c: CorpusRootCase) {
    update_var_unset();
    let mut s = sandbox(&format!("TestSnapshotCorpusRoot/{}", c.name), "");
    let cmd = s.path("cmd/snapshot");
    for d in [cmd.clone(), s.path(c.rel), s.path(c.other)] {
        std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("making {}: {e}", d.display()));
    }
    let cmd = cmd.to_str().expect("a UTF-8 path").to_owned();
    registers(&mut s, c.registration);
    let other = root::find(&cmd, c.other).unwrap_or_else(|e| panic!("{e}"));
    let before = s.snapshot();
    let t = tree(c.trees.1);
    let trees = [(c.trees.0, &t)];
    match snapshot::create(
        &other,
        &project(),
        &script_format(),
        "six",
        &serialize(&trees),
    ) {
        Ok(_) => panic!("create wrote under {}, which no registry records", c.other),
        Err(e) => {
            let text = shown(&s, &e);
            s.note(&format!("snapshot.Create under the corpus root {}, which the registry doesn't record, is refused:\n{text}", c.other));
        }
    }
    s.unchanged(&before);
    let corpus = root::find(&cmd, c.rel).unwrap_or_else(|e| panic!("{e}"));
    let found = must_rel(s.dir(), std::path::Path::new(&corpus.dir()));
    s.note(&format!(
        "root.Find, from cmd/snapshot, found the corpus root {found}"
    ));
    let rel = create_at(&mut s, &corpus, "six", &trees);
    s.edit(&rel, "a person describes the input", |a| {
        a.comment = b"The script gives 6.\n".to_vec();
    });
    let u = s.update(c.registration, &[]);
    s.passes(&u);
    s.result(&u, &format!("script/six/{}", c.test), Status::Pass);
    s.cat_input(&rel);
    s.has_sections(&rel, c.out, &[]);
    let r = s.normal(c.registration, &[]);
    s.passes(&r);
    s.done();
}

#[test]
fn test_snapshot_corpus_root_module() {
    run("TestSnapshotCorpusRoot/module", || {
        snapshot_corpus_root(CorpusRootCase {
            name: "module",
            rel: ".",
            other: "corp",
            registration: "ladder",
            test: "calc",
            trees: ("calc", &[("out/values.txt", "6\n")]),
            out: &[("out/calc/rust/values.txt", "6\n")],
        })
    });
}

#[test]
fn test_snapshot_corpus_root_corp() {
    run("TestSnapshotCorpusRoot/corp", || {
        snapshot_corpus_root(CorpusRootCase {
            name: "corp",
            rel: "corp",
            other: ".",
            registration: "corp-a",
            test: "echo",
            trees: ("do", &[("out/values.txt", "A1 6\n")]),
            out: &[("out/echo/rust/values.txt", "A1 6\n")],
        })
    });
}

/// A create that fails once its temp file is written keeps the directory it
/// made, corp/testdata/script/, and a normal run reads the empty corpus
/// directory as it read the missing one: its records are the same.
#[test]
fn test_snapshot_failed_create() {
    run("TestSnapshotFailedCreate", || {
        update_var_unset();
        let mut s = sandbox("TestSnapshotFailedCreate", "");
        let cmd = s.path("cmd/snapshot");
        for d in [cmd.clone(), s.path("corp")] {
            std::fs::create_dir_all(&d).unwrap_or_else(|e| panic!("making {}: {e}", d.display()));
        }
        let cmd = cmd.to_str().expect("a UTF-8 path").to_owned();
        registers(&mut s, "corp-a");
        if s.exists("corp/testdata/script") {
            panic!("corp/testdata/script/ exists before any create");
        }
        s.note("a normal run, with no corp/testdata/script/");
        let missing = s.normal("corp-a", &[]);
        let corpus = root::find(&cmd, "corp").unwrap_or_else(|e| panic!("{e}"));
        hooks::AFTER_TEMP.with(|h| {
            *h.borrow_mut() = Some(Rc::new(|_: &str| {
                Err(jenny::Error::new("the disk is full"))
            }))
        });
        let t = tree(&[("out/values.txt", "A1 6\n")]);
        let got = snapshot::create(
            &corpus,
            &project(),
            &script_format(),
            "six",
            &serialize(&[("do", &t)]),
        );
        hooks::AFTER_TEMP.with(|h| *h.borrow_mut() = None);
        let Err(e) = got else {
            panic!("create succeeded, and its write should fail");
        };
        let text = shown(&s, &e);
        s.note(&format!("snapshot.Create fails:\n{text}"));
        match std::fs::read_dir(s.path("corp/testdata/script")) {
            Ok(mut entries) => {
                if let Some(e) = entries.next() {
                    panic!("the failed create left corp/testdata/script/ holding {e:?}, not empty");
                }
            }
            Err(e) => panic!("the failed create left no corp/testdata/script/: {e}"),
        }
        s.note("the failed Create keeps corp/testdata/script/, empty; a normal run");
        let empty = s.normal("corp-a", &[]);
        if empty.records != missing.records || empty.code != missing.code {
            s.error(format!(
                "a run reads an empty corpus directory otherwise than a missing one:\n{:#?}\nnot:\n{:#?}",
                empty.records, missing.records
            ));
        }
        s.done();
    });
}

/// A package, b, that registers a format and a morphism over it, and
/// no suite, passes its first update with no input yet, and the update
/// writes its registry, so create then writes an input into the type's
/// directory, testdata/grid/. Once b holds no tests/*.rs file, create
/// refuses b's registry, and writes nothing, and so does the run, before
/// the root-package check, which would fail on the archive in
/// testdata/grid/, as it does once b's registry is gone.
#[test]
fn test_snapshot_untested_registry() {
    run("TestSnapshotUntestedRegistry", || {
        update_var_unset();
        let mut s = sandbox("TestSnapshotUntestedRegistry", "");
        registers(&mut s, "ladder");
        s.write_package_tests("b", "give b its tests");
        let r = s.run("b", "grid-morphism", true, &[]);
        s.passes(&r);
        if !s.exists(&rust_registry("b")) {
            panic!("b's first update wrote no registry");
        }
        let cells = tree(&[("A1", "6\n")]);
        let trees = [("cells", &cells)];
        let path = snapshot::create(
            &module_corpus(&s),
            &project(),
            &grid_format(),
            "six",
            &serialize(&trees),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        let rel = rel_to(&s, &path);
        s.note(&format!("snapshot.Create wrote {rel}"));
        s.edit(&rel, "a person describes the input", |a| {
            a.comment = b"A grid of one cell.\n".to_vec();
        });
        s.remove(
            &format!("b/{PACKAGE_TEST_PATH}"),
            "remove b's tests, and leave its registry",
        );
        let before = s.snapshot();
        match snapshot::create(
            &module_corpus(&s),
            &project(),
            &grid_format(),
            "seven",
            &serialize(&trees),
        ) {
            Ok(_) => panic!("create wrote, beside a registry in a package with no tests/*.rs file"),
            Err(e) => {
                let text = shown(&s, &e);
                s.note(&format!(
                    "snapshot.Create into testdata/grid/ is refused:\n{text}"
                ));
            }
        }
        s.unchanged(&before);
        let undeclared = "testdata/grid/ holds archives, and no registry declares the directory";
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[&untested_refusal(&rust_registry("b"))]);
        s.lacks(&r, &[undeclared]);
        s.remove_all(
            &rust_harness("b"),
            "delete b's harness directory, with its registry",
        );
        let r = s.normal("ladder", &[]);
        s.fails(&r, &[undeclared]);
        s.done();
    });
}

/// `target` relative to `base`, which holds it, each with its symbolic
/// links resolved. Go: mustRel.
fn must_rel(base: &std::path::Path, target: &std::path::Path) -> String {
    let b = std::fs::canonicalize(base).unwrap_or_else(|e| panic!("{}: {e}", base.display()));
    let t = std::fs::canonicalize(target).unwrap_or_else(|e| panic!("{}: {e}", target.display()));
    osfs::rel(
        b.to_str().expect("a UTF-8 path"),
        t.to_str().expect("a UTF-8 path"),
    )
    .unwrap_or_else(|e| panic!("{e}"))
}

/// A registry of a package's head alone, naming the corpus root
/// `corpus_root` and recording Rust's test file patterns.
fn head_of(corpus_root: &str) -> Vec<u8> {
    format!(
        "{{\"version\": {}, \"corpusRoot\": \"{corpus_root}\", \"testFiles\": [\"tests/[^.]*.rs\"]}}\n",
        registry::VERSION
    )
    .into_bytes()
}

/// Makes `name`, in the sandbox, a symbolic link to `target`, and notes it.
fn link(s: &mut Sandbox, target: &str, name: &str) {
    std::os::unix::fs::symlink(target, s.path(name)).unwrap_or_else(|e| panic!("{e}"));
    s.note(&format!("{name} is a symbolic link to {target}"));
}

/// snapshot::read_merged is no package's run, so it repeats the run's
/// message on each kind of registry, and of entry of the archive's corpus,
/// the run refuses: for each, from one fixture, the normal run over the
/// workspace-root corpus fails with the message read_merged gives, whole,
/// from the start of a line to the end of one. The kinds: a registry with
/// git's conflict markers, one whose package has no tests, a temp file
/// among the registries, a registry named by a symbolic link's path, one of
/// a package in a repository nested in the corpus root's, one whose corpus
/// root goes through a symbolic link, a harness directory with no registry,
/// a registry.json that is no registry, another file among the registries
/// no update writes, another package's registry from a later hypercase, an
/// archive that is a symbolic link, a corpus's directory that is one, and a
/// directory among the corpus's archives. Go:
/// TestReadMergedRefusesAsTheRun.
#[test]
fn test_read_merged_refuses_as_the_run() {
    run("TestReadMergedRefusesAsTheRun", || {
        // Each kind: its name, the fixture's change, and what the message
        // says of this kind alone.
        let table: Vec<(&str, fn(&mut Sandbox), &str)> = vec![
            (
                "conflict markers",
                |s| {
                    s.write_package_tests("b", "a package with tests");
                    let data = [
                        b"<<<<<<< HEAD\n=======\n>>>>>>> main\n".as_slice(),
                        &head_of("."),
                    ]
                    .concat();
                    s.write(
                        "testdata/hypercase/rust/b/registry.json",
                        &data,
                        "b's registry, with git's conflict markers",
                    );
                },
                "has git's conflict markers at byte 0.",
            ),
            (
                "untested",
                |s| {
                    s.write(
                        "testdata/hypercase/rust/gone/registry.json",
                        &head_of("."),
                        "a registry whose package has no tests",
                    )
                },
                "or restore its package's tests.",
            ),
            // A read while an update writes its registry finds the
            // update's temp file, and fails with this message:
            // hypercase#310.
            (
                "temp file",
                |s| {
                    let p = format!("testdata/hypercase/rust/{}x-1", tempwrite::PREFIX);
                    s.write(&p, b"x\n", "a temp file among the registries");
                },
                "x-1 is a temp file left by a write that was cut short.\nDelete it.",
            ),
            (
                "linked package",
                |s| {
                    s.write_package_tests("real", "a package with tests");
                    link(s, "real", "link");
                    s.write(
                        "testdata/hypercase/rust/link/registry.json",
                        &head_of("."),
                        "a registry named by the link's path",
                    );
                },
                "and run its package's tests by the package's real path.",
            ),
            (
                "nested repository",
                |s| {
                    s.write(
                        "sub/.git",
                        b"gitdir: ../.git/modules/sub\n",
                        "a git repository at sub, nested in the fixture's",
                    );
                    s.write_package_tests("sub/pkg", "a package with tests, in sub");
                    s.write(
                        "testdata/hypercase/rust/sub~pkg/registry.json",
                        &head_of("."),
                        "a registry of the package in sub",
                    );
                },
                "a corpus root in the package's repository.",
            ),
            (
                "linked corpus root",
                |s| {
                    s.write(
                        "real/README",
                        b"The corpus root real.\n",
                        "the directory real",
                    );
                    link(s, "real", "other");
                    s.write_package_tests("p", "a package with tests");
                    s.write(
                        "testdata/hypercase/rust/p/registry.json",
                        &head_of("other"),
                        "a registry that names the link's path as its corpus root",
                    );
                },
                "the corpus root's real path, a directory of the package's repository.",
            ),
            (
                "no registry",
                |s| {
                    s.write(
                        "testdata/hypercase/rust/b/notes",
                        b"x\n",
                        "a harness directory with no registry",
                    )
                },
                "Delete it, or run the update that writes its registry.json.",
            ),
            (
                "no registry's head",
                |s| {
                    s.write_package_tests("b", "a package with tests");
                    s.write(
                        "testdata/hypercase/rust/b/registry.json",
                        b"{}\n",
                        "a registry.json with no version",
                    );
                },
                "Fix the file, or delete its harness directory, testdata/hypercase/rust/b/.",
            ),
            (
                "no registry's file",
                |s| {
                    s.write(
                        "testdata/hypercase/rust/README",
                        b"x\n",
                        "a file among the registries",
                    )
                },
                "Fix the file, or delete it.",
            ),
            (
                "later version",
                |s| {
                    s.write_package_tests("b", "a package with tests");
                    let data = format!("{{\n  \"version\": {}\n}}\n", registry::VERSION + 1);
                    s.write(
                        "testdata/hypercase/rust/b/registry.json",
                        data.as_bytes(),
                        "a registry from a later hypercase",
                    );
                },
                "Run the update of the rust package in b to write it.",
            ),
            (
                "linked archive",
                |s| {
                    std::fs::rename(s.path("testdata/script/twice.txtar"), s.path("twice.real"))
                        .unwrap_or_else(|e| panic!("{e}"));
                    link(s, "../../twice.real", "testdata/script/twice.txtar");
                },
                "testdata/ holds no symbolic links: testdata/script/twice.txtar is one.",
            ),
            (
                "linked corpus directory",
                |s| {
                    std::fs::rename(s.path("testdata/script"), s.path("script.real"))
                        .unwrap_or_else(|e| panic!("{e}"));
                    link(s, "../script.real", "testdata/script");
                },
                "testdata/ holds no symbolic links: testdata/script is one.",
            ),
            (
                "no archive's entry",
                |s| {
                    s.write(
                        "testdata/script/extra.txtar/README",
                        b"x\n",
                        "a directory among the corpus's archives",
                    )
                },
                "testdata/script/extra.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.",
            ),
        ];
        let mut failed = Vec::new();
        for (name, setup, kind) in table {
            let mut s = sandbox(&format!("TestReadMergedRefusesAsTheRun/{name}"), "basic");
            setup(&mut s);
            let archive = format!("{}/testdata/script/twice.txtar", dir(&s));
            let msg = match snapshot::read_merged(&module_corpus(&s), &archive) {
                Err(e) if e.to_string().contains(kind) => e.to_string(),
                got => {
                    failed.push(format!(
                        "{name}: read_merged gives {:?}, and the message of this kind says {kind:?}",
                        got.map(|_| "an archive")
                    ));
                    continue;
                }
            };
            let r = s.normal("echo", &[]);
            let text = format!("\n{}\n", r.text());
            let whole = format!(
                "\n{}\n",
                msg.split('\n')
                    .map(|l| l.trim_start_matches(' '))
                    .collect::<Vec<_>>()
                    .join("\n")
            );
            if !text.contains(&whole) {
                failed.push(format!(
                    "{name}: the run's messages don't give read_merged's message whole:\n{msg}\nThe run's messages:\n{}",
                    r.text()
                ));
            }
            s.finish();
        }
        assert!(failed.is_empty(), "{}", failed.join("\n\n"));
    });
}

/// Records the message of a normal run where the corpus root's
/// `testdata/`, or the directory of a corpus its package reads, is a
/// regular file: the error alone, which names the directory on disk, or by
/// its path from the corpus root. What is right is a message of its own, as
/// read_merged gives: hypercase#323. Go: TestRunNoDirectory.
#[test]
fn test_run_no_directory() {
    run("TestRunNoDirectory", || {
        let table = [
            (
                "the corpus root's testdata",
                "corp/testdata",
                "reading corp/testdata/script: lstat $SANDBOX/corp/testdata/script: not a directory",
            ),
            (
                "the corpus's directory",
                "corp/testdata/script",
                "reading corp/testdata/script: open testdata/script: not a directory",
            ),
        ];
        for (name, path, want) in table {
            let mut s = sandbox(&format!("TestRunNoDirectory/{name}"), "shared");
            let twice = s.read("testdata/script/twice.txtar");
            s.write(
                "corp/testdata/script/twice.txtar",
                &twice,
                "a corpus under the root corp",
            );
            let r = s.update("corp-a", &[]);
            s.passes(&r);
            osfs::remove_all(&s.path(path).to_string_lossy()).unwrap_or_else(|e| panic!("{e}"));
            s.write(path, b"x\n", "a regular file where a directory belongs");
            let r = s.normal("corp-a", &[]);
            s.fails(&r, &[want]);
            s.finish();
        }
    });
}
