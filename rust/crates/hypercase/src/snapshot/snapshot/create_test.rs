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
    is_child, is_root, join, new_bare_module, new_format_value, new_module, project, read_file,
    rerun, same, serialized, sheet_format, sheet_type_in, sheet_type_name, write_file,
    write_registry, write_registry_of, write_test_file,
};
use crate::archive::{self, LOCK_FILE, Name, Section, View, is_temp};
use crate::decl::{Format, FormatType, FormatView};
use crate::internal::registry::{self, Registry};
use crate::internal::root as introot;
use crate::internal::{hooks, osfs};
use crate::root::Corpus;
use crate::toolchain::{LANG, TEST_FILES};

/// The sections of the base of twice, serialized from [`cells`].
fn cells_sections() -> Vec<Section> {
    serialized(&[("sheet", &cells())])
}

/// The paths under `dir`, with slashes, in the walk's order. Go: dirs.
pub(super) fn dirs(dir: &str) -> Vec<String> {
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
    let corp = new_format_value(&t);
    let path = create(&corp, &project(), &sheet_format(), "twice", &cells_sections())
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
        create(&corp, &project(), &sheet_format(), "twice", &cells_sections()),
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
    let corp = new_format_value(&t);
    let ss = cells_sections();
    let errs: Vec<Option<jenny::Error>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8)
            .map(|_| s.spawn(|| create(&corp, &project(), &sheet_format(), "twice", &ss).err()))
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
        "the input holds:\n{}",
        String::from_utf8_lossy(&got)
    );
    no_temps(&jenny::fs::dir(&path));
}

/// A name that is a path, or that the naming rule rejects; a section
/// outside in/; no sections, or sections with a problem of form; a corpus
/// root that isn't a directory, one that isn't there, one whose parent is a
/// file, and no corpus root; and a format's directory no type can
/// declare: each fails, naming it, and nothing is written. Go:
/// TestCreateRefuses, whose format's directory "../sheet" no Name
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
    let cases: Vec<(&str, Format<Sheet>, Vec<Section>, &str)> = vec![
        (
            "a/b",
            sheet_format(),
            ss.clone(),
            r#"the input's name, "a/b", breaks the naming rule"#,
        ),
        (
            "..",
            sheet_format(),
            ss.clone(),
            r#"the input's name, "..", breaks the naming rule"#,
        ),
        (
            "Open_Quote",
            sheet_format(),
            ss.clone(),
            r#"the input's name, "Open_Quote", breaks the naming rule"#,
        ),
        (
            "twice",
            sheet_format(),
            with(section("out/evaluate/go/values.txt", "A1 6\n")),
            "the section out/evaluate/go/values.txt isn't under in/",
        ),
        (
            "twice",
            sheet_format(),
            with(section("flaws", "circular\n")),
            "the section flaws isn't under in/",
        ),
        (
            "twice",
            sheet_format(),
            Vec::new(),
            "there are no sections for the input twice",
        ),
        (
            "twice",
            sheet_format(),
            vec![section("in/params/x", "1\n")],
            "in/params/x: the tree name params is reserved",
        ),
        (
            "twice",
            sheet_format(),
            with(ss[0].clone()),
            "in/sheet/A1: the section appears twice",
        ),
        (
            "twice",
            sheet_format(),
            vec![section("in/sheet/A1", "3")],
            "section in/sheet/A1 can't be held: it has no final newline",
        ),
        (
            "twice",
            checks(),
            ss.clone(),
            "the format's directory, checks, is reserved for corpus checks' findings",
        ),
        (
            "twice",
            sheet_type_in(Name::new("hypercase")),
            ss.clone(),
            "the format's directory, hypercase, is reserved for the repository's registries",
        ),
    ];
    for (name, typ, sections, want) in &cases {
        let corp = new_format_value(&t);
        let before = dirs(&corp.dir());
        fails(create(&corp, &project(), typ, name, sections), &[want]);
        assert_eq!(
            dirs(&corp.dir()),
            before,
            "what a refused create of {name:?} left"
        );
    }
    let module = new_bare_module(&t);
    let file = join(&module, "corp");
    write_file(&file, b"");
    fails(
        create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[&format!("the corpus root {file} isn't a directory")],
    );
    let module = new_bare_module(&t);
    let missing = join(&module, "corp");
    fails(
        create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[&format!(
            "the corpus root {missing} doesn't exist, so no package's tests would read the input.\nPass the corpus root: the workspace root, or the directory a package passes to hypercase.Root."
        )],
    );
    absent(&missing);
    let module = new_bare_module(&t);
    let parent = join(&module, "a");
    write_file(&parent, b"");
    let under = join(&parent, "corp");
    fails(
        create(
            &corpus_in(&module, "a/corp"),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[&format!(
            "finding the corpus root {under}: stat {under}: not a directory.\nPass the corpus root"
        )],
    );
    same(&parent, b"");
    fails(
        create(&Corpus::default(), &project(), &sheet_format(), "twice", &ss),
        &["Create was given no corpus root.\nFind it with root.Find"],
    );
}

