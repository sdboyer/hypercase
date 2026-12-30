// Ported from github.com/sdboyer/hypercase/langs_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The registries of two languages' hypercases under one corpus root. Each
//! language's readers take every language's registries, from the
//! repository's testdata/hypercase/: a registry is the registry.json of a
//! harness directory there, testdata/hypercase/<language>/<package>/, whose
//! path names its language and its package, and the registry its corpus
//! root and the patterns of its package's test files. The fixture langs is
//! a workspace, the top of its repository, whose root package runs echo
//! over testdata/script/. Each test gives the workspace the other
//! language's package, its registry and the files of its case of shout, as
//! [`other_harness`] writes them. The other language is Go here, where Go's
//! tests give Rust's.

mod common;

use common::*;
use hypercase::archive::{IN, InputId, InputKind, Member, OUT, Section, TestId, VIA, parse_member};
use hypercase::internal::gittest;
use hypercase::internal::registry::{self, Path, Registry, Type, TypeName, Update};
use hypercase::internal::report::{ViewOptions, build_view};
use hypercase::internal::root::{RepoDir, parse_package};
use hypercase::toolchain::{LANG, TEST_COMMAND, TEST_FILES};
use hypercase_selftest::fixtures::FIXTURE_UPDATE;
use hypercase_selftest::fixtures::raw::raw_shout;
use hypercase_selftest::sandbox::{
    PACKAGE_TEST_FILE, PACKAGE_TEST_PATH, drop_sections, insert, rust_harness, rust_registry, set,
};

/// The language of the other port's hypercase, whose registries the
/// readers of a Rust run take beside Rust's. Go: otherLang.
const OTHER_LANG: &str = LANG.go;

/// A file of the other language's harness that the first of its test file
/// patterns, [`TEST_FILES`]' Go side, matches. Go: otherTestFile.
const OTHER_TEST_FILE: &str = "corpus_test.go";

/// The command of the other port's update, which its registries record.
/// Go: otherUpdate.
fn other_update() -> String {
    format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.go)
}

/// Patterns as a registry records them.
fn patterns(ps: &[&str]) -> Vec<String> {
    ps.iter().map(|p| p.to_string()).collect()
}

/// The package in `dir`, a slash path from the workspace root, which is
/// the top of the repository and the corpus root. Go: pkgOf.
fn pkg_of(dir: &str) -> RepoDir {
    parse_package(dir).unwrap_or_else(|err| panic!("{err}"))
}

/// The path, from the workspace root, of the registry of the language
/// `lang` of the package in `dir`. Go: registryOf.
fn registry_of(lang: &str, dir: &str) -> String {
    registry::path_of(lang, &pkg_of(dir))
}

/// The root package's registry, as the update wrote it, with the test file
/// patterns given, and its root-package check registered or not: the
/// update of a run of shout, over the workspace-root corpus, writes it so
/// for a package of any directory. Go: harnessRegistry.
fn harness_registry(s: &Sandbox, test_files: &[&str], root: bool) -> Registry {
    let mut g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
    g.test_files = patterns(test_files);
    g.root_package = root;
    g.update.command = other_update();
    let shout = raw_shout().suite;
    g.suites[0].name = shout.name.to_string();
    g.suites[0].description = shout.description;
    g
}

/// The files of the other language's case of shout on the fixture's input,
/// as its update writes them, by their paths below the archive's directory
/// in its harness directory, sorted. Go: otherFiles.
const OTHER_FILES: &[(&str, &str)] = &[
    (
        "out/shout/inputs",
        "values.txt\n  in/shout/out/values.txt\n",
    ),
    ("out/shout/outcome", "passed\n"),
    ("out/shout/values.txt", "A1 SIX\n"),
];

/// Writes [`OTHER_FILES`] in the harness directory of the language `lang`
/// of the package in `dir`, each noted with `why`.
fn write_other_files(s: &mut Sandbox, lang: &str, dir: &str, why: &str) {
    let h = registry::dir_of(lang, &pkg_of(dir));
    for (p, data) in OTHER_FILES {
        s.write(&format!("{h}/script/twice/{p}"), data.as_bytes(), why);
    }
}

/// Gives `dir` the other language's harness of shout, its test file, its
/// registry, with its root-package check registered or not, and the files
/// of its case. Go: otherHarness.
fn other_harness(s: &mut Sandbox, dir: &str, root: bool) {
    s.write(
        &format!("{dir}/{OTHER_TEST_FILE}"),
        b"// The other language's harness.\n",
        "the test file of the other language's harness",
    );
    let reg = harness_registry(s, TEST_FILES.go, root).marshal();
    s.write(
        &registry_of(OTHER_LANG, dir),
        &reg,
        "the registry the other language's update writes for its harness",
    );
    write_other_files(s, OTHER_LANG, dir, "a file of the other language's case");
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
        const OTHER_STALE: &str = "testdata/hypercase/go/r/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete its harness directory, testdata/hypercase/go/r/, or restore its package's tests.";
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
                &untested_refusal("testdata/hypercase/rust/b/registry.json"),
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

/// A reader takes the registries in the repository's testdata/hypercase/
/// only, each the registry of the package its harness directory's name
/// gives. A copy of the root package's registry, as c's, is c's registry,
/// whose suites the
/// root package's owns too, so the registries disagree. A registry anywhere
/// else is none a reader takes: one in c's own testdata/, and the other
/// language's registry in n's testdata/hypercase/, the registries of a
/// repository whose top is n. Go: TestLangsNames.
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
            "testdata/hypercase/rust/c/registry.json",
            &root,
            "a copy of the root package's registry, as c's",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &["the registries of the workspace-root corpus disagree: the test echo/rust is owned by . and ./c, each as a suite."],
        );
        s.remove_all(
            "testdata/hypercase/rust/c",
            "remove the copy, and its harness directory",
        );
        s.write(
            "c/testdata/hypercase.json",
            &root,
            "the copy, in c's own testdata/",
        );
        s.write(
            &format!("n/r/{OTHER_TEST_FILE}"),
            b"// The nested repository's package.\n",
            "the test file of the other language's package r of a repository whose top is n",
        );
        let nested = s.read(&registry_of(OTHER_LANG, "r"));
        s.write(
            "n/testdata/hypercase/go/r/registry.json",
            &nested,
            "its registry, under n",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A registry's language is a name the readers don't interpret. They take
/// a registry of a language neither port writes, py here, as any other,
/// beside the files of its test's case in its harness directory. With the
/// registry gone, the run refuses the harness directory, which no registry
/// names. Go: TestLangsAnyLanguage.
#[test]
fn test_langs_any_language() {
    run("TestLangsAnyLanguage", || {
        let mut s = sandbox("TestLangsAnyLanguage", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        s.write(
            "p/test_shout.py",
            b"# The py harness.\n",
            "the test file of a py harness",
        );
        let p = harness_registry(&s, &["test_*.py"], true).marshal();
        s.write(
            &registry_of("py", "p"),
            &p,
            "the registry py's update writes for it, its root package's",
        );
        write_other_files(&mut s, "py", "p", "a file of py's case");
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.remove(&registry_of("py", "p"), "remove py's registry");
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/py/p can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.",
            ],
        );
        s.done();
    });
}

