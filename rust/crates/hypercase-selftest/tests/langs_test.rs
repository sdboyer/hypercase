// Ported from github.com/sdboyer/hypercase/langs_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The registries of two languages' hypercases under one corpus root. Each
//! language's readers take every language's registries, by what the
//! registries record: where each sits, and the patterns of its harness's
//! test files. The fixture langs is a workspace whose root package runs
//! echo over testdata/script/, and whose archive has the sections of the
//! other language's shout too. Each test gives the workspace the other
//! language's harness, as [`other_harness`] writes it. The other language
//! is Go here, where Go's tests give Rust's.

mod common;

use common::*;
use hypercase::archive::{InputId, OUTCOME_FILE, TestId};
use hypercase::internal::registry::{self, Registry, TypeName};
use hypercase::internal::root::parse_pkg;
use hypercase::toolchain::{LANG, TEST_FILES};
use hypercase_selftest::fixtures::raw::raw_shout;
use hypercase_selftest::sandbox::{PACKAGE_TEST_FILE, PACKAGE_TEST_PATH, set};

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

/// The root package's registry, as the update wrote it, made the registry
/// of the harness in `dir` of the language `lang`, with the test file
/// patterns given, and its root-package check registered or not: the
/// update of that language's run of shout, over the workspace-root corpus,
/// writes it so. Go: harnessRegistry.
fn harness_registry(
    s: &Sandbox,
    dir: &str,
    lang: &str,
    test_files: &[&str],
    root: bool,
) -> Registry {
    let mut g =
        registry::parse(&s.read("testdata/hypercase.json")).unwrap_or_else(|err| panic!("{err}"));
    g.harness = parse_pkg(dir).unwrap_or_else(|err| panic!("{err}"));
    g.lang = lang.to_owned();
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
    let reg = harness_registry(s, dir, OTHER_LANG, TEST_FILES.go, root).marshal();
    s.write(
        &format!("{dir}/testdata/hypercase.json"),
        &reg,
        "the registry the other language's update writes for its harness",
    );
}

/// The refusal of the other language's stale registry, r's.
const OTHER_STALE: &str = "r/testdata/hypercase.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file in its package's directory, so no test compares it with what the package registers.\nDelete it, or restore the package's tests.";

/// A registry records its harness's test files as patterns, and a reader
/// takes it while one of them matches a regular file in its package's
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
        other_harness(&mut s, "r", false);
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
            &[OTHER_STALE, &untested_refusal("b/testdata/hypercase.json")],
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
        other_harness(&mut s, "r", false);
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

