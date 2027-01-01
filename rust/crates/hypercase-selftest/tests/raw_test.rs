// Ported from github.com/sdboyer/hypercase/raw_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The form of steps 3 to 5 keeps running: a suite over the raw input view
//! names its corpus and runs over that directory's archives with no corpus
//! type, and a suite given to the registration bare is the package's own.

mod common;

use std::panic::{self, AssertUnwindSafe};

use hypercase::internal::diff;
use hypercase::internal::root::{REGISTRIES, REGISTRY_FILE};
use hypercase_selftest::fixtures::{
    self, FIXTURE_PACKAGES, FIXTURE_UPDATE, FixturePkg, SCRIPT_SPELLING, SCRIPT_TYPE,
    TEMP_DIR_PREFIX, raw::raw_form,
};

use common::*;

/// A text with each path of a temp dir a fixture's run makes as `$TMP`.
fn scrub(text: &str) -> String {
    let tmp = std::env::temp_dir();
    let tmp = tmp
        .to_str()
        .expect("a UTF-8 temp dir")
        .trim_end_matches('/');
    let start = format!("{tmp}/{TEMP_DIR_PREFIX}");
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find(&start) {
        out.push_str(&rest[..i]);
        out.push_str("$TMP");
        let tail = &rest[i..];
        let end = tail.find(char::is_whitespace).unwrap_or(tail.len());
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

/// A fixture, its packages in the form of step 6, and in the raw form.
struct Pair {
    fixture: &'static str,
    typed: Vec<FixturePkg>,
    raw: Vec<FixturePkg>,
}

/// Runs every fixture of steps 3 to 5 in that form, and in the form of
/// step 6, each in a sandbox of its own: each run's records and exit
/// status are the step 6 form's, and so is every file the runs leave, the
/// registries aside, and the paths of the temp dirs the runs make. It runs
/// three more pairs: a suite over the raw input view beside a corpus type,
/// and suites over corpus types given to the registration bare. Each pair
/// is Go's subtest `TestRawForm/<fixture>/<registration>`, which
/// pending.txt may list.
#[test]
fn test_raw_form() {
    run("TestRawForm", || {
        let mut fixture_names: Vec<&str> = FIXTURE_PACKAGES.iter().map(|(f, _)| *f).collect();
        fixture_names.sort_unstable();
        fixture_names.dedup();
        let mut pairs = Vec::new();
        for fixture in fixture_names {
            let pkgs: Vec<FixturePkg> = FIXTURE_PACKAGES
                .iter()
                .filter(|(f, _)| *f == fixture)
                .flat_map(|(_, pkgs)| pkgs.iter().copied())
                .collect();
            let raw: Vec<FixturePkg> = pkgs
                .iter()
                .filter_map(|p| {
                    raw_form(p.registration).map(|r| FixturePkg {
                        dir: p.dir,
                        registration: r,
                    })
                })
                .collect();
            if raw.len() == pkgs.len() {
                pairs.push(Pair {
                    fixture,
                    typed: pkgs,
                    raw,
                });
            }
        }
        assert!(
            pairs.len() >= 30,
            "only {} fixtures have a raw form; the fixtures of steps 3 to 5 are more",
            pairs.len()
        );
        let pkg = |dir, registration| vec![FixturePkg { dir, registration }];
        pairs.extend([
            Pair {
                fixture: "two-corpora",
                typed: pkg(".", "two-corpora"),
                raw: pkg(".", "raw-mixed"),
            },
            Pair {
                fixture: "basic",
                typed: pkg(".", "echo"),
                raw: pkg(".", "bare-echo"),
            },
            Pair {
                fixture: "params",
                typed: pkg(".", "calc-only"),
                raw: pkg(".", "bare-calc"),
            },
        ]);
        let mut failed = Vec::new();
        for p in &pairs {
            let name = format!("TestRawForm/{}/{}", p.fixture, p.raw[0].registration);
            if panic::catch_unwind(AssertUnwindSafe(|| run(&name, || raw_form_pair(p)))).is_err() {
                failed.push(name);
            }
        }
        assert!(failed.is_empty(), "failed: {}", failed.join(", "));
    });
}

fn raw_form_pair(p: &Pair) {
    for pkg in p.typed.iter().chain(&p.raw) {
        assert!(
            fixtures::registration(pkg.registration).is_some(),
            "no registration named {}",
            pkg.registration
        );
    }
    let test = format!("TestRawForm/{}/{}", p.fixture, p.raw[0].registration);
    let typed = sandbox(&test, p.fixture);
    let raw = sandbox(&test, p.fixture);
    let regs = sandbox(&test, p.fixture);
    let update = format!("{FIXTURE_UPDATE}=1");
    let update: &[&str] = &[&update];
    let mut errors = Vec::new();
    // The raw form's registries: an update that runs no hypercase writes them,
    // in a sandbox of their own, since it deletes the stale files of its
    // harness directory too, and raw's takes them alone.
    for pkg in &p.raw {
        regs.exec(pkg.dir, pkg.registration, update, &["--exact", ""]);
    }
    for (f, data) in regs.snapshot() {
        if !format!("/{f}").contains(&format!("/{REGISTRIES}/"))
            || jenny::fs::base(&f) != REGISTRY_FILE
        {
            continue;
        }
        let to = raw.path(&f);
        std::fs::create_dir_all(to.parent().expect("a registry's directory"))
            .unwrap_or_else(|e| panic!("{e}"));
        std::fs::write(&to, data).unwrap_or_else(|e| panic!("{e}"));
    }
    regs.finish();
    let steps: [(&str, &[&str]); 3] = [
        ("a normal run", &[]),
        ("an update", update),
        ("a normal run after the update", &[]),
    ];
    for (what, env) in steps {
        for (t, r) in p.typed.iter().zip(&p.raw) {
            let a = typed.exec(t.dir, t.registration, env, &[]);
            let b = raw.exec(r.dir, r.registration, env, &[]);
            let (sa, sb) = (
                scrub(&format!("{:#?}", a.records)),
                scrub(&format!("{:#?}", b.records)),
            );
            if sa != sb || a.ok() != b.ok() {
                errors.push(format!(
                    "{what} of {}, in {}: the run of {} differs from the run of {} (-{} +{}):\n{}[exit {}, then {}]",
                    p.fixture,
                    t.dir,
                    r.registration,
                    t.registration,
                    t.registration,
                    r.registration,
                    diff::lines(sa.as_bytes(), sb.as_bytes()),
                    a.code,
                    b.code
                ));
            }
        }
    }
    let before = typed.snapshot();
    let after = raw.snapshot();
    for (f, data) in &before {
        if format!("/{f}").contains(&format!("/{REGISTRIES}/")) {
            continue;
        }
        match after.get(f) {
            None => errors.push(format!(
                "{}: the typed form's runs leave {f}, and the raw form's don't",
                p.fixture
            )),
            Some(got)
                if scrub(&String::from_utf8_lossy(got))
                    != scrub(&String::from_utf8_lossy(data)) =>
            {
                errors.push(format!(
                    "{}: the runs leave {f} different (-{} +{}):\n{}",
                    p.fixture,
                    p.typed[0].registration,
                    p.raw[0].registration,
                    diff::lines(data, got)
                ));
            }
            Some(_) => {}
        }
    }
    for f in after.keys() {
        if !before.contains_key(f) {
            errors.push(format!(
                "{}: the raw form's runs leave {f}, and the typed form's don't",
                p.fixture
            ));
        }
    }
    typed.finish();
    raw.finish();
    assert!(errors.is_empty(), "{test}:\n{}", errors.join("\n\n"));
}

/// The registry records a suite over the raw input view as consuming the
/// raw input view, over the directory its corpus names, and the
/// root-package check takes that directory as declared.
#[test]
fn test_raw_registry() {
    run("TestRawRegistry", || {
        let mut s = sandbox("TestRawRegistry", "basic");
        let r = s.update("raw-echo", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/registry.json");
        let r = s.normal("raw-echo", &[]);
        s.passes(&r);
        s.write(
            "testdata/stray/a.txtar",
            b"A stray.\n-- in/do/out/values.txt --\nA1 1\n",
            "add archives in a directory nothing declares",
        );
        let r = s.normal("raw-echo", &[]);
        s.fails(
            &r,
            &["testdata/stray/ holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus."],
        );
        s.done();
    });
}

/// A directory is the corpus of a suite over the raw input view, or a
/// corpus type's, not both: registries that say both disagree, which fails
/// the normal run of every package over the corpus root.
#[test]
fn test_raw_corpus_of_type() {
    run("TestRawCorpusOfType", || {
        let mut s = sandbox("TestRawCorpusOfType", "shared");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "pkg-b", true, &[]);
        s.passes(&r);
        let fact = format!(
            "the registries of the workspace-root corpus disagree: the corpus directory script has two different corpus types:\n  . in rust: the raw input view, raw, which a suite's Corpus names\n  ./b in rust: {SCRIPT_SPELLING} ({SCRIPT_TYPE}): "
        );
        const FIX: &str = "\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale. Each registry's update rewrites it: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.";
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(&r, &[&fact, FIX]);
        let r = s.run("b", "pkg-b", false, &[]);
        s.fails(&r, &[&fact, FIX]);
        s.done();
    });
}

/// Go's raw-bad-corpus names the corpus in its refusal, where Name::new's
/// names no name.
#[test]
fn test_raw_refusals() {
    run("TestRawRefusals", || {
        let mut s = sandbox("TestRawRefusals", "basic");
        for (reg, want) in [
            (
                "raw-no-corpus",
                "hypercase: the suite echo consumes fs.FS and names no Corpus. Name the directory of the archives it runs over, testdata/<corpus>/ under the corpus root, or consume a corpus type.",
            ),
            (
                "raw-bad-corpus",
                "hypercase: the name breaks the naming rule",
            ),
            (
                "raw-checks",
                "hypercase: the suite echo names the corpus checks, a name reserved for corpus checks' findings. Name another directory.",
            ),
            (
                "raw-hypercase",
                "hypercase: the suite echo names the corpus hypercase, a name reserved for the repository's registries. Name another directory.",
            ),
            (
                "raw-of-type",
                &format!(
                    "hypercase: the suite echo names the Corpus script, and the corpus type {SCRIPT_TYPE} declares that directory. An archive's directory gives its type: make the suite consume {SCRIPT_TYPE}, or a stage it reaches, and remove Corpus."
                ),
            ),
            (
                "raw-of-type-calls",
                &format!(
                    "hypercase: the suite echo names the Corpus script, and the corpus type {SCRIPT_TYPE} declares that directory."
                ),
            ),
            (
                "raw-two-names",
                "hypercase: two tests are named echo: the suite echo, over the raw input views of testdata/script/, and the suite echo, over the raw input views of testdata/script/. Test names are unique; rename one.",
            ),
        ] {
            let r = s.normal(reg, &[]);
            s.fails(&r, &[want]);
            s.no_results(&r);
        }
        s.done();
    });
}
