// Ported from github.com/sdboyer/hypercase/cmd/hypercase/strip_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// As in main_test.rs, the fixtures are Cargo workspaces where Go's are Go
// modules, and the messages name what stands for Go's toolchain, as
// hypercase::toolchain says. A nested module's go.mod is a manifest with a
// workspace table here, and a link to the fixture's go.mod is a link to its
// manifest. Go's tests that set a hook don't run in parallel; here a hook
// is the thread's, and a test's code runs on the test's thread, so those
// tests run in parallel too.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread::LocalKey;

use hypercase::archive::{self, Archive, InputId, LOCK_FILE, TestId};
use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{self, Converter, Path, Registry, TypeName, Update};
use hypercase::internal::root::{self, REGISTRIES};
use hypercase::internal::view::Problem;
use hypercase::internal::{diff, hooks, osfs, walk};
use hypercase::records;
use hypercase::toolchain::{LANG, MANIFEST, TEST_COMMAND, TEST_FILES};
use jenny::Error;
use jenny::fs::{self, FileMode, Step};
use regex::Regex;

use crate::fixture_test::strings;
use crate::main_test::{
    Output, WORKSPACE_MANIFEST, cases, dir_at, marshal, reg_in, reg_path, run_in, stale_why, suite,
    temp_dir, type_name, with_tests,
};
use crate::usage_test::usage_of;
use crate::view_test::model;

// The strip fixture: a workspace at the top of a repository, whose corpus
// root is its root, with three packages over it, ., format and a/b/c, and
// a second corpus root, step09, with a package of its own. Every
// package's registry is in the top's testdata/hypercase/go/. Its archives
// are the sheets': twice, a sheet with a hand-written variant, cycle, and
// the variants of the perturbations looped and renamed; and prices, a CSV
// that the file converter import makes a sheet of, with a hand-written
// variant, doubled, and the variant of the perturbation padded. The
// registries record only what strip reads, and two packages have findings
// files.

const TWICE_FULL: &str = r#"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- out/resolve/go/outcome --
passed
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/evaluate/go/outcome --
stopped resolve
-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
-- variant/cycle/out/resolve/go/outcome --
failed
-- perturbation/looped/go/in/sheet/A1 --
=A1
-- perturbation/looped/go/out/evaluate/go/outcome --
stopped resolve
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
-- perturbation/looped/go/out/resolve/go/outcome --
failed
-- perturbation/renamed/go/in/sheet/A2 --
=B2*2
-- perturbation/renamed/go/in/sheet/B2 --
3
-- perturbation/renamed/go/delete --
sheet/A1
sheet/B1
-- perturbation/renamed/go/out/evaluate/go/outcome --
passed
-- perturbation/renamed/go/out/evaluate/go/values.txt --
A2 6
B2 3
-- perturbation/renamed/go/out/resolve/go/outcome --
passed
"#;

/// Twice's hand-written sections, written out by hand.
const TWICE_HAND: &str = r#"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/in/sheet/B1 --
=A1
"#;

const PRICES_FULL: &str = r#"A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- via/import/go/sheet/A1 --
3
-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 3
-- out/import/go/outcome --
passed
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
-- variant/doubled/via/import/go/sheet/A1 --
6
-- variant/doubled/out/evaluate/go/outcome --
passed
-- variant/doubled/out/evaluate/go/values.txt --
A1 6
-- variant/doubled/out/import/go/outcome --
passed
-- perturbation/padded/go/in/csv/prices.csv --
 A1 , 3
-- perturbation/padded/go/via/import/go/sheet/A1 --
3
-- perturbation/padded/go/out/evaluate/go/outcome --
passed
-- perturbation/padded/go/out/evaluate/go/values.txt --
A1 3
-- perturbation/padded/go/out/import/go/outcome --
passed
"#;

const PRICES_HAND: &str = r#"A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
"#;

const SHEETS_VAR: &str = "SHEETS_UPDATE_GOLDEN";

/// The variable that rewrites the command's own goldens, as it does the
/// other tests' of the workspace. Go: goldenVar. No test here rewrites a
/// golden, and the toy's cargo runs leave it out of their environment, as
/// Go's go runs do.
const GOLDEN_VAR: &str = "HYPERCASE_UPDATE_GOLDEN";

/// The update the strip fixture's registries record, of the workspace at
/// the repository's top. Go: sheetsUpdate.
pub(crate) fn sheets_update() -> Update {
    Update {
        dir: root::top_dir(),
        command: format!("{SHEETS_VAR}=1 {}", TEST_COMMAND.rust),
    }
}

/// The registry of the package in `pkg` over the corpus root `c`, slash
/// paths from the repository's top, that records the update `u`, and the
/// root-package check where `pkg` is `c`. Go: stripRegistry.
fn strip_registry(pkg: &str, c: &str, u: &Update) -> String {
    reg_in(
        c,
        &Registry {
            update: u.clone(),
            root_package: pkg == c,
            ..Registry::default()
        },
    )
}

/// A map of slash paths to file contents, from pairs.
fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(p, data)| ((*p).to_owned(), (*data).to_owned()))
        .collect()
}

/// The strip fixture's files, by slash path: the packages ., format and
/// a/b/c over the corpus root at the top of the repository, and step09 over
/// its own. Each package with a registry has tests, by [`with_tests`], as
/// the update writes a registry only for one. Go: stripModule.
fn strip_module() -> BTreeMap<String, String> {
    let (root, format, abc) = (reg_path("."), reg_path("format"), reg_path("a/b/c"));
    let step09 = reg_path("step09");
    let mut files = files(&[
        (MANIFEST.rust, WORKSPACE_MANIFEST),
        (&root, &strip_registry(".", ".", &sheets_update())),
        ("testdata/checks/located.txt", "sheet/twice evaluate\n"),
        ("testdata/sheet/twice.txtar", TWICE_FULL),
        ("testdata/csv/prices.txtar", PRICES_FULL),
        (&format, &strip_registry("format", ".", &sheets_update())),
        (
            "format/testdata/checks/formulas.txt",
            "sheet/twice A1 =B1*2\n",
        ),
        (
            "format/testdata/checks/notes.md",
            "Not a check's findings.\n",
        ),
        (&abc, &strip_registry("a/b/c", ".", &sheets_update())),
        (
            &step09,
            &strip_registry("step09", "step09", &sheets_update()),
        ),
        ("step09/testdata/sheet/twice.txtar", TWICE_FULL),
    ]);
    for dir in [".", "format", "a/b/c", "step09"] {
        with_tests(&mut files, dir);
    }
    files
}

/// What a strip with no flags changes in the strip fixture: the
/// workspace-root archives left with their hand-written sections, and the
/// corpus root's registries and their packages' findings files removed.
/// Go: the changes that strippedModule and the tests lay over the fixture.
const STRIPPED: &[(&str, &str)] = &[
    ("testdata/sheet/twice.txtar", TWICE_HAND),
    ("testdata/csv/prices.txtar", PRICES_HAND),
    (ROOT_REG, ""),
    ("testdata/checks/located.txt", ""),
    (FORMAT_REG, ""),
    ("format/testdata/checks/formulas.txt", ""),
    (ABC_REG, ""),
];

/// The paths of the strip fixture's registries of the corpus root ., by
/// [`reg_path`], of the packages ., format and a/b/c.
const ROOT_REG: &str = "testdata/hypercase/go/..json";
const FORMAT_REG: &str = "testdata/hypercase/go/format.json";
const ABC_REG: &str = "testdata/hypercase/go/a~b~c.json";

/// The path of the strip fixture's registry of the corpus root step09, by
/// [`reg_path`], of the package step09.
const STEP09_REG: &str = "testdata/hypercase/go/step09.json";

/// A new, empty directory of a test's own, which it removes when dropped.
/// Go: t.TempDir.
struct TempDir {
    path: String,
}

impl TempDir {
    /// Makes the directory, under the temp dir.
    fn new() -> TempDir {
        TempDir { path: temp_dir() }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        if let Err(err) = osfs::remove_all(&self.path)
            && !std::thread::panicking()
        {
            panic!("TempDir RemoveAll cleanup: {err}");
        }
    }
}

/// Gives a file the mode it holds again when dropped, so that the temp
/// dir's removal finds it as it was, whether or not the test got to give it
/// back. Declared after the temp dir, it is dropped first. Go: the test's
/// t.Cleanup that chmods it.
struct Chmod(String, u32);

impl Drop for Chmod {
    fn drop(&mut self) {
        let _ = osfs::chmod(&self.0, FileMode(self.1));
    }
}

/// Sets a hook until the guard it returns is dropped, so that a test that
/// fails leaves none set. Go: the test's assignment to the hook, and its
/// nil assignment after the run.
fn set_hook<T: 'static>(key: &'static LocalKey<RefCell<Option<T>>>, hook: T) -> Unset<T> {
    key.with(|h| *h.borrow_mut() = Some(hook));
    Unset(key)
}

/// Unsets the hook it holds when dropped.
struct Unset<T: 'static>(&'static LocalKey<RefCell<Option<T>>>);

impl<T: 'static> Drop for Unset<T> {
    fn drop(&mut self) {
        self.0.with(|h| *h.borrow_mut() = None);
    }
}