/// A directory may have a harness of each language, whose registries are
/// files in their languages' directories. A package in r, beside the other
/// language's harness, writes its registry, and its runs pass. A registry
/// of the other language that the run can't read fails the normal run,
/// which names it, and the update of the other language's package that
/// writes it, where it can tell that package, and the update logs it and
/// writes the package's registry still. Go: TestLangsOneDirectory.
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
            format!("{{\n  \"format\": {}\n}}\n", registry::FORMAT + 1).as_bytes(),
            "a registry of the other language's harness in r, from a later hypercase",
        );
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/hypercase/go/r/registry.json can't be read: it holds format {}, and this hypercase reads format {}.\nRun the update of the go package in r to write it.",
                registry::FORMAT + 1,
                registry::FORMAT
            )],
        );
        s.write(
            &registry_of(OTHER_LANG, "r"),
            b"{}\n",
            "a damaged registry of the other language's harness in r",
        );
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.fails(
            &r,
            &["testdata/hypercase/go/r/registry.json can't be read: it is not a registry: it holds no format version, so the run can't tell what corpus root it names, or the update that writes it.\nFix the file, or delete its harness directory, testdata/hypercase/go/r/."],
        );
        s.remove(&rust_registry("r"), "remove r's registry");
        let r = s.run("r", "raw-pkg-b", true, &[]);
        s.contains(
            &r,
            &[&update_refusal(&[
                "  testdata/hypercase/go/r/registry.json: it is not a registry: it holds no format version",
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
        s.remove_all(
            &rust_harness("."),
            "and its harness directory, with its registry",
        );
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
/// language's files are in its own harness directories: with the other
/// language's registry gone, the run refuses its harness directory, which
/// has the files of its case, and names no corpus root. Go:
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
        let mut q = harness_registry(&s, TEST_FILES.go, true);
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
        s.remove_all(
            &registry::dir_of(OTHER_LANG, &pkg_of("q")),
            "remove the second, and its harness directory",
        );
        s.remove(&registry_of(OTHER_LANG, "r"), "remove the first's registry");
        let r = s.normal("raw-pkg-a", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/go/r can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.",
            ],
        );
        s.done();
    });
}

/// Where each language's harness lies is free. In the fixture langs-apart,
/// the Rust harness is in rust/, a workspace of its own, and the other
/// language's in go/, and each passes the directory above it, the
/// fixture's root, as its corpus root. Rust's update writes its registry,
/// named by its package's path from the fixture's top, rust, which records
/// the update that writes it, run in rust, the workspace's root. Until the
/// other language's registry is there too, the run refuses its harness
/// directory, which has the files of its case. With it, named go, a normal
/// run takes both, and passes. Where the two
/// disagree, the fix names each registry's own update: the other
/// language's, in go, and Rust's, in rust. A suite of one name in both, over
/// raw input views, runs over the same corpora in each: where the other
/// language's harness runs echo too, over the raw input views of script and
/// more, and Rust's over script's alone, the normal run fails, naming each
/// language's corpora. Go: TestLangsApart.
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
                "../testdata/hypercase/go/go can't be read: it has no registry.json, the package's registry, so the run can't tell what corpus root it names, or the update that writes it.\nDelete it, or run the update that writes its registry.json.",
            ],
        );
        let mut g = registry::parse(&s.read(&reg)).unwrap_or_else(|err| panic!("{err}"));
        let want = Update {
            dir: repo_dir("rust"),
            command: format!("{FIXTURE_UPDATE}=1 {}", TEST_COMMAND.rust),
        };
        assert_eq!(
            g.update, want,
            "Rust's registry records the update {:?}, want {want:?}",
            g.update
        );
        g.test_files = patterns(TEST_FILES.go);
        g.update = Update {
            dir: repo_dir("go"),
            command: other_update(),
        };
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
        let script = TypeName {
            spelling: "hypercase_test.Script".to_owned(),
            path: "github.com/sdboyer/hypercase_test.Script".to_owned(),
        };
        g.types = vec![Type {
            dir: "script".to_owned(),
            description: "Scripts.".to_owned(),
            r#type: script.clone(),
            perturbations: Vec::new(),
        }];
        g.suites[0].consumes = script;
        s.write(
            &registry_of(OTHER_LANG, "go"),
            &g.marshal(),
            "the other language's registry, whose suite consumes the corpus type of script, where Rust's suite reads its raw input views",
        );
        let r = s.run("rust", "apart-rust", false, &[]);
        s.fails(
            &r,
            &[&format!(
                "If the code does one of these already, a registry is stale. Each registry's update rewrites it: run {} in go and {FIXTURE_UPDATE}=1 {} in rust.",
                other_update(),
                TEST_COMMAND.rust
            )],
        );
        let mut o = registry::parse(&s.read(&reg)).unwrap_or_else(|err| panic!("{err}"));
        o.test_files = patterns(TEST_FILES.go);
        o.update = Update {
            dir: repo_dir("go"),
            command: other_update(),
        };
        let (mut shout, mut echo) = (o.suites[0].clone(), o.suites[0].clone());
        let raw = raw_shout().suite;
        shout.name = raw.name.to_string();
        shout.description = raw.description;
        echo.corpora = vec!["more".to_owned(), "script".to_owned()];
        echo.paths.insert(
            0,
            Path {
                corpus: "more".to_owned(),
                converters: Vec::new(),
            },
        );
        o.suites = vec![echo, shout];
        s.write(
            &registry_of(OTHER_LANG, "go"),
            &o.marshal(),
            "the other language's registry, whose harness runs echo too, over the raw input views of script and more, where Rust's runs over script's alone",
        );
        let r = s.run("rust", "apart-rust", false, &[]);
        s.fails(
            &r,
            &[
                "the suite echo runs over the raw input views of different corpora in different languages:\n  ./go in go: testdata/more/ and testdata/script/\n  ./rust in rust: testdata/script/\n",
            ],
        );
        s.done();
    });
}