/// A reader takes a registry only where it sits at the harness it records.
/// A copy of the root package's registry, in c, and the other language's
/// registry of a project nested at n, which records its harness from n,
/// each sit elsewhere, so the root-package check leaves them out, though
/// each would be a second root package of its language. With its harness
/// made c's, the copy is one, which the check refuses. Go:
/// TestLangsLeftOut.
#[test]
fn test_langs_left_out() {
    run("TestLangsLeftOut", || {
        let mut s = sandbox("TestLangsLeftOut", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let root = s.read("testdata/hypercase.json");
        s.write_package_tests("c", "tests in c");
        s.write(
            "c/testdata/hypercase.json",
            &root,
            "a copy of the root package's registry",
        );
        s.write(
            &format!("n/r/{OTHER_TEST_FILE}"),
            b"// The nested project's harness.\n",
            "the test file of the other language's harness r of a project nested at n",
        );
        let nested = s.read("r/testdata/hypercase.json");
        s.write(
            "n/r/testdata/hypercase.json",
            &nested,
            "its registry, which records its harness from n",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        let mut c = harness_registry(&s, "c", LANG.rust, TEST_FILES.rust, true);
        c.suites = Vec::new();
        s.write(
            "c/testdata/hypercase.json",
            &c.marshal(),
            "the copy, made c's own, with no suite",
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

/// The readers' walk knows no language. It goes into every directory but
/// those named testdata and those whose names start with ., so it takes a
/// registry in a directory a language's toolchain skips: _x/target/r,
/// which go test ./... skips for _x, and cargo for target. It takes a
/// registry of a language neither port writes, py here, as any other, and
/// its test owns its sections. One in a directory the walk skips is none a
/// reader takes, so its sections are no registry's. Go: TestLangsWalk.
#[test]
fn test_langs_walk() {
    run("TestLangsWalk", || {
        let mut s = sandbox("TestLangsWalk", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "_x/target/r", false);
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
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
        let p = harness_registry(&s, "p", "py", &["test_*.py"], false).marshal();
        s.write(
            "p/testdata/hypercase.json",
            &p,
            "the registry py's update writes for it",
        );
        let r = s.normal("raw-pkg-a", &[]);
        s.passes(&r);
        s.remove(
            "p/testdata/hypercase.json",
            "move py's harness to .p, which the walk skips",
        );
        s.write(".p/test_shout.py", b"# The py harness.\n", "its test file");
        let p = harness_registry(&s, ".p", "py", &["test_*.py"], false).marshal();
        s.write(".p/testdata/hypercase.json", &p, "its registry");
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

/// A directory has one language's registry. A run whose package's
/// directory has the registry of another language's hypercase refuses
/// it, saying whose it is, and writes nothing, update or not. A registry
/// whose head the run can't read may be another language's too, so the
/// run refuses it the same way, and says to delete it if it is the
/// package's own, damaged. Go: TestLangsWriteRefused.
#[test]
fn test_langs_write_refused() {
    run("TestLangsWriteRefused", || {
        let mut s = sandbox("TestLangsWriteRefused", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", false);
        s.write_package_tests(
            "r",
            "tests of the root package's language in r, beside the other language's harness",
        );
        const REFUSAL: &str = "r/testdata/hypercase.json is a go registry, and a directory has one language's registry, so the run writes nothing.\nMove the package, or the go harness, to a directory of its own.";
        let before = s.snapshot();
        let r = s.run("r", "raw-pkg-b", true, &[]);
        s.fails(&r, &[REFUSAL]);
        s.unchanged(&before);
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.fails(&r, &[REFUSAL]);
        s.write(
            "r/testdata/hypercase.json",
            b"{}\n",
            "a damaged registry in r, which names no corpus root",
        );
        const DAMAGED: &str = "r/testdata/hypercase.json can't be read: it is not a registry: it names no corpus root. The run can't tell which language's hypercase wrote it, so it writes nothing.\nIf it is the package's own registry, damaged, delete it, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to write it again.";
        let before = s.snapshot();
        let r = s.run("r", "raw-pkg-b", true, &[]);
        s.fails(&r, &[DAMAGED]);
        s.unchanged(&before);
        let r = s.run("r", "raw-pkg-b", false, &[]);
        s.fails(&r, &[DAMAGED]);
        s.done();
    });
}

/// A run of a language over a corpus root needs a root package of its own
/// language there, so that each language's runs check the corpus root as
/// a whole. A root package of the other language is none of this one's:
/// with the root package of this language gone, b's normal run fails,
/// though the other language's harness registers the root-package check.
/// Go: TestLangsRootCheckRequired.
#[test]
fn test_langs_root_check_required() {
    run("TestLangsRootCheckRequired", || {
        let mut s = sandbox("TestLangsRootCheckRequired", "langs");
        let r = s.update("raw-pkg-a", &[]);
        s.passes(&r);
        other_harness(&mut s, "r", true);
        s.write_package_tests("b", "a package b of the root package's language");
        let r = s.run("b", "raw-pkg-b", true, &[]);
        s.passes(&r);
        let r = s.run("b", "raw-pkg-b", false, &[]);
        s.passes(&r);
        s.remove(PACKAGE_TEST_PATH, "remove the root package's tests");
        s.remove("testdata/hypercase.json", "and its registry");
        let r = s.run("b", "raw-pkg-b", false, &[]);
        s.fails(
            &r,
            &["no rust registry records a root-package check for the workspace-root corpus, so no run of this language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister hypercase.RootPackage() in one package over it, then run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace to record it in the package's registry."],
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
        let mut q = harness_registry(&s, "q", OTHER_LANG, TEST_FILES.go, true);
        q.suites = Vec::new();
        s.write(
            &format!("q/{OTHER_TEST_FILE}"),
            b"// The other language's harness.\n",
            "the test file of a second harness of the other language",
        );
        s.write(
            "q/testdata/hypercase.json",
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
        s.remove("q/testdata/hypercase.json", "remove the second");
        s.remove("r/testdata/hypercase.json", "remove the first");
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

/// The types of the fixture langs-types, as the other language's registries
/// name them, by the path Rust's registries give each: its name, which every
/// language gives it alike, and its path in full, which is the other
/// language's own. The other language makes parse's product by pointer,
/// where Rust makes it by value, spells rows's product, a slice, its own
/// way, and spells the type arguments of pair's, a generic type, its own
/// way. Go: otherTypes.
const OTHER_TYPES: &[(&str, &str, &str)] = &[
    (
        "hypercase_selftest::fixtures::Script",
        "Script",
        "github.com/sdboyer/hypercase_test.Script",
    ),
    (
        "hypercase_selftest::fixtures::converters::Parsed",
        "Parsed",
        "*github.com/sdboyer/hypercase_test.Parsed",
    ),
    (
        "alloc::vec::Vec<hypercase_selftest::fixtures::converters::Row>",
        "[]*Row",
        "[]*github.com/sdboyer/hypercase_test.Row",
    ),
    (
        "hypercase_selftest::fixtures::converters::Pair<i64, alloc::string::String>",
        "Pair[int,string]",
        "github.com/sdboyer/hypercase_test.Pair[int,string]",
    ),
    (
        "hypercase::archive::fs::View",
        registry::RAW_INPUT,
        "io/fs.FS",
    ),
    (
        "hypercase_selftest::fixtures::Scripts",
        "Scripts",
        "github.com/sdboyer/hypercase_test.Scripts",
    ),
    (
        "hypercase_selftest::fixtures::converters::Graph",
        "Graph",
        "*github.com/sdboyer/hypercase_test.Graph",
    ),
    (
        "hypercase_selftest::fixtures::converters::Grid",
        "Grid",
        "github.com/sdboyer/hypercase_test.Grid",
    ),
];

/// The type of the path `p`, a path of Rust's, as the other language's
/// registries name it. Go: sandbox.otherType.
fn other_type(p: &str) -> TypeName {
    let (_, name, path) = OTHER_TYPES
        .iter()
        .find(|(rust, _, _)| *rust == p)
        .unwrap_or_else(|| panic!("the other language names no type of Rust's path {p}"));
    TypeName {
        name: (*name).to_owned(),
        path: (*path).to_owned(),
    }
}

/// Gives `dir` the other language's harness of the tests the root package
/// registers, its test file and its registry, which the other language's
/// update writes: the root package's, made the other language's, as
/// [`harness_registry`] makes it, with each type named as [`OTHER_TYPES`]
/// names it, and edited by `edit`, which `why` says, where `edit` is some.
/// Go: sandbox.typesHarness.
fn types_harness(s: &mut Sandbox, dir: &str, why: &str, edit: Option<fn(&mut Registry)>) {
    let mut g =
        registry::parse(&s.read("testdata/hypercase.json")).unwrap_or_else(|err| panic!("{err}"));
    g.harness = parse_pkg(dir).unwrap_or_else(|err| panic!("{err}"));
    g.lang = OTHER_LANG.to_owned();
    g.test_files = patterns(TEST_FILES.go);
    g.root_package = false;
    for n in g.type_names() {
        other_type(&n.path);
    }
    for t in &mut g.types {
        t.r#type = other_type(&t.r#type.path);
    }
    for suite in &mut g.suites {
        suite.consumes = other_type(&suite.consumes.path);
    }
    for c in &mut g.converters {
        c.input = other_type(&c.input.path);
        c.product = other_type(&c.product.path);
    }
    let why = match edit {
        Some(edit) => {
            edit(&mut g);
            why
        }
        None => {
            s.write(
                &format!("{dir}/{OTHER_TEST_FILE}"),
                b"// The other language's harness.\n",
                "the test file of the other language's harness",
            );
            "the registry the other language's update writes for its harness"
        }
    };
    s.write(&format!("{dir}/testdata/hypercase.json"), &g.marshal(), why);
}

/// Registries of every language name a type by its own name, through any
/// pointer, and by its path in full beside it, which is its language's
/// own. The fixture langs-types registers a corpus type, Script, the
/// converter parse over it, to Parsed, and the suite format over Parsed,
/// and the other language's harness registers them too, as its update
/// would: by its own paths, and Parsed through a pointer. The readers of
/// each language take both, and the corpus root's registries agree on each
/// type. Across languages, a reader refuses a corpus directory whose types'
/// names differ, or whose type has different descriptions, or is the raw
/// input view in one language and a corpus type in the other; and a suite
/// or a converter of one name whose types' names differ. Each refusal
/// names each language's path in full. Go: TestLangsTypes.
#[test]
fn test_langs_types() {
    run("TestLangsTypes", || {
        let mut s = sandbox("TestLangsTypes", "langs-types");
        let r = s.update("langs-types", &[]);
        s.passes(&r);
        types_harness(&mut s, "r", "", None);
        let r = s.normal("langs-types", &[]);
        s.passes(&r);
        const FIX: &str = "If the code names it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.";
        let cases: [(&str, fn(&mut Registry), Vec<String>); 5] = [
            (
                "names script's type Scripts",
                |g| g.types[0].r#type = other_type("hypercase_selftest::fixtures::Scripts"),
                vec![format!(
                    "the corpus directory script has corpus types of different names in different languages:\n  ., in a rust registry: Script (hypercase_selftest::fixtures::Script)\n  ./r, in a go registry: Scripts (github.com/sdboyer/hypercase_test.Scripts)\nAn archive's directory gives its type, which every language names alike.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. {FIX}"
                )],
            ),
            (
                "describes script's type otherwise",
                |g| g.types[0].description = "Scripts, in the other language.".to_owned(),
                vec![
                    "the corpus type Script, of testdata/script/, has different descriptions in different languages:\n  ., in a rust registry, as hypercase_selftest::fixtures::Script: \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./r, in a go registry, as github.com/sdboyer/hypercase_test.Script: \"Scripts, in the other language.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.".to_owned(),
                ],
            ),
            (
                "runs a suite over script's raw input view, and declares no corpus type",
                |g| {
                    g.types = Vec::new();
                    g.converters = Vec::new();
                    g.suites = vec![registry::Suite {
                        name: "count".to_owned(),
                        description: "Counts the script's files.".to_owned(),
                        consumes: other_type("hypercase::archive::fs::View"),
                        corpora: vec!["script".to_owned()],
                        paths: vec![registry::Path {
                            corpus: "script".to_owned(),
                            converters: Vec::new(),
                        }],
                        probe: Some(false),
                        outputs: Vec::new(),
                        classifier: None,
                    }];
                },
                vec![
                    "the corpus directory script has two different corpus types:\n  ., in a rust registry: Script (hypercase_selftest::fixtures::Script): \"Trees of instructions, under in/<tree>/, that the fixtures' tests follow.\"\n  ./r, in a go registry: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.".to_owned(),
                ],
            ),
            (
                "gives format the input Graph",
                |g| {
                    g.suites[0].consumes =
                        other_type("hypercase_selftest::fixtures::converters::Graph")
                },
                vec![
                    "the suite format's input has different names in different languages:\n  ., in a rust registry: Parsed (hypercase_selftest::fixtures::converters::Parsed)\n  ./r, in a go registry: Graph (*github.com/sdboyer/hypercase_test.Graph)\nA test of one name is one test, which each language runs, so its input has one name.".to_owned(),
                ],
            ),
            (
                "gives parse the input Grid and the product Graph",
                |g| {
                    g.converters[0].input =
                        other_type("hypercase_selftest::fixtures::converters::Grid");
                    g.converters[0].product =
                        other_type("hypercase_selftest::fixtures::converters::Graph");
                },
                vec![
                    "the converter parse's input has different names in different languages:\n  ., in a rust registry: Script (hypercase_selftest::fixtures::Script)\n  ./r, in a go registry: Grid (github.com/sdboyer/hypercase_test.Grid)\nA test of one name is one test, which each language runs, so its input has one name.".to_owned(),
                    "the converter parse's product has different names in different languages:\n  ., in a rust registry: Parsed (hypercase_selftest::fixtures::converters::Parsed)\n  ./r, in a go registry: Graph (*github.com/sdboyer/hypercase_test.Graph)\nA test of one name is one test, which each language runs, so its product has one name.".to_owned(),
                ],
            ),
        ];
        for (why, edit, want) in cases {
            types_harness(
                &mut s,
                "r",
                &format!("the other language's registry, which {why}"),
                Some(edit),
            );
            let r = s.normal("langs-types", &[]);
            let want: Vec<&str> = want.iter().map(String::as_str).collect();
            s.fails(&r, &want);
        }
        s.done();
    });
}

/// A type with no name of its own, such as a slice, is named by its
/// language's spelling of it, with what qualifies each type in it left
/// out: rows makes Vec<Row> in Rust, and []*Row in the other language. For
/// a converter both languages run, the names differ, and a reader refuses
/// them, as for any type whose names differ. Go: TestLangsTypeUnnamed.
#[test]
fn test_langs_type_unnamed() {
    run("TestLangsTypeUnnamed", || {
        let mut s = sandbox("TestLangsTypeUnnamed", "langs-types");
        let r = s.update("langs-types-rows", &[]);
        s.passes(&r);
        types_harness(&mut s, "r", "", None);
        let r = s.normal("langs-types-rows", &[]);
        s.fails(
            &r,
            &[
                "the converter rows's product has different names in different languages:\n  ., in a rust registry: Vec<Row> (alloc::vec::Vec<hypercase_selftest::fixtures::converters::Row>)\n  ./r, in a go registry: []*Row ([]*github.com/sdboyer/hypercase_test.Row)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            ],
        );
        s.done();
    });
}

/// A generic type is named with its type arguments, which each language
/// spells its own way: pair makes Pair<i64, String> in Rust, and
/// Pair[int,string] in the other language. For a converter both languages
/// run, the names differ, and a reader refuses them, as for any type whose
/// names differ, and says to declare a type that isn't generic. Go:
/// TestLangsTypeGeneric.
#[test]
fn test_langs_type_generic() {
    run("TestLangsTypeGeneric", || {
        let mut s = sandbox("TestLangsTypeGeneric", "langs-types");
        let r = s.update("langs-types-pair", &[]);
        s.passes(&r);
        types_harness(&mut s, "r", "", None);
        let r = s.normal("langs-types-pair", &[]);
        s.fails(
            &r,
            &[
                "the converter pair's product has different names in different languages:\n  ., in a rust registry: Pair<i64, String> (hypercase_selftest::fixtures::converters::Pair<i64, alloc::string::String>)\n  ./r, in a go registry: Pair[int,string] (github.com/sdboyer/hypercase_test.Pair[int,string])\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            ],
        );
        s.done();
    });
}