/// Writes files, by slash path, under a new temp dir, the top of a git
/// repository, as its .git directory makes it, and returns it. Go:
/// writeTree.
fn write_tree(files: &BTreeMap<String, String>) -> TempDir {
    let dir = TempDir::new();
    osfs::mkdir(&fs::join(&[dir.path.as_str(), ".git"]), FileMode(0o755))
        .unwrap_or_else(|err| panic!("{err}"));
    for (p, data) in files {
        let full = fs::join(&[dir.path.as_str(), p]);
        osfs::mkdir_all(&fs::dir(&full), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        osfs::write_file(&full, data.as_bytes(), FileMode(0o644))
            .unwrap_or_else(|err| panic!("{err}"));
    }
    dir
}

/// Reads every file under `dir`, by slash path, but the corpus roots' lock
/// files, which strip creates as an update does. Go: tree.
fn tree(dir: &str) -> BTreeMap<String, String> {
    let mut files = BTreeMap::new();
    osfs::walk_dir(dir, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        if d.is_dir() || d.name() == LOCK_FILE {
            return Ok(Step::Continue);
        }
        let data = osfs::read_file(p)?;
        let rel = osfs::rel(dir, p)?;
        let data = String::from_utf8(data).unwrap_or_else(|err| panic!("{p}: {err}"));
        files.insert(rel, data);
        Ok(Step::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    files
}

/// The file at `p` of `files`, or "" where it holds none, as Go's map
/// index gives.
fn at<'a>(files: &'a BTreeMap<String, String>, p: &str) -> &'a str {
    files.get(p).map_or("", String::as_str)
}

/// Fails the test unless `dir` holds exactly the files `want` holds, naming
/// each that differs. Go: sameTree.
#[track_caller]
fn same_tree(dir: &str, want: &BTreeMap<String, String>) {
    let got = tree(dir);
    let mut errs = Vec::new();
    for (p, w) in want {
        match got.get(p) {
            None => errs.push(format!("{p} is gone")),
            Some(g) if g != w => errs.push(format!(
                "{p} differs (-want +got):\n{}",
                diff::lines(w.as_bytes(), g.as_bytes())
            )),
            Some(_) => {}
        }
    }
    for p in got.keys() {
        if !want.contains_key(p) {
            errs.push(format!("{p} is there, and shouldn't be"));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// Files with the changes laid over them: a "" value removes a file. Go:
/// with.
fn with(files: &BTreeMap<String, String>, changes: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut out = files.clone();
    for (p, data) in changes {
        if data.is_empty() {
            out.remove(*p);
        } else {
            out.insert((*p).to_owned(), (*data).to_owned());
        }
    }
    out
}

/// Runs hypercase strip in `dir`, a slash path under the tree. Go: stripIn.
fn strip_in(top: &str, dir: &str, args: &[&str]) -> Output {
    let mut all = vec!["strip"];
    all.extend_from_slice(args);
    run_in(top, dir, None, &all)
}

/// Runs strip and fails the test unless it exits 0 with nothing on stderr,
/// and its stdout is `want`. Go: stripOK.
#[track_caller]
fn strip_ok(top: &str, dir: &str, want: &str, args: &[&str]) {
    let r = strip_in(top, dir, args);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "hypercase strip {} exited {}:\n{}",
        args.join(" "),
        r.code,
        r.stderr
    );
    assert!(
        r.stdout == want,
        "hypercase strip {} printed (-want +got):\n{}",
        args.join(" "),
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
}

/// Runs strip, and fails the test unless it exits with `code`, with each of
/// `want` on stderr and nothing on stdout. Go: stripFails.
#[track_caller]
fn strip_fails(top: &str, dir: &str, code: i32, args: &[&str], want: &[&str]) {
    let r = strip_in(top, dir, args);
    assert!(
        r.code == code,
        "hypercase strip {} exited {}, want {code}:\n{}",
        args.join(" "),
        r.code,
        r.stderr
    );
    assert!(
        r.stdout.is_empty(),
        "hypercase strip {} wrote to stdout:\n{}",
        args.join(" "),
        r.stdout
    );
    for w in want {
        assert!(
            r.stderr.contains(w),
            "hypercase strip {}: stderr doesn't hold {w:?}:\n{}",
            args.join(" "),
            r.stderr
        );
    }
}

/// The archive less each section whose name matches `re`. Go: filtered.
pub(crate) fn filtered(data: &str, re: &str) -> String {
    let a = archive::parse(data.as_bytes());
    let m = Regex::new(re).expect("a regexp");
    let next = Archive {
        comment: a.comment,
        sections: a
            .sections
            .into_iter()
            .filter(|s| !m.is_match(&s.name))
            .collect(),
    };
    String::from_utf8(next.format()).expect("an archive of UTF-8")
}

/// Go: sectionCount.
fn section_count(data: &str) -> usize {
    archive::parse(data.as_bytes()).sections.len()
}

/// The lines of a strip that removes every update-written section of the
/// fixture's two workspace-root archives. Go: the fmt.Sprintf the tests
/// give.
fn both_removed() -> String {
    format!(
        "testdata/csv/prices.txtar: removed {} sections\ntestdata/sheet/twice.txtar: removed {} sections\n",
        section_count(PRICES_FULL) - section_count(PRICES_HAND),
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    )
}

const NEXT_LINE: &str = "Next, run SHEETS_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and again until nothing changes.\n";

/// Go: TestStripAll. With no flags, strip removes every update-written
/// section of every archive under the corpus root, base, variants and
/// perturbations' variants, via/ included, and leaves every hand-written
/// section's bytes, in their order. It removes the registries that record
/// the corpus root and the findings files in their packages'
/// testdata/checks/, and nothing of the corpus root step09.
#[test]
fn test_strip_all() {
    for hand in [TWICE_HAND, PRICES_HAND] {
        let a = archive::parse(hand.as_bytes());
        assert!(
            a.check().is_ok() && a.hand_written_sections().len() == a.sections.len(),
            "a hand-written form isn't one:\n{hand}"
        );
    }
    let files = strip_module();
    let top = write_tree(&files);
    strip_ok(&top.path, "", &(both_removed() + NEXT_LINE), &[]);
    same_tree(&top.path, &with(&files, STRIPPED));

    // Again, with nothing left to strip and no registry to name the
    // corpus root or the update: strip finds no corpus root, and with
    // --root, it strips nothing.
    strip_fails(&top.path, "", 1, &[], &[NO_ROOT]);
    strip_ok(&top.path, "", &no_registry_line("."), &["--root", "."]);
}

/// Strip's last line when no registry names the corpus root at `rel`,
/// from where strip runs. Go: noRegistryLine.
fn no_registry_line(rel: &str) -> String {
    format!(
        "Next, run the update of each package whose tests run over the corpus root {rel}, and again until nothing changes: no registry names the corpus root {rel}, so strip can't name the updates.\n"
    )
}

/// What strip says where no registry names a directory from the one it
/// runs in upward as its corpus root. Go: noRootFound.
const NO_ROOT: &str = "hypercase strip: no registry in testdata/hypercase/, at the top of the repository, names a directory from the current one upward as its corpus root.\nRun strip inside a corpus root, or name one with --root, relative to the current directory or by an absolute path.\n";

/// Go: TestStripNoRegistry. With no registry that names a directory from
/// the one strip runs in upward as its corpus root, strip finds no corpus
/// root, so it fails, naming --root, and nothing is written. With --root,
/// it removes the same sections from the archives, and its last line says
/// to run the project's update.
#[test]
fn test_strip_no_registry() {
    let files = with(
        &strip_module(),
        &[(ROOT_REG, ""), (FORMAT_REG, ""), (ABC_REG, "")],
    );
    let top = write_tree(&files);
    strip_fails(&top.path, "", 1, &[], &[NO_ROOT]);
    same_tree(&top.path, &files);
    strip_ok(
        &top.path,
        "",
        &(both_removed() + &no_registry_line(".")),
        &["--root", "."],
    );
    same_tree(
        &top.path,
        &with(
            &files,
            &[
                ("testdata/sheet/twice.txtar", TWICE_HAND),
                ("testdata/csv/prices.txtar", PRICES_HAND),
            ],
        ),
    );
}

/// A workspace whose root is a Go module's root too, as hypercase's own
/// is, with a Go registry of the root package, as Go's update writes it:
/// with its corpus root, the root; Go's test file patterns, which m_test.go
/// matches; and the root-package check, which the root package registers.
/// And an archive of its corpus.
pub(crate) fn go_module() -> BTreeMap<String, String> {
    let reg = Registry {
        corpus_root: dir_at("."),
        test_files: strings(TEST_FILES.go),
        update: sheets_update(),
        root_package: true,
        ..Registry::default()
    };
    files(&[
        (MANIFEST.rust, WORKSPACE_MANIFEST),
        ("go.mod", "module example.com/m\n"),
        ("m_test.go", "package m\n"),
        (ROOT_REG, &marshal(&reg)),
        ("testdata/sheet/twice.txtar", TWICE_FULL),
    ])
}

/// Go has no counterpart. Strip in a workspace that is a Go module too, by
/// [`go_module`], takes Go's registry as any other: Go's test file matches
/// its patterns, so it is no stale registry. Strip strips the corpus, and
/// removes the registry.
#[test]
fn test_strip_go_module() {
    let files = go_module();
    let top = write_tree(&files);
    let out = format!(
        "testdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    strip_ok(&top.path, "", &out, &[]);
    same_tree(
        &top.path,
        &with(
            &files,
            &[("testdata/sheet/twice.txtar", TWICE_HAND), (ROOT_REG, "")],
        ),
    );
}

/// The test of the name that the Go hypercase runs, as strip's --test takes
/// it. Go: goTest.
pub(crate) fn go_test(name: &str) -> String {
    TestId::new(name, LANG.go).to_string()
}

/// The perturbation's variant of the name that the Go hypercase makes, as
/// strip's --perturbation takes it. Go: goPerturbation.
fn go_perturbation(name: &str) -> String {
    InputId::perturbation(name, LANG.go).name_and_lang()
}

/// Go: TestStripTest. --test limits strip to the test's sections, at every
/// level, a file converter's via/ among them, and leaves the registries and
/// findings files.
#[test]
fn test_strip_test() {
    let evaluate = r"^(variant/[^/]+/|perturbation/[^/]+/[^/]+/)?out/evaluate/go/";
    let table = [
        (
            "evaluate",
            filtered(TWICE_FULL, evaluate),
            filtered(PRICES_FULL, evaluate),
            6,
            6,
        ),
        (
            "import",
            TWICE_FULL.to_owned(),
            filtered(
                PRICES_FULL,
                r"^(variant/[^/]+/|perturbation/[^/]+/[^/]+/)?(via|out)/import/go/",
            ),
            0,
            6,
        ),
    ];
    cases(
        table
            .into_iter()
            .map(|(test, twice, prices, twice_n, price_n)| {
                let f: Box<dyn FnOnce()> = Box::new(move || {
                    let files = strip_module();
                    let top = write_tree(&files);
                    let mut want = String::new();
                    if price_n > 0 {
                        want += &format!("testdata/csv/prices.txtar: removed {price_n} sections\n");
                    }
                    if twice_n > 0 {
                        want +=
                            &format!("testdata/sheet/twice.txtar: removed {twice_n} sections\n");
                    }
                    strip_ok(
                        &top.path,
                        "",
                        &(want + NEXT_LINE),
                        &["--test", &go_test(test)],
                    );
                    same_tree(
                        &top.path,
                        &with(
                            &files,
                            &[
                                ("testdata/sheet/twice.txtar", &twice),
                                ("testdata/csv/prices.txtar", &prices),
                            ],
                        ),
                    );
                });
                (test.to_owned(), f)
            }),
    );
}

/// Go: TestStripPerturbation. --perturbation limits strip to the sections
/// under the perturbation's variant, its inputs among them, and leaves the
/// registries and findings files. With --test, only the test's sections
/// under the variant go.
#[test]
fn test_strip_perturbation() {
    let files = strip_module();
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &format!("testdata/sheet/twice.txtar: removed 4 sections\n{NEXT_LINE}"),
        &["--perturbation", &go_perturbation("looped")],
    );
    same_tree(
        &top.path,
        &with(
            &files,
            &[(
                "testdata/sheet/twice.txtar",
                &filtered(TWICE_FULL, "^perturbation/looped/go/"),
            )],
        ),
    );

    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &format!("testdata/sheet/twice.txtar: removed 2 sections\n{NEXT_LINE}"),
        &[
            "--perturbation",
            &go_perturbation("looped"),
            "--test",
            &go_test("resolve"),
        ],
    );
    same_tree(
        &top.path,
        &with(
            &files,
            &[(
                "testdata/sheet/twice.txtar",
                &filtered(TWICE_FULL, "^perturbation/looped/go/out/resolve/go/"),
            )],
        ),
    );

    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &format!("testdata/csv/prices.txtar: removed 2 sections\n{NEXT_LINE}"),
        &[
            "--test",
            &go_test("import"),
            "--perturbation",
            &go_perturbation("padded"),
        ],
    );
    same_tree(
        &top.path,
        &with(
            &files,
            &[(
                "testdata/csv/prices.txtar",
                &filtered(PRICES_FULL, "^perturbation/padded/go/(via|out)/import/go/"),
            )],
        ),
    );
}

/// Go: TestStripNoMatch. A --test or --perturbation that matches no section
/// under the corpus root fails, naming it, and nothing is written.
#[test]
fn test_strip_no_match() {
    let files = strip_module();
    let top = write_tree(&files);
    let table: [(&[&str], &str); 4] = [
        (
            &["--test", &go_test("nutrition")],
            "hypercase strip: --test nutrition/go matches no section under the corpus root .: no archive holds out/nutrition/go/… or via/nutrition/go/…, at any level.\nName a test or perturbation whose sections an archive holds.\n",
        ),
        (
            &["--perturbation", &go_perturbation("nope")],
            "hypercase strip: --perturbation nope/go matches no section under the corpus root .: no archive holds perturbation/nope/go/….",
        ),
        (
            &[
                "--test",
                &go_test("import"),
                "--perturbation",
                &go_perturbation("looped"),
            ],
            "hypercase strip: --test import/go --perturbation looped/go matches no section under the corpus root .: no archive holds perturbation/looped/go/out/import/go/… or perturbation/looped/go/via/import/go/….",
        ),
        (
            &["--test", &go_test("padded")],
            "hypercase strip: --test padded/go matches no section",
        ),
    ];
    for (args, want) in table {
        strip_fails(&top.path, "", 1, args, &[want]);
    }
    let lock = fs::join(&[top.path.as_str(), "testdata", LOCK_FILE]);
    match osfs::stat(&lock) {
        Err(err) if err.is_not_exist() => {}
        Err(err) => panic!("a strip that matched nothing took the lock: {err}"),
        Ok(_) => panic!("a strip that matched nothing took the lock: <nil>"),
    }
    same_tree(&top.path, &files);
}

/// Go: TestStripNoMatchLeft. When only archives that strip leaves as they
/// are contain the sections --test names, the failure lists those archives,
/// each with why, and no other, and nothing is written. An archive that
/// can't be read is listed with them, since it may contain them.
#[test]
fn test_strip_no_match_left() {
    const TWIN: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/nutrition/go/outcome --\npassed\n-- out/nutrition/go/outcome --\npassed\n";
    const STRAY: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/nutrition/go/outcome --\npassed\n";
    let x = STRAY.replace("nutrition", "evaluate");
    let files = with(
        &strip_module(),
        &[
            ("testdata/sheet/twin.txtar", TWIN),
            ("testdata/sheet/old/y.txtar", STRAY),
            ("testdata/x.txtar", &x),
        ],
    );
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &["--test", &go_test("nutrition")]);
    let want = r#"hypercase strip: --test nutrition/go matches no section that strip removes under the corpus root .. Only archives that it leaves as they are hold out/nutrition/go/… or via/nutrition/go/…, at any level, or can't be read:
testdata/sheet/old/y.txtar: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input. Move it into a corpus's directory, or delete it.
testdata/sheet/twin.txtar: the archive has problems of form, so no update writes it: out/nutrition/go/outcome: the section appears twice. Fix the archive by hand.
Fix them, then run hypercase strip --test nutrition/go again.
"#;
    assert!(
        r.code == 1 && r.stdout.is_empty() && r.stderr == want,
        "strip --test nutrition/go exited {}, printing {:?}, with stderr (-want +got):\n{}",
        r.code,
        r.stdout,
        diff::lines(want.as_bytes(), r.stderr.as_bytes())
    );
    same_tree(&top.path, &files);

    // An archive that can't be read, one with no permissions, may hold
    // them, and is listed with why.
    let files = with(&strip_module(), &[("testdata/sheet/locked.txtar", STRAY)]);
    let top = write_tree(&files);
    let locked = fs::join(&[top.path.as_str(), "testdata", "sheet", "locked.txtar"]);
    osfs::chmod(&locked, FileMode(0)).unwrap_or_else(|err| panic!("{err}"));
    let _restore = Chmod(locked.clone(), 0o644);
    if osfs::read_file(&locked).is_ok() {
        eprintln!(
            "skipped: a file with no permissions reads here, as it does for root, so no read fails on it"
        );
        return;
    }
    let r = strip_in(&top.path, "", &["--test", &go_test("nutrition")]);
    let want = format!(
        "hypercase strip: --test nutrition/go matches no section that strip removes under the corpus root .. Only archives that it leaves as they are hold out/nutrition/go/… or via/nutrition/go/…, at any level, or can't be read:\ntestdata/sheet/locked.txtar: reading it failed: open {locked}: permission denied.\nFix them, then run hypercase strip --test nutrition/go again.\n"
    );
    assert!(
        r.code == 1 && r.stdout.is_empty() && r.stderr == want,
        "strip --test nutrition/go exited {}, printing {:?}, with stderr (-want +got):\n{}",
        r.code,
        r.stdout,
        diff::lines(want.as_bytes(), r.stderr.as_bytes())
    );
    osfs::chmod(&locked, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
    same_tree(&top.path, &files);
}

/// Go: TestStripWalk. The walk for archives passes over a directory under
/// testdata/ that a registry names as another corpus root, and over one
/// with a testdata/hypercase/ of its own, the top of another repository's
/// copy, and strip leaves their files as they are, and doesn't list them.
/// A directory with a manifest with a workspace table, a nested workspace,
/// is neither, so the walk reads it: strip lists its archive, which lies
/// below a corpus's directory, as one it left as it was.
#[test]
fn test_strip_walk() {
    const STRAY: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n";
    let nested = format!("testdata/nested/{}", MANIFEST.rust);
    let inner = format!("testdata/inner/{ROOT_REG}");
    let mut files = with(
        &strip_module(),
        &[
            (&nested, WORKSPACE_MANIFEST),
            ("testdata/nested/sheet/b.txtar", STRAY),
            (&inner, &strip_registry(".", ".", &sheets_update())),
            ("testdata/inner/testdata/sheet/c.txtar", STRAY),
            ("testdata/inner/testdata/sheet/d/e.txtar", STRAY),
            ("testdata/inner/sheet/f.txtar", STRAY),
            (
                &reg_path("named"),
                &strip_registry("named", "testdata/named", &sheets_update()),
            ),
            ("testdata/named/testdata/sheet/g.txtar", STRAY),
            ("testdata/named/sheet/h.txtar", STRAY),
        ],
    );
    with_tests(&mut files, "named");
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    let want = format!(
        "testdata/csv/prices.txtar: removed {} sections\n{}testdata/nested/sheet/b.txtar: left as it was: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/nested/, so it is no input. Move it into a corpus's directory, or delete it, then run hypercase strip again.\ntestdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        section_count(PRICES_FULL) - section_count(PRICES_HAND),
        kept_regs(KEPT),
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    assert!(
        r.code == 1 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    same_tree(
        &top.path,
        &with(
            &files,
            &[
                ("testdata/sheet/twice.txtar", TWICE_HAND),
                ("testdata/csv/prices.txtar", PRICES_HAND),
                ("testdata/checks/located.txt", ""),
                ("format/testdata/checks/formulas.txt", ""),
            ],
        ),
    );
}

/// Go: TestStripUpdates. Strip's last line names the update that each
/// registry of the corpus root records, each once, in the registries'
/// order: the root package's, which a/b/c's records too; format's, as a
/// package of a workspace of its own in format records it; and that of
/// r's Rust registry, of a workspace of its own in r. Strip removes every
/// one of the registries, so each update writes its own again.
#[test]
fn test_strip_updates() {
    let format = strip_registry(
        "format",
        ".",
        &Update {
            dir: dir_at("format"),
            command: format!("FORMAT_UPDATE_GOLDEN=1 {}", TEST_COMMAND.rust),
        },
    );
    let rust_reg = registry::path_of(
        LANG.rust,
        &root::parse_package("r").unwrap_or_else(|err| panic!("{err}")),
    );
    let rust = marshal(&Registry {
        update: Update {
            dir: dir_at("r"),
            command: format!("{SHEETS_VAR}=1 {}", TEST_COMMAND.rust),
        },
        root_package: true,
        corpus_root: dir_at("."),
        test_files: vec!["tests/[^.]*.rs".to_owned()],
        ..Registry::default()
    });
    let files = with(
        &strip_module(),
        &[
            (FORMAT_REG, &format),
            ("r/tests/corpus.rs", "// A rust harness.\n"),
            (&rust_reg, &rust),
        ],
    );
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(both_removed()
            + "Next, run SHEETS_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, FORMAT_UPDATE_GOLDEN=1 cargo test --workspace in format and SHEETS_UPDATE_GOLDEN=1 cargo test --workspace in r, and again until nothing changes.\n"),
        &[],
    );
    let mut stripped: Vec<(&str, &str)> = STRIPPED.to_vec();
    stripped.push((&rust_reg, ""));
    same_tree(&top.path, &with(&files, &stripped));
}

/// Go: TestStripUsage. A repeated flag, an unknown flag, an argument and an
/// empty or ill-formed name each fail with the usage, and nothing is
/// written.
#[test]
fn test_strip_usage() {
    let files = strip_module();
    let top = write_tree(&files);
    const USAGE: &str = "\nusage: hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]\n";
    let cobra_usage = format!("\n{}", usage_of(&["strip"]));
    let (evaluate, resolve) = (go_test("evaluate"), go_test("resolve"));
    let table: [(&[&str], String); 18] = [
        (
            &["--test", &evaluate, "--test", &resolve],
            format!("hypercase strip: --test is given twice, and each flag may be given once{cobra_usage}"),
        ),
        (
            &["--perturbation", "looped", "--perturbation", "looped"],
            format!("hypercase strip: --perturbation is given twice, and each flag may be given once{cobra_usage}"),
        ),
        (
            &["--root", ".", "--root", "."],
            format!("hypercase strip: --root is given twice, and each flag may be given once{cobra_usage}"),
        ),
        (
            &["--gaps", "--gaps"],
            format!("hypercase strip: --gaps is given twice, and each flag may be given once{cobra_usage}"),
        ),
        (
            &["--gaps=false", "--gaps"],
            format!("hypercase strip: --gaps is given twice, and each flag may be given once{cobra_usage}"),
        ),
        (
            &["--gaps=maybe"],
            format!(r#"hypercase strip: invalid argument "maybe" for "--gaps" flag: strconv.ParseBool: parsing "maybe": invalid syntax{cobra_usage}"#),
        ),
        (
            &["--nope"],
            format!("hypercase strip: unknown flag: --nope{cobra_usage}"),
        ),
        (
            &["--test"],
            format!("hypercase strip: flag needs an argument: --test{cobra_usage}"),
        ),
        (
            &["testdata/sheet/twice.txtar"],
            format!("hypercase strip takes no arguments, and was given 1: testdata/sheet/twice.txtar.{USAGE}"),
        ),
        (
            &["--test", &evaluate, "x", "y"],
            format!("hypercase strip takes no arguments, and was given 2: x y.{USAGE}"),
        ),
        (
            &["x", "--test", &evaluate],
            format!("hypercase strip takes no arguments, and was given 3: x --test evaluate/go.{USAGE}"),
        ),
        (
            &["--test", ""],
            format!("hypercase strip: --test names a test, and was given an empty name.{USAGE}"),
        ),
        (
            &["--root="],
            format!("hypercase strip: --root names the corpus root, and was given an empty name.{USAGE}"),
        ),
        (
            &["--test", "out/evaluate/go"],
            r#"hypercase strip: --test "out/evaluate/go" names no test: the language after its name is lowercase ASCII letters and digits"#.to_owned(),
        ),
        (
            &["--test", "Evaluate/go"],
            r#"hypercase strip: --test "Evaluate/go" names no test: a test's name is lowercase ASCII letters and digits"#.to_owned(),
        ),
        // The example each message gives is of the language of the
        // hypercase that refuses the name, as Go's is of Go.
        (
            &["--test", "evaluate"],
            format!(r#"hypercase strip: --test "evaluate" names no test: a test is written <name>/<lang>, its name and the language of the hypercase that runs it, as evaluate/{} or evaluate/{}."#, LANG.go, LANG.rust),
        ),
        (
            &["--perturbation", "Looped/go"],
            format!(r#"hypercase strip: --perturbation "Looped/go" names no perturbation's variant: one is written <name>/<lang>, the perturbation's name and the language of the hypercase that made it, as looped/{}, each lowercase ASCII letters and digits"#, LANG.rust),
        ),
        (
            &["--perturbation", "looped"],
            r#"hypercase strip: --perturbation "looped" names no perturbation's variant: one is written <name>/<lang>"#.to_owned(),
        ),
    ];
    for (args, want) in &table {
        strip_fails(&top.path, "", 2, args, &[want]);
    }
    let r = strip_in(&top.path, "", &["-h"]);
    assert!(
        r.code == 0
            && r.stderr.is_empty()
            && r.stdout.contains(
                "hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]"
            )
            && r.stdout
                .contains("the corpus root, at dir relative to the current directory, or absolute"),
        "strip -h: exit {}, stdout {:?}, stderr {:?}",
        r.code,
        r.stdout,
        r.stderr
    );
    same_tree(&top.path, &files);
}

// The gaps fixture: the strip fixture with four cases a gap marks,
// evaluate's and perturbation/looped/resolve's in twice's gaps,
// variant/cycle/resolve's in its variant's, and import's in prices's.
const TWICE_GAPS: &str = "evaluate/go Evaluates A1 to 6, and B1 to 3. Waits on sheets#4.\nperturbation/looped/go resolve/go Names the cycle's cells. Waits on sheets#5.\n";
const CYCLE_GAPS: &str = "resolve/go Says which cell to break the cycle at. Waits on sheets#6.\n";
const PRICES_GAPS: &str = "import/go Keeps the price's currency. Waits on sheets#7.\n";

/// Go: gapsModule.
fn gaps_module() -> BTreeMap<String, String> {
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        &format!("-- gaps --\n{TWICE_GAPS}-- out/evaluate/go/outcome --"),
        1,
    );
    let twice = twice.replacen(
        "-- variant/cycle/in/sheet/B1 --",
        &format!("-- variant/cycle/gaps --\n{CYCLE_GAPS}-- variant/cycle/in/sheet/B1 --"),
        1,
    );
    let prices = PRICES_FULL.replacen(
        "-- via/import/go/sheet/A1 --",
        &format!("-- gaps --\n{PRICES_GAPS}-- via/import/go/sheet/A1 --"),
        1,
    );
    with(
        &strip_module(),
        &[
            ("testdata/sheet/twice.txtar", &twice),
            ("testdata/csv/prices.txtar", &prices),
        ],
    )
}

/// Go: TestStripGaps. Strip leaves the sections of a case a gap marks in
/// place, a file converter's via/ among them, and lists the case, with the
/// command that strips it, which names the corpus root, since a strip of
/// every section removes the registries that name it; --gaps strips them
/// too. Only the marked case's sections are left: a perturbation's inputs
/// and the cases no gap marks are stripped. Every gaps section keeps its
/// bytes.
#[test]
fn test_strip_gaps() {
    let files = gaps_module();
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(r#"testdata/csv/prices.txtar: removed 11 sections
testdata/csv/prices.txtar: left the case import/go, which the gap on line 1 of gaps marks; hypercase strip --root . --test import/go --gaps strips it, and import/go's other marked cases
testdata/sheet/twice.txtar: removed 10 sections
testdata/sheet/twice.txtar: left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --root . --test evaluate/go --gaps strips it, and evaluate/go's other marked cases
testdata/sheet/twice.txtar: left the case variant/cycle/resolve/go, which the gap on line 1 of variant/cycle/gaps marks; hypercase strip --root . --test resolve/go --gaps strips it, and resolve/go's other marked cases
testdata/sheet/twice.txtar: left the case perturbation/looped/go/resolve/go, which the gap on line 2 of gaps marks; hypercase strip --root . --test resolve/go --perturbation looped/go --gaps strips it, and resolve/go's other marked cases under perturbation/looped/go/
"#
        .to_owned()
            + NEXT_LINE),
        &[],
    );
    let got = tree(&top.path);
    let twice = format!(
        r#"A1 is twice B1.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- gaps --
{TWICE_GAPS}-- out/evaluate/go/outcome --
passed
-- out/evaluate/go/values.txt --
A1 6
B1 3
-- variant/cycle/about --
B1 refers back to A1, so the sheet has a cycle.
-- variant/cycle/flaws --
circular
-- variant/cycle/gaps --
{CYCLE_GAPS}-- variant/cycle/in/sheet/B1 --
=A1
-- variant/cycle/out/resolve/go/error.txt --
A1 -> B1 -> A1: cycle
-- variant/cycle/out/resolve/go/outcome --
failed
-- perturbation/looped/go/out/resolve/go/error.txt --
A1 -> A1: cycle
-- perturbation/looped/go/out/resolve/go/outcome --
failed
"#
    );
    let prices = format!(
        r#"A CSV of one price, which import makes a sheet of.
-- in/csv/prices.csv --
A1,3
-- gaps --
{PRICES_GAPS}-- via/import/go/sheet/A1 --
3
-- out/import/go/outcome --
passed
-- variant/doubled/about --
The price is doubled.
-- variant/doubled/in/csv/prices.csv --
A1,6
"#
    );
    let mut errs = Vec::new();
    for (path, want) in [
        ("testdata/sheet/twice.txtar", twice.as_str()),
        ("testdata/csv/prices.txtar", prices.as_str()),
    ] {
        if at(&got, path) != want {
            errs.push(format!(
                "{path} (-want +got):\n{}",
                diff::lines(want.as_bytes(), at(&got, path).as_bytes())
            ));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));

    // --gaps strips the marked cases too, and leaves every gaps section.
    // The strip of every section removed the registries, so --root names
    // the corpus root.
    strip_ok(
        &top.path,
        "",
        &("testdata/csv/prices.txtar: removed 2 sections\ntestdata/sheet/twice.txtar: removed 6 sections\n".to_owned() + &no_registry_line(".")),
        &["--root", ".", "--gaps"],
    );
    let got = tree(&top.path);
    let gaps: [(&str, &[(&str, &str)]); 2] = [
        (
            "testdata/sheet/twice.txtar",
            &[("gaps", TWICE_GAPS), ("variant/cycle/gaps", CYCLE_GAPS)],
        ),
        ("testdata/csv/prices.txtar", &[("gaps", PRICES_GAPS)]),
    ];
    for (path, gaps) in gaps {
        let a = archive::parse(at(&got, path).as_bytes());
        assert!(
            a.sections.len() == a.hand_written_sections().len(),
            "{path} keeps update-written sections:\n{}",
            at(&got, path)
        );
        for (name, want) in gaps {
            let data = a.section(name).unwrap_or_default();
            assert!(
                data == want.as_bytes(),
                "{path}'s {name} is {:?}, not {want:?}",
                String::from_utf8_lossy(data)
            );
        }
    }
}

/// Go: TestStripVariantGap. Strip leaves the in/ and delete of a
/// perturbation's variant a gap marks, and lists the variant, with the
/// command that strips it: `--perturbation` with the variant, and `--gaps`.
/// The cases on the variant, which no gap marks, go. That command strips
/// the variant's sections, and those of the perturbation's variant of each
/// other archive under the corpus root, which a gap marks too here, as the
/// line says; and `--gaps` with no other flag strips them too.
#[test]
fn test_strip_variant_gap() {
    let gaps = "perturbation/renamed/go * renamed keeps the names A1 and B1. Waits on sheets#8.\n";
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        &format!("-- gaps --\n{gaps}-- out/evaluate/go/outcome --"),
        1,
    );
    let files = with(
        &strip_module(),
        &[
            ("testdata/sheet/twice.txtar", &twice),
            ("testdata/sheet/again.txtar", &twice),
        ],
    );
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "strip exited {}:\n{}",
        r.code,
        r.stderr
    );
    let left = |name: &str| {
        format!(
            "testdata/sheet/{name}.txtar: removed 13 sections\ntestdata/sheet/{name}.txtar: left the variant perturbation/renamed/go, which the gap on line 1 of gaps marks; hypercase strip --root . --perturbation renamed/go --gaps strips it, with every other section under perturbation/renamed/go/, and renamed/go's variants of the other archives under the corpus root, those a gap marks among them\n"
        )
    };
    assert!(
        r.stdout
            .contains(&format!("{}{}", left("again"), left("twice"))),
        "strip doesn't list the variants it left:\n{}",
        r.stdout
    );
    let kept = filtered(
        &twice,
        "^(out/|variant/cycle/out/|perturbation/looped/go/|perturbation/renamed/go/out/)",
    );
    const BOTH: [&str; 2] = ["testdata/sheet/again.txtar", "testdata/sheet/twice.txtar"];
    let got = tree(&top.path);
    for p in BOTH {
        assert!(
            at(&got, p) == kept,
            "{p} (-want +got):\n{}",
            diff::lines(kept.as_bytes(), at(&got, p).as_bytes())
        );
    }
    let stripped = got;
    let want = filtered(&kept, "^perturbation/renamed/go/");
    let strips_both = format!(
        "testdata/sheet/again.txtar: removed 3 sections\ntestdata/sheet/twice.txtar: removed 3 sections\n{}",
        no_registry_line(".")
    );

    // The command strip printed strips the variant of each archive.
    strip_ok(
        &top.path,
        "",
        &strips_both,
        &[
            "--root",
            ".",
            "--perturbation",
            &go_perturbation("renamed"),
            "--gaps",
        ],
    );
    let got = tree(&top.path);
    for p in BOTH {
        assert!(
            at(&got, p) == want,
            "{p} (-want +got):\n{}",
            diff::lines(want.as_bytes(), at(&got, p).as_bytes())
        );
    }

    // So does --gaps alone.
    let top = write_tree(&stripped);
    strip_ok(&top.path, "", &strips_both, &["--root", ".", "--gaps"]);
    let got = tree(&top.path);
    for p in BOTH {
        assert!(
            at(&got, p) == want,
            "{p} (-want +got):\n{}",
            diff::lines(want.as_bytes(), at(&got, p).as_bytes())
        );
    }
}

/// Go: TestStripGapCommand. The command strip prints for a marked case
/// strips that case and the test's other marked cases, and no other. Each,
/// run as its line says after a strip with no flags, leaves the marked cases
/// of the other tests. perturbation/looped/resolve's, with --perturbation,
/// leaves variant/cycle/resolve; variant/cycle/resolve's, which no flag
/// limits to its variant, strips perturbation/looped/resolve too.
#[test]
fn test_strip_gap_command() {
    let top = write_tree(&gaps_module());
    let r = strip_in(&top.path, "", &[]);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "strip exited {}:\n{}",
        r.code,
        r.stderr
    );
    let stripped = tree(&top.path);
    let re =
        Regex::new(r"left the case (\S+), which [^;]* marks; hypercase strip (.*) strips it, ")
            .expect("a regexp");
    let mut cmds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for m in re.captures_iter(&r.stdout) {
        cmds.insert(
            m[1].to_owned(),
            m[2].split_whitespace().map(str::to_owned).collect(),
        );
    }
    assert!(
        cmds.len() == 4,
        "strip printed the commands {cmds:?} for four marked cases:\n{}",
        r.stdout
    );
    let table: [(String, &str, &[&str]); 4] = [
        (
            go_test("evaluate"),
            "testdata/sheet/twice.txtar",
            &["out/evaluate/go/outcome", "out/evaluate/go/values.txt"],
        ),
        (
            go_test("import"),
            "testdata/csv/prices.txtar",
            &["via/import/go/sheet/A1", "out/import/go/outcome"],
        ),
        (
            InputId::variant("cycle").prefix() + &go_test("resolve"),
            "testdata/sheet/twice.txtar",
            &[
                "variant/cycle/out/resolve/go/error.txt",
                "variant/cycle/out/resolve/go/outcome",
                "perturbation/looped/go/out/resolve/go/error.txt",
                "perturbation/looped/go/out/resolve/go/outcome",
            ],
        ),
        (
            InputId::perturbation("looped", LANG.go).prefix() + &go_test("resolve"),
            "testdata/sheet/twice.txtar",
            &[
                "perturbation/looped/go/out/resolve/go/error.txt",
                "perturbation/looped/go/out/resolve/go/outcome",
            ],
        ),
    ];
    let (stripped, cmds) = (&stripped, &cmds);
    cases(table.iter().map(|(kase, archive, removed)| {
        let (archive, removed) = (*archive, *removed);
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            // The strip removed the registries, and left
            // testdata/hypercase/, which tree reads no file of.
            let dir = write_tree(stripped);
            osfs::mkdir_all(&fs::join(&[dir.path.as_str(), REGISTRIES]), FileMode(0o755))
                .unwrap_or_else(|err| panic!("{err}"));
            let args: Vec<&str> = cmds
                .get(kase.as_str())
                .map(|c| c.iter().map(String::as_str).collect())
                .unwrap_or_default();
            let r = strip_in(&dir.path, "", &args);
            assert!(
                r.code == 0 && r.stderr.is_empty(),
                "hypercase strip {} exited {}:\n{}",
                args.join(" "),
                r.code,
                r.stderr
            );
            let names: Vec<String> = removed.iter().map(|n| regex::escape(n)).collect();
            let left = filtered(at(stripped, archive), &format!("^({})$", names.join("|")));
            same_tree(&dir.path, &with(stripped, &[(archive, &left)]));
        });
        (kase.replace('/', "_"), f)
    }));
}

