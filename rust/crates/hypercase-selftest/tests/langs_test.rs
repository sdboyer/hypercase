// Ported from github.com/sdboyer/hypercase/langs_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The registries of two languages' hypercases under one corpus root. Each
//! language's readers take every language's registries, from the corpus
//! root's testdata/hypercase/: a registry's directory there names its
//! language, its file's name its harness, and the registry the patterns of
//! its harness's test files. The fixture langs is a workspace whose root
//! package runs echo over testdata/script/, and whose archive has the
//! sections of the other language's shout too. Each test gives the
//! workspace the other language's harness, as [`other_harness`] writes it.
//! The other language is Go here, where Go's tests give Rust's.

mod common;

use common::*;
use hypercase::archive::{InputId, OUTCOME_FILE, TestId};
use hypercase::internal::registry::{self, Registry};
use hypercase::internal::root::{Harness, parse_harness};
use hypercase::toolchain::{LANG, TEST_FILES};
use hypercase_selftest::fixtures::raw::raw_shout;
use hypercase_selftest::sandbox::{PACKAGE_TEST_FILE, PACKAGE_TEST_PATH, rust_registry, set};

/// The language of the other port's hypercase, whose registries the
/// readers of a Rust run take beside Rust's. Go: otherLang.
const OTHER_LANG: &str = LANG.go;

/// A file of the other language's harness that the first of its test file
/// patterns, [`TEST_FILES`]' Go side, matches. Go: otherTestFile.
const OTHER_TEST_FILE: &str = "corpus_test.go";

/// The fixture's one input. Go: langsArchive.
const LANGS_ARCHIVE: &str = "testdata/script/twice.txtar";

/// Patterns as a registry records them.
fn patterns(ps: &[&str]) -> Vec<String> {
    ps.iter().map(|p| p.to_string()).collect()
}

/// The harness in `dir`, a slash path from the workspace root, which is
/// the corpus root. Go: harnessOf.
fn harness_of(dir: &str) -> Harness {
    parse_harness(dir).unwrap_or_else(|err| panic!("{err}"))
}

/// The path, from the workspace root, of the registry of the language
/// `lang` of the harness in `dir`. Go: registryOf.
fn registry_of(lang: &str, dir: &str) -> String {
    registry::path_of(lang, &harness_of(dir))
}

/// The root package's registry, as the update wrote it, made the registry
/// of the harness in `dir`, with the test file patterns given, and its
/// root-package check registered or not: the update of a run of shout,
/// over the workspace-root corpus, writes it so. Go: harnessRegistry.
fn harness_registry(s: &Sandbox, dir: &str, test_files: &[&str], root: bool) -> Registry {
    let mut g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
    g.harness = harness_of(dir);
    g.test_files = patterns(test_files);
    g.root_package = root;
    let shout = raw_shout().suite;
    g.suites[0].name = shout.name.to_string();
    g.suites[0].description = shout.description;
    g
}

/// Gives `dir` the other language's harness of shout, its test file and its
/// registry, with its root-package check registered or not. Go:
/// otherHarness.
fn other_harness(s: &mut Sandbox, dir: &str, root: bool) {
    s.write(
        &format!("{dir}/{OTHER_TEST_FILE}"),
        b"// The other language's harness.\n",
        "the test file of the other language's harness",
    );
    let reg = harness_registry(s, dir, TEST_FILES.go, root).marshal();
    s.write(
        &registry_of(OTHER_LANG, dir),
        &reg,
        "the registry the other language's update writes for its harness",
    );
}

