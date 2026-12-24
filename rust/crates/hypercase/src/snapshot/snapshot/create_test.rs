// Ported from github.com/sdboyer/hypercase/snapshot/create_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// Go's messages name Go's toolchain: the module root, a package's _test.go
// file and the update, go test ./.... Here they name what stands for each,
// as crate::toolchain says: the workspace root, a tests/*.rs file,
// tests/*/main.rs file or [[test]] path, and cargo test --workspace.

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use jenny::fs::Step;

use super::create;
use super::helpers_test::{
    Sheet, TEST_FILE, Temps, UPDATE_VAR, absent, cells, corpus, corpus_in, fails, format, is,
    is_child, is_root, join, new_bare_module, new_corpus, new_module, project, read_file, rerun,
    same, serialized, sheet_name, sheet_type, sheet_type_in, write_file, write_registry,
    write_registry_of, write_test_file,
};
use crate::archive::{self, LOCK_FILE, Name, Section, View, is_temp};
use crate::decl::{CorpusType, CorpusView, Type};
use crate::internal::registry::{self, Registry};
use crate::internal::testutil::must_root;
use crate::internal::{hooks, osfs};
use crate::root::Corpus;
use crate::toolchain::LANG;

/// The sections of the base of twice, serialized from [`cells`].
fn cells_sections() -> Vec<Section> {
    serialized(&[("sheet", &cells())])
}

/// The paths under `dir`, with slashes, in the walk's order. Go: dirs.
fn dirs(dir: &str) -> Vec<String> {
    let mut got = Vec::new();
    osfs::walk_dir(dir, &mut |p, _, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if p != dir {
            // Go's filepath.ToSlash, the identity on Unix.
            got.push(osfs::rel(dir, p).unwrap_or_default());
        }
        Ok(Step::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    got
}

/// Fails the test if `dir` holds a temp file. Go: noTemps.
#[track_caller]
fn no_temps(dir: &str) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|err| panic!("{dir}: {err}")) {
        let name = e.expect("an entry").file_name();
        let name = name.to_str().expect("a UTF-8 name");
        assert!(!is_temp(name), "{dir} holds the temp file {name}");
    }
}

/// create writes the sections, under an empty comment, as
/// testdata/<dir>/<name>.txtar, making the missing testdata/sheet/, and
/// returns the path. Go: TestCreate.
#[test]
fn test_create() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let path = create(&corp, &project(), &sheet_type(), "twice", &cells_sections())
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(path, join(&corp.dir(), "testdata/sheet/twice.txtar"));
    let got = read_file(&path);
    assert_eq!(
        String::from_utf8_lossy(&got),
        "-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n",
        "what create wrote"
    );
}

/// create refuses an existing input, naming it, leaves it byte-identical,
/// and leaves no temp file beside it. Go: TestCreateExisting.
#[test]
fn test_create_existing() {
    let t = Temps::default();
    let (corp, path) = corpus(&t);
    let before = read_file(&path);
    fails(
        create(&corp, &project(), &sheet_type(), "twice", &cells_sections()),
        &[&format!(
            "{path} exists, and Create never replaces an input."
        )],
    );
    same(&path, &before);
    no_temps(&jenny::fs::dir(&path));
}

/// Of eight creates of one name at once, exactly one succeeds, the others
/// say the input exists, and no temp file is left. Go:
/// TestCreateConcurrent.
#[test]
fn test_create_concurrent() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let ss = cells_sections();
    let errs: Vec<Option<jenny::Error>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8)
            .map(|_| s.spawn(|| create(&corp, &project(), &sheet_type(), "twice", &ss).err()))
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("a create's thread"))
            .collect()
    });
    let mut won = 0;
    for err in &errs {
        match err {
            None => won += 1,
            Some(err)
                if !err
                    .to_string()
                    .contains("exists, and Create never replaces an input") =>
            {
                panic!("a create that lost failed otherwise: {err}");
            }
            Some(_) => {}
        }
    }
    assert_eq!(won, 1, "creates that succeeded");
    let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
    let got = read_file(&path);
    assert!(
        got == format(&ss),
        "the case holds:\n{}",
        String::from_utf8_lossy(&got)
    );
    no_temps(&jenny::fs::dir(&path));
}