/// Twice with a via/resolve/… in a case a gap marks, resolve's, where
/// resolve is a converter. Go: resolveViaTwice.
fn resolve_via_twice() -> String {
    TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        "-- gaps --\nresolve/go Names the cycle's cells. Waits on sheets#5.\n-- via/resolve/go/sheet/A1 --\n6\n-- out/evaluate/go/outcome --",
        1,
    )
}

/// The types the strip fixture's converters go between: a sheet, which
/// resolve resolves to a graph, and a CSV export, which import imports as a
/// sheet. Go: stripSheet, stripGraph and stripCSV.
fn strip_sheet() -> TypeName {
    type_name("sheets.Sheet", "example.com/sheets.Sheet")
}

/// Go: stripGraph.
fn strip_graph() -> TypeName {
    type_name("*sheets.Graph", "*example.com/sheets.Graph")
}

/// Go: stripCSV.
fn strip_csv() -> TypeName {
    type_name("sheets.CSV", "example.com/sheets.CSV")
}

/// A converter, from one type to another, over the corpus sheet or csv,
/// with one path from it.
fn converter(
    name: &str,
    (input, product): (TypeName, TypeName),
    file: bool,
    corpus: &str,
) -> Converter {
    Converter {
        name: name.to_owned(),
        input,
        product,
        file,
        corpora: strings(&[corpus]),
        paths: vec![Path {
            corpus: corpus.to_owned(),
            ..Path::default()
        }],
        ..Converter::default()
    }
}

/// The registry of the package in `pkg` over the corpus root at the top of
/// the repository, recording the converters over the corpora: resolve,
/// which makes no bytes, and import, a file converter, and the root-package
/// check where `pkg` is the corpus root. Go: convertersRegistry.
fn converters_registry(pkg: &str) -> String {
    reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            root_package: pkg == ".",
            converters: vec![
                converter("resolve", (strip_sheet(), strip_graph()), false, "sheet"),
                converter("import", (strip_csv(), strip_sheet()), true, "csv"),
            ],
            ..Registry::default()
        },
    )
}