/// Why a registry of the corpus root whose test file patterns match no file
/// is refused, after its path. Go: staleWhy.
const STALE_WHY: &str = " is a registry, and its test file patterns, tests/[^.]*.rs and tests/[^.]*/main.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers";

/// A corpus root that no registry in the repository's testdata/hypercase/
/// names is refused, saying where create looked, and nothing is written; so
/// is a workspace with no registry. A registry of another corpus root
/// counts for nothing, and a registry of any package that names the corpus
/// root counts, not only the workspace root's. A file there create can't
/// read is refused, naming it by its path from the workspace root, even
/// beside a registry it reads. Go: TestCreateUnrecordedRoot.
#[test]
fn test_create_unrecorded_root() {
    let t = Temps::default();
    let module = new_module(&t);
    std::fs::create_dir(join(&module, "other")).expect("make other");
    let before = dirs(&module);
    let ss = cells_sections();
    fails(
        create(
            &corpus_in(&module, "."),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[
            &format!(
                r#"the corpus root "." has no registry: none in testdata/hypercase/, from the workspace root {module}, names it, so no package's tests would read the input."#
            ),
            "Pass root.Find the path a package passes to hypercase.Root",
        ],
    );
    fails(
        create(
            &corpus_in(&module, "other"),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[&format!(
            r#"the corpus root "other" has no registry: none in testdata/hypercase/, from the workspace root {module}, names it,"#
        )],
    );
    assert_eq!(dirs(&module), before, "what a refused create left");

    let bare = new_bare_module(&t);
    fails(
        create(
            &corpus_in(&bare, "."),
            &project(),
            &sheet_format(),
            "twice",
            &ss,
        ),
        &[
            &format!(
                r#"the corpus root "." has no registry: none in testdata/hypercase/, from the workspace root {bare}, names it, so no package's tests would read the input."#
            ),
            &format!(
                "A new package's first update, {UPDATE_VAR}=1 cargo test --workspace, writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still."
            ),
        ],
    );
    assert_eq!(
        dirs(&bare),
        [".git", "Cargo.toml"],
        "what a refused create left"
    );

    // ./pkg's registry is of the workspace root.
    let reg = write_registry_of(
        &join(&module, "pkg"),
        ".",
        &Registry {
            root_package: true,
            ..types_registry(&["sheet"])
        },
        true,
    );
    if let Err(err) = create(
        &corpus_in(&module, "."),
        &project(),
        &sheet_format(),
        "twice",
        &ss,
    ) {
        panic!("create refused a root ./pkg's registry is of: {err}");
    }
    write_file(&reg, b"{");
    let r = create(
        &corpus_in(&module, "."),
        &project(),
        &sheet_format(),
        "once",
        &ss,
    );
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (unexpected end of JSON input).
    is(
        &r,
        &format!(
            "testdata/hypercase/rust/pkg/registry.json can't be read: it is not a registry: EOF while parsing an object at line 1 column 1, so Create can't tell what corpus root it names.\nCreate writes nothing until each is fixed. Each path is from the workspace root, {module}.\nFix or delete each file whose corpus root can't be told."
        ),
    );
}

/// A corpus root in no git repository, no directory from it upward having a
/// .git, has no registry, since a repository's registries are at its top,
/// so create refuses it, saying why, and nothing is written. Go:
/// TestCreateNoRepository.
#[test]
fn test_create_no_repository() {
    let t = Temps::default();
    let module = t.dir();
    write_file(&join(&module, "Cargo.toml"), b"[workspace]\n");
    std::fs::create_dir(join(&module, "corp")).expect("make corp");
    let before = dirs(&module);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &cells_sections(),
        ),
        &format!(
            "the corpus root \"corp\" has no registry: no directory, from {} upward, has a .git, so it is in no git repository, and a repository's registries are at its top, so no package's tests would read the input.\nCreate the input in a git checkout of the corpus root's repository.",
            join(&module, "corp")
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// A registry of the corpus root whose package has no tests records what
/// no test runs, so it fails create, naming it by its path from the
/// workspace root, and nothing is written; with two such registries, the
/// refusal names both. A tested package's registry of the root beside them
/// changes nothing. Once each such package's tests are restored, or its
/// registry deleted, create writes. Go: TestCreateStaleRegistry.
#[test]
fn test_create_stale_registry() {
    let t = Temps::default();
    let module = new_module(&t);
    std::fs::remove_file(join(&module, TEST_FILE)).expect("remove the test file");
    let before = dirs(&module);
    let refused = format!(
        "Create writes nothing until each is fixed. Each path is from the workspace root, {module}.\nDelete each registry whose test file patterns match no file, or restore its package's tests."
    );
    let ss = cells_sections();
    let corp = corpus_in(&module, "corp");
    is(
        &create(&corp, &project(), &sheet_format(), "twice", &ss),
        &format!("testdata/hypercase/rust/_top/registry.json{STALE_WHY}.\n{refused}"),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
    let old = write_registry_of(&join(&module, "old"), "corp", &Registry::default(), false);
    write_registry(&join(&module, "pkg"), "corp");
    is(
        &create(&corp, &project(), &sheet_format(), "twice", &ss),
        &format!(
            "testdata/hypercase/rust/_top/registry.json{STALE_WHY}.\ntestdata/hypercase/rust/old/registry.json{STALE_WHY}.\n{refused}"
        ),
    );
    write_test_file(&module);
    std::fs::remove_dir_all(jenny::fs::dir(&old)).expect("remove old's harness directory");
    if let Err(err) = create(&corp, &project(), &sheet_format(), "twice", &ss) {
        panic!("create refused a root whose registries' packages all have tests: {err}");
    }
}

/// A registry of the corpus root whose package's path goes through a
/// symbolic link fails create, which says why, as every reader of the
/// registries does, though the package's test files are there through the
/// link, and says to run the package's tests by its real path. Nothing is
/// written. Go: TestCreateLinkedRegistry.
#[test]
fn test_create_linked_registry() {
    let t = Temps::default();
    let module = new_module(&t);
    write_test_file(&join(&module, "real"));
    if let Err(err) = osfs::symlink("real", &join(&module, "pkg")) {
        eprintln!("skipped: no symbolic links here: {err}");
        return;
    }
    let sheet = Registry {
        formats: vec![registry::Format {
            dir: "sheet".to_owned(),
            r#type: sheet_type_name(),
            ..registry::Format::default()
        }],
        ..Registry::default()
    };
    write_registry_of(&join(&module, "pkg"), "corp", &sheet, false);
    let before = dirs(&module);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &cells_sections(),
        ),
        &format!(
            "testdata/hypercase/rust/pkg/registry.json is a registry, and its package's path, pkg, goes through the symbolic link pkg, and a revision's tree has no files under a link, so only a reader of the files on disk would find the package's test files.\nCreate writes nothing until each is fixed. Each path is from the workspace root, {module}.\nDelete each registry whose package's path goes through a symbolic link, and run the package's tests by its real path."
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// Registries of the corpus root that disagree, here on a flaw's
/// description, fail create, saying the disagreement and how to end it,
/// and nothing is written. Each harness is named by its path from the
/// corpus root, here above it. Go: TestCreateRegistriesDisagree.
#[test]
fn test_create_registries_disagree() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    let reg = |description: &str| Registry {
        flaws: vec![registry::Flaw {
            name: "circular".to_owned(),
            description: description.to_owned(),
        }],
        ..types_registry(&["sheet"])
    };
    write_registry_of(&module, "corp", &reg("A loop."), true);
    write_registry_of(&join(&module, "pkg"), "corp", &reg("A cycle."), true);
    let before = dirs(&module);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &cells_sections(),
        ),
        &format!(
            "the registries of the corpus root \"corp\" disagree: the flaw circular has two different entries:\n  .. in rust: \"A loop.\"\n  ../pkg in rust: \"A cycle.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale. Each registry's update rewrites it: run {UPDATE_VAR}=1 cargo test --workspace at the repository's top.\nCreate writes nothing until each disagreement is ended, as it says. Each path is from the workspace root, {module}."
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// A language none of whose registries of the corpus root records the
/// root-package check fails create, as every reader of the registries but
/// an update refuses them: here go's, beside a rust registry that records
/// it, then go's and rust's both, in language order. Create names each
/// language and how to end it, and nothing is written. Once each
/// language's registries record the check, create writes. Go:
/// TestCreateRootUnchecked, whose unchecked language is rust.
#[test]
fn test_create_root_unchecked() {
    let t = Temps::default();
    let module = new_module(&t);
    let mut go = Registry {
        corpus_root: introot::parse_repo_dir("corp").unwrap_or_else(|err| panic!("{err}")),
        test_files: TEST_FILES.go.iter().map(|p| p.to_string()).collect(),
        update: registry::Update {
            dir: introot::top_dir(),
            command: format!("{UPDATE_VAR}=1 go test ./..."),
        },
        ..Registry::default()
    };
    let pkg = introot::parse_package("g").unwrap_or_else(|err| panic!("{err}"));
    let go_at = join(&module, &registry::path_of(LANG.go, &pkg));
    write_file(&go_at, &go.marshal());
    write_file(&join(&module, "g/corpus_test.go"), b"package corpus\n");
    let unchecked = |lang: &str| {
        format!(
            "for the corpus root \"corp\", no {lang} registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one {lang} package over the corpus root, then run that package's update, which records the check in its registry.\n"
        )
    };
    const REFUSED: &str = "Create writes nothing until each check is registered, as it says.";
    let before = dirs(&module);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &cells_sections(),
        ),
        &format!("{}{REFUSED}", unchecked(LANG.go)),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");

    write_registry_of(&module, "corp", &types_registry(&["sheet"]), true);
    is(
        &create(
            &corpus_in(&module, "corp"),
            &project(),
            &sheet_format(),
            "twice",
            &cells_sections(),
        ),
        &format!("{}{}{REFUSED}", unchecked(LANG.go), unchecked(LANG.rust)),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");

    write_registry(&module, "corp");
    go.root_package = true;
    write_file(&go_at, &go.marshal());
    if let Err(err) = create(
        &corpus_in(&module, "corp"),
        &project(),
        &sheet_format(),
        "twice",
        &cells_sections(),
    ) {
        panic!(
            "create refused a root each of whose languages' registries record the root-package check: {err}"
        );
    }
}

/// A file of the repository's registries that create can't take fails it,
/// naming the file by its path from the workspace root, and why, and
/// nothing is written, whatever corpus root the file names. One of another
/// version is refused for its version, whatever else it records, with or
/// without tests, and so is one registry::parse refuses, such as one that
/// records a harness, as older versions did: the update of the package the
/// file's path names writes both again, and the refusal names it. One whose
/// test file patterns match no file is refused as stale, whatever the rest
/// of its body and whatever corpus root it names. Create can't tell what
/// corpus root a file names where it can't read its head, or the corpus
/// root it records is no path from the repository's top, or it is a file
/// beside the harness directories, a registry of an older version among
/// them, so it names no update for one of those. Go:
/// TestCreateUnreadableRegistry.
#[test]
fn test_create_unreadable_registry() {
    let t = Temps::default();
    let old = format!(
        r#"{{"version": {}, "lang": "rust", "harness": "pkg", "corpusRoot": "corp"}}"#,
        registry::VERSION - 1
    );
    let old_why = format!(
        " can't be read: it records version {}, and this hypercase reads version {}",
        registry::VERSION - 1,
        registry::VERSION
    );
    let refused = ".\nCreate writes nothing until each is fixed. Each path is from the workspace root, $MODULE.\n";
    // Says which package's update writes pkg/registry.json, as its path
    // names it.
    let owned = ". The update of the rust package in pkg writes it";
    let update = "Run the update of each package whose registry can't be read, as its line names it, to write the registry again.";
    let unowned = format!(
        ", so Create can't tell what corpus root it names{refused}Fix or delete each file whose corpus root can't be told."
    );
    let untested = "Delete each registry whose test file patterns match no file, or restore its package's tests.";
    let stale = format!(
        " is a registry, and its test file patterns, tests/[^.]*.rs, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers{refused}{untested}"
    );
    // What follows the file's path, with $MODULE the workspace root, in
    // parts the refusal has in order. The decoders' texts are serde_json's,
    // where Go's are encoding/json's: unexpected end of JSON input, and
    // json: unknown field "harness", where serde_json also lists the fields
    // it expected.
    let cases: Vec<(&str, String, bool, Vec<String>)> = vec![
        (
            "pkg/registry.json",
            old.clone(),
            true,
            vec![format!("{old_why}{owned}{refused}{update}")],
        ),
        (
            "pkg/registry.json",
            old.clone(),
            false,
            vec![format!("{old_why}{owned}{refused}{update}")],
        ),
        (
            "pkg/registry.json",
            format!(
                r#"{{"version": {}, "corpusRoot": "corp", "testFiles": ["tests/[^.]*.rs"], "formats": 7}}"#,
                registry::VERSION
            ),
            false,
            vec![stale.clone()],
        ),
        (
            "pkg/registry.json",
            format!(
                r#"{{"version": {}, "corpusRoot": "other", "testFiles": ["tests/[^.]*.rs"]}}"#,
                registry::VERSION
            ),
            false,
            vec![stale.clone()],
        ),
        (
            "pkg/registry.json",
            format!(
                r#"{{"version": {}, "corpusRoot": "corp", "testFiles": ["tests/[^.]*.rs"], "harness": "pkg"}}"#,
                registry::VERSION
            ),
            true,
            vec![
                " can't be read: it is not a registry: unknown field `harness`, expected one of `version`, `corpusRoot`, ".to_owned(),
                format!("{owned}{refused}{update}"),
            ],
        ),
        (
            "pkg/registry.json",
            "{".to_owned(),
            false,
            vec![format!(
                " can't be read: it is not a registry: EOF while parsing an object at line 1 column 1{unowned}"
            )],
        ),
        (
            "pkg/registry.json",
            format!(
                r#"{{"version": {}, "corpusRoot": "../corp", "testFiles": ["tests/[^.]*.rs"]}}"#,
                registry::VERSION
            ),
            true,
            vec![format!(
                r#" can't be read: it is not a registry: the corpus root "../corp" is no clean slash path from the repository's top, such as walkthrough/sheets or .{unowned}"#
            )],
        ),
        (
            "pkg.json",
            old.clone(),
            true,
            vec![format!(
                " can't be read: it is a registry, of another version: {}, and a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it{unowned}",
                old_why.trim_start_matches(" can't be read: ")
            )],
        ),
        (
            "pkg.txt",
            "{}".to_owned(),
            true,
            vec![format!(
                " can't be read: it is no registry's file: a language's directory has only a harness directory for each package, with the package's registry, registry.json, in it{unowned}"
            )],
        ),
    ];
    for (name, data, tested, want) in &cases {
        let corp = new_format_value(&t);
        let pkg = join(corp.workspace(), "pkg");
        write_file(
            &join(corp.workspace(), &format!("testdata/hypercase/rust/{name}")),
            data.as_bytes(),
        );
        if *tested {
            write_test_file(&pkg);
        }
        let before = dirs(corp.workspace());
        let r = create(&corp, &project(), &sheet_format(), "twice", &cells_sections());
        let want: Vec<String> = want
            .iter()
            .map(|w| w.replace("$MODULE", corp.workspace()))
            .collect();
        let path = format!("testdata/hypercase/rust/{name}");
        if let [one] = &want[..] {
            is(&r, &format!("{path}{one}"));
        } else {
            let err = match &r {
                Err(err) => err.to_string(),
                Ok(p) => panic!("with the file {name}, {data}, create wrote {p}"),
            };
            let mut rest = err
                .strip_prefix(&path)
                .unwrap_or_else(|| panic!("with the file {name}, {data}, create failed: {err}"));
            for w in &want {
                let i = rest.find(w.as_str()).unwrap_or_else(|| {
                    panic!("with the file {name}, {data}, create failed: {err}\nwant, in order, {want:?}")
                });
                rest = &rest[i + w.len()..];
            }
            assert!(
                rest.is_empty(),
                "with the file {name}, {data}, create failed: {err}\nwant it to end {:?}",
                want.last()
            );
        }
        assert_eq!(
            dirs(corp.workspace()),
            before,
            "with the file {name}, {data}, what a refused create left"
        );
    }
}

/// A registry whose corpus root is in a git repository nested in the
/// corpus root's, which every reader refuses, as registry::check_root finds
/// it, fails create, naming the registry by its path from the workspace
/// root, and why, and nothing is written. Go: TestCreateNestedCorpusRoot.
#[test]
fn test_create_nested_corpus_root() {
    let t = Temps::default();
    let corp = new_format_value(&t);
    write_file(
        &join(corp.workspace(), "sub/.git"),
        b"gitdir: ../.git/modules/sub\n",
    );
    write_test_file(&join(corp.workspace(), "pkg"));
    write_file(
        &join(
            corp.workspace(),
            "testdata/hypercase/rust/pkg/registry.json",
        ),
        format!(
            r#"{{"version": {}, "corpusRoot": "sub", "testFiles": ["tests/[^.]*.rs"]}}"#,
            registry::VERSION
        )
        .as_bytes(),
    );
    let before = dirs(corp.workspace());
    let r = create(&corp, &project(), &sheet_format(), "twice", &cells_sections());
    is(
        &r,
        &format!(
            "testdata/hypercase/rust/pkg/registry.json is a registry, and its corpus root, sub, is outside the tree it is read from, in the git repository sub nested in it, and no revision of the tree has that repository's files.\nCreate writes nothing until each is fixed. Each path is from the workspace root, {}.\nDelete each registry whose corpus root's path goes through a symbolic link, or into a repository nested in this one, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.",
            corp.workspace()
        ),
    );
    assert_eq!(dirs(corp.workspace()), before, "what a refused create left");
}

/// A registry the file system won't read fails create, naming it by its
/// path from the repository's top, and the cause, as what stopped create's
/// reading the registries, and nothing is written. Go:
/// TestCreateRegistryReadFails.
#[test]
fn test_create_registry_read_fails() {
    use std::os::unix::fs::PermissionsExt;
    let t = Temps::default();
    if is_root(&t) {
        eprintln!("skipped: root reads a file of mode 0");
        return;
    }
    let corp = new_format_value(&t);
    let reg = join(corp.workspace(), "testdata/hypercase/rust/_top/registry.json");
    std::fs::set_permissions(&reg, std::fs::Permissions::from_mode(0o000)).expect("chmod");
    let before = dirs(corp.workspace());
    let r = create(&corp, &project(), &sheet_format(), "twice", &cells_sections());
    std::fs::set_permissions(&reg, std::fs::Permissions::from_mode(0o644)).expect("chmod");
    is(
        &r,
        "reading the registries of the corpus root \"corp\": reading testdata/hypercase/rust/_top/registry.json: permission denied.\nFix what stopped it, and create the input again.",
    );
    assert_eq!(dirs(corp.workspace()), before, "what a refused create left");
}

/// A suite over the raw input's registry entry, of the corpus `dir`.
fn raw_suite(name: &str, dir: &str) -> registry::Suite {
    registry::Suite {
        name: name.to_owned(),
        consumes: registry::TypeName {
            spelling: registry::RAW_INPUT.to_owned(),
            path: std::any::type_name::<crate::archive::View>().to_owned(),
        },
        corpora: vec![dir.to_owned()],
        paths: vec![registry::Path {
            corpus: dir.to_owned(),
            morphisms: Vec::new(),
        }],
        probe: Some(false),
        ..registry::Suite::default()
    }
}

/// A registry that declares the formats of the directories `dirs`.
fn types_registry(dirs: &[&str]) -> Registry {
    Registry {
        formats: dirs
            .iter()
            .map(|d| registry::Format {
                dir: (*d).to_owned(),
                r#type: sheet_type_name(),
                ..registry::Format::default()
            })
            .collect(),
        ..Registry::default()
    }
}

/// A format's directory that no registry of the corpus root declares
/// is refused, naming the directories they declare by their paths from the
/// workspace root, and saying so, and nothing is written. A suite over the
/// raw input declares its corpus, as a format declares its directory.
/// A registry of another corpus root declares nothing. Go:
/// TestCreateUndeclaredDir.
#[test]
fn test_create_undeclared_dir() {
    let t = Temps::default();
    let corp = new_format_value(&t);
    let module = corp.workspace().to_owned();
    let ss = cells_sections();
    let from_module = format!(" Each path is from the workspace root, {module}.\n");
    let of = |dir: &'static str| sheet_type_in(Name::new(dir));
    let before = dirs(&corp.dir());
    is(
        &create(&corp, &project(), &of("undeclared"), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/undeclared/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/.{from_module}Pass the format a package of the corpus root registers."#
        ),
    );
    assert_eq!(dirs(&corp.dir()), before, "what a refused create left");

    write_registry_of(
        &join(&module, "raw"),
        "corp",
        &Registry {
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
        "other",
        &types_registry(&["away"]),
        true,
    );
    is(
        &create(&corp, &project(), &of("away"), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/away/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare corp/testdata/sheet/, corp/testdata/undeclared/.{from_module}Pass the format a package of the corpus root registers."#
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
        "corp",
        &Registry {
            root_package: true,
            ..Registry::default()
        },
        true,
    );
    let corp = corpus_in(&module, "corp");
    let before = dirs(&module);
    let from_module = format!(" Each path is from the workspace root, {module}.\n");
    let ss = cells_sections();
    is(
        &create(&corp, &project(), &sheet_format(), "twice", &ss),
        &format!(
            r#"no registry of the corpus root "corp" declares the directory corp/testdata/sheet/, as a format's directory or the corpus of a suite over the raw input, so no package's tests would read the input: the registries declare none.{from_module}Pass the format a package of the corpus root registers."#
        ),
    );
    assert_eq!(dirs(&module), before, "what a refused create left");
}

/// The type of another format than the tests' Sheet's.
struct Grid(FormatView);

impl FormatType for Grid {
    fn from_view(view: FormatView) -> Grid {
        Grid(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// Of the format, create checks the directory, not the Rust type. A
/// type of another Rust type, with the directory a registry's format
/// declares, passes, and the input is written there. Go:
/// TestCreateChecksTheDirectoryAlone, whose types are Go's.
#[test]
fn test_create_checks_the_directory_alone() {
    let t = Temps::default();
    let module = new_bare_module(&t);
    write_registry_of(
        &module,
        "corp",
        &Registry {
            root_package: true,
            formats: vec![registry::Format {
                dir: "sheet".to_owned(),
                r#type: registry::TypeName {
                    spelling: "m.Sheet".to_owned(),
                    path: "example.com/m.Sheet".to_owned(),
                },
                ..registry::Format::default()
            }],
            ..Registry::default()
        },
        true,
    );
    let ss = cells_sections();
    let grid: Format<Grid> = Format {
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

/// testdata/sheet/ there as a file fails create's mkdir_all, naming it,
/// and nothing is written. Go: TestCreateMkdirFails.
#[test]
fn test_create_mkdir_fails() {
    let t = Temps::default();
    let corp = new_format_value(&t);
    write_file(&join(&corp.dir(), "testdata/sheet"), b"");
    let before = dirs(&corp.dir());
    let dir = corp.dir();
    fails(
        create(&corp, &project(), &sheet_format(), "twice", &cells_sections()),
        &[&format!(
            "creating {dir}/testdata/sheet: mkdir {dir}/testdata/sheet: not a directory.\nFix what stopped it, and create the input again."
        )],
    );
    assert_eq!(
        dirs(&corp.dir()),
        before,
        "with testdata/sheet a file, what a failed create left"
    );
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
    let corp = new_format_value(&t);
    let before = dirs(&corp.dir());
    fails(
        create(&corp, &project(), &sheet_format(), "twice", &cells_sections()),
        &[&format!(
            "{UPDATE_VAR} is set, so this may be an update, and no update creates an input.\nCreate the input from the project's command, or from a test run without {UPDATE_VAR}."
        )],
    );
    assert_eq!(dirs(&corp.dir()), before, "what a refused create left");
}

/// create writes the input to a temp file beside it, whose name no run
/// reads as an archive, and gives the file the input's name only once every
/// byte is written and synced: a reader at that moment finds no input,
/// never part of one. No temp file is left after. Go:
/// TestCreateNoPartialFile.
#[test]
fn test_create_no_partial_file() {
    let t = Temps::default();
    let corp = new_format_value(&t);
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
    let r = create(&corp, &project(), &sheet_format(), "twice", &ss);
    hooks::AFTER_TEMP.set(None);
    r.unwrap_or_else(|err| panic!("{err}"));
    let problems = problems.borrow();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    let temp = temp.borrow();
    assert!(!temp.is_empty(), "create wrote no temp file");
    same(&path, &format(&ss));
    absent(&temp);
}

/// The paths under a corpus root of [`new_format_value`]'s, with its lock file,
/// and testdata/sheet/: the lock file and the directory. The corpus root's
/// registries are at the top of its repository, outside it. Go: withLock.
fn with_lock() -> Vec<String> {
    vec![
        "testdata".to_owned(),
        format!("testdata/{LOCK_FILE}"),
        "testdata/sheet".to_owned(),
    ]
}

/// A create whose write fails once the temp file is written leaves neither
/// the input nor the temp file, and keeps testdata/sheet/, whether it made
/// the directory or found it. The corpus root's lock file stays, as
/// rewrite_inputs leaves it. The next create completes. Go:
/// TestCreateFailsPartWay.
#[test]
fn test_create_fails_part_way() {
    let t = Temps::default();
    let want = with_lock();
    for pre in ["", "testdata/sheet"] {
        let corp = new_format_value(&t);
        if !pre.is_empty() {
            std::fs::create_dir_all(join(&corp.dir(), pre)).expect("make the directories");
        }
        let temp = Rc::new(RefCell::new(String::new()));
        let tp = temp.clone();
        hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
            *tp.borrow_mut() = tmp.to_owned();
            Err(jenny::Error::new("the disk is full"))
        })));
        let r = create(&corp, &project(), &sheet_format(), "twice", &cells_sections());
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
        if let Err(err) = create(&corp, &project(), &sheet_format(), "twice", &cells_sections()) {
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
    let corp = new_format_value(&t);
    if std::fs::File::create(join(&corp.dir(), &"a".repeat(300))).is_ok() {
        eprintln!(
            "skipped: the filesystem holds a name of 300 bytes, so the temp file's open doesn't fail"
        );
        return;
    }
    let name = "a".repeat(240);
    fails(
        create(&corp, &project(), &sheet_format(), &name, &cells_sections()),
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
        with_lock(),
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
    let corp = new_format_value(&t);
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
            let _ = tx.send(create(&c, &project(), &sheet_format(), "second", &s));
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
    let r = create(&corp, &project(), &sheet_format(), "first", &ss);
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
    let corp = new_format_value(&t);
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
            let r = create(&c, &project(), &sheet_format(), "second", &s);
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
    let r = create(&corp, &project(), &sheet_format(), "first", &ss);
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
    let corp = new_format_value(&t);
    let ss = cells_sections();
    let temp = Rc::new(RefCell::new(String::new()));
    let tp = temp.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *tp.borrow_mut() = tmp.to_owned();
        panic!("the process dies");
    })));
    let _ = catch_unwind(AssertUnwindSafe(|| {
        create(&corp, &project(), &sheet_format(), "twice", &ss)
    }));
    hooks::AFTER_TEMP.set(None);
    let path = join(&corp.dir(), "testdata/sheet/twice.txtar");
    absent(&path);
    let temp = temp.borrow();
    if let Err(err) = std::fs::metadata(&*temp) {
        panic!("the cut-short create left no temp file: {err}");
    }
    if let Err(err) = create(&corp, &project(), &sheet_format(), "twice", &ss) {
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
        &new_format_value(&t),
        &project(),
        &sheet_format(),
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