/// A registry records its harness's test files as patterns, and a reader
/// takes it while one of them matches a regular file in its harness's
/// directory, whatever its language. A test file added matches a pattern
/// already, so it asks for no update. A registry none of whose patterns
/// matches is stale, of either language: the root-package check refuses
/// it, and says to delete it. Go: TestLangsTestFiles.
#[test]
fn test_langs_test_files() {
    run("TestLangsTestFiles", || {
        let mut s = sandbox("TestLangsTestFiles", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.write(
            "tests/more.rs",
            PACKAGE_TEST_FILE.as_bytes(),
            "a second test file of the root package",
        );
        s.write(
            "r/more_test.go",
            b"// A second test of the other language's harness.\n",
            "a second test file of the other language's harness",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.remove(
            &format!("r/{OTHER_TEST_FILE}"),
            "remove the first test file of the other language's harness",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.remove("r/more_test.go", "remove the second");
        s.write(
            "r/.more_test.go",
            b"// No test of the harness.\n",
            "a file that no pattern of the harness's registry matches",
        );
        const OTHER_STALE: &str = "testdata/hypercase/go/r.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its harness's directory, so no test compares it with what the harness registers.\nDelete it, or restore its harness's tests.";
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(&r, &[OTHER_STALE]);
        s.write_package_tests("b", "a package b of the root package's language");
        let r = s.run("b", "raw-pkg-b", true, &[]);
        s.passes(&r);
        s.remove(
            "b/tests/corpus.rs",
            "remove b's tests, and leave its registry",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                OTHER_STALE,
                &untested_refusal("testdata/hypercase/rust/b.json"),
            ],
        );
        s.done();
    });
}

/// A test file may be a symbolic link, which each toolchain compiles where
/// it resolves to a regular file, and a pattern matches it by the link's
/// name, whatever its language. With the root package's test file a link,
/// and then the other language's harness's too, neither registry is stale.
/// Go: TestLangsLinkedTestFiles.
#[test]
fn test_langs_linked_test_files() {
    run("TestLangsLinkedTestFiles", || {
        let mut s = sandbox("TestLangsLinkedTestFiles", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        if !s.link(PACKAGE_TEST_PATH, "") {
            return;
        }
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        if !s.link(&format!("r/{OTHER_TEST_FILE}"), "") {
            return;
        }
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A reader takes the registries in the corpus root's testdata/hypercase/
/// only, and each only where its file's name is the path of the harness it
/// records. A copy of the root package's registry, as c's, is refused, and
/// says whose registry it is. A registry anywhere else is none a reader
/// takes: one in c's own testdata/, and the other language's registry of a
/// corpus root nested at n. With its harness made c's, the copy is c's
/// registry, a second root package of its language, which the check
/// refuses. Go: TestLangsNames.
#[test]
fn test_langs_names() {
    run("TestLangsNames", || {
        let mut s = sandbox("TestLangsNames", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let root = s.read(&rust_registry("."));
        s.write_package_tests("c", "tests in c");
        s.write(
            "testdata/hypercase/rust/c.json",
            &root,
            "a copy of the root package's registry, as c's",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &["testdata/hypercase/rust/c.json can't be read: it records the harness ., whose registry is testdata/hypercase/rust/..json, so its file's name isn't its harness's path, so the run can't tell whose registry it is, or the update that writes it.\nFix the file, or delete it."],
        );
        s.remove("testdata/hypercase/rust/c.json", "remove the copy");
        s.write(
            "c/testdata/hypercase.json",
            &root,
            "the copy, in c's own testdata/",
        );
        s.write(
            &format!("n/r/{OTHER_TEST_FILE}"),
            b"// The nested corpus root's harness.\n",
            "the test file of the other language's harness r over a corpus root nested at n",
        );
        let nested = s.read(&registry_of(OTHER_LANG, "r"));
        s.write(
            "n/testdata/hypercase/go/r.json",
            &nested,
            "its registry, under n",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let mut c = harness_registry(&s, "c", TEST_FILES.rust, true);
        c.suites = Vec::new();
        s.write(
            "testdata/hypercase/rust/c.json",
            &c.marshal(),
            "c's own registry, with no suite",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                ". and ./c, each in a rust registry, register the root-package check for the workspace-root corpus. It runs once per corpus root in each language.\nRegister it in one package of the language.",
            ],
        );
        s.done();
    });
}

/// A registry's language is a name the readers don't interpret. They take
/// a registry of a language neither port writes, py here, as any other,
/// and its test owns its sections. With the registry gone, its sections
/// are no registry's. Go: TestLangsAnyLanguage.
#[test]
fn test_langs_any_language() {
    run("TestLangsAnyLanguage", || {
        let mut s = sandbox("TestLangsAnyLanguage", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        let shout = TestId::new(&raw_shout().suite.name.to_string(), "py");
        s.edit(LANGS_ARCHIVE, "the sections of py's shout", |a| {
            let base = InputId::BASE;
            set(
                &base.out(&shout, "inputs").to_string(),
                "values.txt\n  in/shout/out/values.txt\n",
            )(a);
            set(&base.out(&shout, OUTCOME_FILE).to_string(), "passed\n")(a);
            set(&base.out(&shout, "values.txt").to_string(), "A1 SIX\n")(a);
            *a = a.place();
        });
        s.write(
            "p/test_shout.py",
            b"# The py harness.\n",
            "the test file of a py harness",
        );
        let p = harness_registry(&s, "p", &["test_*.py"], true).marshal();
        s.write(
            &registry_of("py", "p"),
            &p,
            "the registry py's update writes for it, its root package's",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.remove(&registry_of("py", "p"), "remove py's registry");
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: no registry claims out/shout/py/inputs, out/shout/py/outcome and out/shout/py/values.txt: no py test named shout runs over the corpus script.",
            ],
        );
        s.done();
    });
}

/// A directory may have a harness of each language, whose registries are
/// files in their languages' directories. A package in r, beside the other
/// language's harness, writes its registry, and its runs pass. A registry
/// of the other language that the run can't read fails the normal run,
/// which names it, and the update logs it and writes the package's
/// registry still. Go: TestLangsOneDirectory.
#[test]
fn test_langs_one_directory() {
    run("TestLangsOneDirectory", || {
        let mut s = sandbox("TestLangsOneDirectory", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        s.write_package_tests(
            "r",
            "tests of the root package's language in r, beside the other language's harness",
        );
        let r = s.run("r", "raw-pkg-b", true, &[]);
        s.passes(&r);
        assert!(
            s.exists(&rust_registry("r")),
            "the update in r wrote no registry"
        );
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.passes(&r);
        s.write(
            &registry_of(OTHER_LANG, "r"),
            b"{}\n",
            "a damaged registry of the other language's harness in r",
        );
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.fails(
            &r,
            &["testdata/hypercase/go/r.json can't be read: it is not a registry: it holds no format version, so the run can't tell whose registry it is, or the update that writes it.\nFix the file, or delete it."],
        );
        s.remove(&rust_registry("r"), "remove r's registry");
        let r = s.run("r", "raw-pkg-b", true, &[]);
        s.contains(
            &r,
            &[&update_refusal(&[
                "  testdata/hypercase/go/r.json: it is not a registry: it holds no format version",
            ])],
        );
        assert!(
            s.exists(&rust_registry("r")),
            "the update in r wrote no registry"
        );
        s.done();
    });
}

/// A corpus root has a root package in each language whose tests run over
/// it, so that each language's runs check the corpus root as a whole. A
/// language with registries over the corpus root and no root package fails
/// the normal run of every package, of any language: with the other
/// language's harness r registering no root-package check, the root
/// package's run and b's fail, naming the other language. With r's check
/// registered, they pass. A root package of the other language is none of
/// this one's: with the root package of this language gone, b's normal run
/// fails, naming this one. Go: TestLangsRootCheckRequired.
#[test]
fn test_langs_root_check_required() {
    run("TestLangsRootCheckRequired", || {
        let mut s = sandbox("TestLangsRootCheckRequired", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", false);
        s.write_package_tests("b", "a package b of the root package's language");
        let r = s.run("b", "raw-pkg-b", true, &[]);
        s.passes(&r);
        let other = unchecked_refusal("the workspace-root corpus", OTHER_LANG);
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(&r, &[&other]);
        let r = s.run("b", "raw-pkg-b", false, &[]);
        s.fails(&r, &[&other]);
        other_harness(&mut s, "r", true);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let r = s.run("b", "raw-pkg-b", false, &[]);
        s.passes(&r);
        s.remove(PACKAGE_TEST_PATH, "remove the root package's tests");
        s.remove(&rust_registry("."), "and its registry");
        let r = s.run("b", "raw-pkg-b", false, &[]);
        s.fails(
            &r,
            &[&unchecked_refusal("the workspace-root corpus", LANG.rust)],
        );
        s.done();
    });
}

/// A corpus root has one root package in each language, so the
/// root-package check of each runs once. A root package of the other
/// language beside this one's is no second, and a second of the other
/// language is refused, by the language whose registries register it. Each
/// language's sections are its own tests': with the other language's
/// harness gone, its sections are no registry's. Go:
/// TestLangsRootPackages.
#[test]
fn test_langs_root_packages() {
    run("TestLangsRootPackages", || {
        let mut s = sandbox("TestLangsRootPackages", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let mut q = harness_registry(&s, "q", TEST_FILES.go, true);
        q.suites = Vec::new();
        s.write(
            &format!("q/{OTHER_TEST_FILE}"),
            b"// The other language's harness.\n",
            "the test file of a second harness of the other language",
        );
        s.write(
            &registry_of(OTHER_LANG, "q"),
            &q.marshal(),
            "its registry, with no suite",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                "./q and ./r, each in a go registry, register the root-package check for the workspace-root corpus. It runs once per corpus root in each language.\nRegister it in one package of the language.",
            ],
        );
        s.remove(&registry_of(OTHER_LANG, "q"), "remove the second");
        s.remove(&registry_of(OTHER_LANG, "r"), "remove the first");
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.",
            ],
        );
        s.done();
    });
}

/// Where each language's harness lies is free. In the fixture langs-apart,
/// the Rust harness is in rust/, a workspace of its own, and the other
/// language's in go/, and each passes the directory above it, the
/// fixture's root, as its corpus root. Rust's update writes its registry
/// there, named by the harness's path from the corpus root, rust. Until
/// the other language's registry is there too, its sections are no
/// registry's. With it, named go, a normal run takes both, and passes. Go:
/// TestLangsApart.
#[test]
fn test_langs_apart() {
    run("TestLangsApart", || {
        let mut s = sandbox("TestLangsApart", "langs-apart");
        let reg = rust_registry("rust");
        s.remove(&reg, "Rust's registry, which its update writes");
        let r = s.run("rust", "apart-rust", true, &[]);
        s.passes(&r);
        assert!(
            s.exists(&reg),
            "the update in rust/ wrote no registry at {reg}"
        );
        let r = s.run("rust", "apart-rust", false, &[]);
        s.fails(
            &r,
            &[
                "../testdata/script/twice.txtar: no registry claims out/shout/go/inputs, out/shout/go/outcome and out/shout/go/values.txt: no go test named shout runs over the corpus script.",
            ],
        );
        let mut g = registry::parse(&s.read(&reg)).unwrap_or_else(|err| panic!("{err}"));
        g.harness = harness_of("go");
        g.test_files = patterns(TEST_FILES.go);
        let shout = raw_shout().suite;
        g.suites[0].name = shout.name.to_string();
        g.suites[0].description = shout.description;
        s.write(
            &registry_of(OTHER_LANG, "go"),
            &g.marshal(),
            "the registry the other language's update writes for its harness in go/",
        );
        let r = s.run("rust", "apart-rust", false, &[]);
        s.passes(&r);
        s.done();
    });
}