/// Go: TestStripGapsVia. A via/<test>/<lang>/… goes with a marked case only for
/// a file converter, as the runner reads a case. Where the registries say the
/// test is a converter of no bytes, resolve here, a via/resolve/… is part of no
/// case, and --test resolve removes it while it leaves the marked case's
/// out/resolve/…. Where no registry says, it may be a file converter's, and is
/// left with the case. Registries that disagree on whether it is a file
/// converter fail strip, as they fail every reader, and nothing is written. So
/// does a registry that can't be read: one that isn't a registry, one of
/// another format, and one whose paths don't follow its corpora.
#[test]
fn test_strip_gaps_via() {
    let twice = resolve_via_twice();
    let converters = converters_registry(".");
    let older = converters.replacen(
        &format!(r#""format": {}"#, registry::FORMAT),
        &format!(r#""format": {}"#, registry::FORMAT - 1),
        1,
    );
    assert!(
        older != converters,
        "the registry holds no format {}",
        registry::FORMAT
    );
    let bytes_resolve = |pkg: &str| {
        reg_in(
            ".",
            &Registry {
                update: sheets_update(),
                root_package: pkg == ".",
                converters: vec![converter(
                    "resolve",
                    (strip_sheet(), strip_graph()),
                    true,
                    "sheet",
                )],
                ..Registry::default()
            },
        )
    };
    const LEFT: &str = "testdata/sheet/twice.txtar: left the case resolve/go, which the gap on line 1 of gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked cases\n";
    let unknown = strip_registry(".", ".", &sheets_update());
    let six = format!("testdata/sheet/twice.txtar: removed 6 sections\n{LEFT}{NEXT_LINE}");
    let five = format!("testdata/sheet/twice.txtar: removed 5 sections\n{LEFT}{NEXT_LINE}");
    let table: [(&str, &str, &str, &str, &[&str]); 2] = [
        ("known", &converters, "", &six, &["via/resolve/go/sheet/A1"]),
        ("unknown", &unknown, "", &five, &[]),
    ];
    let twice_ref = &twice;
    cases(table.iter().map(|&(name, reg, format, out, removed)| {
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let mut files = with(
                &strip_module(),
                &[(ROOT_REG, reg), ("testdata/sheet/twice.txtar", twice_ref)],
            );
            if !format.is_empty() {
                files.insert(FORMAT_REG.to_owned(), format.to_owned());
            }
            let top = write_tree(&files);
            strip_ok(&top.path, "", out, &["--test", &go_test("resolve")]);
            let got = archive::parse(at(&tree(&top.path), "testdata/sheet/twice.txtar").as_bytes());
            let left: Vec<&str> = got
                .sections
                .iter()
                .filter(|s| !archive::hand_written(&s.name))
                .map(|s| s.name.as_str())
                .collect();
            let want: Vec<&str> = [
                "via/resolve/go/sheet/A1",
                "out/evaluate/go/outcome",
                "out/evaluate/go/values.txt",
                "out/resolve/go/outcome",
                "variant/cycle/out/evaluate/go/outcome",
                "perturbation/looped/go/in/sheet/A1",
                "perturbation/looped/go/out/evaluate/go/outcome",
                "perturbation/renamed/go/in/sheet/A2",
                "perturbation/renamed/go/in/sheet/B2",
                "perturbation/renamed/go/delete",
                "perturbation/renamed/go/out/evaluate/go/outcome",
                "perturbation/renamed/go/out/evaluate/go/values.txt",
            ]
            .into_iter()
            .filter(|n| !removed.contains(n))
            .collect();
            assert!(
                left == want,
                "strip --test resolve left the update-written sections {left:?}, not {want:?}"
            );
        });
        (name.to_owned(), f)
    }));

    for (registry, format, root, other) in [
        (&converters, &bytes_resolve("format"), "false", "true"),
        (
            &bytes_resolve("."),
            &converters_registry("format"),
            "true",
            "false",
        ),
    ] {
        let files = with(
            &strip_module(),
            &[
                (ROOT_REG, registry),
                (FORMAT_REG, format),
                ("testdata/sheet/twice.txtar", &twice),
            ],
        );
        let top = write_tree(&files);
        strip_fails(
            &top.path,
            "",
            1,
            &["--test", &go_test("resolve")],
            &[
                &format!(
                    "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the converter resolve/go differ in file:\n  file:\n    .: {root}\n    ./format: {other}\n"
                ),
                "Nothing was removed. End each disagreement as it says, then run hypercase strip --test resolve/go again.\n",
            ],
        );
        same_tree(&top.path, &files);
    }

    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (`json: unknown field "nope"`).
    {
        let nope = converters.replacen("{\n", "{\n  \"nope\": 1,\n", 1);
        let files = with(
            &strip_module(),
            &[(ROOT_REG, &nope), ("testdata/sheet/twice.txtar", &twice)],
        );
        let top = write_tree(&files);
        strip_fails(
            &top.path,
            "",
            1,
            &["--test", &go_test("resolve")],
            &[
                "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it is not a registry: unknown field `nope`, expected one of `format`, `corpusRoot`, `testFiles`, `update`, `rootPackage`, `codes`, `positions`, `issueLinks`, `flaws`, `properties`, `types`, `converters`, `suites`, `checks` at line 2 column 8. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n",
            ],
        );
        same_tree(&top.path, &files);
    }

    let files = with(
        &strip_module(),
        &[(ROOT_REG, &older), ("testdata/sheet/twice.txtar", &twice)],
    );
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &["--test", &go_test("resolve")],
        &[&format!(
            "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it holds format {}, and this hypercase reads format {}. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n",
            registry::FORMAT - 1,
            registry::FORMAT
        )],
    );
    same_tree(&top.path, &files);

    let no_paths = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            converters: vec![Converter {
                name: "resolve".to_owned(),
                input: strip_sheet(),
                product: strip_graph(),
                corpora: strings(&["sheet"]),
                ..Converter::default()
            }],
            ..Registry::default()
        },
    );
    let files = with(
        &strip_module(),
        &[
            (ROOT_REG, &no_paths),
            ("testdata/sheet/twice.txtar", &twice),
        ],
    );
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &["--test", &go_test("resolve")],
        &[
            "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: the converter resolve runs over testdata/sheet/, and has paths from none, where a registry gives each test one path from each corpus it runs over, in the same order. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n",
        ],
    );
    same_tree(&top.path, &files);
}

/// What strip says of a registry it keeps while a *.txtar file is left as
/// it was. Go: the tests' constant kept.
const KEPT: &str = ": left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.\n";

/// Strip's lines for the fixture's registries of the corpus root ., each
/// with `kept`, the reason strip left it. Go: keptRegs.
fn kept_regs(kept: &str) -> String {
    format!("{ROOT_REG}{kept}{ABC_REG}{kept}{FORMAT_REG}{kept}")
}

/// Go: TestStripProblems. An archive with problems of form, a sheet with a
/// section twice or with variant/cycle/notes, is left byte for byte as it
/// was and listed with the reason, and so is an archive no corpus holds,
/// testdata/x.txtar and testdata/sheet/old/y.txtar, each with an out/
/// section. The other archives are stripped, and strip exits 1. The
/// registries stay while any of them is left.
#[test]
fn test_strip_problems() {
    const TWIN: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n";
    const NOTES: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n";
    const STRAY: &str = "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n";
    let files = with(
        &strip_module(),
        &[
            ("testdata/sheet/twin.txtar", TWIN),
            ("testdata/sheet/notes.txtar", NOTES),
            ("testdata/x.txtar", STRAY),
            ("testdata/sheet/old/y.txtar", STRAY),
            ("testdata/sheet/old/y.golden", STRAY),
        ],
    );
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    let want = format!(
        "testdata/csv/prices.txtar: removed {} sections
{}testdata/sheet/notes.txtar: left as it was: the archive has problems of form, so no update writes it: variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out. Fix the archive by hand, then run hypercase strip again.
testdata/sheet/old/y.txtar: left as it was: an archive belongs directly in a corpus's directory, testdata/<corpus>/, and this one is below testdata/sheet/, so it is no input. Move it into a corpus's directory, or delete it, then run hypercase strip again.
testdata/sheet/twice.txtar: removed {} sections
testdata/sheet/twin.txtar: left as it was: the archive has problems of form, so no update writes it: out/evaluate/go/outcome: the section appears twice. Fix the archive by hand, then run hypercase strip again.
testdata/x.txtar: left as it was: an archive belongs in a corpus's directory, testdata/<corpus>/, and this one is directly in testdata/. Move it into one, or delete it, then run hypercase strip again.
{NEXT_LINE}",
        section_count(PRICES_FULL) - section_count(PRICES_HAND),
        kept_regs(KEPT),
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    assert!(
        r.code == 1 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    // The registries are kept for a strip run again, once the archives
    // are fixed or moved; the findings files go.
    same_tree(
        &top.path,
        &with(
            &files,
            &[
                ("testdata/sheet/twice.txtar", TWICE_HAND),
                ("testdata/csv/prices.txtar", PRICES_HAND),
                ("testdata/checks/located.txt", ""),
                ("format/testdata/checks/formulas.txt", ""),
            ],
        ),
    );
}

/// Go: TestStripCorpusEntries. Strip lists the inputs of each corpus a
/// registry declares, sheet and csv here, as every reader of a corpus does.
/// It passes over an entry whose name the Go toolchain ignores, an editor's
/// lock file .#twice.txtar and a directory of drafts _old/, and leaves them
/// as they are. Any other entry that is no input fails strip before it
/// removes anything: a file that is no archive, a directory, and an archive
/// whose name breaks the naming rule. Go's test names that archive
/// Prices.txtar, beside prices.txtar, which a file system that ignores
/// case, as macOS's does by default, takes for the same file; Euros.txtar
/// breaks the rule alike.
#[test]
fn test_strip_corpus_entries() {
    let declares = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            root_package: true,
            types: vec![
                registry::Type {
                    dir: "csv".to_owned(),
                    description: "A CSV export of a sheet.".to_owned(),
                    r#type: strip_csv(),
                    perturbations: Vec::new(),
                },
                registry::Type {
                    dir: "sheet".to_owned(),
                    description: "A sheet.".to_owned(),
                    r#type: strip_sheet(),
                    perturbations: Vec::new(),
                },
            ],
            ..Registry::default()
        },
    );
    let files = with(
        &strip_module(),
        &[
            (ROOT_REG, &declares),
            (
                "testdata/sheet/.#twice.txtar",
                "someone@host.1234:1700000000",
            ),
            ("testdata/sheet/_old/twice.txtar", TWICE_FULL),
            ("testdata/sheet/_old/notes.md", "Notes.\n"),
        ],
    );
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &format!("{}{NEXT_LINE}", both_removed()),
        &[],
    );
    same_tree(&top.path, &with(&files, STRIPPED));

    let table: [(&str, &str, String); 3] = [
        (
            "testdata/sheet/notes.md",
            "Notes.\n",
            "hypercase strip: testdata/sheet/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't. Nothing was removed.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it, then run hypercase strip again.\n".to_owned(),
        ),
        (
            "testdata/sheet/old/twice.txtar",
            TWICE_FULL,
            "hypercase strip: testdata/sheet/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. Nothing was removed.\nMove it out of the corpus's directory, or delete it, then run hypercase strip again.\n".to_owned(),
        ),
        (
            "testdata/csv/Euros.txtar",
            PRICES_FULL,
            format!(
                "hypercase strip: testdata/csv/Euros.txtar is no archive a run reads: the archive's name, \"Euros\", breaks the naming rule: {}, so none of its cases run, and no update writes it. Nothing was removed.\nRename the archive, then run hypercase strip again.\n",
                archive::NAME_RULE
            ),
        ),
    ];
    for (entry, data, want) in &table {
        let files = with(&files, &[(entry, data)]);
        let top = write_tree(&files);
        strip_fails(&top.path, "", 1, &[], &[want]);
        same_tree(&top.path, &files);
    }
}

/// Go: TestViaOfUnnamedTest. A via/gone/go/… of a test no registry names
/// over the corpus may be a file converter's product, so hypercase strip
/// and the view both take it as part of gone's case, as
/// [`cases::part`](hypercase::internal::cases::part) has it. The view
/// places it in the case, and drops no section, and its problem is that no
/// go registry claims a test named gone over it; strip --test gone/go
/// removes it with the case's outcome.
#[test]
fn test_via_of_unnamed_test() {
    let files = crate::main_test::module(&[(
        "x",
        "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/gone/go/outcome --\npassed\n-- via/gone/go/sheet/A1 --\n1\n",
    )]);
    let g = Repo::new();
    g.write(&files);
    let m = model(&g, "", &[]);
    for a in &m.archives {
        for sec in &a.sections {
            assert!(!sec.dropped, "the view drops {} of {}", sec.name, a.path);
        }
    }
    let claims = Problem {
        r#where: "testdata/sheet/".to_owned(),
        msg: "the directory holds 1 case of the test gone/go, and no go registry claims a test named gone over it.".to_owned(),
        ..Problem::default()
    };
    assert!(
        m.problems == [claims.clone()],
        "the view's problems are {:?}, want {claims:?} alone",
        m.problems
    );

    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &["--test", &go_test("gone")]);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "hypercase strip --test gone/go exited {}, printing:\n{}{}",
        r.code,
        r.stdout,
        r.stderr
    );
    let a = archive::parse(at(&tree(&top.path), "testdata/sheet/x.txtar").as_bytes());
    for sec in &a.sections {
        assert!(
            !sec.name.starts_with("out/gone/go/") && !sec.name.starts_with("via/gone/go/"),
            "hypercase strip --test gone/go left {}",
            sec.name
        );
    }
}

/// Go: TestStripRegistries. Strip reads every registry in the repository's
/// testdata/hypercase/ before it removes anything. Registries of the corpus
/// root that disagree, here on a test two packages own, fail it, and so
/// does each registry that can't be read, such as one that records a field
/// no registry has, and each whose package has no tests, another corpus
/// root's as well. So does each language none of whose registries of the
/// corpus root records the root-package check, here rust's beside a go
/// root package that records it, and go's and rust's both, in language
/// order, as every reader but an update refuses them. It names each, and
/// nothing is written.
#[test]
fn test_strip_registries() {
    let calc = Registry {
        update: sheets_update(),
        suites: vec![registry::Suite {
            probe: Some(true),
            ..suite("calc", "Runs calc.", "sheet")
        }],
        ..Registry::default()
    };
    let (format_calc, abc_calc) = (reg_in(".", &calc), reg_in(".", &calc));
    let recorded = strip_registry("a/b/c", ".", &sheets_update()).replacen(
        "{\n",
        "{\n  \"harness\": \"a/b/c\",\n",
        1,
    );
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (unexpected end of JSON input, and json: unknown field "harness").
    const EOF: &str = "it is not a registry: EOF while parsing an object at line 2 column 0";
    let unreadable = format!(
        "hypercase strip: {ABC_REG} can't be read as a registry: {EOF}. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n"
    );
    let several = format!(
        "hypercase strip: {ABC_REG} can't be read as a registry: {EOF}.\n{FORMAT_REG} is a registry, and {}.\n{STEP09_REG} is a registry, and {}. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
        stale_why(),
        stale_why()
    );
    let rust_reg = registry::path_of(
        LANG.rust,
        &root::parse_package("r").unwrap_or_else(|err| panic!("{err}")),
    );
    let rust = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            ..Registry::default()
        },
    );
    let go_unchecked = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            ..Registry::default()
        },
    );
    let unchecked = |lang: &str| {
        format!(
            "for the corpus root ., no {lang} registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one {lang} package over the corpus root, then run that package's update, which records the check in its registry.\n"
        )
    };
    const UNCHECKED: &str =
        "Nothing was removed. Register each check as it says, then run hypercase strip again.\n";
    let rust_unchecked = format!("hypercase strip: {}{UNCHECKED}", unchecked(LANG.rust));
    let each_unchecked = format!(
        "hypercase strip: {}{}{UNCHECKED}",
        unchecked(LANG.go),
        unchecked(LANG.rust)
    );
    // Each case's name, the files it writes, and what strip says.
    type Case<'a> = (&'a str, &'a [(&'a str, &'a str)], &'a [&'a str]);
    let table: [Case; 6] = [
        (
            "a test twice",
            &[(FORMAT_REG, &format_calc), (ABC_REG, &abc_calc)],
            &[
                "hypercase strip: the registries of the corpus root . disagree: the test calc/go is owned by ./a/b/c and ./format, each as a suite. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the suites, or remove one.\nNothing was removed. End each disagreement as it says, then run hypercase strip again.\n",
            ],
        ),
        ("unreadable", &[(ABC_REG, "{\n")], &[&unreadable]),
        (
            "a harness",
            &[(ABC_REG, &recorded)],
            &[
                "hypercase strip: testdata/hypercase/go/a~b~c.json can't be read as a registry: it is not a registry: unknown field `harness`, expected one of `format`, `corpusRoot`, `testFiles`, `update`, `rootPackage`, `codes`, `positions`, `issueLinks`, `flaws`, `properties`, `types`, `converters`, `suites`, `checks` at line 2 column 11. Nothing was removed.\n",
            ],
        ),
        (
            "several",
            &[
                (ABC_REG, "{\n"),
                ("format/tests/x.rs", ""),
                ("step09/tests/x.rs", ""),
            ],
            &[&several],
        ),
        (
            "a language unchecked",
            &[
                ("r/tests/corpus.rs", "// A rust harness.\n"),
                (&rust_reg, &rust),
            ],
            &[&rust_unchecked],
        ),
        (
            "each language unchecked",
            &[
                (ROOT_REG, &go_unchecked),
                ("r/tests/corpus.rs", "// A rust harness.\n"),
                (&rust_reg, &rust),
            ],
            &[&each_unchecked],
        ),
    ];
    cases(table.iter().map(|&(name, changes, want)| {
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let files = with(&strip_module(), changes);
            let top = write_tree(&files);
            strip_fails(&top.path, "", 1, &[], want);
            same_tree(&top.path, &files);
        });
        (name.to_owned(), f)
    }));
}