/// The name of the language `l`'s copy of a section, `m`, that the root
/// package's update writes, where `m` is one: a section of a test of the
/// root package's language, or of a variant its perturbation makes, in `l`.
/// Go: inLang.
fn in_lang(m: &Member, l: &str) -> Option<String> {
    let mut input = m.input().clone();
    let made = input.kind() == Some(InputKind::Perturbation) && input.lang() == LANG.rust;
    if made {
        input = InputId::perturbation(input.name(), l);
    }
    let test = TestId::new(m.test().name(), l);
    if m.top() == OUT && m.test().lang() == LANG.rust {
        Some(input.out(&test, m.path()).to_string())
    } else if m.top() == VIA && m.test().lang() == LANG.rust {
        Some(input.via(&test, m.path()).to_string())
    } else if made && m.top() == IN {
        Some(input.r#in(m.path()).to_string())
    } else if made {
        Some(input.section(m.top()).to_string())
    } else {
        None
    }
}

/// Gives `dir` the other language's harness, its test file and its
/// registry, which registers what the root package does, and gives each
/// archive of the corpus in `corpus`, a slash path from the workspace root,
/// the other language's files in that harness directory: a copy, in the
/// other language, of each file the root package's update wrote. Go:
/// mirror.
fn mirror(s: &mut Sandbox, dir: &str, corpus: &str) {
    mirror_as(s, OTHER_LANG, "the other language", dir, corpus);
}

/// [`mirror`] in the language `l`, which `who` names in the steps: it gives
/// `dir` `l`'s harness, whose test files and update are the other
/// language's, and each archive of the corpus in `corpus` a copy, in `l`,
/// of each file the root package's update wrote. Go: mirrorAs.
fn mirror_as(s: &mut Sandbox, l: &str, who: &str, dir: &str, corpus: &str) {
    let mut g = registry::parse(&s.read(&rust_registry("."))).unwrap_or_else(|err| panic!("{err}"));
    g.test_files = patterns(TEST_FILES.go);
    g.update.command = other_update();
    s.write(
        &format!("{dir}/{OTHER_TEST_FILE}"),
        b"// The other language's harness.\n",
        &format!("the test file of {who}'s harness"),
    );
    s.write(
        &registry_of(l, dir),
        &g.marshal(),
        &format!("the registry {who}'s update writes for its harness"),
    );
    let mut names: Vec<String> = std::fs::read_dir(s.path(corpus))
        .unwrap_or_else(|err| panic!("{err}"))
        .map(|e| {
            e.unwrap_or_else(|err| panic!("{err}"))
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    for name in names {
        s.edit(
            &format!("{corpus}/{name}"),
            &format!("{who}'s sections, a copy of the root package's language's"),
            |a| {
                let mut copies = Vec::new();
                for sec in &a.sections {
                    let m = parse_member(&sec.name).unwrap_or_else(|err| panic!("{err}"));
                    if let Some(name) = in_lang(&m, l) {
                        copies.push(Section {
                            name,
                            data: sec.data.clone(),
                        });
                    }
                }
                a.sections.extend(copies);
                *a = a.place();
            },
        );
    }
}

/// A test of one name in two languages is one test, so each of its cases
/// commits the same files in both, as the root-package check of each language
/// compares them. With the other language's harness registering what the root
/// package does, and each archive committing the other language's sections as a
/// copy of this one's, a normal run passes. The other language's echo described
/// otherwise is refused. A file of the other language's case of a base, or of a
/// hand-written variant, that differs from this one's fails the normal run,
/// which names both cases, each file, and each language's update; an update
/// passes, since the other language's update writes its files. A case a gap
/// marks, in either language, isn't compared. A perturbation of one name in two
/// languages is one perturbation: a file of the other language's case on the
/// variant its upper makes that differs from this one's on the variant this
/// language's upper makes fails the normal run, which offers no line of a
/// differences section, since none marks the cases on a perturbation's
/// variants, until a gap marks it. A file that one language's case commits
/// and the other's doesn't fails the normal run. So does a variant of the
/// other language's upper whose in/ tree differs from this one's, and a
/// variant this language's looped makes that the other language's looped
/// declines, until a gap marks the other language's variant.
/// A variant a gap marks isn't compared, nor are the cases on it, but where it
/// is the same as the variants no gap marks, the gap is closed, and the normal
/// run fails; another marked variant closes no gap, so two languages may mark
/// the same variant. A variant a language's update hasn't written isn't
/// compared: the run of the language whose variant it is fails on it, and names
/// its update. A gap that marks a variant the archive doesn't record, none of
/// whose in/, delete and declined sections it commits, marks nothing, as the
/// run judges it: where the variant's cases' sections stay, the run fails on
/// the variant, which isn't written, and the root-package check compares it, as
/// it compares a variant no gap marks. Go: TestLangsCompared.
#[test]
fn test_langs_compared() {
    run("TestLangsCompared", || {
        let mut s = sandbox("TestLangsCompared", "perturbations");
        const TWICE: &str = "testdata/script/twice.txtar";
        s.edit(
            TWICE,
            "a hand-written variant, doubled",
            insert(
                "variant/doubled/about",
                "A1 is twice B1, which is doubled.\n",
                "variant/doubled/in/",
            ),
        );
        s.edit(
            TWICE,
            "doubled's value",
            set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"),
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        mirror(&mut s, "r", "testdata/script");
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        let reg = registry_of(OTHER_LANG, "r");
        let g = registry::parse(&s.read(&reg)).unwrap_or_else(|err| panic!("{err}"));
        let mut described = g.clone();
        described.suites[0].description =
            "Does what the input's do/ tree says, in the other language.".to_owned();
        s.write(
            &reg,
            &described.marshal(),
            "the other language's echo, described otherwise",
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["the registries of the workspace-root corpus disagree: the test echo is declared otherwise in different languages, in description:"],
        );
        s.write(
            &reg,
            &g.marshal(),
            "the other language's echo, described alike",
        );

        s.edit(
            TWICE,
            "the other language's echo prints other values",
            |a| {
                set("out/echo/go/values.txt", "a1 seven\n")(a);
                set("variant/doubled/out/echo/go/values.txt", "a1 thirteen\n")(a);
            },
        );
        let updates = format!(
            "rust's is {FIXTURE_UPDATE}=1 {} at the repository's top, and go's is {} at the repository's top.",
            TEST_COMMAND.rust,
            other_update()
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                &format!("testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/go commit different files.\nout/echo/rust/values.txt and out/echo/go/values.txt differ (-rust +go):\n- a1 six\n+ a1 seven\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {updates}"),
                "testdata/script/twice.txtar: script/twice/variant/doubled#echo/rust and script/twice/variant/doubled#echo/go commit different files.\nvariant/doubled/out/echo/rust/values.txt and variant/doubled/out/echo/go/values.txt differ (-rust +go):\n- a1 twelve\n+ a1 thirteen\n",
            ],
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "gaps mark the other language's case of the base, and this one's of doubled, which errs now, and whose files go",
            |a| {
                insert(
                    "gaps",
                    "echo/go The other language's echo prints a1 six. Waits on sheets#9.\n",
                    "out/",
                )(a);
                insert(
                    "variant/doubled/gaps",
                    "echo/rust echo errs on no input. Waits on sheets#9.\n",
                    "variant/doubled/in/",
                )(a);
                set("variant/doubled/in/do/error", "A1: doubled\n")(a);
                drop_sections("variant/doubled/out/echo/rust/")(a);
            },
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the other language's upper's variant prints another value",
            set("perturbation/upper/go/out/echo/go/values.txt", "A1 SEVEN\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!("testdata/script/twice.txtar: script/twice/perturbation/upper/rust#echo/rust and script/twice/perturbation/upper/go#echo/go commit different files.\nperturbation/upper/rust/out/echo/rust/values.txt and perturbation/upper/go/out/echo/go/values.txt differ (-rust +go):\n- A1 SIX\n+ A1 SEVEN\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {updates}")],
        );
        // The message offers no line: none accepts a difference between the
        // cases on perturbations' variants. Today's behavior, which
        // sdboyer/hypercase#305 tracks.
        s.lacks(&r, &["differ by design"]);
        s.edit(
            TWICE,
            "a gap marks the other language's case of its upper's variant",
            set(
                "gaps",
                "echo/go The other language's echo prints a1 six. Waits on sheets#9.\nperturbation/upper/go echo/go The other language's echo prints A1 SIX. Waits on sheets#9.\n",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the gaps of the base are gone, the other language's upper's variant prints A1 SIX again, and the other language's case of the base commits no values.txt",
            |a| {
                drop_sections("gaps")(a);
                set("perturbation/upper/go/out/echo/go/values.txt", "A1 SIX\n")(a);
                drop_sections("out/echo/go/values.txt")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/go commit different files.\nout/echo/rust/values.txt is committed, and out/echo/go/values.txt isn't.\nA test of one name is one test"],
        );
        s.edit(
            TWICE,
            "the other language's case of the base commits values.txt again",
            |a| {
                set("out/echo/go/values.txt", "a1 six\n")(a);
                *a = a.place();
            },
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        let variants = format!(
            "A perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: {updates}"
        );
        s.edit(
            TWICE,
            "the other language's upper makes another do/out/values.txt",
            set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!("testdata/script/twice.txtar: script/twice/perturbation/upper/rust and script/twice/perturbation/upper/go are different variants.\nperturbation/upper/rust/in/do/out/values.txt and perturbation/upper/go/in/do/out/values.txt differ (-rust +go):\n- A1 SIX\n+ A1 SEVEN\n{variants}")],
        );
        s.edit(
            TWICE,
            "the other language's upper makes this one's do/out/values.txt again",
            set("perturbation/upper/go/in/do/out/values.txt", "A1 SIX\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the other language's upper makes another do/out/values.txt, its echo prints it, and a gap marks its variant",
            |a| {
                set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n")(a);
                set("perturbation/upper/go/out/echo/go/values.txt", "A1 SEVEN\n")(a);
                insert(
                    "gaps",
                    "perturbation/upper/go * The other language's upper makes A1 SEVEN. Waits on sheets#12.\n",
                    "out/",
                )(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the other language's upper makes this one's do/out/values.txt again, and the gap stays",
            set("perturbation/upper/go/in/do/out/values.txt", "A1 SIX\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: gaps, line 1, marks script/twice/perturbation/upper/go, which is the same variant as script/twice/perturbation/upper/rust: the gap is closed.\nRemove the line."],
        );
        s.lacks(&r, &["commit different files"]);
        s.edit(
            TWICE,
            "a gap marks this language's upper variant too, which is the same as the other's",
            set(
                "gaps",
                "perturbation/upper/rust * This language's upper makes A1 SIX, as the other's does. Waits on sheets#12.\nperturbation/upper/go * The other language's upper makes A1 SEVEN. Waits on sheets#12.\n",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the gap is gone, and the other language's echo prints A1 SIX again",
            |a| {
                drop_sections("gaps")(a);
                set("perturbation/upper/go/out/echo/go/values.txt", "A1 SIX\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let made = s.merged(TWICE);
        s.edit(
            TWICE,
            "the other language's update hasn't written its looped variant",
            drop_sections("perturbation/looped/go/"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.lacks(&r, &["different variants"]);
        s.edit(
            TWICE,
            "the other language's looped declines the base",
            |a| {
                set(
                    "perturbation/looped/go/declined",
                    "the base's do/ tree already errs\n",
                )(a);
                *a = a.place();
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: script/twice/perturbation/looped/rust and script/twice/perturbation/looped/go are different variants.\nperturbation/looped/go/declined is committed, and perturbation/looped/rust/declined isn't.\nperturbation/looped/rust/in/do/error is committed, and perturbation/looped/go/in/do/error isn't.\n"],
        );
        s.edit(
            TWICE,
            "a gap marks the other language's looped variant",
            insert(
                "gaps",
                "perturbation/looped/go * The other language's looped declines the base. Waits on sheets#11.\n",
                "out/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.lacks(&r, &["different variants"]);
        s.restore_merged(
            TWICE,
            &made,
            "the other language's looped makes this one's variant again",
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "this language's update hasn't written its looped variant",
            drop_sections("perturbation/looped/rust/"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!(
                "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\nlooped's variant of the base isn't written: its owner's harness directory has none of its inputs.\nRun {FIXTURE_UPDATE}=1 {} to write them",
                TEST_COMMAND.rust
            )],
        );
        s.lacks(&r, &["different variants"]);
        s.restore_merged(
            TWICE,
            &made,
            "this language's looped variant, written again",
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "a gap marks this language's looped variant, whose in/ tree goes, and the sections of its cases stay",
            |a| {
                insert(
                    "gaps",
                    "perturbation/looped/rust * This language's looped adds do/error. Waits on sheets#11.\n",
                    "out/",
                )(a);
                drop_sections("perturbation/looped/rust/in/")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: script/twice/perturbation/looped/rust and script/twice/perturbation/looped/go are different variants.\nperturbation/looped/go/in/do/error is committed, and perturbation/looped/rust/in/do/error isn't.\nperturbation/looped/go/in/resolve/error is committed, and perturbation/looped/rust/in/resolve/error isn't.\n",
                "script/twice/perturbation/looped/rust: Adds do/error and resolve/error, so echo and resolve err as on a cycle.\nlooped's variant of the base isn't written: its owner's harness directory has none of its inputs.\n",
            ],
        );
        s.restore_merged(
            TWICE,
            &made,
            "this language's looped variant, written again, and its gap gone",
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.done();
    });
}

/// A file converter's product is a file of each of its cases, so the
/// root-package check compares it as it compares the case's outputs. With
/// the other language's harness registering what the root package does,
/// and each archive committing the other language's sections as a copy of
/// this one's, a normal run passes. A file of the product of the other
/// language's import that differs from this one's fails it. Go:
/// TestLangsComparedProducts.
#[test]
fn test_langs_compared_products() {
    run("TestLangsComparedProducts", || {
        let mut s = sandbox("TestLangsComparedProducts", "chain");
        let r = s.update("chain", &[]);
        s.passes(&r);
        mirror(&mut s, "r", "testdata/export");
        let r = s.normal("chain", &[]);
        s.passes(&r);
        s.edit(
            "testdata/export/prices.txtar",
            "the other language's import quotes B1 otherwise",
            set("via/import/go/quote/B1", "=A1*3\n"),
        );
        let r = s.normal("chain", &[]);
        s.fails(
            &r,
            &["testdata/export/prices.txtar: export/prices#import/rust and export/prices#import/go commit different files.\nvia/import/rust/quote/B1 and via/import/go/quote/B1 differ (-rust +go):\n- =A1*2\n+ =A1*3\nA test of one name is one test"],
        );
        s.done();
    });
}

/// A line of an input's differences section says that two languages' cases
/// of one test differ by design, and cites the document that says why, so
/// the root-package check accepts the files they commit although they
/// differ. With the other language's harness registering what the root
/// package does, and each archive committing the other language's sections
/// as a copy of this one's, a normal run passes. Where the other language's
/// cases of the base and of the hand-written variant doubled print other
/// values, the normal run fails on each, and says how to mark a difference
/// by design. The base's line accepts the base's difference, and only the
/// base's; doubled's own line accepts doubled's. An update passes with the
/// lines in place. A line accepts any difference between its two cases, so
/// where the other language's case of the base prints yet another value,
/// the normal run passes still. The base's line doesn't reach the cases on
/// upper's variants: where the other language's prints another value, the
/// normal run fails, and offers no line. Where the other language's case of
/// the base prints this one's value again, the base's line is stale, and
/// the normal run fails on it, while the view shows the cases agree; but
/// where a gap marks one of the two cases the line names, the comparison
/// leaves that case out, and the line fails nothing.
/// A line that names a test no registry has over the corpus fails the
/// normal run, as a gap's does, and a line with no document is a problem of
/// the archive's form. Go: TestLangsByDesign.
#[test]
fn test_langs_by_design() {
    run("TestLangsByDesign", || {
        let mut s = sandbox("TestLangsByDesign", "perturbations");
        const TWICE: &str = "testdata/script/twice.txtar";
        s.edit(
            TWICE,
            "a hand-written variant, doubled",
            insert(
                "variant/doubled/about",
                "A1 is twice B1, which is doubled.\n",
                "variant/doubled/in/",
            ),
        );
        s.edit(
            TWICE,
            "doubled's value",
            set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"),
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        mirror(&mut s, "r", "testdata/script");
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        s.edit(
            TWICE,
            "the other language's echo spells the values of the base and of doubled out",
            |a| {
                set("out/echo/go/values.txt", "a1 six (6)\n")(a);
                set("variant/doubled/out/echo/go/values.txt", "a1 twelve (12)\n")(a);
            },
        );
        let updates = format!(
            "rust's is {FIXTURE_UPDATE}=1 {} at the repository's top, and go's is {} at the repository's top.",
            TEST_COMMAND.rust,
            other_update()
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                &format!("testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/go commit different files.\nout/echo/rust/values.txt and out/echo/go/values.txt differ (-rust +go):\n- a1 six\n+ a1 six (6)\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {updates} If the cases differ by design, say so in a line of differences instead: echo/rust echo/go <doc> <why>, with the document that says why."),
                "testdata/script/twice.txtar: script/twice/variant/doubled#echo/rust and script/twice/variant/doubled#echo/go commit different files.\n",
                "If the cases differ by design, say so in a line of variant/doubled/differences instead: echo/rust echo/go <doc> <why>, with the document that says why.",
            ],
        );

        s.edit(
            TWICE,
            "a line says the base's cases differ by design",
            insert(
                "differences",
                "echo/rust echo/go docs/echo.md The other language's echo spells each value out after its words.\n",
                "out/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: script/twice/variant/doubled#echo/rust and script/twice/variant/doubled#echo/go commit different files.\n"],
        );
        s.lacks(
            &r,
            &["script/twice#echo/rust and script/twice#echo/go commit different files"],
        );
        s.edit(
            TWICE,
            "doubled's own line says its cases differ by design",
            insert(
                "variant/doubled/differences",
                "echo/go echo/rust docs/echo.md The other language's echo spells each value out after its words.\n",
                "variant/doubled/in/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the other language's echo spells the base's value out otherwise",
            set("out/echo/go/values.txt", "a1 SIX (6)\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        // The base's line doesn't reach the cases on its perturbations'
        // variants, and the message offers no line: today's behavior, which
        // sdboyer/hypercase#305 tracks.
        s.edit(
            TWICE,
            "the other language's echo spells upper's value out",
            set("perturbation/upper/go/out/echo/go/values.txt", "A1 SIX (6)\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: script/twice/perturbation/upper/rust#echo/rust and script/twice/perturbation/upper/go#echo/go commit different files.\n"],
        );
        s.lacks(&r, &["differ by design"]);
        s.edit(
            TWICE,
            "the other language's echo prints upper's value as this one's does",
            set("perturbation/upper/go/out/echo/go/values.txt", "A1 SIX\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        s.edit(
            TWICE,
            "the other language's echo prints the base's value as this one's does",
            set("out/echo/go/values.txt", "a1 six\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: differences, line 1, says script/twice#echo/rust and script/twice#echo/go differ by design, and they commit the same files: the difference is gone.\nRemove the line."],
        );
        // The view shows the cases agree, though the run fails on the line:
        // today's behavior, which sdboyer/hypercase#304 tracks.
        let got = viewed(&mut s, "echo");
        if !got.iter().any(|l| l == "script/twice script/twice agrees") {
            s.error(format!(
                "hypercase view's built-in cross-check echo has the inputs\n{}\nwant script/twice script/twice agrees among them",
                got.join("\n")
            ));
        }
        // A gap on one of the line's cases suspends the line, and nothing
        // says the archive holds both: today's behavior, which
        // sdboyer/hypercase#307 tracks.
        s.edit(
            TWICE,
            "a gap marks the other language's case of the base",
            insert(
                "gaps",
                "echo/go The other language's echo prints a1 six. Waits on sheets#9.\n",
                "differences",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        s.edit(
            TWICE,
            "the gap is gone, and the other language's echo spells the base's value out again",
            |a| {
                drop_sections("gaps")(a);
                set("out/echo/go/values.txt", "a1 six (6)\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);

        s.edit(
            TWICE,
            "the base's line names zig's echo too",
            set(
                "differences",
                "echo/rust echo/go docs/echo.md The other language's echo spells each value out after its words.\necho/rust echo/zig docs/echo.md Zig's echo spells each value out too.\n",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: differences, line 2, names echo/zig, and no zig registry has a test named echo over the corpus script.\nRegister the test, or remove the line."],
        );
        s.edit(
            TWICE,
            "the base's line cites no document",
            set("differences", "echo/rust echo/go\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar has problems of form, so none of its cases run, and no update writes its files:\n          differences, line 1: the line names echo/rust and echo/go and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why\n"],
        );
        s.done();
    });
}

/// Where three languages run a test of one name, and list a perturbation
/// of one name, a gap that marks one language's case, or its variant,
/// leaves that side out, and the root-package check compares the other two.
/// With the other language's harness and zig's each registering what the
/// root package does, and each archive committing their sections as a copy
/// of this one's, a normal run passes. Where a gap marks the other
/// language's case of the base, and zig's echo prints another value, the
/// normal run fails on this language's case and zig's, and the view shows
/// the base's cases differ, the other language's left out. Where a gap
/// marks the other language's variant of upper instead, and zig's upper
/// makes another do/out/values.txt, the normal run fails on this language's
/// variant and zig's, and the view shows the cases on the variants agree,
/// the other language's left out by its variant's gap. Where no gap marks a
/// case, and zig's echo spells the base's value out, the normal run fails
/// on this language's case and zig's, until a line of the differences
/// section says the other language's case and zig's differ by design: the
/// other language's commits the same files as this one's, so the line
/// accepts the difference between this one's and zig's. The view shows the
/// base's cases differ still: today's behavior, which
/// sdboyer/hypercase#304 tracks. Go: TestLangsMarkedOfThree.
#[test]
fn test_langs_marked_of_three() {
    run("TestLangsMarkedOfThree", || {
        const ZIG: &str = "zig";
        let mut s = sandbox("TestLangsMarkedOfThree", "perturbations");
        const TWICE: &str = "testdata/script/twice.txtar";
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        mirror(&mut s, "r", "testdata/script");
        mirror_as(&mut s, ZIG, ZIG, "z", "testdata/script");
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        const BASE: &str = "script/twice script/twice script/twice";
        const LOOPED: &str = "script/twice/perturbation/looped/rust script/twice/perturbation/looped/go script/twice/perturbation/looped/zig";
        const UPPER: &str = "script/twice/perturbation/upper/rust script/twice/perturbation/upper/go script/twice/perturbation/upper/zig";
        // want checks the inputs of twice, the archive the test changes.
        let want = |s: &mut Sandbox, lines: &[String]| {
            let mut got = viewed(s, "echo");
            got.retain(|l| l.starts_with("script/twice"));
            if got != lines {
                s.error(format!(
                    "hypercase view's built-in cross-check echo has the inputs of twice\n{}\nwant\n{}",
                    got.join("\n"),
                    lines.join("\n")
                ));
            }
        };
        want(
            &mut s,
            &[
                format!("{BASE} agrees"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );

        let updates = format!(
            "rust's is {FIXTURE_UPDATE}=1 {} at the repository's top, and zig's is {} at the repository's top.",
            TEST_COMMAND.rust,
            other_update()
        );
        s.edit(
            TWICE,
            "a gap marks the other language's case of the base, and zig's echo prints another value",
            |a| {
                insert(
                    "gaps",
                    "echo/go The other language's echo prints a1 six. Waits on sheets#9.\n",
                    "out/",
                )(a);
                set("out/echo/zig/values.txt", "a1 seven\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/zig commit different files.\nout/echo/rust/values.txt and out/echo/zig/values.txt differ (-rust +zig):\n- a1 six\n+ a1 seven\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {updates}"
            )],
        );
        want(
            &mut s,
            &[
                format!("{BASE} differs values.txt marked echo/go"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );

        s.edit(
            TWICE,
            "zig's echo prints a1 six again, a gap marks the other language's variant of upper instead, and zig's upper makes another do/out/values.txt",
            |a| {
                set("out/echo/zig/values.txt", "a1 six\n")(a);
                set(
                    "gaps",
                    "perturbation/upper/go * The other language's upper makes A1 SIX. Waits on sheets#12.\n",
                )(a);
                set("perturbation/upper/zig/in/do/out/values.txt", "A1 SEVEN\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/script/twice.txtar: script/twice/perturbation/upper/rust and script/twice/perturbation/upper/zig are different variants.\nperturbation/upper/rust/in/do/out/values.txt and perturbation/upper/zig/in/do/out/values.txt differ (-rust +zig):\n- A1 SIX\n+ A1 SEVEN\nA perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: {updates}"
            )],
        );
        want(
            &mut s,
            &[
                format!("{BASE} agrees"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees marked echo/go by its variant echo/go"),
            ],
        );

        s.edit(
            TWICE,
            "zig's upper makes A1 SIX again, the gap is gone, and zig's echo spells the base's value out",
            |a| {
                set("perturbation/upper/zig/in/do/out/values.txt", "A1 SIX\n")(a);
                drop_sections("gaps")(a);
                set("out/echo/zig/values.txt", "a1 six (6)\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[&format!(
                "testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/zig commit different files.\nout/echo/rust/values.txt and out/echo/zig/values.txt differ (-rust +zig):\n- a1 six\n+ a1 six (6)\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: {updates} If the cases differ by design, say so in a line of differences instead: echo/rust echo/zig <doc> <why>, with the document that says why."
            )],
        );
        s.edit(
            TWICE,
            "a line says the other language's case of the base and zig's differ by design",
            insert(
                "differences",
                "echo/go echo/zig docs/echo.md Zig's echo spells each value out after its words.\n",
                "out/",
            ),
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        want(
            &mut s,
            &[
                format!("{BASE} differs values.txt"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );
        s.done();
    });
}

/// The inputs of the cross-check hypercase view shows built in for the test
/// `name`, as the view of the sandbox's working tree has them, each a line
/// of its inputs, its standing, and its detail and its product's files that
/// differ, then the tests whose case a gap marks, which it leaves out, and
/// those of them whose variant's gap marks them, which it notes in the
/// transcript. The first time, it makes the
/// sandbox a git repository, which the view reads. Go: viewed.
fn viewed(s: &mut Sandbox, name: &str) -> Vec<String> {
    if !s.exists(".git/HEAD") {
        s.git(&["init", "-q", "-b", "main", "--object-format=sha1"]);
    }
    let m = build_view(&ViewOptions {
        dir: s.dir().to_str().expect("a UTF-8 path").to_owned(),
        env: Some(gittest::env()),
        ..ViewOptions::default()
    })
    .unwrap_or_else(|err| panic!("hypercase view of the sandbox: {err}"));
    let mut out = Vec::new();
    for cl in m
        .cross_checks
        .iter()
        .filter(|c| c.built_in && c.name == name)
    {
        for g in &cl.groups {
            for input in &g.inputs {
                let files: Vec<&str> = input
                    .detail
                    .iter()
                    .chain(&input.product)
                    .map(String::as_str)
                    .collect();
                let mut line = format!(
                    "{} {} {}",
                    input.inputs.join(" "),
                    input.standing,
                    files.join(", ")
                )
                .trim()
                .to_owned();
                if !input.marked.is_empty() {
                    line += &format!(" marked {}", input.marked.join(", "));
                }
                if !input.by_variant.is_empty() {
                    line += &format!(" by its variant {}", input.by_variant.join(", "));
                }
                out.push(line);
            }
        }
    }
    s.note(&format!(
        "hypercase view's built-in cross-check {name}:\n{}",
        out.join("\n")
    ));
    out
}

/// hypercase view shows the cross-check hypercase has built in for a test
/// of one name in two languages, through the comparison the root-package
/// check makes, so it says what a normal run says. With the other
/// language's harness registering what the root package does, and each
/// archive committing the other language's sections as a copy of this
/// one's, a normal run passes, and echo's cases agree on the base, on the
/// hand-written variant doubled and on each perturbation's variants, each
/// language's on its own. Where the other language's cases of the base and
/// of doubled print other values, the normal run fails on each, and the
/// view shows each input's cases differ in values.txt. Where gaps mark the
/// other language's case of the base and this one's of doubled, the normal
/// run passes, and the view shows each exempt, with the test whose gap
/// exempts it. Where the other language's case of its upper's variant
/// prints another value, the normal run fails, and the view shows the two
/// variants' cases differ. Where the other language's update hasn't written
/// its looped variant, the normal run passes, and the view shows looped's
/// variants' cases unpaired, with the other language's test, which has no
/// case. Go: TestLangsViewed.
#[test]
fn test_langs_viewed() {
    run("TestLangsViewed", || {
        let mut s = sandbox("TestLangsViewed", "perturbations");
        const TWICE: &str = "testdata/script/twice.txtar";
        s.edit(
            TWICE,
            "a hand-written variant, doubled",
            insert(
                "variant/doubled/about",
                "A1 is twice B1, which is doubled.\n",
                "variant/doubled/in/",
            ),
        );
        s.edit(
            TWICE,
            "doubled's value",
            set("variant/doubled/in/do/out/values.txt", "a1 twelve\n"),
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        mirror(&mut s, "r", "testdata/script");
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        const BASE: &str = "script/twice script/twice";
        const DOUBLED: &str = "script/twice/variant/doubled script/twice/variant/doubled";
        const LOOPED: &str =
            "script/twice/perturbation/looped/rust script/twice/perturbation/looped/go";
        const UPPER: &str =
            "script/twice/perturbation/upper/rust script/twice/perturbation/upper/go";
        // want checks the inputs of twice, the archive the test changes.
        let want = |s: &mut Sandbox, lines: &[String]| {
            let mut got = viewed(s, "echo");
            got.retain(|l| l.starts_with("script/twice"));
            if got != lines {
                s.error(format!(
                    "hypercase view's built-in cross-check echo has the inputs of twice\n{}\nwant\n{}",
                    got.join("\n"),
                    lines.join("\n")
                ));
            }
        };
        want(
            &mut s,
            &[
                format!("{BASE} agrees"),
                format!("{DOUBLED} agrees"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );

        s.edit(
            TWICE,
            "the other language's echo prints other values",
            |a| {
                set("out/echo/go/values.txt", "a1 seven\n")(a);
                set("variant/doubled/out/echo/go/values.txt", "a1 thirteen\n")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &[
                "testdata/script/twice.txtar: script/twice#echo/rust and script/twice#echo/go commit different files.\nout/echo/rust/values.txt and out/echo/go/values.txt differ (-rust +go):\n",
                "testdata/script/twice.txtar: script/twice/variant/doubled#echo/rust and script/twice/variant/doubled#echo/go commit different files.\nvariant/doubled/out/echo/rust/values.txt and variant/doubled/out/echo/go/values.txt differ (-rust +go):\n",
            ],
        );
        want(
            &mut s,
            &[
                format!("{BASE} differs values.txt"),
                format!("{DOUBLED} differs values.txt"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );

        s.edit(
            TWICE,
            "gaps mark the other language's case of the base, and this one's of doubled, which errs now, and whose files go",
            |a| {
                insert(
                    "gaps",
                    "echo/go The other language's echo prints a1 six. Waits on sheets#9.\n",
                    "out/",
                )(a);
                insert(
                    "variant/doubled/gaps",
                    "echo/rust echo errs on no input. Waits on sheets#9.\n",
                    "variant/doubled/in/",
                )(a);
                set("variant/doubled/in/do/error", "A1: doubled\n")(a);
                drop_sections("variant/doubled/out/echo/rust/")(a);
            },
        );
        let r = s.update("perturbations", &[]);
        s.passes(&r);
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        want(
            &mut s,
            &[
                format!("{BASE} exempt echo/go"),
                format!("{DOUBLED} exempt echo/rust"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} agrees"),
            ],
        );

        s.edit(
            TWICE,
            "the other language's upper's variant prints another value",
            set("perturbation/upper/go/out/echo/go/values.txt", "A1 SEVEN\n"),
        );
        let r = s.normal("perturbations", &[]);
        s.fails(
            &r,
            &["testdata/script/twice.txtar: script/twice/perturbation/upper/rust#echo/rust and script/twice/perturbation/upper/go#echo/go commit different files.\nperturbation/upper/rust/out/echo/rust/values.txt and perturbation/upper/go/out/echo/go/values.txt differ (-rust +go):\n"],
        );
        want(
            &mut s,
            &[
                format!("{BASE} exempt echo/go"),
                format!("{DOUBLED} exempt echo/rust"),
                format!("{LOOPED} agrees"),
                format!("{UPPER} differs values.txt"),
            ],
        );

        s.edit(
            TWICE,
            "the other language's upper's variant prints A1 SIX again, and the other language's update hasn't written its looped variant",
            |a| {
                set("perturbation/upper/go/out/echo/go/values.txt", "A1 SIX\n")(a);
                drop_sections("perturbation/looped/go/")(a);
            },
        );
        let r = s.normal("perturbations", &[]);
        s.passes(&r);
        want(
            &mut s,
            &[
                format!("{BASE} exempt echo/go"),
                format!("{DOUBLED} exempt echo/rust"),
                format!("{LOOPED} unpaired echo/go"),
                format!("{UPPER} agrees"),
            ],
        );
        s.done();
    });
}