/// A name that is a path, or that the naming rule rejects; a section
/// outside in/; no sections, or sections with a problem of form; a corpus
/// root that isn't a directory, one that isn't there, one whose parent is a
/// file, and no corpus root; and a corpus type's directory no type can
/// declare: each fails, naming it, and nothing is written. Go:
/// TestCreateRefuses, whose corpus type's directory "../sheet" no Name
/// holds.
#[test]
fn test_create_refuses() {
    let t = Temps::default();
    let ss = cells_sections();
    let section = |name: &str, data: &str| Section {
        name: name.to_owned(),
        data: data.as_bytes().to_vec(),
    };
    let with = |s: Section| vec![ss[0].clone(), s];
    let checks = || sheet_type_in(Name::new("checks"));
    let cases: Vec<(&str, Type<Sheet>, Vec<Section>, &str)> = vec![
        (
            "a/b",
            sheet_type(),
            ss.clone(),
            r#"the input's name, "a/b", breaks the naming rule"#,
        ),
        (
            "..",
            sheet_type(),
            ss.clone(),
            r#"the input's name, "..", breaks the naming rule"#,
        ),
        (
            "Open_Quote",
            sheet_type(),
            ss.clone(),
            r#"the input's name, "Open_Quote", breaks the naming rule"#,
        ),
        (
            "twice",
            sheet_type(),
            with(section("out/evaluate/go/values.txt", "A1 6\n")),
            "the section out/evaluate/go/values.txt isn't under in/",
        ),
        (
            "twice",
            sheet_type(),
            with(section("flaws", "circular\n")),
            "the section flaws isn't under in/",
        ),
        (
            "twice",
            sheet_type(),
            Vec::new(),
            "there are no sections for the input twice",
        ),
        (
            "twice",
            sheet_type(),
            vec![section("in/params/x", "1\n")],
            "in/params/x: the tree name params is reserved",
        ),
        (
            "twice",
            sheet_type(),
            with(ss[0].clone()),
            "in/sheet/A1: the section appears twice",
        ),
        (
            "twice",
            sheet_type(),
            vec![section("in/sheet/A1", "3")],
            "section in/sheet/A1 can't be held: it has no final newline",
        ),
        (
            "twice",
            checks(),
            ss.clone(),
            "the corpus type's directory, checks, is reserved for the findings of corpus checks",
        ),
    ];
    for (name, typ, sections, want) in &cases {
        let corp = new_corpus(&t);
        fails(create(&corp, &project(), typ, name, sections), &[want]);
        let entries: Vec<_> = std::fs::read_dir(corp.dir())
            .map(|d| d.collect())
            .unwrap_or_default();
        assert!(
            entries.is_empty(),
            "a refused create of {name:?} wrote {entries:?}"
        );
    }
    let module = new_module(&t);
    let file = join(&module, "corp");
    write_file(&file, b"");
    fails(
        create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[&format!("the corpus root {file} isn't a directory")],
    );
    let module = new_module(&t);
    let missing = join(&module, "corp");
    fails(
        create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[&format!(
            "the corpus root {missing} doesn't exist, and a registry records it, so its package's tests read inputs under it.\nMake the directory, and create the input again."
        )],
    );
    absent(&missing);
    let module = new_bare_module(&t);
    write_registry(&module, "a/corp");
    let parent = join(&module, "a");
    write_file(&parent, b"");
    let under = join(&parent, "corp");
    fails(
        create(
            &corpus_in(&module, "a/corp"),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[&format!(
            "finding the corpus root {under}: stat {under}: not a directory.\nPass the corpus root"
        )],
    );
    same(&parent, b"");
    fails(
        create(&Corpus::default(), &project(), &sheet_type(), "twice", &ss),
        &["Create was given no corpus root.\nFind it with root.Find"],
    );
}

/// A corpus root that no registry under the workspace records is refused,
/// naming the roots the registries record, and nothing is written; so is a
/// workspace with no registry. Any package's registry records a root, not
/// only the workspace root's. A registry create can't read is refused,
/// naming it by its path from the workspace root, even beside one that
/// records the root. Go: TestCreateUnrecordedRoot.
#[test]
fn test_create_unrecorded_root() {
    let t = Temps::default();
    let module = new_module(&t);
    let before = dirs(&module);
    let ss = cells_sections();
    fails(
        create(
            &corpus_in(&module, "."),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[
            &format!(
                r#"no registry under the workspace root {module} records the corpus root ".", so no package's tests would read the input: its registries record "corp"."#
            ),
            "Pass root.Find the path a package passes to hypercase.Root",
        ],
    );
    fails(
        create(
            &corpus_in(&module, "other"),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[
            r#"records the corpus root "other""#,
            r#"its registries record "corp"."#,
        ],
    );
    assert_eq!(dirs(&module), before, "what a refused create left");

    let bare = new_bare_module(&t);
    fails(
        create(
            &corpus_in(&bare, "."),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[
            r#"records the corpus root ".", so no package's tests would read the input: no registry is under it."#,
            &format!(
                "A new package's first update, {UPDATE_VAR}=1 cargo test --workspace, writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still."
            ),
        ],
    );
    assert_eq!(dirs(&bare), ["Cargo.toml"], "what a refused create left");

    // ./pkg records the workspace root.
    write_registry(&join(&module, "pkg"), ".");
    if let Err(err) = create(
        &corpus_in(&module, "."),
        &project(),
        &sheet_type(),
        "twice",
        &ss,
    ) {
        panic!("create refused a root ./pkg's registry records: {err}");
    }
    write_file(
        &join(&module, &format!("pkg/testdata/{}", registry::NAME)),
        b"{",
    );
    let r = create(
        &corpus_in(&module, "corp"),
        &project(),
        &sheet_type(),
        "twice",
        &ss,
    );
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (unexpected end of JSON input).
    is(
        &r,
        &format!(
            "pkg/testdata/hypercase.json can't be read: it is not a registry: EOF while parsing an object at line 1 column 1, so Create can't tell which corpus root it records.\nCreate writes nothing until each is fixed. Each path is from the workspace root, {module}.\nFix or delete each registry whose corpus root can't be told."
        ),
    );
}

/// A registry of the corpus root in a package with no tests records what no
/// test runs, so it fails create, naming it by its path from the workspace
/// root, and nothing is written; with two such registries, the refusal
/// names both. A tested package's registry of the root beside them changes
/// nothing. Once each such package's tests are restored, or its registry
/// deleted, create writes. Create of another corpus root names the root
/// such a registry records, as it names any other registry's: a create of
/// that root says why it refuses it. Go: TestCreateStaleRegistry.
#[test]
fn test_create_stale_registry() {
    let t = Temps::default();
    let module = new_module(&t);
    std::fs::remove_file(join(&module, TEST_FILE)).expect("remove the test file");
    std::fs::create_dir(join(&module, "corp")).expect("make corp");
    let before = dirs(&module);
    let stale = " is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file in its package's directory, so no test compares it with what the package registers.\n";
    let refused = format!(
        "Create writes nothing until each is fixed. Each path is from the workspace root, {module}.\nDelete each registry whose test file patterns match no file, or restore its package's tests."
    );
    let ss = cells_sections();
    let corp = corpus_in(&module, "corp");
    is(
        &create(&corp, &project(), &sheet_type(), "twice", &ss),
        &format!("testdata/hypercase.json{stale}{refused}"),
    );
    fails(
        create(
            &corpus_in(&module, "."),
            &project(),
            &sheet_type(),
            "twice",
            &ss,
        ),
        &[
            r#"records the corpus root ".", so no package's tests would read the input: its registries record "corp"."#,
        ],
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
    write_registry_of(
        &join(&module, "old"),
        &Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("corp"),
            ..Registry::default()
        },
        false,
    );
    write_registry(&join(&module, "pkg"), "corp");
    is(
        &create(&corp, &project(), &sheet_type(), "twice", &ss),
        &format!("testdata/hypercase.json{stale}old/testdata/hypercase.json{stale}{refused}"),
    );
    write_test_file(&module);
    std::fs::remove_file(join(&module, &format!("old/testdata/{}", registry::NAME)))
        .expect("remove old's registry");
    if let Err(err) = create(&corp, &project(), &sheet_type(), "twice", &ss) {
        panic!("create refused a root whose registries' packages all have tests: {err}");
    }
}

/// Registries of the corpus root that disagree, here on a flaw's
/// description, fail create, saying the disagreement and how to end it,
/// and nothing is written. Go: TestCreateRegistriesDisagree.
#[test]
fn test_create_registries_disagree() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    let reg = |description: &str| Registry {
        lang: LANG.rust.to_owned(),
        update_var: UPDATE_VAR.to_owned(),
        corpus_root: must_root("corp"),
        types: vec![registry::Type {
            dir: "sheet".to_owned(),
            r#type: sheet_name(),
            ..registry::Type::default()
        }],
        flaws: vec![registry::Flaw {
            name: "circular".to_owned(),
            description: description.to_owned(),
        }],
        ..Registry::default()
    };
    write_registry_of(&module, &reg("A loop."), true);
    write_registry_of(&join(&module, "pkg"), &reg("A cycle."), true);
    std::fs::create_dir(join(&module, "corp")).expect("make corp");
    let before = dirs(&module);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_type(),
            "twice",
            &cells_sections(),
        ),
        &format!(
            "the registries of the corpus root \"corp\" disagree: the flaw circular has two different entries:\n  .: \"A loop.\"\n  ./pkg: \"A cycle.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale: run {UPDATE_VAR}=1 cargo test --workspace, which rewrites the registry of every package with tests.\nCreate writes nothing until each disagreement is ended, as it says. Each path is from the workspace root, {module}."
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// A registry create can't read fails it, naming the registry by its path
/// from the workspace root, and why, and nothing is written. That is one
/// that isn't valid JSON, even another corpus root's whose head's fields
/// are whole, whether or not its package has tests; one of the corpus root
/// of another format; and one whose corpus root is no slash path relative
/// to the workspace root, such as sheets/, which is no registry, of this
/// format or an older one. Create can't tell which corpus root a registry
/// whose head it can't read records, so it names no update for one, as it
/// does for one of the corpus root. One of the corpus root whose test file
/// patterns match no file is refused as stale, whatever the rest of its
/// body. One of the previous format records no patterns, so it is refused
/// for its format, with or without tests. Of another corpus root's
/// registry, only the head's fields are read, so one of the previous
/// format, in a package with or without tests, leaves create to write. Go:
/// TestCreateUnreadableRegistry.
#[test]
fn test_create_unreadable_registry() {
    let t = Temps::default();
    let old = |root: &str| {
        format!(
            r#"{{"format": {}, "corpusRoot": "{root}"}}"#,
            registry::FORMAT - 1
        )
    };
    let old_why = format!(
        " can't be read: it holds format {}, and this hypercase reads format {}",
        registry::FORMAT - 1,
        registry::FORMAT
    );
    let refused = ".\nCreate writes nothing until each is fixed. Each path is from the workspace root, $MODULE.\n";
    let update = format!(
        "Run the update, {UPDATE_VAR}=1 cargo test --workspace, to write again each registry of the corpus root that can't be read."
    );
    let rootless = format!(
        ", so Create can't tell which corpus root it records{refused}Fix or delete each registry whose corpus root can't be told."
    );
    let untested = "Delete each registry whose test file patterns match no file, or restore its package's tests.";
    let bad_root = " can't be read: it is not a registry: the corpus root \"sheets/\" isn't a slash path relative to the workspace root, such as walkthrough/step05";
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (unexpected end of JSON input). It ends at the last column.
    let truncated = format!(
        r#"{{"format": {}, "corpusRoot": "other", "types": ["#,
        registry::FORMAT - 1
    );
    // What follows the registry's path, with $MODULE the workspace root;
    // none when create writes.
    let cases: Vec<(String, bool, String)> = vec![
        (old("corp"), true, format!("{old_why}{refused}{update}")),
        (old("corp"), false, format!("{old_why}{refused}{update}")),
        (
            format!(
                r#"{{"format": {}, "harness": "pkg", "testFiles": ["tests/[^.]*.rs"], "corpusRoot": "corp", "types": 7}}"#,
                registry::FORMAT
            ),
            false,
            format!(
                " is a registry, and its test file patterns, tests/[^.]*.rs, match no regular file in its package's directory, so no test compares it with what the package registers{refused}{untested}"
            ),
        ),
        (
            "{".to_owned(),
            false,
            format!(
                " can't be read: it is not a registry: EOF while parsing an object at line 1 column 1{rootless}"
            ),
        ),
        (
            truncated.clone(),
            true,
            format!(
                " can't be read: it is not a registry: EOF while parsing a list at line 1 column {}{rootless}",
                truncated.len()
            ),
        ),
        (
            format!(
                r#"{{"format": {}, "corpusRoot": "sheets/"}}"#,
                registry::FORMAT
            ),
            true,
            format!("{bad_root}{rootless}"),
        ),
        (old("sheets/"), true, format!("{bad_root}{rootless}")),
        (old("other"), true, String::new()),
        (old("other"), false, String::new()),
    ];
    for (data, tested, want) in &cases {
        let corp = new_corpus(&t);
        let pkg = join(corp.workspace(), "pkg");
        write_file(
            &join(&pkg, &format!("testdata/{}", registry::NAME)),
            data.as_bytes(),
        );
        if *tested {
            write_test_file(&pkg);
        }
        let before = dirs(corp.workspace());
        let r = create(&corp, &project(), &sheet_type(), "twice", &cells_sections());
        if want.is_empty() {
            if let Err(err) = r {
                panic!("with the registry {data}, create failed: {err}");
            }
            continue;
        }
        is(
            &r,
            &format!(
                "pkg/testdata/hypercase.json{}",
                want.replace("$MODULE", corp.workspace())
            ),
        );
        assert_eq!(
            dirs(corp.workspace()),
            before,
            "with the registry {data}, what a refused create left"
        );
    }
}

/// A registry the file system won't read fails create, naming it by its
/// path from the workspace root, and the cause, as what stopped create's
/// finding the registries, and nothing is written. Go:
/// TestCreateRegistryReadFails.
#[test]
fn test_create_registry_read_fails() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temps::default();
    if is_root(&t) {
        eprintln!("skipped: root reads a file of mode 0");
        return;
    }
    let corp = new_corpus(&t);
    let reg = join(corp.workspace(), &format!("testdata/{}", registry::NAME));
    std::fs::set_permissions(&reg, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let before = dirs(corp.workspace());
    let r = create(&corp, &project(), &sheet_type(), "twice", &cells_sections());
    std::fs::set_permissions(&reg, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    is(
        &r,
        &format!(
            "finding the registries under the workspace root {}: reading testdata/hypercase.json: open testdata/hypercase.json: permission denied.\nFix what stopped it, and create the input again.",
            corp.workspace()
        ),
    );
    assert_eq!(dirs(corp.workspace()), before, "what a refused create left");
}

/// A suite over the raw input's registry entry, of the corpus `dir`.
fn raw_suite(name: &str, dir: &str) -> registry::Suite {
    registry::Suite {
        name: name.to_owned(),
        consumes: registry::TypeName {
            name: registry::RAW_INPUT.to_owned(),
            path: "hypercase::archive::fs::View".to_owned(),
        },
        corpora: vec![dir.to_owned()],
        paths: vec![registry::Path {
            corpus: dir.to_owned(),
            converters: Vec::new(),
        }],
        probe: Some(false),
        ..registry::Suite::default()
    }
}

/// The registry of the corpus root `rel` that declares the corpus types of
/// the directories `dirs`.
fn types_registry(rel: &str, dirs: &[&str]) -> Registry {
    Registry {
        lang: LANG.rust.to_owned(),
        corpus_root: must_root(rel),
        types: dirs
            .iter()
            .map(|d| registry::Type {
                dir: (*d).to_owned(),
                r#type: sheet_name(),
                ..registry::Type::default()
            })
            .collect(),
        ..Registry::default()
    }
}

/// A corpus type's directory that no registry of the corpus root declares
/// is refused, naming the directories they declare by their paths from the
/// workspace root, and saying so, and nothing is written. A suite over the
/// raw input declares its corpus, as a corpus type declares its directory.
/// A registry of another corpus root declares nothing. Go:
/// TestCreateUndeclaredDir.
#[test]
fn test_create_undeclared_dir() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let module = corp.workspace().to_owned();
    let ss = cells_sections();
    let from_module = format!(" Each path is from the workspace root, {module}.\n");
    let of = |dir: &'static str| sheet_type_in(Name::new(dir));
    is(
        &create(&corp, &project(), &of("undeclared"), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/undeclared/, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/.{from_module}Pass the corpus type a package of the corpus root registers."#
        ),
    );
    let got = dirs(&corp.dir());
    assert!(got.is_empty(), "a refused create wrote {got:?}");

    write_registry_of(
        &join(&module, "raw"),
        &Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("corp"),
            suites: vec![raw_suite("count", "undeclared")],
            ..Registry::default()
        },
        true,
    );
    if let Err(err) = create(&corp, &project(), &of("undeclared"), "twice", &ss) {
        panic!("create refused a raw-input suite's corpus: {err}");
    }

    write_registry_of(
        &join(&module, "elsewhere"),
        &types_registry("other", &["away"]),
        true,
    );
    is(
        &create(&corp, &project(), &of("away"), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/away/, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/, corp/testdata/undeclared/.{from_module}Pass the corpus type a package of the corpus root registers."#
        ),
    );
    absent(&join(&corp.dir(), "testdata/away"));
}

/// Under a corpus root whose one registry declares no directory, as one
/// that registers only the root-package check, create refuses, saying the
/// registries declare none. Nothing is written. Go:
/// TestCreateNoneDeclared.
#[test]
fn test_create_none_declared() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    write_registry_of(
        &module,
        &Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("corp"),
            root_package: true,
            ..Registry::default()
        },
        true,
    );
    std::fs::create_dir(join(&module, "corp")).expect("make corp");
    let corp = corpus_in(&module, "corp");
    let before = dirs(&module);
    let from_module = format!(" Each path is from the workspace root, {module}.\n");
    let ss = cells_sections();
    is(
        &create(&corp, &project(), &sheet_type(), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/sheet/, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare none.{from_module}Pass the corpus type a package of the corpus root registers."#
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// Another corpus type than the tests' Sheet.
struct Grid(CorpusView);

impl CorpusType for Grid {
    fn from_view(view: CorpusView) -> Grid {
        Grid(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// Of the corpus type, create checks the directory, not the Rust type. A
/// type of another Rust type, with the directory a registry's corpus type
/// declares, passes, and the input is written there. Go:
/// TestCreateChecksTheDirectoryAlone, whose types are Go's.
#[test]
fn test_create_checks_the_directory_alone() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    write_registry_of(
        &module,
        &Registry {
            lang: LANG.rust.to_owned(),
            corpus_root: must_root("corp"),
            types: vec![registry::Type {
                dir: "sheet".to_owned(),
                r#type: registry::TypeName {
                    name: "Sheet".to_owned(),
                    path: "example.com/m.Sheet".to_owned(),
                },
                ..registry::Type::default()
            }],
            ..Registry::default()
        },
        true,
    );
    std::fs::create_dir(join(&module, "corp")).expect("make corp");
    let ss = cells_sections();
    let grid: Type<Grid> = Type {
        dir: Name::new("sheet"),
        description: String::new(),
        perturbations: Vec::new(),
    };
    let path = create(&corpus_in(&module, "corp"), &project(), &grid, "twice", &ss).unwrap_or_else(
        |err| {
            panic!("create refused a type of another Rust type, with a declared directory: {err}")
        },
    );
    same(&path, &format(&ss));
}

/// testdata/sheet/ there as a file fails create's mkdir_all, naming it.
/// testdata/ there as a file fails it sooner: the walk to the registries
/// looks for testdata/hypercase.json in the corpus root, as in every
/// directory it visits. Nothing is written either way. Go:
/// TestCreateMkdirFails.
#[test]
fn test_create_mkdir_fails() {
    let t = Temps::default();
    for (file, want) in [
        (
            "testdata/sheet",
            "creating $DIR/testdata/sheet: mkdir $DIR/testdata/sheet: not a directory.\nFix what stopped it, and create the input again.",
        ),
        (
            "testdata",
            "finding the registries under the workspace root $MODULE: stat corp/testdata/hypercase.json: not a directory.\nFix what stopped it, and create the input again.",
        ),
    ] {
        let corp = new_corpus(&t);
        write_file(&join(&corp.dir(), file), b"");
        let before = dirs(&corp.dir());
        let want = want
            .replace("$DIR", &corp.dir())
            .replace("$MODULE", corp.workspace());
        fails(
            create(&corp, &project(), &sheet_type(), "twice", &cells_sections()),
            &[&want],
        );
        assert_eq!(
            dirs(&corp.dir()),
            before,
            "with {file} a file, what a failed create left"
        );
    }
}

/// While the variable the project's update variable names is set, create
/// fails, naming it, and writes nothing. It sets the variable, so it runs
/// in a process of its own. Go: TestCreateDuringUpdate, which also refuses
/// a project with no UpdateVar, which no UpdateVar is.
#[test]
fn test_create_during_update() {
    if !is_child() {
        rerun(
            module_path!(),
            "test_create_during_update",
            &[(UPDATE_VAR, "1")],
        );
        return;
    }
    let t = Temps::default();
    let corp = new_corpus(&t);
    fails(
        create(&corp, &project(), &sheet_type(), "twice", &cells_sections()),
        &[&format!(
            "{UPDATE_VAR} is set, so this may be an update, and no update creates an input.\nCreate the input from the project's command, or from a test run without {UPDATE_VAR}."
        )],
    );
    let got = dirs(&corp.dir());
    assert!(got.is_empty(), "a refused create wrote {got:?}");
}

/// create writes the input to a temp file beside it, whose name no run
/// reads as an archive, and gives the file the input's name only once every
/// byte is written and synced: a reader at that moment finds no input,
/// never part of one. No temp file is left after. Go:
/// TestCreateNoPartialFile.
#[test]
fn test_create_no_partial_file() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let ss = cells_sections();
    let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
    let temp = Rc::new(RefCell::new(String::new()));
    let problems = Rc::new(RefCell::new(Vec::<String>::new()));
    let (tp, pr, p, want) = (temp.clone(), problems.clone(), path.clone(), format(&ss));
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *tp.borrow_mut() = tmp.to_owned();
        if !is_temp(tmp) || tmp.ends_with(".txtar") || jenny::fs::dir(tmp) != jenny::fs::dir(&p) {
            pr.borrow_mut().push(format!(
                "the temp file is {tmp}, which a run may read as an archive, or which isn't beside the input"
            ));
        }
        let got = read_file(tmp);
        if got != want {
            pr.borrow_mut().push(format!(
                "the temp file holds:\n{}",
                String::from_utf8_lossy(&got)
            ));
        }
        if std::fs::symlink_metadata(&p).is_ok() {
            pr.borrow_mut()
                .push(format!("{p} exists before the rename, and nothing should"));
        }
        Ok(())
    })));
    let r = create(&corp, &project(), &sheet_type(), "twice", &ss);
    hooks::AFTER_TEMP.set(None);
    r.unwrap_or_else(|err| panic!("{err}"));
    let problems = problems.borrow();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let temp = temp.borrow();
    assert!(!temp.is_empty(), "create wrote no temp file");
    same(&path, &format(&ss));
    absent(&temp);
}