/// Go: TestStripRoot. --root names the corpus root, and strip changes
/// nothing outside it. Without --root, strip finds the nearest directory,
/// from the one it runs in upward, that a registry in the repository's
/// testdata/hypercase/ names as its corpus root: run from a/b/c or a/b,
/// below the corpus root ., or from .x or testdata/p, it strips the corpus
/// root ., and from step09 or step09/testdata, the corpus root step09.
/// With no such directory, it asks for --root.
#[test]
fn test_strip_root() {
    let mut files = strip_module();
    with_tests(&mut files, ".x");
    with_tests(&mut files, "testdata/p");
    let module = with(&files, STRIPPED);
    let step09 = with(
        &files,
        &[
            ("step09/testdata/sheet/twice.txtar", TWICE_HAND),
            (STEP09_REG, ""),
        ],
    );
    let module_out = both_removed() + NEXT_LINE;
    let step09_out = format!(
        "testdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    struct Case<'a> {
        dir: &'a str,
        args: &'a [&'a str],
        out: &'a str,
        want: &'a BTreeMap<String, String>,
    }
    let case = |dir, args, out, want| Case {
        dir,
        args,
        out,
        want,
    };
    let table = [
        case("", &["--root", "step09"], &step09_out, &step09),
        case("format", &["--root", "../step09"], &step09_out, &step09),
        case("step09", &[], &step09_out, &step09),
        case("step09/testdata", &[], &step09_out, &step09),
        case("step09/testdata", &["--root", ".."], &step09_out, &step09),
        case("a/b/c", &[], &module_out, &module),
        case("a/b", &[], &module_out, &module),
        case(".x", &[], &module_out, &module),
        case("testdata/p", &[], &module_out, &module),
        case("a/b", &["--root", "../.."], &module_out, &module),
        case("step09", &["--root", ".."], &module_out, &module),
    ];
    for tt in table {
        let top = write_tree(&files);
        strip_ok(&top.path, tt.dir, tt.out, tt.args);
        same_tree(&top.path, tt.want);
    }
    // An absolute --root names the root as a relative one does.
    let abs = write_tree(&files);
    let abs_root = fs::join(&[abs.path.as_str(), "step09"]);
    strip_ok(&abs.path, "format", &step09_out, &["--root", &abs_root]);
    same_tree(&abs.path, &step09);

    // A directory no registry names is no corpus root, though it has
    // tests: from step09, with step09's registry gone, strip finds the
    // corpus root . above it.
    let no09 = with(&files, &[(STEP09_REG, "")]);
    let top = write_tree(&no09);
    strip_ok(&top.path, "step09", &module_out, &[]);
    same_tree(&top.path, &with(&module, &[(STEP09_REG, "")]));

    let top = write_tree(&files);
    let no_testdata = format!(
        "hypercase strip: {} holds no testdata/ directory, so it is no corpus root.\nName the corpus root with --root, relative to the current directory or by an absolute path.\n",
        fs::join(&[top.path.as_str(), "a"])
    );
    let table: [(&str, &[&str], &str); 2] = [
        (
            "",
            &["--root", "nope"],
            "hypercase strip: --root nope names no directory.\nName the corpus root relative to the current directory or by an absolute path.\n",
        ),
        ("", &["--root", "a"], &no_testdata),
    ];
    for (dir, args, want) in table {
        let r = strip_in(&top.path, dir, args);
        assert!(
            r.code == 1 && r.stdout.is_empty() && r.stderr.starts_with(want),
            "strip {} from {dir:?} exited {}, printing {:?}, with stderr (-want +got):\n{}",
            args.join(" "),
            r.code,
            r.stdout,
            diff::lines(want.as_bytes(), r.stderr.as_bytes())
        );
        assert!(
            !r.stderr.contains("usage:"),
            "strip {} from {dir:?} gave the usage, for no usage error:\n{}",
            args.join(" "),
            r.stderr
        );
    }
    same_tree(&top.path, &files);

    // A registry whose corpus root can't be told, one above the
    // repository's top, is refused, and nothing is written.
    let above = strip_registry("format", ".", &sheets_update()).replacen(
        r#""corpusRoot": ".""#,
        r#""corpusRoot": "..""#,
        1,
    );
    let files = with(&strip_module(), &[(FORMAT_REG, &above)]);
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            r#"hypercase strip: testdata/hypercase/go/format.json can't be read as a registry: it is not a registry: the corpus root ".." is no clean slash path from the repository's top, such as walkthrough/sheets or .. Nothing was removed."#,
            "\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
        ],
    );
    same_tree(&top.path, &files);

    // A corpus root inside a nested workspace is a corpus root like any
    // other: strip run in it strips it.
    let sub_manifest = format!("sub/{}", MANIFEST.rust);
    let corp_reg = reg_path("sub/corp");
    let mut files = with(
        &strip_module(),
        &[
            (&sub_manifest, WORKSPACE_MANIFEST),
            (
                &corp_reg,
                &strip_registry("sub/corp", "sub/corp", &sheets_update()),
            ),
            ("sub/corp/testdata/sheet/twice.txtar", TWICE_FULL),
        ],
    );
    with_tests(&mut files, "sub/corp");
    let top = write_tree(&files);
    strip_ok(&top.path, "sub/corp", &step09_out, &[]);
    same_tree(
        &top.path,
        &with(
            &files,
            &[
                ("sub/corp/testdata/sheet/twice.txtar", TWICE_HAND),
                (&corp_reg, ""),
            ],
        ),
    );

    // A directory at the top of a repository whose registries name no
    // corpus root at or above it fails strip run from it, and named with
    // --root is stripped as a corpus root with no registries.
    let bare = write_tree(&BTreeMap::from([(
        "testdata/sheet/twice.txtar".to_owned(),
        TWICE_HAND.to_owned(),
    )]));
    strip_fails(&bare.path, "", 1, &[], &[NO_ROOT]);
    strip_ok(&bare.path, "", &no_registry_line("."), &["--root", "."]);

    // A directory in no git repository, none from it upward with a .git,
    // has no registries, so strip refuses it, run from it or named with
    // --root, and removes nothing.
    let out = TempDir::new();
    osfs::mkdir_all(
        &fs::join(&[out.path.as_str(), "testdata", "sheet"]),
        FileMode(0o755),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let no_repo = format!(
        "no directory, from {} upward, has a .git, so it is in no git repository",
        out.path
    );
    strip_fails(
        &out.path,
        "",
        1,
        &[],
        &[&format!(
            "hypercase strip: finding the corpus root failed: {no_repo}.\nName the corpus root with --root, relative to the current directory or by an absolute path.\n"
        )],
    );
    strip_fails(
        &out.path,
        "",
        1,
        &["--root", "."],
        &[&format!(
            "hypercase strip: finding the corpus root {} failed: {no_repo}. Nothing was removed.\nFix what failed, then run hypercase strip --root . again.\n",
            out.path
        )],
    );
}

/// Go: TestStripOtherTop. A directory below the top with a
/// testdata/hypercase/ of its own is the top of another repository, or of a
/// copy of one, as each of hypercase's fixtures is in place. strip run in it,
/// or below it, finds no corpus root: it refuses there, though the registry
/// at the outer top names the top as a corpus root, and removes nothing, of
/// the copy's archives or of the outer corpus root's.
#[test]
fn test_strip_other_top() {
    let mut files = strip_module();
    with_tests(&mut files, "testdata/fx");
    files.insert(
        format!("testdata/fx/{}", reg_path(".")),
        strip_registry(".", ".", &sheets_update()),
    );
    files.insert(
        "testdata/fx/testdata/sheet/twice.txtar".to_owned(),
        TWICE_FULL.to_owned(),
    );
    const WANT: &str = "hypercase strip: finding the corpus root failed: testdata/fx has a testdata/hypercase/ of its own, so it is the top of another repository, or of a copy of one, and no corpus root of this repository has it in it. Nothing was removed.\nRun strip in that repository, or name a corpus root of this one with --root, relative to the current directory or by an absolute path.\n";
    let top = write_tree(&files);
    for dir in ["testdata/fx", "testdata/fx/testdata/sheet"] {
        let r = strip_in(&top.path, dir, &[]);
        assert!(
            r.code == 1 && r.stdout.is_empty() && r.stderr == WANT,
            "strip from {dir} exited {}, printing {:?}, with stderr (-want +got):\n{}",
            r.code,
            r.stdout,
            diff::lines(WANT.as_bytes(), r.stderr.as_bytes())
        );
    }
    same_tree(&top.path, &files);
}

/// Go: TestStripRerun. Strip's line for a marked case gives the command to
/// strip the case, and that command, run from the same directory, strips
/// the same corpus root, and no other. It names the root with --root
/// unless strip, run there without it, finds the same root after the run.
/// A strip of every section removes the registries that name the corpus
/// root, so no registry names it after the run, and the command names the
/// root: run from step09, from a/b/c below the corpus root ., or at the
/// root, as well as from step09 with --root .., which names another root
/// than strip finds there.
#[test]
fn test_strip_rerun() {
    const GAPS: &str = "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n";
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        &format!("{GAPS}-- out/evaluate/go/outcome --"),
        1,
    );
    struct Case<'a> {
        name: &'a str,
        dir: &'a str,
        args: &'a [&'a str],
        cmd: &'a str,     // the marked case's command, past hypercase strip
        archive: &'a str, // the archive whose marked case the command strips
    }
    let table = [
        Case {
            name: "from step09",
            dir: "step09",
            args: &[],
            cmd: "--root . --test evaluate/go --gaps",
            archive: "step09/testdata/sheet/twice.txtar",
        },
        Case {
            name: "from a/b/c",
            dir: "a/b/c",
            args: &[],
            cmd: "--root ../../.. --test evaluate/go --gaps",
            archive: "testdata/sheet/twice.txtar",
        },
        Case {
            name: "from step09 with --root ..",
            dir: "step09",
            args: &["--root", ".."],
            cmd: "--root .. --test evaluate/go --gaps",
            archive: "testdata/sheet/twice.txtar",
        },
        Case {
            name: "at the corpus root",
            dir: "",
            args: &[],
            cmd: "--root . --test evaluate/go --gaps",
            archive: "testdata/sheet/twice.txtar",
        },
    ];
    let twice_ref = &twice;
    cases(
        table
            .iter()
            .map(|&Case { name, dir, args, cmd, archive }| {
                let f: Box<dyn FnOnce() + '_> = Box::new(move || {
                    let files = with(
                        &strip_module(),
                        &[
                            ("step09/testdata/sheet/twice.txtar", twice_ref),
                            ("testdata/sheet/twice.txtar", twice_ref),
                        ],
                    );
                    let top = write_tree(&files);
                    let r = strip_in(&top.path, dir, args);
                    let line = format!(
                        "testdata/sheet/twice.txtar: left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip {cmd} strips it, and evaluate/go's other marked cases\n"
                    );
                    assert!(
                        r.code == 0 && r.stderr.is_empty() && r.stdout.contains(&line),
                        "strip {} from {dir:?} exited {}, with stderr {:?}, and printed no line {line:?}:\n{}",
                        args.join(" "),
                        r.code,
                        r.stderr,
                        r.stdout
                    );
                    let after = tree(&top.path);
                    let fields: Vec<&str> = cmd.split_whitespace().collect();
                    let r = strip_in(&top.path, dir, &fields);
                    assert!(
                        r.code == 0
                            && r.stderr.is_empty()
                            && r.stdout
                                .starts_with("testdata/sheet/twice.txtar: removed 2 sections\n"),
                        "hypercase strip {cmd} from {dir:?} exited {}, printing:\n{}{}",
                        r.code,
                        r.stdout,
                        r.stderr
                    );
                    let left = filtered(at(&after, archive), "^out/evaluate/");
                    same_tree(&top.path, &with(&after, &[(archive, &left)]));
                });
                (name.replace('/', "_"), f)
            }),
    );
}

/// The path of the program `name` in the first directory of $PATH that
/// holds it as a file someone may execute, or None where none does. An
/// empty directory in $PATH is the current one. Go: exec.LookPath, for a
/// name with no slash, less its refusal of a path relative to the current
/// directory.
fn look_path(name: &str) -> Option<String> {
    osfs::getenv("PATH").split(':').find_map(|dir| {
        let p = fs::join(&[if dir.is_empty() { "." } else { dir }, name]);
        let md = std::fs::metadata(&p).ok()?;
        (!md.is_dir() && md.permissions().mode() & 0o111 != 0).then_some(p)
    })
}

/// Go: TestStripRerunQuoted. A line that says to run strip again quotes a
/// corpus root whose path has a space, so that a POSIX shell reads the
/// command as the arguments strip takes, and the command, run with them,
/// strips the root. It runs sh to read the command, so it skips where there
/// is none.
#[test]
fn test_strip_rerun_quoted() {
    let Some(sh) = look_path("sh") else {
        eprintln!(
            "skipped: no sh to read the command: exec: \"sh\": executable file not found in $PATH"
        );
        return;
    };
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n-- out/evaluate/go/outcome --",
        1,
    );
    let reg = strip_registry("my corp", "my corp", &sheets_update());
    let my_reg = reg_path("my corp");
    let mut files = with(
        &strip_module(),
        &[
            (&my_reg, &reg),
            ("my corp/testdata/sheet/twice.txtar", &twice),
        ],
    );
    with_tests(&mut files, "my corp");
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &["--root", "my corp"]);
    let re = Regex::new(
        r"left the case evaluate/go, which the gap on line 1 of gaps marks; hypercase strip (.*) strips it, ",
    )
    .expect("a regexp");
    let m = re.captures(&r.stdout);
    let cmd = match &m {
        Some(m)
            if r.code == 0
                && r.stderr.is_empty()
                && m[1] == format!("--root 'my corp' --test {} --gaps", go_test("evaluate")) =>
        {
            &m[1]
        }
        _ => panic!(
            "strip --root 'my corp' exited {}, printing no command with the root quoted:\n{}{}",
            r.code, r.stdout, r.stderr
        ),
    };
    let out = Command::new(&sh)
        .arg("-c")
        .arg(format!(
            r#"set -- {cmd}; for a; do printf '%s\n' "$a"; done"#
        ))
        .output()
        .unwrap_or_else(|err| panic!("sh reading {cmd}: {err}"));
    assert!(out.status.success(), "sh reading {cmd}: {}", out.status);
    let out = String::from_utf8(out.stdout).expect("sh's output is UTF-8");
    let args: Vec<&str> = out.strip_suffix('\n').unwrap_or(&out).split('\n').collect();
    let evaluate = go_test("evaluate");
    let want = ["--root", "my corp", "--test", &evaluate, "--gaps"];
    assert!(args == want, "sh reads {cmd} as {args:?}, not {want:?}");
    let after = tree(&top.path);
    strip_ok(
        &top.path,
        "",
        &("testdata/sheet/twice.txtar: removed 2 sections\n".to_owned()
            + &no_registry_line("my corp")),
        &args,
    );
    const P: &str = "my corp/testdata/sheet/twice.txtar";
    let left = filtered(at(&after, P), "^out/evaluate/");
    same_tree(&top.path, &with(&after, &[(P, &left)]));
}

/// Go: TestStripFailedWrite. A write made to fail once its temp file is
/// written leaves that archive as it was, with no temp file, and strip goes
/// on to strip the next archive, keeps the registries, and exits 1. It sets
/// a hook, which is its thread's.
#[test]
fn test_strip_failed_write() {
    let files = strip_module();
    let top = write_tree(&files);
    let temps: Rc<RefCell<Vec<String>>> = Rc::default();
    let hook: hooks::FailHook = {
        let temps = Rc::clone(&temps);
        Rc::new(move |tmp: &str| -> Result<(), Error> {
            temps.borrow_mut().push(fs::base(tmp).to_owned());
            if temps.borrow().len() == 1 {
                return Err(Error::new("disk full"));
            }
            Ok(())
        })
    };
    let hook = set_hook(&hooks::AFTER_TEMP, hook);
    let r = strip_in(&top.path, "", &[]);
    drop(hook);
    let temps = temps.borrow();
    assert!(
        temps.len() == 2 && temps[0].starts_with(".hypercase-tmp-prices.txtar-"),
        "the writes' temp files were {temps:?}, not prices's and then twice's"
    );
    let want = format!(
        "testdata/csv/prices.txtar: left as it was: stripping it failed, and the archive is as it was: disk full. Fix what failed, then run hypercase strip again.\n{}testdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        kept_regs(KEPT),
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    assert!(
        r.code == 1 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    // tree reads every file, so a temp file left behind is one more.
    same_tree(
        &top.path,
        &with(
            &files,
            &[
                ("testdata/sheet/twice.txtar", TWICE_HAND),
                ("testdata/checks/located.txt", ""),
                ("format/testdata/checks/formulas.txt", ""),
            ],
        ),
    );
}

/// Go: TestStripFailedWriteRerun. After a failed write, strip run again as
/// its line says ends where one strip that fails nothing does. The
/// registries the first run kept tell the second that resolve makes no
/// bytes, so it removes the via/resolve/… of resolve's marked case, and it
/// names the update by their variable. The test sets a hook, which is its
/// thread's.
#[test]
fn test_strip_failed_write_rerun() {
    let files = with(
        &strip_module(),
        &[
            (ROOT_REG, &converters_registry(".")),
            ("testdata/sheet/twice.txtar", &resolve_via_twice()),
        ],
    );
    let once = write_tree(&files);
    let want = strip_in(&once.path, "", &[]);
    assert!(
        want.code == 0
            && want.stderr.is_empty()
            && want
                .stdout
                .contains("testdata/sheet/twice.txtar: left the case resolve"),
        "strip exited {}, printing:\n{}{}",
        want.code,
        want.stdout,
        want.stderr
    );
    assert!(
        archive::parse(at(&tree(&once.path), "testdata/sheet/twice.txtar").as_bytes())
            .section("via/resolve/go/sheet/A1")
            .is_none(),
        "strip left via/resolve/go/sheet/A1, a section of no case"
    );

    let top = write_tree(&files);
    let failed = Rc::new(Cell::new(false));
    let hook: hooks::FailHook = {
        let failed = Rc::clone(&failed);
        Rc::new(move |tmp: &str| -> Result<(), Error> {
            if !failed.get() && fs::base(tmp).starts_with(".hypercase-tmp-twice.txtar-") {
                failed.set(true);
                return Err(Error::new("disk full"));
            }
            Ok(())
        })
    };
    let hook = set_hook(&hooks::AFTER_TEMP, hook);
    let r = strip_in(&top.path, "", &[]);
    drop(hook);
    let re = Regex::new(
        r"(?m)^testdata/sheet/twice\.txtar: left as it was: .*disk full\. Fix what failed, then run hypercase strip(.*) again\.$",
    )
    .expect("a regexp");
    let m = match re.captures(&r.stdout) {
        Some(m) if r.code == 1 => m,
        _ => panic!(
            "strip exited {}, printing no failed write of twice:\n{}{}",
            r.code, r.stdout, r.stderr
        ),
    };
    let args: Vec<&str> = m[1].split_whitespace().collect();
    let again = strip_in(&top.path, "", &args);
    assert!(
        again.code == 0 && again.stderr.is_empty() && again.stdout.ends_with(NEXT_LINE),
        "hypercase strip{} exited {}, printing:\n{}{}",
        &m[1],
        again.code,
        again.stdout,
        again.stderr
    );
    same_tree(&top.path, &tree(&once.path));
}

/// Go: TestStripMisplacedRerun. An archive strip leaves for its place,
/// below a corpus's directory, keeps every registry, as one left for its
/// form or a failed write does. Moved into the corpus's directory, and
/// stripped again as its line says, it ends where one strip of it in place
/// does: the registries the first run kept tell the second that resolve
/// makes no bytes, so it removes the via/resolve/… of resolve's marked
/// case, and it names the update by their variable.
#[test]
fn test_strip_misplaced_rerun() {
    let files = with(
        &strip_module(),
        &[
            (ROOT_REG, &converters_registry(".")),
            ("testdata/sheet/twice.txtar", &resolve_via_twice()),
        ],
    );
    let once = write_tree(&files);
    let r = strip_in(&once.path, "", &[]);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "strip exited {}, printing:\n{}{}",
        r.code,
        r.stdout,
        r.stderr
    );
    assert!(
        archive::parse(at(&tree(&once.path), "testdata/sheet/twice.txtar").as_bytes())
            .section("via/resolve/go/sheet/A1")
            .is_none(),
        "strip left via/resolve/go/sheet/A1, a section of no case"
    );

    let top = write_tree(&with(
        &files,
        &[
            ("testdata/sheet/twice.txtar", ""),
            ("testdata/sheet/old/twice.txtar", &resolve_via_twice()),
        ],
    ));
    let r = strip_in(&top.path, "", &[]);
    for reg in [ROOT_REG, FORMAT_REG, ABC_REG] {
        assert!(
            r.stdout.contains(&format!("{reg}{KEPT}")),
            "strip printed no line keeping {reg}:\n{}",
            r.stdout
        );
    }
    let re = Regex::new(
        r"(?m)^testdata/sheet/old/twice\.txtar: left as it was: .*, so it is no input\. Move it into a corpus's directory, or delete it, then run hypercase strip(.*) again\.$",
    )
    .expect("a regexp");
    let args: Vec<&str> = match re.captures(&r.stdout) {
        Some(m) if r.code == 1 => m
            .get(1)
            .map_or("", |g| g.as_str())
            .split_whitespace()
            .collect(),
        _ => panic!(
            "strip exited {}, printing no line that leaves testdata/sheet/old/twice.txtar and says to run strip again:\n{}{}",
            r.code, r.stdout, r.stderr
        ),
    };
    let old = fs::join(&[top.path.as_str(), "testdata", "sheet", "old", "twice.txtar"]);
    let moved = fs::join(&[top.path.as_str(), "testdata", "sheet", "twice.txtar"]);
    osfs::rename(&old, &moved).unwrap_or_else(|err| panic!("{err}"));
    osfs::remove(&fs::dir(&old)).unwrap_or_else(|err| panic!("{err}"));
    let again = strip_in(&top.path, "", &args);
    assert!(
        again.code == 0 && again.stderr.is_empty() && again.stdout.ends_with(NEXT_LINE),
        "hypercase strip {} exited {}, printing:\n{}{}",
        args.join(" "),
        again.code,
        again.stdout,
        again.stderr
    );
    same_tree(&top.path, &tree(&once.path));
}

/// Go: TestStripFailedRemoval. A registry whose removal fails is left in
/// place and listed, and so is the registry that records the root-package
/// check of its language, so that strip run again finds the check. The
/// others are removed, and strip exits 1. The removal is made to fail by
/// putting a directory with a file in it where the registry was, the first
/// time strip holds the lock, which is for the first archive it strips,
/// testdata/csv/prices.txtar, before it removes any registry. So the test
/// sets a hook, which is its thread's.
#[test]
fn test_strip_failed_removal() {
    let files = strip_module();
    let top = write_tree(&files);
    let reg = fs::join(&[top.path.as_str(), FORMAT_REG]);
    let hook: hooks::StepHook = {
        let reg = reg.clone();
        Rc::new(move |step: &str| {
            if step != "locked" || !walk::is_file(&reg) {
                return;
            }
            osfs::remove(&reg).unwrap_or_else(|err| panic!("{err}"));
            osfs::mkdir_all(&fs::join(&[reg.as_str(), "x"]), FileMode(0o755))
                .unwrap_or_else(|err| panic!("{err}"));
        })
    };
    let hook = set_hook(&hooks::MODIFY, hook);
    let r = strip_in(&top.path, "", &[]);
    drop(hook);
    assert!(
        r.code == 1 && r.stderr.is_empty(),
        "strip exited {}, with stderr {:?}",
        r.code,
        r.stderr
    );
    for line in [
        format!("{ROOT_REG}: {KEPT_CHECK}"),
        format!(
            "{FORMAT_REG}: left in place: removing it failed: remove {reg}: directory not empty. Fix what failed, then run hypercase strip again.\n"
        ),
    ] {
        assert!(
            r.stdout.contains(&line) && r.stdout.ends_with(NEXT_LINE),
            "strip printed:\n{}\nwhich lacks the line {line:?}, or doesn't end with the next step",
            r.stdout
        );
    }
    let got = tree(&top.path);
    assert!(
        got.get(ROOT_REG) == files.get(ROOT_REG),
        "{ROOT_REG} is removed or changed, and should be left as it was"
    );
    for p in [ABC_REG, "format/testdata/checks/formulas.txt"] {
        assert!(!got.contains_key(p), "{p} is left, and should be removed");
    }
}

/// What strip says of the registry it leaves in place because it left
/// another registry of its language, go here, after the registry's path.
const KEPT_CHECK: &str = "left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n";

/// The strip fixture as a strip with no flags leaves it. Go:
/// strippedModule.
fn stripped_module() -> BTreeMap<String, String> {
    with(&strip_module(), STRIPPED)
}

/// Go: TestStripFailedFindings. A package's findings file whose removal
/// fails keeps the package's registry, and the registry that records the
/// root-package check of its language, so that strip run again, as its line
/// says, finds the file and removes it, and then the registries. The
/// removal is made to fail by putting a directory with a file in it where
/// the findings file was, once strip holds the lock to remove it. Strip
/// removes the registries' packages' files in the registries' path order,
/// those that record the root-package check last, so that is the first time
/// it holds the lock once a/b/c's registry is gone. The test sets a hook,
/// which is its thread's.
#[test]
fn test_strip_failed_findings() {
    let files = strip_module();
    let top = write_tree(&files);
    let f = fs::join(&[
        top.path.as_str(),
        "format",
        "testdata",
        "checks",
        "formulas.txt",
    ]);
    let abc = fs::join(&[top.path.as_str(), ABC_REG]);
    let hook: hooks::StepHook = {
        let f = f.clone();
        Rc::new(move |step: &str| {
            if step != "locked" || walk::is_file(&abc) || !walk::is_file(&f) {
                return;
            }
            osfs::remove(&f).unwrap_or_else(|err| panic!("{err}"));
            osfs::mkdir_all(&fs::join(&[f.as_str(), "x"]), FileMode(0o755))
                .unwrap_or_else(|err| panic!("{err}"));
        })
    };
    let hook = set_hook(&hooks::MODIFY, hook);
    let r = strip_in(&top.path, "", &[]);
    drop(hook);
    let want = format!(
        "format/testdata/checks/formulas.txt: left in place: removing it failed: remove {f}: directory not empty. Fix what failed, then run hypercase strip again.\ntestdata/csv/prices.txtar: removed {} sections\n{ROOT_REG}: {KEPT_CHECK}{FORMAT_REG}: left in place, so that strip run again finds the findings files of its package that this run left.\ntestdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        section_count(PRICES_FULL) - section_count(PRICES_HAND),
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    assert!(
        r.code == 1 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    // tree reads files alone, so formulas.txt, a directory, is no file.
    same_tree(
        &top.path,
        &with(
            &stripped_module(),
            &[
                (ROOT_REG, at(&files, ROOT_REG)),
                (FORMAT_REG, at(&files, FORMAT_REG)),
            ],
        ),
    );

    // What failed is fixed, and strip run again.
    osfs::remove_all(&f).unwrap_or_else(|err| panic!("{err}"));
    osfs::write_file(
        &f,
        at(&files, "format/testdata/checks/formulas.txt").as_bytes(),
        FileMode(0o644),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    strip_ok(&top.path, "", NEXT_LINE, &[]);
    same_tree(&top.path, &stripped_module());
}

/// Puts a symbolic link in place of `rel`, under `top`, moving what it
/// replaces to shared/<name>.d. The link names `target`, relative to its
/// directory, or, for "", what it replaces. Where making the link fails, it
/// says the test is skipped, and returns false, and the test returns. Go:
/// linkIn, which skips the test then. [`unlink_in`] moves `rel` back, and
/// removes shared/ once it is empty.
#[must_use]
fn link_in(top: &str, rel: &str, target: &str) -> bool {
    let p = fs::join(&[top, rel]);
    let moved = fs::join(&[top, "shared", &format!("{}.d", fs::base(rel))]);
    osfs::mkdir_all(&fs::dir(&moved), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    osfs::rename(&p, &moved).unwrap_or_else(|err| panic!("{err}"));
    let mut target = target.to_owned();
    if target.is_empty() {
        target = osfs::rel(&fs::dir(&p), &moved).unwrap_or_else(|err| panic!("{err}"));
    }
    if let Err(err) = osfs::symlink(&target, &p) {
        eprintln!("skipped: making a symbolic link failed: {err}");
        return false;
    }
    true
}

/// Go: unlinkIn.
fn unlink_in(top: &str, rel: &str) {
    let p = fs::join(&[top, rel]);
    osfs::remove(&p).unwrap_or_else(|err| panic!("{err}"));
    osfs::rename(
        &fs::join(&[top, "shared", &format!("{}.d", fs::base(rel))]),
        &p,
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let shared = fs::join(&[top, "shared"]);
    let entries = osfs::read_dir(&shared).unwrap_or_else(|err| panic!("{err}"));
    if entries.is_empty() {
        osfs::remove(&shared).unwrap_or_else(|err| panic!("{err}"));
    }
}

/// Go: TestStripLinks. Nothing under the corpus root's testdata/ is a
/// symbolic link, so one there fails strip, exit 1, before it removes
/// anything, the registries included, whatever it names: a corpus's
/// directory, an archive, testdata/checks/, nothing or itself. A link in
/// place of testdata/hypercase/, the repository's registries at its top,
/// fails strip as a failure to read the registries. test_strip_testdata_link
/// covers testdata/ itself.
#[test]
fn test_strip_links() {
    const ONE: &str = ". Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n";
    // Each link's path and target, where a target of "" names what the
    // link replaces.
    let table: [(&[(&str, &str)], String); 7] = [
        (
            &[("testdata/sheet", "")],
            format!(
                "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"
            ),
        ),
        (
            &[("testdata/sheet/twice.txtar", "")],
            format!(
                "hypercase strip: testdata/ holds no symbolic links: testdata/sheet/twice.txtar is one{ONE}"
            ),
        ),
        (
            &[("testdata/checks", "")],
            format!(
                "hypercase strip: testdata/ holds no symbolic links: testdata/checks is one{ONE}"
            ),
        ),
        (
            &[("testdata/hypercase", "")],
            "hypercase strip: reading the repository's registries failed: testdata/hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again.\n".to_owned(),
        ),
        (
            &[("testdata/sheet", "../shared/missing")],
            format!(
                "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"
            ),
        ),
        (
            &[("testdata/sheet", "sheet")],
            format!(
                "hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"
            ),
        ),
        (
            &[("testdata/csv", ""), ("testdata/sheet", "")],
            "hypercase strip: testdata/ holds no symbolic links: testdata/csv and testdata/sheet are links. Nothing was removed.\nRemove each, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n".to_owned(),
        ),
    ];
    for (links, want) in &table {
        let files = strip_module();
        let top = write_tree(&files);
        for (rel, target) in *links {
            if !link_in(&top.path, rel, target) {
                return;
            }
        }
        strip_fails(&top.path, "", 1, &[], &[want.as_str()]);
        for (rel, _) in *links {
            unlink_in(&top.path, rel);
        }
        same_tree(&top.path, &files);
    }
}

/// Go: TestStripTestdataLink. A symbolic link in place of the corpus
/// root's testdata/ fails strip, exit 1, before it reads anything through
/// it, whatever the link names: a directory, nothing, itself or a file.
/// That is so at a corpus root and below one, with --root and without, and
/// the line that says to run strip again names --root where strip run
/// without it would find another corpus root, or none. The repository's
/// registries are in its testdata/, which no reader reads through a link,
/// so a link in place of it fails strip of any corpus root, found or named
/// with --root, as a failure to read the registries. With no registry once
/// the link is gone, strip run again says that none names a corpus root.
#[test]
fn test_strip_testdata_link() {
    const LINKED_REGISTRIES: &str = "testdata is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it";
    let found = format!(
        "hypercase strip: reading the repository's registries failed: {LINKED_REGISTRIES}. Nothing was removed.\nFix what failed, then run hypercase strip again.\n"
    );
    let linked_root = |again: &str| {
        format!(
            "hypercase strip: testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none. Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run {again}\n"
        )
    };
    let table: [(&str, &str, &[&str], String); 7] = [
        ("testdata", "", &[], found.clone()),
        (
            "testdata",
            "",
            &["--root", "."],
            linked_root("hypercase strip --root . again."),
        ),
        (
            "testdata",
            "",
            &["--root", "step09"],
            format!(
                "hypercase strip: reading the registries of the corpus root step09 failed: {LINKED_REGISTRIES}. Nothing was removed.\nFix what failed, then run hypercase strip --root step09 again.\n"
            ),
        ),
        ("testdata", "a/b/c", &[], found.clone()),
        (
            "step09/testdata",
            "step09",
            &[],
            linked_root("hypercase strip again."),
        ),
        (
            "step09/testdata",
            "step09",
            &["--root", "."],
            linked_root("hypercase strip again."),
        ),
        (
            "step09/testdata",
            "",
            &["--root", "step09"],
            linked_root("hypercase strip --root step09 again."),
        ),
    ];
    let mut subtests: Vec<(String, Box<dyn FnOnce() + '_>)> = Vec::new();
    for (link, dir, args, want) in &table {
        for names in ["a directory", "nothing", "itself", "a file"] {
            let mut by = vec!["hypercase strip"];
            by.extend_from_slice(args);
            let name = format!(
                "{link} naming {names}, from {}, by {}",
                fs::join(&[".", dir]),
                by.join(" ")
            );
            subtests.push((
                name,
                Box::new(move || {
                    let files = strip_module();
                    let top = write_tree(&files);
                    let target = match names {
                        "a directory" => String::new(),
                        "nothing" => "missing".to_owned(),
                        "itself" => "testdata".to_owned(),
                        _ => {
                            let from = fs::dir(&fs::join(&[top.path.as_str(), link]));
                            let manifest = fs::join(&[top.path.as_str(), MANIFEST.rust]);
                            osfs::rel(&from, &manifest).unwrap_or_else(|err| panic!("{err}"))
                        }
                    };
                    if !link_in(&top.path, link, &target) {
                        return;
                    }
                    strip_fails(&fs::join(&[top.path.as_str(), dir]), "", 1, args, &[want]);
                    unlink_in(&top.path, link);
                    same_tree(&top.path, &files);
                }),
            ));
        }
    }
    let found = &found;
    subtests.push((
        "testdata naming a directory, with no testdata/hypercase/".to_owned(),
        Box::new(move || {
            let files = files(&[("testdata/sheet/twice.txtar", TWICE_FULL)]);
            let top = write_tree(&files);
            if !link_in(&top.path, "testdata", "") {
                return;
            }
            strip_fails(&top.path, "", 1, &[], &[found]);
            unlink_in(&top.path, "testdata");
            same_tree(&top.path, &files);
            strip_fails(&top.path, "", 1, &[], &[NO_ROOT]);
        }),
    ));
    cases(subtests);
}

/// Go: TestStripRootPastLink. Strip reads the testdata/ of the corpus root
/// it names, and the repository's, where the registries are, and no
/// others, so a symbolic link in place of another directory's testdata/
/// fails nothing: from a/b/c, by --root ../../../step09, with the testdata/
/// of a/b/c a link to a directory, to nothing, to itself or to a file,
/// strip strips step09 and leaves the link and its target as they were.
#[test]
fn test_strip_root_past_link() {
    let out = format!(
        "testdata/sheet/twice.txtar: removed {} sections\n{NEXT_LINE}",
        section_count(TWICE_FULL) - section_count(TWICE_HAND)
    );
    let manifest = format!("../../../{}", MANIFEST.rust);
    let table = [
        ("a directory", ""),
        ("nothing", "missing"),
        ("itself", "testdata"),
        ("a file", manifest.as_str()),
    ];
    let out = &out;
    cases(table.iter().map(|&(names, target)| {
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let files = with(
                &strip_module(),
                &[(
                    "a/b/c/testdata/notes.txt",
                    "Not under a corpus root's testdata/.\n",
                )],
            );
            let top = write_tree(&files);
            if !link_in(&top.path, "a/b/c/testdata", target) {
                return;
            }
            strip_ok(&top.path, "a/b/c", out, &["--root", "../../../step09"]);
            match osfs::lstat(&fs::join(&[top.path.as_str(), "a/b/c/testdata"])) {
                Err(err) => panic!("a/b/c/testdata is gone after strip: {err}"),
                Ok(fi) => assert!(
                    (fi.mode() & FileMode::SYMLINK).0 != 0,
                    "a/b/c/testdata is no symbolic link after strip"
                ),
            }
            unlink_in(&top.path, "a/b/c/testdata");
            same_tree(
                &top.path,
                &with(
                    &files,
                    &[
                        ("step09/testdata/sheet/twice.txtar", TWICE_HAND),
                        (STEP09_REG, ""),
                    ],
                ),
            );
        });
        (names.to_owned(), f)
    }));
}

/// Go: TestStripHarnessLink. A symbolic link in place of the testdata/ of
/// a harness, format, which is no corpus root's, fails nothing when strip
/// runs from the corpus root: strip removes the harness's findings file
/// through the link, in its target, and leaves the link (#57).
#[test]
fn test_strip_harness_link() {
    let files = strip_module();
    let top = write_tree(&files);
    if !link_in(&top.path, "format/testdata", "") {
        return;
    }
    strip_ok(&top.path, "", &(both_removed() + NEXT_LINE), &[]);
    let fi = osfs::lstat(&fs::join(&[top.path.as_str(), "format", "testdata"]));
    assert!(
        fi.as_ref()
            .is_ok_and(|fi| (fi.mode() & FileMode::SYMLINK).0 != 0),
        "format/testdata is no symbolic link after strip: {:?}",
        fi.err()
    );
    unlink_in(&top.path, "format/testdata");
    same_tree(&top.path, &stripped_module());
}

/// Go: TestStripRegistryUnread. A registry's file that can't be read fails
/// strip, which names it, and nothing is written: a directory in its
/// place, and a file with no permissions.
#[test]
fn test_strip_registry_unread() {
    let in_place = format!("{ROOT_REG}/x");
    let files = with(&strip_module(), &[(ROOT_REG, ""), (&in_place, "x\n")]);
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            "hypercase strip: testdata/hypercase/go/..json can't be read as a registry: it is no registry's file: a registry is a regular file, named by its package's path from the repository's top, each / written ~, then .json. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
        ],
    );
    same_tree(&top.path, &files);

    let files = strip_module();
    let top = write_tree(&files);
    let reg = fs::join(&[top.path.as_str(), ROOT_REG]);
    osfs::chmod(&reg, FileMode(0)).unwrap_or_else(|err| panic!("{err}"));
    let _restore = Chmod(reg.clone(), 0o644);
    if osfs::read_file(&reg).is_ok() {
        eprintln!(
            "skipped: a file with no permissions reads here, as it does for root, so no read fails on it"
        );
        return;
    }
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            "hypercase strip: reading the repository's registries failed: reading testdata/hypercase/go/..json: permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n",
        ],
    );
    osfs::chmod(&reg, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
    same_tree(&top.path, &files);
}

/// Go: TestStripUnreadTestdata. A directory under the corpus root's
/// testdata/ that can't be read fails strip's walk for archives, and strip
/// exits 1 having removed nothing, as reading the corpus root's testdata/
/// fails.
#[test]
fn test_strip_unread_testdata() {
    let files = with(
        &strip_module(),
        &[("testdata/sheet/old/y.txtar", "A1 is 3.\n")],
    );
    let top = write_tree(&files);
    let locked = fs::join(&[top.path.as_str(), "testdata", "sheet", "old"]);
    osfs::chmod(&locked, FileMode(0)).unwrap_or_else(|err| panic!("{err}"));
    let _restore = Chmod(locked.clone(), 0o755);
    if osfs::read_dir(&locked).is_ok() {
        eprintln!(
            "skipped: a directory with no permissions reads here, as it does for root, so no walk fails on it"
        );
        return;
    }
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            "hypercase strip: reading testdata failed: ",
            "permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n",
        ],
    );
    osfs::chmod(&locked, FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    same_tree(&top.path, &files);
}

/// Go: TestStripUnreadFindings. A package whose testdata/checks/ can't be
/// read, a file in its place, keeps its registry, and the registry that
/// records the root-package check of its language, so that strip run again,
/// once it is a directory, removes the findings files in it, and then the
/// registries.
#[test]
fn test_strip_unread_findings() {
    let files = with(
        &strip_module(),
        &[
            ("format/testdata/checks/formulas.txt", ""),
            ("format/testdata/checks/notes.md", ""),
            ("format/testdata/checks", "not a directory\n"),
        ],
    );
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    const LINE: &str = "format/testdata/checks: left as it was: reading it failed: ";
    const FIX: &str = ". Fix what failed, then run hypercase strip again.\n";
    const KEPT_FINDINGS: &str = "testdata/hypercase/go/format.json: left in place, so that strip run again finds the findings files of its package that this run left.\n";
    assert!(
        r.code == 1
            && r.stderr.is_empty()
            && r.stdout.contains(LINE)
            && r.stdout.contains(FIX)
            && r.stdout.contains(KEPT_FINDINGS)
            && r.stdout.contains(&format!("{ROOT_REG}: {KEPT_CHECK}"))
            && r.stdout.ends_with(NEXT_LINE),
        "strip exited {}, with stderr {:?}, and printed:\n{}",
        r.code,
        r.stderr,
        r.stdout
    );
    same_tree(
        &top.path,
        &with(
            &stripped_module(),
            &[
                (ROOT_REG, at(&files, ROOT_REG)),
                (FORMAT_REG, at(&files, FORMAT_REG)),
                (
                    "format/testdata/checks",
                    at(&files, "format/testdata/checks"),
                ),
                ("format/testdata/checks/notes.md", ""),
            ],
        ),
    );

    let checks = fs::join(&[top.path.as_str(), "format", "testdata", "checks"]);
    osfs::remove(&checks).unwrap_or_else(|err| panic!("{err}"));
    osfs::mkdir_all(&checks, FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
    osfs::write_file(
        &fs::join(&[checks.as_str(), "formulas.txt"]),
        b"sheet/twice A1 =B1*2\n",
        FileMode(0o644),
    )
    .unwrap_or_else(|err| panic!("{err}"));
    strip_ok(&top.path, "", NEXT_LINE, &[]);
    same_tree(
        &top.path,
        &with(
            &stripped_module(),
            &[("format/testdata/checks/notes.md", "")],
        ),
    );
}

/// Go: TestStripToys. On a copy of the walkthrough's toy workspace,
/// stripping each of its corpus roots, then running the update over the
/// whole workspace until it changes nothing, gives back every file as it
/// was. Stale files a person left are gone: a removed suite's sections, in
/// an archive of each root, and a findings file no check writes. The toy's
/// known gaps keep their committed files.
///
/// The update builds the toy, and every crate it depends on, in the copy's
/// target directory of its own, and the copy's report tests build the
/// hypercase command in another, so the test takes minutes and gigabytes of
/// temp disk, and takes its turn with the other tests that copy the toy
/// ([`TOY_TURN`]).
#[test]
fn test_strip_toys() {
    let toy = toy_copy();
    let dir = toy.dir.as_str();
    let regs = fs::join(&[toy.top.as_str(), REGISTRIES]);
    let (want, want_regs) = (tree(dir), tree(&regs));
    let roots = corpus_roots(&toy.top);

    let mut stale = files(&[("step06/testdata/checks/gone.txt", "sheet/twice gone\n")]);
    for r in &roots {
        let p = format!("{r}/testdata/sheet/twice.txtar");
        let data = format!(
            "{}-- out/gone/{}/outcome --\npassed\n",
            at(&want, &p),
            LANG.rust
        );
        stale.insert(p, data);
    }
    for (p, data) in &stale {
        let full = fs::join(&[dir, p]);
        osfs::mkdir_all(&fs::dir(&full), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        osfs::write_file(&full, data.as_bytes(), FileMode(0o644))
            .unwrap_or_else(|err| panic!("{err}"));
    }
    strip_toy(dir, &roots);
    let stripped = tree(dir);
    let left = tree(&regs);
    assert!(
        left.is_empty(),
        "strip left the registries {:?}",
        left.keys().collect::<Vec<_>>()
    );
    let negative = "step04/testdata/sheet/negative.txtar";
    let (got, w) = (at(&stripped, negative), at(&want, negative));
    assert!(
        got == w,
        "strip changed step04's negative.txtar, whose only update-written case is a known gap (-want +got):\n{}",
        diff::lines(w.as_bytes(), got.as_bytes())
    );

    let mut pass = 1;
    loop {
        let before = tree(&toy.top);
        toy.cargo(&[(SHEETS_VAR, "1")], &["test", "--workspace"]);
        if tree(&toy.top) == before {
            break;
        }
        assert!(
            pass != 5,
            "the update still changes files after {pass} passes"
        );
        pass += 1;
    }
    same_tree(dir, &want);
    same_tree(&regs, &want_regs);
}

/// Go: TestStripToysReportFirst. On a copy of the walkthrough's toy
/// workspace, with each of its corpus roots stripped, the report tests, run
/// in the update before the packages that write prices' calc sections back,
/// write every report as it was. A report test copies its corpus root as it
/// finds it, and in the update of the whole workspace, the other packages
/// over the root write their sections back while it runs (#74). The report
/// tests run twice, each time with the committed reports removed: first
/// alone, with every corpus stripped, then after the update of their own
/// packages alone, as cargo test --workspace can order them, where
/// prices.txtar holds its own package's sections and none of calc's, which
/// each root's cli package writes.
///
/// Go runs a package's TestReport, of its report_test.go, with go test
/// -run=^TestReport$, and its TestCorpus so, which is of corpus_test.go in
/// the walkthrough's steps and of evaluate_test.go in the tutorial's. Here
/// each is the package's test target of that file's name, report_test,
/// corpus_test or evaluate_test, as the toy's packages name a Go test
/// file's port. Go names each package by its directory, and cargo takes
/// the name its manifest gives it, as tutorial-step09 for tutorial/step09.
/// A report test is report_test's test_report, which cargo test selects
/// with --exact, as Go's ^TestReport$ selects TestReport and not the
/// file's TestCommit.
#[test]
fn test_strip_toys_report_first() {
    let toy = toy_copy();
    let dir = toy.dir.as_str();
    let want = tree(dir);
    strip_toy(dir, &corpus_roots(&toy.top));
    let mut reports: Vec<&str> = Vec::new();
    let mut pkgs: Vec<&str> = Vec::new();
    for p in want.keys() {
        if p.ends_with("/testdata/report.txt") || p.ends_with("/testdata/report.html") {
            reports.push(p.as_str());
            let pkg = p
                .split_once("/testdata/")
                .map_or(p.as_str(), |(pkg, _)| pkg);
            if !pkgs.contains(&pkg) {
                pkgs.push(pkg);
            }
        }
    }
    assert!(!reports.is_empty(), "the toy commits no report");
    let names: Vec<String> = pkgs.iter().map(|pkg| package_name(&want, pkg)).collect();
    let update = [(SHEETS_VAR, "1")];
    // cargo test's arguments that run the test targets `tests` of each of
    // the packages, each of which has one of them: Go's go test
    // -run=^TestX$ over them.
    let targets = |tests: &[&'static str]| {
        let mut args = vec!["test"];
        for name in &names {
            args.extend(["-p", name.as_str()]);
        }
        for t in tests {
            args.extend(["--test", *t]);
        }
        args
    };
    let reports_first = |state: &str| {
        for p in &reports {
            osfs::remove(&fs::join(&[dir, p])).unwrap_or_else(|err| panic!("{err}"));
        }
        let mut args = targets(&["report_test"]);
        args.extend(["--", "--exact", "test_report"]);
        let out = toy.cargo(&update, &args);
        // Each package's report_test binary prints how many tests it runs,
        // and one that has no test_report runs none, and passes.
        let running: Vec<&str> = out.lines().filter(|l| l.starts_with("running ")).collect();
        assert!(
            running == vec!["running 1 test"; names.len()],
            "{state}, cargo {} printed {running:?}, where each of the {} packages' report_test is to run test_report alone",
            args.join(" "),
            names.len()
        );
        let got = tree(dir);
        let mut errs = Vec::new();
        for &p in &reports {
            match got.get(p) {
                None => errs.push(format!("{state}, the report tests didn't write {p}")),
                Some(g) if g != at(&want, p) => errs.push(format!(
                    "{state}, {p} differs (-want +got):\n{}",
                    diff::lines(at(&want, p).as_bytes(), g.as_bytes())
                )),
                Some(_) => {}
            }
        }
        assert!(errs.is_empty(), "{}", errs.join("\n"));
    };

    reports_first("With every corpus stripped");
    toy.cargo(&update, &targets(&["corpus_test", "evaluate_test"]));
    let files = tree(dir);
    for pkg in &pkgs {
        let p = format!("{pkg}/testdata/sheet/prices.txtar");
        let a = archive::parse(at(&files, &p).as_bytes());
        let (own_name, calc_name) = (
            format!("out/evaluate/{}/outcome", LANG.rust),
            format!("out/calc/{}/outcome", LANG.rust),
        );
        let own = a.section(&own_name).is_some();
        let calc = a.section(&calc_name).is_some();
        assert!(
            own && !calc,
            "after the update of {} alone, {p} holds {own_name}: {own}, and {calc_name}: {calc}, where the report tests are to find the first and not the second",
            pkgs.join(" ")
        );
    }
    reports_first("After the update of the report tests' own packages alone");
}

/// The name of the package whose directory is `pkg` in the toy's `files`,
/// as its manifest gives it.
fn package_name(files: &BTreeMap<String, String>, pkg: &str) -> String {
    let manifest = format!("{pkg}/Cargo.toml");
    manifest_name(at(files, &manifest))
        .unwrap_or_else(|| panic!("{manifest} names no package"))
        .to_owned()
}

/// The name the package table of `manifest` gives, from the table's header
/// to the next header: the basic string of its key name, which a comment
/// can follow. None where the manifest has no such key.
fn manifest_name(manifest: &str) -> Option<&str> {
    let mut in_package = false;
    for line in manifest.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            let header = line.split_once('#').map_or(line, |(h, _)| h).trim_end();
            in_package = header == "[package]";
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if in_package && key.trim_end() == "name" {
            return value
                .trim_start()
                .strip_prefix('"')?
                .split_once('"')
                .map(|(name, _)| name);
        }
    }
    None
}

/// The package's name is its package table's, wherever the table is in the
/// manifest, with or without spaces around the =, with a comment after it
/// or after the table's header, and never another table's name.
#[test]
fn test_manifest_name() {
    let mut errs = Vec::new();
    for (manifest, want) in [
        ("[package]\nname = \"step09\"\n", Some("step09")),
        ("[package]\nname=\"step09\"\n", Some("step09")),
        (
            "[package]\nname = \"step09\" # the step's\n\n[[test]]\nname = \"corpus_test\"\n",
            Some("step09"),
        ),
        (
            "[[test]]\nname = \"corpus_test\"\n\n[package]\nname = \"step09\"\n",
            Some("step09"),
        ),
        (
            "# The step.\n[package] # its package\nversion = \"0.0.0\"\nname = \"step09\"\n",
            Some("step09"),
        ),
        ("[lib]\nname = \"step09\"\n", None),
        (
            "[package]\nversion = \"0.0.0\"\n\n[lib]\nname = \"step09\"\n",
            None,
        ),
    ] {
        let got = manifest_name(manifest);
        if got != want {
            errs.push(format!("{manifest:?} names {got:?}, want {want:?}"));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// A copy of the walkthrough's toy, whose directory in the copy is `dir`,
/// with what its cargo runs take: their environment, and the cargo that
/// runs them. Go: what toyCopy returns.
struct Toy {
    /// The copy's top, the top of a git repository.
    top: String,
    dir: String,
    env: Vec<(String, String)>,
    cargo: String,
    _top: TempDir,
    /// The test's turn with the toy. Declared after the temp dir, it is
    /// dropped after it, so that the next test's copy starts once this one
    /// is removed.
    _turn: MutexGuard<'static, ()>,
}

/// Lets one test at a time copy the toy. Each copy builds the toy, and
/// every crate it depends on, in a target directory of its own, gigabytes
/// of temp disk, so the tests that copy it take turns, and the most temp
/// disk they take at once is one copy's. The lock guards no data, so a test
/// that panicked in its turn leaves the next nothing to distrust. Go's
/// copies run at once, and share go's build cache.
static TOY_TURN: Mutex<()> = Mutex::new(());

impl Toy {
    /// Runs cargo in the toy with `extra` added to its environment, fails
    /// the test unless cargo exits 0, and returns what cargo printed to its
    /// stdout, where the test binaries it runs print. Go: the goCmd
    /// function that toyCopy returns.
    #[track_caller]
    fn cargo(&self, extra: &[(&str, &str)], args: &[&str]) -> String {
        let out = Command::new(&self.cargo)
            .args(args)
            .current_dir(&self.dir)
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .envs(extra.iter().copied())
            .output()
            .unwrap_or_else(|err| panic!("cargo {}: {err}", args.join(" ")));
        assert!(
            out.status.success(),
            "cargo {}: {}\n{}{}",
            args.join(" "),
            out.status,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).expect("cargo's stdout is UTF-8")
    }
}

/// Copies the walkthrough's toy workspace, in the test's turn with it
/// ([`TOY_TURN`]), and returns the copy. Each cargo run there has a target
/// directory of its own, in the copy's temp dir, and the environment
/// [`toy_env`] gives, with what `extra` adds. Its cargo is the one that
/// runs this test, which Cargo names by CARGO, or else the cargo on PATH.
/// Go: toyCopy, whose go runs leave out GOFLAGS too, and set GOWORK=off,
/// which Cargo has no counterpart of.
///
/// The toy's manifest takes hypercase and the crates beside it by paths
/// from the toy, rust/crates/hypercase/walkthrough/sheets in the
/// repository, whose root is the workspace root of hypercase's crates, as
/// Go's toy replaces hypercase by ../.., hypercase's own module. So the toy
/// is copied to its place in a copy of the repository, by
/// [`copy_workspace`], the top of a git repository, as its .git directory
/// makes it, with the registries of the toy's packages at its top.
fn toy_copy() -> Toy {
    let turn = TOY_TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let ws = osfs::abs(&fs::join(&[env!("CARGO_MANIFEST_DIR"), "..", "..", ".."]))
        .unwrap_or_else(|err| panic!("{err}"));
    let toy = fs::join(&["rust", "crates", "hypercase", "walkthrough", "sheets"]);
    let top = TempDir::new();
    let copy = fs::join(&[top.path.as_str(), "workspace"]);
    copy_workspace(&ws, &copy, &toy).unwrap_or_else(|err| panic!("{err}"));
    osfs::mkdir(&fs::join(&[copy.as_str(), ".git"]), FileMode(0o755))
        .unwrap_or_else(|err| panic!("{err}"));
    for (p, data) in toy_registries_at(&ws) {
        let full = fs::join(&[copy.as_str(), &p]);
        osfs::mkdir_all(&fs::dir(&full), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        osfs::write_file(&full, &data, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
    }
    let target = fs::join(&[top.path.as_str(), "target"]);
    Toy {
        top: copy.clone(),
        dir: fs::join(&[copy.as_str(), &toy]),
        env: toy_env(std::env::vars(), &target),
        cargo: std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()),
        _top: top,
        _turn: turn,
    }
}

/// The toy's workspace, by its slash path from the top of this repository.
/// Go: toyAt.
const TOY_AT: &str = "rust/crates/hypercase/walkthrough/sheets";

/// The files of the harness directories of the toy's packages in the
/// repository whose top is `ws`, their registries among them, by their
/// slash paths from there. Go: toyRegistriesAt.
fn toy_registries_at(ws: &str) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let regs = fs::join(&[ws, REGISTRIES]);
    for l in osfs::read_dir(&regs).unwrap_or_else(|err| panic!("{err}")) {
        let dir = fs::join(&[regs.as_str(), l.name()]);
        for e in osfs::read_dir(&dir).unwrap_or_else(|err| panic!("{err}")) {
            let Some(pkg) = root::package_of_harness_dir(e.name()) else {
                continue;
            };
            if !format!("{}/", pkg.dir()).starts_with(&format!("{TOY_AT}/")) {
                continue;
            }
            let dir = fs::join(&[REGISTRIES, l.name(), e.name()]);
            fs::walk_dir(&osfs::dir_fs(ws), &dir, &mut |p, d, err| {
                if let Some(err) = err {
                    return Err(err);
                }
                if d.is_some_and(|d| d.is_dir()) {
                    return Ok(Step::Continue);
                }
                files.insert(p.to_owned(), osfs::read_file(&fs::join(&[ws, p]))?);
                Ok(Step::Continue)
            })
            .unwrap_or_else(|err| panic!("{err}"));
        }
    }
    files
}

/// The variable that names a directory for the toy's report tests to keep
/// their scratch repository in: reporttest's KEEP, of the toy's workspace,
/// which this crate doesn't depend on.
const REPORTTEST_KEEP: &str = "REPORTTEST_KEEP";

/// The environment of the toy's cargo runs: `vars`, this process's, with
/// CARGO_TARGET_DIR set to `target`, and without PWD, the update variables,
/// the toy's and the command's own, and two variables that would take what
/// the copy's tests write out of the copy: hypercase's record stream, which
/// they would add their records to, and [`REPORTTEST_KEEP`], whose
/// directory the first report test would make, and each later one fail on.
fn toy_env(vars: impl Iterator<Item = (String, String)>, target: &str) -> Vec<(String, String)> {
    let dropped = [
        "PWD",
        "CARGO_TARGET_DIR",
        SHEETS_VAR,
        GOLDEN_VAR,
        records::ENV,
        REPORTTEST_KEEP,
    ];
    let mut env: Vec<(String, String)> = vars
        .filter(|(k, _)| !dropped.contains(&k.as_str()))
        .collect();
    env.push(("CARGO_TARGET_DIR".to_owned(), target.to_owned()));
    env
}

/// The toy's cargo runs take every variable of this process's environment
/// but PWD, CARGO_TARGET_DIR, the update variables, the record stream and
/// [`REPORTTEST_KEEP`], and CARGO_TARGET_DIR names the copy's own target
/// directory. reporttest's KEEP is the variable [`REPORTTEST_KEEP`] names.
#[test]
fn test_toy_env() {
    let vars = [
        ("PATH", "/bin"),
        ("PWD", "/here"),
        ("CARGO_TARGET_DIR", "/elsewhere"),
        (SHEETS_VAR, "1"),
        (GOLDEN_VAR, "1"),
        (records::ENV, "/records"),
        (REPORTTEST_KEEP, "/keep"),
        ("HOME", "/home"),
    ];
    let got = toy_env(
        vars.iter().map(|&(k, v)| (k.to_owned(), v.to_owned())),
        "/copy/target",
    );
    let want: Vec<(String, String)> = [
        ("PATH", "/bin"),
        ("HOME", "/home"),
        ("CARGO_TARGET_DIR", "/copy/target"),
    ]
    .iter()
    .map(|&(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    assert_eq!(got, want);

    let lib = fs::join(&[
        env!("CARGO_MANIFEST_DIR"),
        "..",
        "hypercase",
        "walkthrough",
        "sheets",
        "internal",
        "reporttest",
        "src",
        "lib.rs",
    ]);
    let src = osfs::read_file(&lib).unwrap_or_else(|err| panic!("{err}"));
    let keep = format!("pub const KEEP: &str = \"{REPORTTEST_KEEP}\";");
    assert!(
        String::from_utf8_lossy(&src).contains(&keep),
        "{lib} doesn't contain {keep}"
    );
}

/// Copies hypercase's repository at `ws`, the workspace root of its
/// crates, to `copy`, with the toy at `toy`, a path from `ws`. Outside the
/// toy, it leaves out what no build of the workspace reads, any of which
/// can change while it copies: a directory or file whose name starts with
/// . or _, as .git, the worktrees under .claude and an editor's swap file
/// do; a testdata directory, which the workspace's own tests write; and a
/// file that isn't a regular file, as a link, which may lead nowhere, as an
/// editor's lock file does. In the toy, it copies every file but a lock
/// file, and fails on one that isn't a regular file, which the strip tests
/// couldn't compare. In both, it leaves out the target/ directories, where
/// cargo writes its builds. Go: copyModule, which leaves out rust/ and
/// other modules' directories too, as no Go build reads them, where the
/// crates read files of the Go tree, as the brand and the page's style
/// sheet and script.
fn copy_workspace(ws: &str, copy: &str, toy: &str) -> Result<(), Error> {
    let ignored = |name: &str| name.starts_with('.') || name.starts_with('_');
    let in_toy = format!("{toy}{}", std::path::MAIN_SEPARATOR);
    osfs::walk_dir(ws, &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry the walk read");
        let rel = osfs::rel(ws, p)?;
        let toy_file = rel == toy || rel.starts_with(&in_toy);
        let name = d.name();
        if d.is_dir() {
            let skip = rel != "."
                && (name == ".git"
                    || name == "target"
                    || !toy_file && (ignored(name) || name == "testdata"));
            return Ok(if skip { Step::SkipDir } else { Step::Continue });
        }
        let regular = d.type_bits().is_regular();
        if name == ".git" || name == LOCK_FILE || !toy_file && (ignored(name) || !regular) {
            return Ok(Step::Continue);
        }
        if !regular {
            return Err(Error::new(format!(
                "{p} isn't a regular file, which the toy's copy can't compare"
            )));
        }
        let data = osfs::read_file(p)?;
        osfs::mkdir_all(&fs::join(&[copy, &fs::dir(&rel)]), FileMode(0o755))?;
        osfs::write_file(&fs::join(&[copy, &rel]), &data, FileMode(0o644))?;
        Ok(Step::Continue)
    })
}

/// Go: TestCopyModule. The copy leaves out, outside the toy, the files and
/// directories whose names start with . or _, the testdata/ directories and
/// what isn't a regular file, as a dangling link; and in and out of it, the
/// target/ directories and lock files. It keeps the rest, the toy's files
/// whose names start with . or _ and its testdata/ among them.
#[test]
fn test_copy_workspace() {
    let ws = write_tree(&files(&[
        (MANIFEST.rust, "[workspace]\n"),
        ("go.mod", "module example.com/m\n"),
        (".gitignore", "/target/\n"),
        ("internal/brand/hypercase.svg", "<svg/>\n"),
        ("internal/x/.x.go.swp", "swap\n"),
        ("internal/x/_x.go", "package x\n"),
        ("testdata/x.txt", "x\n"),
        ("_scratch/s.rs", "\n"),
        (".claude/worktrees/w/.git", "gitdir: /elsewhere\n"),
        (".claude/worktrees/w/target/w.rcgu.o", "o\n"),
        (".thresh/go.mod", "module thresh\n"),
        ("target/debug/deps/built.rcgu.o", "o\n"),
        ("rust/crates/c/Cargo.toml", "[package]\n"),
        ("rust/crates/c/src/lib.rs", "\n"),
        ("rust/toy/Cargo.toml", "[workspace]\n"),
        ("rust/toy/.keep", ""),
        ("rust/toy/_fixtures/f.txt", "f\n"),
        ("rust/toy/.hidden/h.txt", "h\n"),
        ("rust/toy/testdata/sheet.txt", "sheet\n"),
        (&format!("rust/toy/testdata/{LOCK_FILE}"), ""),
        ("rust/toy/target/debug/t.rcgu.o", "o\n"),
    ]));
    for (link, to) in [
        (".#run.go", "someone@host.1:2"),
        ("docs", "rust"),
        ("rust/crates/c/src/gone.rs", "removed"),
    ] {
        osfs::symlink(to, &fs::join(&[ws.path.as_str(), link]))
            .unwrap_or_else(|err| panic!("{link}: {err}"));
    }
    let top = TempDir::new();
    let copy = fs::join(&[top.path.as_str(), "workspace"]);
    copy_workspace(&ws.path, &copy, &fs::join(&["rust", "toy"]))
        .unwrap_or_else(|err| panic!("{err}"));
    let want = files(&[
        (MANIFEST.rust, "[workspace]\n"),
        ("go.mod", "module example.com/m\n"),
        ("internal/brand/hypercase.svg", "<svg/>\n"),
        ("rust/crates/c/Cargo.toml", "[package]\n"),
        ("rust/crates/c/src/lib.rs", "\n"),
        ("rust/toy/Cargo.toml", "[workspace]\n"),
        ("rust/toy/.keep", ""),
        ("rust/toy/_fixtures/f.txt", "f\n"),
        ("rust/toy/.hidden/h.txt", "h\n"),
        ("rust/toy/testdata/sheet.txt", "sheet\n"),
    ]);
    let got = tree(&copy);
    assert!(got == want, "the copy is {got:?}, want {want:?}");
    let lock = fs::join(&[copy.as_str(), "rust", "toy", "testdata", LOCK_FILE]);
    assert!(
        osfs::lstat(&lock).is_err(),
        "the copy has the lock file {lock}"
    );
}

/// Go: TestCopyModuleToyLink. A link in the toy, which the strip tests
/// couldn't compare, fails the copy, naming it.
#[test]
fn test_copy_workspace_toy_link() {
    let ws = write_tree(&files(&[
        (MANIFEST.rust, "[workspace]\n"),
        ("rust/toy/Cargo.toml", "[workspace]\n"),
        ("rust/toy/testdata/a.txtar", "a\n"),
    ]));
    let link = fs::join(&[ws.path.as_str(), "rust", "toy", "testdata", "b.txtar"]);
    osfs::symlink("a.txtar", &link).unwrap_or_else(|err| panic!("{err}"));
    let top = TempDir::new();
    let err = copy_workspace(&ws.path, &top.path, &fs::join(&["rust", "toy"]));
    let want = format!("{link} isn't a regular file");
    assert!(
        err.as_ref()
            .is_err_and(|err| err.to_string().contains(&want)),
        "copying a toy with a link: {err:?}, want an error naming the link"
    );
}

/// The toy's corpus roots, each a directory a registry at `top`, the top
/// of the toy's copy, names, sorted, by their slash paths from the toy's
/// directory. It fails the test unless there is more than one. Go:
/// corpusRoots.
fn corpus_roots(top: &str) -> Vec<String> {
    let named = registry::read_roots(&osfs::dir_fs(top)).unwrap_or_else(|err| panic!("{err:?}"));
    let mut roots: Vec<String> = Vec::new();
    for r in &named {
        let Some(rel) = r.dir().strip_prefix(&format!("{TOY_AT}/")) else {
            panic!(
                "a registry of the toy names the corpus root {}, outside the toy",
                r.dir()
            );
        };
        roots.push(rel.to_owned());
    }
    roots.sort();
    assert!(
        roots.len() >= 2,
        "the toy's corpus roots are {roots:?}, and it has more"
    );
    roots
}

/// Runs hypercase strip --root on each of `roots`, in the toy at `dir`, and
/// fails the test unless each exits 0 and says to run the toy's update
/// next. Go: stripToy.
#[track_caller]
fn strip_toy(dir: &str, roots: &[String]) {
    for r in roots {
        let res = strip_in(dir, "", &["--root", r]);
        let next = format!(
            "Next, run {SHEETS_VAR}=1 {} in {TOY_AT}, and again until nothing changes.\n",
            TEST_COMMAND.rust
        );
        assert!(
            res.code == 0 && res.stderr.is_empty() && res.stdout.ends_with(&next),
            "strip --root {r} exited {}, printing:\n{}{}",
            res.code,
            res.stdout,
            res.stderr
        );
    }
}