/// A create whose write fails once the temp file is written leaves neither
/// the input nor the temp file, and keeps testdata/sheet/, whether it made
/// the directories or found them: from an empty corpus root, with
/// testdata/ there, and with both there. The corpus root's lock file
/// stays, as an update leaves it. The next create completes. Go:
/// TestCreateFailsPartWay.
#[test]
fn test_create_fails_part_way() {
    let t = Temps::default();
    let want = [
        "testdata".to_owned(),
        format!("testdata/{LOCK_FILE}"),
        "testdata/sheet".to_owned(),
    ];
    for pre in ["", "testdata", "testdata/sheet"] {
        let corp = new_corpus(&t);
        if !pre.is_empty() {
            std::fs::create_dir_all(join(&corp.dir(), pre)).expect("make the directories");
        }
        let temp = Rc::new(RefCell::new(String::new()));
        let tp = temp.clone();
        hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
            *tp.borrow_mut() = tmp.to_owned();
            Err(jenny::Error::new("the disk is full"))
        })));
        let r = create(&corp, &project(), &sheet_type(), "twice", &cells_sections());
        hooks::AFTER_TEMP.set(None);
        let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
        fails(
            r,
            &[&format!(
                "creating {path}: the disk is full.\nFix what stopped the write, and create the input again."
            )],
        );
        assert!(!temp.borrow().is_empty(), "create wrote no temp file");
        assert_eq!(
            dirs(&corp.dir()),
            want,
            "with {pre:?} there, what a failed create left"
        );
        if let Err(err) = create(&corp, &project(), &sheet_type(), "twice", &cells_sections()) {
            panic!("the next create failed: {err}");
        }
    }
}

/// A create whose temp file can't be opened, here because the temp file's
/// name, longer than the input's, is longer than the filesystem holds,
/// writes no file, and keeps the directories it made and the corpus root's
/// lock file. A filesystem that holds a name of 300 bytes skips it, since
/// there the open doesn't fail. Go: TestCreateOpenFails.
#[test]
fn test_create_open_fails() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    if std::fs::File::create(join(&corp.dir(), &"a".repeat(300))).is_ok() {
        eprintln!(
            "skipped: the filesystem holds a name of 300 bytes, so the temp file's open doesn't fail"
        );
        return;
    }
    let name = "a".repeat(240);
    fails(
        create(&corp, &project(), &sheet_type(), &name, &cells_sections()),
        &[
            &format!(
                "creating {}: open ",
                join(&corp.dir(), &format!("testdata/sheet/{name}.txtar"))
            ),
            "file name too long",
        ],
    );
    assert_eq!(
        dirs(&corp.dir()),
        [
            "testdata".to_owned(),
            format!("testdata/{LOCK_FILE}"),
            "testdata/sheet".to_owned()
        ],
        "what a create that couldn't open its temp file left"
    );
}

/// How long a test waits for another create it started.
const TIMEOUT: Duration = Duration::from_secs(30);

/// A create, A, that fails after another, B, has run to the end in the
/// directories A made leaves B's input as B wrote it. A's after-mkdir hook
/// runs B, once A has made the directories and before A takes the corpus
/// root's lock, and waits for B to return; then A's write fails. The
/// directories hold B's input by then, so this holds even of a create that
/// removes its directories when they are empty;
/// test_create_beside_a_removal is the race that removal loses. A's hook
/// stops waiting for B after a timeout, so a B that can't finish there, as
/// one waiting on a lock A held, fails the test and doesn't hang it. The
/// hooks are thread-local, so B, on a thread of its own, runs with none.
/// Go: TestCreateFailsBesideAnother, whose B reads A's hooks, which do
/// nothing for it.
#[test]
fn test_create_fails_beside_another() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let ss = cells_sections();
    // A's hook has started B.
    let started = Rc::new(Cell::new(false));
    let b_returned = Rc::new(Cell::new(false));
    let (b_tx, b_rx) = mpsc::channel::<Result<String, jenny::Error>>();
    let b_result = Rc::new(RefCell::new(None));
    let (st, br, res, c, s) = (
        started.clone(),
        b_returned.clone(),
        b_result.clone(),
        corp.clone(),
        ss.clone(),
    );
    hooks::AFTER_MKDIR.set(Some(Rc::new(move |_: &str| {
        if st.replace(true) {
            return;
        }
        let (c, s, tx) = (c.clone(), s.clone(), b_tx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(create(&c, &project(), &sheet_type(), "second", &s));
        });
        if let Ok(r) = b_rx.recv_timeout(TIMEOUT) {
            br.set(true);
            *res.borrow_mut() = Some(r);
        }
    })));
    hooks::AFTER_TEMP.set(Some(Rc::new(|tmp: &str| {
        if !jenny::fs::base(tmp).starts_with(".hypercase-tmp-first.txtar-") {
            return Ok(());
        }
        Err(jenny::Error::new("the disk is full"))
    })));
    let r = create(&corp, &project(), &sheet_type(), "first", &ss);
    hooks::AFTER_MKDIR.set(None);
    hooks::AFTER_TEMP.set(None);
    if !started.get() {
        panic!("A failed before its after-mkdir hook ran, so B never ran: {r:?}");
    }
    if !b_returned.get() {
        panic!("B, run from A's after-mkdir hook, hadn't returned {TIMEOUT:?} later");
    }
    let b_path = match b_result.borrow_mut().take() {
        Some(Ok(p)) => p,
        Some(Err(err)) => panic!("B, run from A's after-mkdir hook, failed: {err}"),
        None => unreachable!("B returned"),
    };
    let dir = join(&corp.dir(), "testdata/sheet");
    fails(
        r,
        &[&format!(
            "creating {}: the disk is full.",
            join(&dir, "first.txtar")
        )],
    );
    same(&b_path, &format(&ss));
    absent(&join(&dir, "first.txtar"));
    no_temps(&dir);
}

/// What B, a create test_create_beside_a_removal starts, tells A.
enum BEvent {
    /// B's after-mkdir hook runs: B has found the directory.
    Found,
    /// B has returned.
    Done(Result<String, jenny::Error>),
}

/// A create, B, that has found the directory another, A, made, and has yet
/// to open its temp file there, completes though A fails meanwhile, since
/// A keeps the directories it made. B's after-mkdir hook, between its
/// mkdir_all and its temp file, waits until A has failed. A create that
/// removed the empty directories it made would remove testdata/sheet/
/// then, and B couldn't open its temp file. A's hook stops waiting for B
/// once B returns, or after a timeout, so a B that returns before its own
/// hook runs, or never reaches it, fails the test, naming which, and
/// doesn't hang it. Only one after-mkdir call waits, for a bounded time:
/// B's first, since the hooks are thread-local, and B, on a thread of its
/// own, sets its own. So a create that calls the hook more than once hangs
/// neither. Go: TestCreateBesideARemoval, whose one AfterMkdir hook tells
/// B's first call by a flag A's AfterTemp hook sets.
#[test]
fn test_create_beside_a_removal() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let ss = cells_sections();
    // A's hook has started B.
    let started = Rc::new(Cell::new(false));
    // B's hook stopped waiting for A to fail.
    let gave_up = Arc::new(AtomicBool::new(false));
    let (ev_tx, ev_rx) = mpsc::channel::<BEvent>();
    let (a_failed_tx, a_failed_rx) = mpsc::channel::<()>();
    let a_failed_rx = Arc::new(std::sync::Mutex::new(Some(a_failed_rx)));
    let ev_rx = Rc::new(ev_rx);
    // B's result, once A's hook has seen it.
    let b_done: Rc<RefCell<Option<Result<String, jenny::Error>>>> = Rc::new(RefCell::new(None));
    // Why A's hook stopped waiting, when B never found the directory.
    let stopped = Rc::new(RefCell::new(String::new()));
    let (st, rx, done, why, c, s, gu) = (
        started.clone(),
        ev_rx.clone(),
        b_done.clone(),
        stopped.clone(),
        corp.clone(),
        ss.clone(),
        gave_up.clone(),
    );
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        if !jenny::fs::base(tmp).starts_with(".hypercase-tmp-first.txtar-") {
            return Ok(());
        }
        st.set(true);
        let (c, s, tx, gu) = (c.clone(), s.clone(), ev_tx.clone(), gu.clone());
        let a_failed = a_failed_rx.lock().expect("A's signal").take();
        std::thread::spawn(move || {
            // AfterMkdir calls of B's.
            let calls = AtomicUsize::new(0);
            let found = tx.clone();
            let a_failed = RefCell::new(a_failed);
            hooks::AFTER_MKDIR.set(Some(Rc::new(move |_: &str| {
                if calls.fetch_add(1, Ordering::SeqCst) != 0 {
                    return;
                }
                let _ = found.send(BEvent::Found);
                let waited = a_failed
                    .borrow_mut()
                    .take()
                    .map(|rx| rx.recv_timeout(TIMEOUT));
                if !matches!(waited, Some(Ok(()))) {
                    gu.store(true, Ordering::SeqCst);
                }
            })));
            let r = create(&c, &project(), &sheet_type(), "second", &s);
            let _ = tx.send(BEvent::Done(r));
        });
        match rx.recv_timeout(TIMEOUT) {
            Ok(BEvent::Found) => {}
            Ok(BEvent::Done(r)) => {
                *why.borrow_mut() = "B returned before its after-mkdir hook ran".to_owned();
                *done.borrow_mut() = Some(r);
            }
            Err(_) => {
                *why.borrow_mut() = format!(
                    "B had neither reached its after-mkdir hook nor returned {TIMEOUT:?} after A's temp file was written"
                );
            }
        }
        Err(jenny::Error::new("the disk is full"))
    })));
    let r = create(&corp, &project(), &sheet_type(), "first", &ss);
    hooks::AFTER_TEMP.set(None);
    let _ = a_failed_tx.send(());
    if !started.get() {
        panic!("A failed before its temp file was written, so B never ran: {r:?}");
    }
    if b_done.borrow().is_none() {
        loop {
            match ev_rx.recv_timeout(TIMEOUT) {
                Ok(BEvent::Done(r)) => {
                    *b_done.borrow_mut() = Some(r);
                    break;
                }
                Ok(BEvent::Found) => {}
                Err(_) => panic!(
                    "B hadn't returned {TIMEOUT:?} after A failed. {}",
                    stopped.borrow()
                ),
            }
        }
    }
    let b = b_done.borrow_mut().take().expect("B's result");
    if !stopped.borrow().is_empty() {
        panic!("{}: B returned {b:?}", stopped.borrow());
    }
    assert!(
        !gave_up.load(Ordering::SeqCst),
        "B's after-mkdir hook gave up waiting for A to fail after {TIMEOUT:?}"
    );
    let dir = join(&corp.dir(), "testdata/sheet");
    fails(
        r,
        &[&format!(
            "creating {}: the disk is full.",
            join(&dir, "first.txtar")
        )],
    );
    let b_path = b.unwrap_or_else(|err| panic!("B failed beside A's failure: {err}"));
    same(&b_path, &format(&ss));
    absent(&join(&dir, "first.txtar"));
    no_temps(&dir);
}

/// A create cut short once its temp file is written, here by a panic in
/// the hook, which no cleanup undoes, leaves only the temp file, which no
/// run reads as an archive. It blocks no later create. Go:
/// TestCreateAfterACrash.
#[test]
fn test_create_after_a_crash() {
    let t = Temps::default();
    let corp = new_corpus(&t);
    let ss = cells_sections();
    let temp = Rc::new(RefCell::new(String::new()));
    let tp = temp.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *tp.borrow_mut() = tmp.to_owned();
        panic!("the process dies");
    })));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        create(&corp, &project(), &sheet_type(), "twice", &ss)
    }));
    hooks::AFTER_TEMP.set(None);
    let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
    absent(&path);
    let temp = temp.borrow();
    if let Err(err) = std::fs::metadata(&*temp) {
        panic!("the cut-short create left no temp file: {err}");
    }
    if let Err(err) = create(&corp, &project(), &sheet_type(), "twice", &ss) {
        panic!("the next create failed: {err}");
    }
    same(&path, &format(&ss));
}

/// A new input states no flaw, and its comment is empty. Go:
/// TestCreateNoFlaws.
#[test]
fn test_create_no_flaws() {
    let t = Temps::default();
    let path = create(
        &new_corpus(&t),
        &project(),
        &sheet_type(),
        "twice",
        &cells_sections(),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let a = archive::parse(&read_file(&path));
    let flaws = a
        .check()
        .unwrap_or_else(|ps| panic!("the new input has problems of form: {ps:?}"))
        .flaws();
    assert!(
        a.comment.is_empty() && flaws.is_empty(),
        "the new input has the comment {:?} and the flaws {flaws:?}",
        String::from_utf8_lossy(&a.comment)
    );
}
