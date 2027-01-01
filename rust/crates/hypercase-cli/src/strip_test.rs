// Ported from github.com/sdboyer/hypercase/cmd/hypercase/strip_test.go (4fe11265).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// As in main_test.rs, the fixtures are Cargo workspaces where Go's are Go
// modules, and the messages name what stands for Go's toolchain, as
// hypercase::toolchain says. A nested module's go.mod is a manifest with a
// workspace table here, and a link to the fixture's go.mod is a link to its
// manifest. A Go package's _test.go file is a package's tests here, by
// with_tests.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::mpsc;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use hypercase::archive::{self, Archive, InputId, LOCK_FILE, TestId};
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry::{
    self, Check, Flaw, INPUTS_ALL, Morphism, Output as Declared, Path, Perturbation, Registry,
    Suite, Type, TypeName, Update,
};
use hypercase::internal::root::{self, REGISTRIES};
use hypercase::internal::view::Problem;
use hypercase::internal::{diff, osfs, rootlock, subtree, tempwrite};
use hypercase::records;
use hypercase::toolchain::{LANG, MANIFEST, TEST_COMMAND, TEST_FILES};
use jenny::Error;
use jenny::fs::{self, FileMode, MapFs, Step};
use regex::Regex;

use crate::fixture_test::strings;
use crate::main_test::{
    Output, WORKSPACE_MANIFEST, cases, dir_at, marshal, module, reg_in, reg_path, run_in,
    stale_why, temp_dir, type_name, with_tests, write, writer_of,
};
use crate::usage_test::usage_of;
use crate::view_test::model;

// The strip fixture: a workspace at the top of a repository, whose corpus
// root is its root, with three packages over it, ., format and a/b/c, and
// a second corpus root, step09, with a package of its own. Over the corpus
// root ., the root package owns the suite evaluate, the file morphism
// import and the perturbations, looped and renamed of the sheets and
// padded of the CSVs; format owns the morphism resolve; and a/b/c owns
// nothing. step09's package owns evaluate, resolve, looped and renamed
// over step09. The archives are the sheets': twice, a sheet with a
// hand-written variant, cycle, and the variants of looped and renamed; and
// prices, a CSV that import makes a sheet of, with a hand-written variant,
// doubled, and the variant of padded. Each archive has only what people
// write. The files updates write for its hypercases are in the harness
// directory of the package whose update writes them, in the top's
// testdata/hypercase/go/, beside the package's registry, and the root
// package and format have the findings of a corpus check there too.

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

/// The types the strip fixture's morphisms go between: a sheet, which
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

/// An output declaration of the pattern, whose inputs are all the hypercase's.
fn output(pattern: &str, description: &str) -> Declared {
    Declared {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: INPUTS_ALL.to_owned(),
    }
}

/// A path from the corpus, through the morphisms.
fn path(corpus: &str, morphisms: &[&str]) -> Path {
    Path {
        corpus: corpus.to_owned(),
        morphisms: strings(morphisms),
    }
}

/// The strip fixture's flaw, which twice's variant cycle has, as the
/// registry of the package that owns it records it. Go: stripFlaws.
fn strip_flaws() -> Vec<Flaw> {
    vec![Flaw {
        name: "circular".to_owned(),
        description: "Some formula refers back to itself.".to_owned(),
    }]
}

/// The file morphism import, as the root package's registry records it.
/// Go: stripImport.
fn strip_import() -> Morphism {
    Morphism {
        name: "import".to_owned(),
        description: "Imports the CSV as a sheet.".to_owned(),
        input: strip_csv(),
        product: strip_sheet(),
        owned: true,
        file: true,
        corpora: strings(&["csv"]),
        paths: vec![path("csv", &[])],
        product_files: vec![output("sheet/*", "The sheet, a file for each value.")],
        ..Morphism::default()
    }
}

/// The morphism resolve, as format's registry records it. Go:
/// stripResolve.
fn strip_resolve() -> Morphism {
    Morphism {
        name: "resolve".to_owned(),
        description: "Resolves the sheet's references.".to_owned(),
        input: strip_sheet(),
        product: strip_graph(),
        owned: true,
        corpora: strings(&["sheet"]),
        paths: vec![path("sheet", &[])],
        outputs: vec![output("error.txt", "Why the sheet can't be resolved.")],
        ..Morphism::default()
    }
}

/// The suite evaluate, as the root package's registry records it. Go:
/// stripEvaluate.
fn strip_evaluate() -> Suite {
    Suite {
        name: "evaluate".to_owned(),
        description: "Evaluates the sheet.".to_owned(),
        consumes: strip_sheet(),
        corpora: strings(&["csv", "sheet"]),
        paths: vec![path("csv", &["import"]), path("sheet", &[])],
        probe: Some(false),
        outputs: vec![output("values.txt", "Each value of the sheet.")],
        ..Suite::default()
    }
}

/// The corpus type of the sheets, whose perturbations the package of the
/// registry that records it owns where `owned` says so. Go: stripSheets.
fn strip_sheets(owned: bool) -> Type {
    let perturbation = |name: &str, description: &str| Perturbation {
        name: name.to_owned(),
        description: description.to_owned(),
        owned,
        ..Perturbation::default()
    };
    Type {
        dir: "sheet".to_owned(),
        description: "A sheet.".to_owned(),
        r#type: strip_sheet(),
        perturbations: vec![
            perturbation("looped", "Makes A1 refer to itself."),
            perturbation("renamed", "Moves A1 and B1 to A2 and B2."),
        ],
    }
}

/// The registry of the package in `c`, a slash path from the repository's
/// top, the one package over the corpus root `c`, which owns the sheets'
/// perturbations, resolve, and evaluate over the sheets alone. Go:
/// soloRegistry.
fn solo_registry(c: &str) -> String {
    let evaluate = Suite {
        corpora: strings(&["sheet"]),
        paths: vec![path("sheet", &[])],
        ..strip_evaluate()
    };
    reg_in(
        c,
        &Registry {
            update: sheets_update(),
            root_package: true,
            flaws: strip_flaws(),
            types: vec![strip_sheets(true)],
            morphisms: vec![strip_resolve()],
            suites: vec![evaluate],
            ..Registry::default()
        },
    )
}

/// The files of a corpus root in `c`, a slash path from the repository's
/// top, with one package, whose registry [`solo_registry`] gives, and
/// twice, written in full, as [`harnessed`] takes it. Go: soloRoot.
fn solo_root(c: &str) -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([
        (reg_path(c), solo_registry(c)),
        (
            format!("{c}/testdata/sheet/twice.txtar"),
            TWICE_FULL.to_owned(),
        ),
    ]);
    with_tests(&mut files, c);
    files
}

/// A map of slash paths to file contents, from pairs.
fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(p, data)| ((*p).to_owned(), (*data).to_owned()))
        .collect()
}

/// The strip fixture's files, by slash path, with each archive written in
/// full, as [`harnessed`] takes it. Each package with a registry has tests,
/// by [`with_tests`], as the update writes a registry only for one. Go:
/// stripFiles.
fn strip_files() -> BTreeMap<String, String> {
    let csv = Type {
        dir: "csv".to_owned(),
        description: "A CSV export.".to_owned(),
        r#type: strip_csv(),
        perturbations: vec![Perturbation {
            name: "padded".to_owned(),
            description: "Pads each field with spaces.".to_owned(),
            owned: true,
            ..Perturbation::default()
        }],
    };
    let check = |name: &str, description: &str| Check {
        name: name.to_owned(),
        description: description.to_owned(),
        ..Check::default()
    };
    let root_reg = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            root_package: true,
            flaws: strip_flaws(),
            types: vec![csv, strip_sheets(true)],
            morphisms: vec![strip_import()],
            suites: vec![strip_evaluate()],
            checks: Some(vec![check("located", "Names each hypercase's input.")]),
            ..Registry::default()
        },
    );
    let format_reg = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            types: vec![strip_sheets(false)],
            morphisms: vec![strip_resolve()],
            checks: Some(vec![check("formulas", "Names each formula.")]),
            ..Registry::default()
        },
    );
    let abc_reg = reg_in(
        ".",
        &Registry {
            update: sheets_update(),
            ..Registry::default()
        },
    );
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (
            "testdata/sheet/twice.txtar".to_owned(),
            TWICE_FULL.to_owned(),
        ),
        (
            "testdata/csv/prices.txtar".to_owned(),
            PRICES_FULL.to_owned(),
        ),
        (reg_path("."), root_reg),
        (
            format!("{ROOT_HD}checks/located.txt"),
            "sheet/twice evaluate\n".to_owned(),
        ),
        (reg_path("format"), format_reg),
        (
            format!("{FORMAT_HD}checks/formulas.txt"),
            "sheet/twice A1 =B1*2\n".to_owned(),
        ),
        (reg_path("a/b/c"), abc_reg),
    ]);
    for dir in [".", "format", "a/b/c"] {
        with_tests(&mut files, dir);
    }
    files.extend(solo_root("step09"));
    files
}

/// The harness directories of the strip fixture's packages, by their slash
/// paths from the top, each ending in a slash. Go: rootHD, formatHD, abcHD
/// and step09HD, by harnessDir.
const ROOT_HD: &str = "testdata/hypercase/go/_top/";
const FORMAT_HD: &str = "testdata/hypercase/go/format/";
const ABC_HD: &str = "testdata/hypercase/go/a~b~c/";
const STEP09_HD: &str = "testdata/hypercase/go/step09/";

/// The harness directory of the Go package in `pkg`, a slash path from the
/// repository's top, by its slash path from there, ending in a slash. Go:
/// harnessDir.
fn harness_dir(pkg: &str) -> String {
    format!("{}/", fs::dir(&reg_path(pkg)))
}

/// The harness directories are those of [`harness_dir`].
#[test]
fn test_harness_dirs() {
    for (pkg, hd) in [
        (".", ROOT_HD),
        ("format", FORMAT_HD),
        ("a/b/c", ABC_HD),
        ("step09", STEP09_HD),
    ] {
        assert_eq!(harness_dir(pkg), hd, "the harness directory of {pkg}");
    }
}

/// `files`, by slash path from the top of a repository, as updates leave
/// them, as [`write`] leaves a repository: with each file an update writes
/// moved out of each archive under a corpus root that the registries among
/// `files` declare, into the harness directory of the package whose update
/// writes it. Go: harnessed.
fn harnessed(files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let fsys: MapFs = files
        .iter()
        .map(|(p, data)| (p.clone(), data.as_bytes().to_vec()))
        .collect();
    let mut out = files.clone();
    let mut declared: BTreeMap<String, Option<registry::Declared>> = BTreeMap::new();
    for (p, data) in files {
        let parts: Vec<&str> = p.split('/').collect();
        let Some(i) = parts.len().checked_sub(3) else {
            continue;
        };
        let Some(name) = parts[parts.len() - 1].strip_suffix(".txtar") else {
            continue;
        };
        if parts[i] != "testdata" || !archive::valid_corpus_dir(parts[i + 1]) {
            continue;
        }
        let mut dir = vec!["."];
        dir.extend(&parts[..i]);
        let (c, corpus) = (fs::join(&dir), parts[i + 1]);
        let d = declared
            .entry(c.clone())
            .or_insert_with(|| registry::read_declared(&fsys, &dir_at(&c), false).ok());
        let Some(d) = d.as_ref().filter(|d| !d.regs.is_empty()) else {
            continue;
        };
        let a = archive::parse(data.as_bytes());
        let mut hand = Archive {
            comment: a.comment.clone(),
            sections: Vec::new(),
        };
        for sec in &a.sections {
            let m = match archive::parse_member(&sec.name) {
                Ok(m) if !m.hand_written() => m,
                _ => {
                    hand.sections.push(sec.clone());
                    continue;
                }
            };
            let w = writer_of(d, corpus, &m);
            out.insert(
                format!(
                    "{}/{}/{}",
                    registry::dir_of(&w.lang, &w.dir),
                    subtree::packed_file(corpus, name),
                    m.harness_path()
                ),
                String::from_utf8(sec.data.clone()).expect("a section of UTF-8"),
            );
        }
        out.insert(
            p.clone(),
            String::from_utf8(hand.format()).expect("an archive of UTF-8"),
        );
    }
    out
}

/// The strip fixture's files, by slash path, as updates leave them. Go:
/// stripModule.
fn strip_module() -> BTreeMap<String, String> {
    harnessed(&strip_files())
}

/// `files`, the strip fixture's or a change of it, as a strip of the corpus
/// root . with no flags leaves them: with no harness directory of a package
/// over it. Go: strippedModule.
fn stripped_module(files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    without(files, "^testdata/hypercase/go/(_top|format|a~b~c)/")
}

/// `files` less each whose path matches `re`. Go: without.
fn without(files: &BTreeMap<String, String>, re: &str) -> BTreeMap<String, String> {
    let m = Regex::new(re).expect("a regexp");
    files
        .iter()
        .filter(|(p, _)| !m.is_match(p))
        .map(|(p, data)| (p.clone(), data.clone()))
        .collect()
}

/// Strip's line for the harness directory `hd`, by its path from the corpus
/// root, ending in a slash, when it removed `n` files from it. Go: removed.
fn removed(hd: &str, n: usize) -> String {
    if n == 1 {
        return format!("{hd}: removed 1 file\n");
    }
    format!("{hd}: removed {n} files\n")
}

/// The registry `data`, changed by `change`. Go: edited.
fn edited(data: &str, change: impl FnOnce(&mut Registry)) -> String {
    let mut g = registry::parse(data.as_bytes()).unwrap_or_else(|err| panic!("{err}"));
    change(&mut g);
    marshal(&g)
}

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

/// Gives a file the mode it had again when dropped, so that the temp dir's
/// removal finds it as it was, whether or not the test got to give it back.
/// Declared after the temp dir, it is dropped first. Go: the test's
/// t.Cleanup that chmods it.
struct Chmod(String, u32);

impl Drop for Chmod {
    fn drop(&mut self) {
        let _ = osfs::chmod(&self.0, FileMode(self.1));
    }
}

/// Writes files, by slash path, under a new temp dir, the top of a git
/// repository, as its .git directory makes it, and returns it. A member of
/// a packed file, by its location, as [`subtree::split_member`] splits it,
/// goes into its packed file. Go: writeTree.
fn write_tree(files: &BTreeMap<String, String>) -> TempDir {
    let dir = TempDir::new();
    osfs::mkdir(&fs::join(&[dir.path.as_str(), ".git"]), FileMode(0o755))
        .unwrap_or_else(|err| panic!("{err}"));
    for (p, data) in &packed_tree(files) {
        let full = fs::join(&[dir.path.as_str(), p]);
        osfs::mkdir_all(&fs::dir(&full), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        osfs::write_file(&full, data, FileMode(0o644))
            .unwrap_or_else(|err| panic!("{err}"));
    }
    dir
}

/// `files`, by slash path, with each member of a packed file, by its
/// location, as [`subtree::split_member`] splits it, in its packed file, as
/// [`subtree::pack`] packs it. Go: packedTree.
fn packed_tree(files: &BTreeMap<String, String>) -> BTreeMap<String, Vec<u8>> {
    let mut out: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // By packed file: its members, by name.
    let mut members: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    for (p, data) in files {
        match subtree::split_member(p) {
            Some((file, name)) => {
                members
                    .entry(file.to_owned())
                    .or_default()
                    .insert(name.to_owned(), data.as_bytes().to_vec());
            }
            None => {
                out.insert(p.clone(), data.as_bytes().to_vec());
            }
        }
    }
    for (file, ms) in members {
        let data = subtree::pack(&ms).unwrap_or_else(|err| panic!("{err}"));
        out.insert(file, data);
    }
    out
}

/// Reads every file under `dir`, by slash path, but the corpus roots' lock
/// files, which strip creates as an update does. A packed file in a harness
/// directory that [`subtree::unpack`] reads, with a member or more, is its
/// members, each by its location, as [`subtree::split_member`] splits it.
/// Go: tree.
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
        if subtree::archive_of(d.name()).is_some() && p.contains(&format!("/{REGISTRIES}/")) {
            if let Ok(ms) = subtree::unpack(&data).map_err(|_| ()).and_then(|ms| {
                if ms.is_empty() { Err(()) } else { Ok(ms) }
            }) {
                for m in ms {
                    let data = String::from_utf8(m.data).unwrap_or_else(|err| panic!("{p}: {err}"));
                    files.insert(format!("{rel}/{}", m.name), data);
                }
                return Ok(Step::Continue);
            }
        }
        let data = String::from_utf8(data).unwrap_or_else(|err| panic!("{p}: {err}"));
        files.insert(rel, data);
        Ok(Step::Continue)
    })
    .unwrap_or_else(|err| panic!("{err}"));
    files
}

/// The file at `p` of `files`, or "" where there is none, as Go's map
/// index gives.
fn at<'a>(files: &'a BTreeMap<String, String>, p: &str) -> &'a str {
    files.get(p).map_or("", String::as_str)
}

/// Fails the test unless `dir` has exactly the files `want` has, naming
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
            "hypercase strip {}: stderr doesn't say {w:?}:\n{}",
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

const NEXT_LINE: &str = "Next, run SHEETS_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and again until nothing changes.\n";

/// What strip with no flags prints for the strip fixture's corpus root .:
/// the files it removed from format's harness directory, twice's of resolve
/// and formulas.txt, and from the root package's, the rest of twice's, all
/// of prices's and located.txt. Go: stripAllOut.
fn strip_all_out() -> String {
    removed(ROOT_HD, 24) + &removed(FORMAT_HD, 7) + NEXT_LINE
}

/// Go: TestStripAll. With no flags, strip removes every file of each
/// harness directory of a package over the corpus root but its registry:
/// the files of each archive's hypercases, base, variants and perturbations'
/// variants, via/ included, and the findings of corpus checks. Then it
/// removes the registries, and the harness directories with them. It leaves
/// each archive, which has only what people write, and everything of the
/// corpus root step09.
#[test]
fn test_strip_all() {
    let files = strip_module();
    for (p, hand) in [
        ("testdata/sheet/twice.txtar", TWICE_HAND),
        ("testdata/csv/prices.txtar", PRICES_HAND),
    ] {
        assert!(
            at(&files, p) == hand,
            "the fixture's {p} isn't its hand-written form (-want +got):\n{}",
            diff::lines(hand.as_bytes(), at(&files, p).as_bytes())
        );
    }
    let top = write_tree(&files);
    strip_ok(&top.path, "", &strip_all_out(), &[]);
    same_tree(&top.path, &stripped_module(&files));
    for hd in [ROOT_HD, FORMAT_HD, ABC_HD] {
        let fi = osfs::lstat(&fs::join(&[top.path.as_str(), hd]));
        assert!(
            fi.as_ref().is_err_and(|err| err.is_not_exist()),
            "strip left the directory {hd}: {:?}",
            fi.err()
        );
    }

    // Again, with nothing left to strip and no registry to name the
    // corpus root or the update: strip finds no corpus root, and with
    // --root, it removes nothing.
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

/// Go: TestStripNoRegistry. A harness directory with no registry, here
/// format's with its registry gone, fails strip, as it fails every reader
/// of the registries, and nothing is removed, run from the corpus root or
/// with --root.
#[test]
fn test_strip_no_registry() {
    let files = with(&strip_module(), &[(&reg_path("format"), "")]);
    let top = write_tree(&files);
    const WANT: &str = "hypercase strip: testdata/hypercase/go/format can't be read as a registry: it has no registry.json, the package's registry. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip ";
    strip_fails(&top.path, "", 1, &[], &[&format!("{WANT}again.\n")]);
    strip_fails(
        &top.path,
        "",
        1,
        &["--root", "."],
        &[&format!("{WANT}--root . again.\n")],
    );
    same_tree(&top.path, &files);
}

/// A workspace whose root is a Go module's root too, as hypercase's own
/// is, with a Go registry of the root package, as Go's update writes it:
/// with its corpus root, the root; Go's test file patterns, which m_test.go
/// matches; and the root-package check, which the root package registers.
/// And an archive of its corpus, which has only what people write.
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
        (&reg_path("."), &marshal(&reg)),
        ("testdata/sheet/twice.txtar", TWICE_HAND),
    ])
}

/// Go has no counterpart. Strip in a workspace that is a Go module too, by
/// [`go_module`], takes Go's registry as any other: Go's test file matches
/// its patterns, so it is no stale registry. Strip removes the registry,
/// and leaves the archive.
#[test]
fn test_strip_go_module() {
    let files = go_module();
    let top = write_tree(&files);
    strip_ok(&top.path, "", NEXT_LINE, &[]);
    same_tree(&top.path, &with(&files, &[(&reg_path("."), "")]));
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

/// Go: TestStripTest. --test limits strip to the test's files, at every
/// level, a file morphism's via/ among them, in the harness directory of
/// the package that owns it, and leaves the registries and findings.
#[test]
fn test_strip_test() {
    let (root_hd, format_hd) = (regex::escape(ROOT_HD), regex::escape(FORMAT_HD));
    // Each test, what strip prints, and the files it removes.
    let table = [
        (
            "evaluate",
            removed(ROOT_HD, 12),
            format!(r"^{root_hd}[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/"),
        ),
        (
            "import",
            removed(ROOT_HD, 6),
            format!(
                r"^{root_hd}[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?(via|out)/import/"
            ),
        ),
        (
            "resolve",
            removed(FORMAT_HD, 6),
            format!(r"^{format_hd}[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/resolve/"),
        ),
    ];
    cases(table.into_iter().map(|(test, out, re)| {
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let files = strip_module();
            let top = write_tree(&files);
            strip_ok(
                &top.path,
                "",
                &(out + NEXT_LINE),
                &["--test", &go_test(test)],
            );
            same_tree(&top.path, &without(&files, &re));
        });
        (test.to_owned(), f)
    }));
}

/// Go: TestStripPerturbation. --perturbation limits strip to the files
/// under the perturbation's variant, its in/ files among them, in every
/// harness directory of its language, and leaves the registries and
/// findings. With --test, only the test's files under the variant go.
#[test]
fn test_strip_perturbation() {
    let (root_hd, format_hd) = (regex::escape(ROOT_HD), regex::escape(FORMAT_HD));
    let files = strip_module();
    let (looped, padded) = (go_perturbation("looped"), go_perturbation("padded"));
    let (resolve, import) = (go_test("resolve"), go_test("import"));
    let table: [(&[&str], String, String); 3] = [
        (
            &["--perturbation", &looped],
            removed(ROOT_HD, 2) + &removed(FORMAT_HD, 2),
            r"^testdata/hypercase/go/(_top|format)/sheet/twice\.hypercase/perturbation/looped/"
                .to_owned(),
        ),
        (
            &["--perturbation", &looped, "--test", &resolve],
            removed(FORMAT_HD, 2),
            format!(r"^{format_hd}sheet/twice\.hypercase/perturbation/looped/out/resolve/"),
        ),
        (
            &["--test", &import, "--perturbation", &padded],
            removed(ROOT_HD, 2),
            format!(r"^{root_hd}csv/prices\.hypercase/perturbation/padded/(via|out)/import/"),
        ),
    ];
    for (args, out, re) in &table {
        let top = write_tree(&files);
        strip_ok(&top.path, "", &format!("{out}{NEXT_LINE}"), args);
        same_tree(&top.path, &without(&files, re));
    }
}

/// Go: TestStripNoMatch. A --test that no package over the corpus root
/// owns, and a --perturbation that matches no file in a harness directory
/// of the corpus root, fail, naming it, and nothing is removed.
#[test]
fn test_strip_no_match() {
    let files = strip_module();
    let top = write_tree(&files);
    let (nutrition, nope) = (go_test("nutrition"), go_perturbation("nope"));
    let (import, looped, padded) = (
        go_test("import"),
        go_perturbation("looped"),
        go_test("padded"),
    );
    let table: [(&[&str], &str); 4] = [
        (
            &["--test", &nutrition],
            "hypercase strip: --test nutrition/go matches no file under the corpus root .: no registry of it lists nutrition/go as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.\n",
        ),
        (
            &["--perturbation", &nope],
            "hypercase strip: --perturbation nope/go matches no file under the corpus root .: no harness directory of it has perturbation/nope/….\nName a test or perturbation whose files a harness directory has.\n",
        ),
        (
            &["--test", &import, "--perturbation", &looped],
            "hypercase strip: --test import/go --perturbation looped/go matches no file under the corpus root .: no harness directory of it has perturbation/looped/out/import/… or perturbation/looped/via/import/….\nName a test or perturbation whose files a harness directory has.\n",
        ),
        (
            &["--test", &padded],
            "hypercase strip: --test padded/go matches no file under the corpus root .: no registry of it lists padded/go as its package's own",
        ),
    ];
    for (args, want) in table {
        strip_fails(&top.path, "", 1, args, &[want]);
    }
    same_tree(&top.path, &files);
}

/// Go: TestStripUpdates. Strip's last line names the update that each
/// registry of the corpus root records, each once, in the registries'
/// order: the root package's, which a/b/c's records too; format's, as a
/// package of a workspace of its own in format records it; and that of r's
/// Rust registry, of a workspace of its own in r. Strip removes every one
/// of the registries, so each update writes its own again.
#[test]
fn test_strip_updates() {
    let r = root::parse_package("r").unwrap_or_else(|err| panic!("{err}"));
    let rust = Registry {
        update: Update {
            dir: dir_at("r"),
            command: format!("{SHEETS_VAR}=1 cargo test --workspace"),
        },
        root_package: true,
        corpus_root: dir_at("."),
        test_files: strings(&["tests/[^.]*.rs"]),
        ..Registry::default()
    };
    let rust_at = registry::path_of(LANG.rust, &r);
    let files = strip_module();
    let format = edited(at(&files, &reg_path("format")), |g| {
        g.update = Update {
            dir: dir_at("format"),
            command: format!("FORMAT_UPDATE_GOLDEN=1 {}", TEST_COMMAND.rust),
        };
    });
    let files = with(
        &files,
        &[
            (&reg_path("format"), &format),
            ("r/tests/corpus.rs", "// A rust harness.\n"),
            (&rust_at, &marshal(&rust)),
        ],
    );
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 24)
            + &removed(FORMAT_HD, 7)
            + "Next, run SHEETS_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, FORMAT_UPDATE_GOLDEN=1 cargo test --workspace in format and SHEETS_UPDATE_GOLDEN=1 cargo test --workspace in r, and again until nothing changes.\n"),
        &[],
    );
    same_tree(
        &top.path,
        &with(&stripped_module(&files), &[(&rust_at, "")]),
    );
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

// The gaps fixture: the strip fixture with four hypercases a gap marks. twice's
// gaps mark evaluate/go and perturbation/looped/go resolve/go, its variant
// cycle's mark resolve/go, and prices's mark import/go.
const TWICE_GAPS: &str = "evaluate/go Evaluates A1 to 6, and B1 to 3. Waits on sheets#4.\nperturbation/looped/go resolve/go Names the cycle. Waits on sheets#5.\n";
const CYCLE_GAPS: &str = "resolve/go Says where to break the cycle. Waits on sheets#6.\n";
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
    harnessed(&with(
        &strip_files(),
        &[
            ("testdata/sheet/twice.txtar", &twice),
            ("testdata/csv/prices.txtar", &prices),
        ],
    ))
}

/// The files of the gaps fixture's marked hypercases, by slash path from the
/// top. Go: gapsLeft.
fn gaps_left() -> Vec<String> {
    vec![
        format!("{ROOT_HD}sheet/twice.hypercase/out/evaluate/outcome"),
        format!("{ROOT_HD}sheet/twice.hypercase/out/evaluate/values.txt"),
        format!("{FORMAT_HD}sheet/twice.hypercase/variant/cycle/out/resolve/error.txt"),
        format!("{FORMAT_HD}sheet/twice.hypercase/variant/cycle/out/resolve/outcome"),
        format!("{FORMAT_HD}sheet/twice.hypercase/perturbation/looped/out/resolve/error.txt"),
        format!("{FORMAT_HD}sheet/twice.hypercase/perturbation/looped/out/resolve/outcome"),
        format!("{ROOT_HD}csv/prices.hypercase/via/import/sheet/A1"),
        format!("{ROOT_HD}csv/prices.hypercase/out/import/outcome"),
    ]
}

/// `files` less the corpus root .'s harness directories, but for the
/// registries and the files of `paths`. Go: kept.
fn kept(files: &BTreeMap<String, String>, paths: &[String]) -> BTreeMap<String, String> {
    let mut out = stripped_module(files);
    let regs = [reg_path("."), reg_path("format"), reg_path("a/b/c")];
    for p in regs.iter().chain(paths) {
        out.insert(p.clone(), at(files, p).to_owned());
    }
    out
}

/// What strip says of each registry of the corpus root . that it leaves
/// while it leaves files in the harness directories of the root package
/// and format, after the registry's path.
const REGS_KEPT: &str = ": left in place, since this run left files in testdata/hypercase/go/_top/ and testdata/hypercase/go/format/, so that strip run again reads the registries as this run did.\n";

/// Go: TestStripGaps. Strip leaves the files of a hypercase a gap marks in
/// place, a file morphism's via/ among them, and lists the hypercase, with the
/// command that strips it, and keeps the registries while it leaves them;
/// --gaps strips them too. Only the marked hypercase's files are left: a
/// perturbation's in/ files and the hypercases no gap marks are stripped. No
/// archive changes.
#[test]
fn test_strip_gaps() {
    let files = gaps_module();
    let top = write_tree(&files);
    let want = format!(
        "testdata/csv/prices.txtar: left the hypercase import/go, which the gap on line 1 of gaps marks; hypercase strip --test import/go --gaps strips it, and import/go's other marked hypercases\n{root_removed}{root}{REGS_KEPT}{abc}{REGS_KEPT}{fmt_removed}{fmt}{REGS_KEPT}testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --test evaluate/go --gaps strips it, and evaluate/go's other marked hypercases\ntestdata/sheet/twice.txtar: left the hypercase perturbation/looped/go/resolve/go, which the gap on line 2 of gaps marks; hypercase strip --test resolve/go --perturbation looped/go --gaps strips it, and resolve/go's other marked hypercases under perturbation/looped/go/\ntestdata/sheet/twice.txtar: left the hypercase variant/cycle/resolve/go, which the gap on line 1 of variant/cycle/gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked hypercases\n{NEXT_LINE}",
        abc = reg_path("a/b/c"),
        fmt_removed = removed(FORMAT_HD, 3),
        fmt = reg_path("format"),
        root_removed = removed(ROOT_HD, 20),
        root = reg_path("."),
    );
    strip_ok(&top.path, "", &want, &[]);
    same_tree(&top.path, &kept(&files, &gaps_left()));

    // --gaps strips the marked hypercases too, and then the registries, which
    // name the corpus root, so strip finds it with no --root.
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 4) + &removed(FORMAT_HD, 4) + NEXT_LINE),
        &["--gaps"],
    );
    same_tree(&top.path, &stripped_module(&files));
}

/// Go: TestStripVariantGap. Strip leaves the in/ and delete files of a
/// perturbation's variant a gap marks, and lists the variant, with the
/// command that strips it: --perturbation with the variant, and --gaps. The
/// hypercases of the variant, which no gap marks, go. That command strips the
/// variant's files, and those of the perturbation's variant of each other
/// archive under the corpus root, which a gap marks too here, as the line
/// says; and --gaps with no other flag strips them too.
#[test]
fn test_strip_variant_gap() {
    const GAPS: &str =
        "perturbation/renamed/go * renamed keeps the names A1 and B1. Waits on sheets#8.\n";
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        &format!("-- gaps --\n{GAPS}-- out/evaluate/go/outcome --"),
        1,
    );
    let files = harnessed(&with(
        &strip_files(),
        &[
            ("testdata/sheet/twice.txtar", &twice),
            ("testdata/sheet/again.txtar", &twice),
        ],
    ));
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
            "testdata/sheet/{name}.txtar: left the variant perturbation/renamed/go, which the gap on line 1 of gaps marks; hypercase strip --perturbation renamed/go --gaps strips it, with every other file under perturbation/renamed/, and renamed/go's variants of the other archives under the corpus root, those a gap marks among them\n"
        )
    };
    assert!(
        r.stdout.contains(&removed(FORMAT_HD, 13))
            && r.stdout.contains(&removed(ROOT_HD, 28))
            && r.stdout.contains(&(left("again") + &left("twice"))),
        "strip doesn't list the files it removed and the variants it left:\n{}",
        r.stdout
    );
    let mut variants = Vec::new();
    for name in ["again", "twice"] {
        for f in ["in/sheet/A2", "in/sheet/B2", "delete"] {
            variants.push(format!(
                "{ROOT_HD}sheet/{name}.hypercase/perturbation/renamed/{f}"
            ));
        }
    }
    same_tree(&top.path, &kept(&files, &variants));
    let stripped = tree(&top.path);

    // The command strip printed strips the variant of each archive, and
    // leaves the registries, as a strip limited to a perturbation does.
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 6) + NEXT_LINE),
        &["--perturbation", &go_perturbation("renamed"), "--gaps"],
    );
    same_tree(&top.path, &kept(&files, &[]));

    // So does --gaps alone, which then strips the registries.
    let top = write_tree(&stripped);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 6) + NEXT_LINE),
        &["--gaps"],
    );
    same_tree(&top.path, &stripped_module(&files));
}

/// Go: TestStripGapCommand. The command strip prints for a marked hypercase
/// strips that hypercase and the test's other marked hypercases, and no other. Each,
/// run as its line says after a strip with no flags, leaves the marked
/// hypercases of the other tests. perturbation/looped/go/resolve/go's, with
/// --perturbation, leaves variant/cycle/resolve/go;
/// variant/cycle/resolve/go's, which no flag limits to its variant, strips
/// perturbation/looped/go/resolve/go too.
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
        Regex::new(r"left the hypercase (\S+), which [^;]* marks; hypercase strip (.*) strips it, ")
            .expect("a regexp");
    let cmds: BTreeMap<String, Vec<String>> = re
        .captures_iter(&r.stdout)
        .map(|m| {
            (
                m[1].to_owned(),
                m[2].split_whitespace().map(str::to_owned).collect(),
            )
        })
        .collect();
    assert!(
        cmds.len() == 4,
        "strip printed the commands {cmds:?} for four marked hypercases:\n{}",
        r.stdout
    );
    let left = gaps_left();
    let table = [
        (go_test("evaluate"), left[..2].to_vec()),
        (go_test("import"), left[6..].to_vec()),
        (
            format!(
                "{}{}",
                InputId::variant("cycle").prefix(),
                go_test("resolve")
            ),
            left[2..6].to_vec(),
        ),
        (
            format!(
                "{}{}",
                InputId::perturbation("looped", LANG.go).prefix(),
                go_test("resolve")
            ),
            left[4..6].to_vec(),
        ),
    ];
    let (cmds, stripped) = (&cmds, &stripped);
    cases(table.into_iter().map(|(hc, removed)| {
        let name = hc.replace('/', "_");
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let dir = write_tree(stripped);
            let cmd: Vec<&str> = cmds[&hc].iter().map(String::as_str).collect();
            let r = strip_in(&dir.path, "", &cmd);
            assert!(
                r.code == 0 && r.stderr.is_empty(),
                "hypercase strip {} exited {}:\n{}",
                cmd.join(" "),
                r.code,
                r.stderr
            );
            let mut want = stripped.clone();
            for p in &removed {
                want.remove(p);
            }
            same_tree(&dir.path, &want);
        });
        (name, f)
    }));
}

/// Go: TestStripGapsVia. A via/<test>/… goes with a marked hypercase only for a
/// file morphism, as a reader reads a hypercase. Where the registries say the
/// test is a morphism of no bytes, resolve here, no reader reads a
/// via/resolve/… of its harness directory, which is part of no hypercase, so
/// --test resolve/go removes it while it leaves the marked hypercase's
/// out/resolve/…. Registries that disagree on whether it is a file
/// morphism fail strip, as they fail every reader, and nothing is removed.
/// So does a registry that can't be read: one that isn't a registry, one of
/// another format, and one whose paths don't follow its corpora.
#[test]
fn test_strip_gaps_via() {
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        "-- gaps --\nresolve/go Names the cycle. Waits on sheets#5.\n-- via/resolve/go/sheet/A1 --\n6\n-- out/evaluate/go/outcome --",
        1,
    );
    let files = harnessed(&with(
        &strip_files(),
        &[("testdata/sheet/twice.txtar", &twice)],
    ));
    let via = format!("{FORMAT_HD}sheet/twice.hypercase/via/resolve/sheet/A1");
    assert!(files.contains_key(&via), "the fixture has no {via}");
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(FORMAT_HD, 6)
            + "testdata/sheet/twice.txtar: left the hypercase resolve/go, which the gap on line 1 of gaps marks; hypercase strip --test resolve/go --gaps strips it, and resolve/go's other marked hypercases\n"
            + NEXT_LINE),
        &["--test", &go_test("resolve")],
    );
    same_tree(
        &top.path,
        &without(
            &files,
            &format!(
                r"^{}sheet/twice\.hypercase/(via/|(variant/[^/]+/|perturbation/[^/]+/)out/)",
                regex::escape(FORMAT_HD)
            ),
        ),
    );

    // The root package uses resolve, as a file morphism or not, where
    // format, which owns it, says the other.
    let used = |file: bool| {
        move |g: &mut Registry| {
            g.morphisms.push(Morphism {
                owned: false,
                file,
                ..strip_resolve()
            });
        }
    };
    let resolve = go_test("resolve");
    let table: [(&str, String, String, &str); 2] = [
        (
            "a file morphism to the root package",
            edited(at(&files, &reg_path(".")), used(true)),
            at(&files, &reg_path("format")).to_owned(),
            "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the morphism resolve/go differ in file:\n  file:\n    .: true\n    ./format: false\n",
        ),
        (
            "a file morphism to format",
            edited(at(&files, &reg_path(".")), used(false)),
            edited(at(&files, &reg_path("format")), |g| {
                g.morphisms[0].file = true;
            }),
            "hypercase strip: the registries of the corpus root . disagree: the registries that own or use the morphism resolve/go differ in file:\n  file:\n    .: false\n    ./format: true\n",
        ),
    ];
    for (_, root_reg, format_reg, want) in &table {
        let files = with(
            &files,
            &[
                (&reg_path("."), root_reg),
                (&reg_path("format"), format_reg),
            ],
        );
        let top = write_tree(&files);
        strip_fails(
            &top.path,
            "",
            1,
            &["--test", &resolve],
            &[
                want,
                "Nothing was removed. End each disagreement as it says, then run hypercase strip --test resolve/go again.\n",
            ],
        );
        same_tree(&top.path, &files);
    }

    let reg = at(&files, &reg_path(".")).to_owned();
    let older = reg.replacen(
        &format!(r#""format": {}"#, registry::FORMAT),
        &format!(r#""format": {}"#, registry::FORMAT - 1),
        1,
    );
    assert!(
        older != reg,
        "the registry records no format {}",
        registry::FORMAT
    );
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (json: unknown field "nope").
    let table: [(&str, String, String); 3] = [
        (
            "no registry",
            reg.replacen("{\n", "{\n  \"nope\": 1,\n", 1),
            "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it is not a registry: unknown field `nope`".to_owned(),
        ),
        (
            "another format",
            older,
            format!(
                "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it holds format {}, and this hypercase reads format {}.",
                registry::FORMAT - 1,
                registry::FORMAT
            ),
        ),
        (
            "no paths",
            edited(&reg, |g| g.morphisms[0].paths = Vec::new()),
            "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: the morphism import runs over testdata/csv/, and has paths from none, where a registry gives each test one path from each corpus it runs over, in the same order.".to_owned(),
        ),
    ];
    for (_, registry, want) in &table {
        let files = with(&files, &[(&reg_path("."), registry)]);
        let top = write_tree(&files);
        strip_fails(
            &top.path,
            "",
            1,
            &["--test", &resolve],
            &[
                want,
                " Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip --test resolve/go again.\n",
            ],
        );
        same_tree(&top.path, &files);
    }
}

/// Go: TestStripProblems. The files of an archive with problems of form, a
/// sheet with a section twice, one with variant/cycle/notes, and one with a
/// section an update writes, are left byte for byte as they were, and the
/// archive is listed with the reason, since strip can't read which of its
/// hypercases a gap marks. The files of the other archives are removed, and
/// strip exits 1. The registries stay while any file is left.
#[test]
fn test_strip_problems() {
    let twin = format!("{ROOT_HD}sheet/twin.hypercase/out/evaluate/outcome");
    let notes = format!("{ROOT_HD}sheet/notes.hypercase/out/evaluate/outcome");
    let written = format!("{FORMAT_HD}sheet/written.hypercase/out/resolve/outcome");
    let files = with(
        &strip_module(),
        &[
            (
                "testdata/sheet/twin.txtar",
                "A1 is 3.\n-- in/sheet/A1 --\n3\n-- in/sheet/A1 --\n3\n",
            ),
            (&twin, "passed\n"),
            (
                "testdata/sheet/notes.txtar",
                "A1 is 3.\n-- in/sheet/A1 --\n3\n-- variant/cycle/about --\nA cycle.\n-- variant/cycle/notes --\nA note.\n",
            ),
            (&notes, "passed\n"),
            (
                "testdata/sheet/written.txtar",
                "A1 is 3.\n-- in/sheet/A1 --\n3\n-- out/evaluate/go/outcome --\npassed\n",
            ),
            (&written, "passed\n"),
        ],
    );
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    const LEFT: &str = ": left its files in the harness directories as they are: the archive has problems of form, so no update writes its files: ";
    const FIX: &str = " Fix the archive by hand, then run hypercase strip again.\n";
    let want = format!(
        "{root_removed}{root}{REGS_KEPT}{abc}{REGS_KEPT}{fmt_removed}{fmt}{REGS_KEPT}testdata/sheet/notes.txtar{LEFT}variant/cycle/notes: notes is not one of a hand-written variant's sections: about, in, delete, flaws, properties, gaps, via and out.{FIX}testdata/sheet/twin.txtar{LEFT}in/sheet/A1: the section appears twice.{FIX}testdata/sheet/written.txtar{LEFT}out/evaluate/go/outcome: it goes in a packed file in a harness directory under testdata/hypercase/, and an archive has only what people write.{FIX}{NEXT_LINE}",
        abc = reg_path("a/b/c"),
        fmt_removed = removed(FORMAT_HD, 7),
        fmt = reg_path("format"),
        root_removed = removed(ROOT_HD, 24),
        root = reg_path("."),
    );
    assert!(
        r.code == 1 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    same_tree(&top.path, &kept(&files, &[twin, notes, written]));
}

/// Go: TestStripCorpusEntries. Strip lists the inputs of each corpus a
/// registry declares, sheet and csv here, as every reader of a corpus does.
/// It passes over an entry whose name starts with . or _, an editor's lock
/// file .#twice.txtar and a directory of drafts _old/, and leaves them as
/// they are. Any other entry that is no input fails strip before it removes
/// anything: a file that is no archive, a directory, and an archive whose
/// name breaks the naming rule.
#[test]
fn test_strip_corpus_entries() {
    let files = with(
        &strip_module(),
        &[
            (
                "testdata/sheet/.#twice.txtar",
                "someone@host.1234:1700000000",
            ),
            ("testdata/sheet/_old/twice.txtar", TWICE_FULL),
            ("testdata/sheet/_old/notes.md", "Notes.\n"),
        ],
    );
    let top = write_tree(&files);
    strip_ok(&top.path, "", &strip_all_out(), &[]);
    same_tree(&top.path, &stripped_module(&files));

    let table: [(&str, &str, String); 3] = [
        (
            "testdata/sheet/notes.md",
            "Notes.\n",
            "hypercase strip: testdata/sheet/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't. Nothing was removed.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it, then run hypercase strip again.\n".to_owned(),
        ),
        (
            "testdata/sheet/old/twice.txtar",
            TWICE_HAND,
            "hypercase strip: testdata/sheet/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory. Nothing was removed.\nMove it out of the corpus's directory, or delete it, then run hypercase strip again.\n".to_owned(),
        ),
        (
            "testdata/csv/Prices.txtar",
            PRICES_HAND,
            format!(
                "hypercase strip: testdata/csv/Prices.txtar is no archive a run reads: the archive's name, \"Prices\", breaks the naming rule: {}, so no test runs on it, and no update writes its files. Nothing was removed.\nRename the archive, then run hypercase strip again.\n",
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

/// Go: TestViaOfUnnamedTest. The files of a test no registry names over the
/// corpus, gone here, out/gone/… and via/gone/…, in a harness directory,
/// are files no update writes, so no reader reads them. The view lists them
/// as a problem, and drops no section of the archive. Strip with no flags
/// removes them, with the rest, and strip --test gone/go fails, since no
/// package owns gone, so no harness directory has its files.
#[test]
fn test_via_of_unnamed_test() {
    let files = module(&[(
        "x",
        "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n-- out/gone/go/outcome --\npassed\n-- via/gone/go/sheet/A1 --\n1\n",
    )]);
    let g = Repo::new();
    write(&g, &files);
    let written = tree(&g.dir);
    for p in [
        format!("{ROOT_HD}sheet/x.hypercase/out/gone/outcome"),
        format!("{ROOT_HD}sheet/x.hypercase/via/gone/sheet/A1"),
    ] {
        assert!(written.contains_key(&p), "the fixture has no {p}");
    }
    let m = model(&g, "", &[]);
    for a in &m.archives {
        for sec in &a.sections {
            assert!(!sec.dropped, "the view drops {} of {}", sec.name, a.path);
        }
    }
    let unread: Vec<Problem> = ["out/gone/inputs", "out/gone/outcome", "via/gone/sheet/A1"]
        .iter()
        .map(|f| Problem {
            r#where: format!("{ROOT_HD}sheet/x.hypercase/{f}"),
            msg: "no update writes the member, by what the registries say, so the view leaves it out. Delete it, or run hypercase strip, which removes it.".to_owned(),
            ..Problem::default()
        })
        .collect();
    assert!(
        m.problems == unread,
        "the view's problems are {:?}, want {unread:?}",
        m.problems
    );

    strip_fails(
        &g.dir,
        "",
        1,
        &["--test", &go_test("gone")],
        &[
            "hypercase strip: --test gone/go matches no file under the corpus root .: no registry of it lists gone/go as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.\n",
        ],
    );
    same_tree(&g.dir, &written);
    strip_ok(
        &g.dir,
        "",
        &(removed(ROOT_HD, 5)
            + "Next, run M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top, and again until nothing changes.\n"),
        &[],
    );
    same_tree(
        &g.dir,
        &without(&written, &format!("^{}", regex::escape(ROOT_HD))),
    );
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
/// nothing is removed.
#[test]
fn test_strip_registries() {
    let calc = Registry {
        update: sheets_update(),
        types: vec![strip_sheets(false)],
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: strip_sheet(),
            corpora: strings(&["sheet"]),
            paths: vec![path("sheet", &[])],
            probe: Some(true),
            ..Suite::default()
        }],
        ..Registry::default()
    };
    let rust = Registry {
        update: sheets_update(),
        corpus_root: dir_at("."),
        test_files: strings(&["tests/[^.]*.rs", "tests/[^.]*/main.rs"]),
        ..Registry::default()
    };
    let rust_at = registry::path_of(
        LANG.rust,
        &root::parse_package("r").unwrap_or_else(|err| panic!("{err}")),
    );
    let unchecked = |lang: &str| {
        format!(
            "for the corpus root ., no {lang} registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it.\nRegister the root-package check in one {lang} package over the corpus root, then run that package's update, which records the check in its registry.\n"
        )
    };
    let files = strip_module();
    let (root_reg, format_reg, abc_reg, step09_reg) = (
        reg_path("."),
        reg_path("format"),
        reg_path("a/b/c"),
        reg_path("step09"),
    );
    let calc = reg_in(".", &calc);
    let rust = marshal(&rust);
    let harness = at(&files, &abc_reg).replacen("{\n", "{\n  \"harness\": \"a/b/c\",\n", 1);
    let go_unchecked = edited(at(&files, &root_reg), |g| g.root_package = false);
    // The decoder's text is serde_json's, where Go's is encoding/json's
    // (unexpected end of JSON input, and json: unknown field "harness").
    const EOF: &str = "it is not a registry: EOF while parsing an object at line 2 column 0";
    const UNCHECKED: &str =
        "Nothing was removed. Register each check as it says, then run hypercase strip again.\n";
    // Each case's name, the files it changes, and what strip says.
    let table: Vec<(&str, Vec<(&str, &str)>, String)> = vec![
        (
            "a test twice",
            vec![(&format_reg, &calc), (&abc_reg, &calc)],
            "hypercase strip: the registries of the corpus root . disagree: the test calc/go is owned by ./a/b/c and ./format, each as a suite. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the suites, or remove one.\nNothing was removed. End each disagreement as it says, then run hypercase strip again.\n".to_owned(),
        ),
        (
            "unreadable",
            vec![(&abc_reg, "{\n")],
            format!(
                "hypercase strip: {abc_reg} can't be read as a registry: {EOF}. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n"
            ),
        ),
        (
            "a harness",
            vec![(&abc_reg, &harness)],
            format!(
                "hypercase strip: {abc_reg} can't be read as a registry: it is not a registry: unknown field `harness`"
            ),
        ),
        (
            "several",
            vec![
                (&abc_reg, "{\n"),
                ("format/tests/x.rs", ""),
                ("step09/tests/x.rs", ""),
            ],
            format!(
                "hypercase strip: {abc_reg} can't be read as a registry: {EOF}.\n{format_reg} is a registry, and {why}.\n{step09_reg} is a registry, and {why}. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
                why = stale_why()
            ),
        ),
        (
            "a language unchecked",
            vec![
                ("r/tests/corpus.rs", "// A rust harness.\n"),
                (&rust_at, &rust),
            ],
            format!("hypercase strip: {}{UNCHECKED}", unchecked(LANG.rust)),
        ),
        (
            "each language unchecked",
            vec![
                (&root_reg, &go_unchecked),
                ("r/tests/corpus.rs", "// A rust harness.\n"),
                (&rust_at, &rust),
            ],
            format!(
                "hypercase strip: {}{}{UNCHECKED}",
                unchecked(LANG.go),
                unchecked(LANG.rust)
            ),
        ),
    ];
    let files = &files;
    cases(table.into_iter().map(|(name, changes, want)| {
        let f: Box<dyn FnOnce() + '_> = Box::new(move || {
            let files = with(files, &changes);
            let top = write_tree(&files);
            strip_fails(&top.path, "", 1, &[], &[&want]);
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
/// With no such directory, it asks for --root. Each line names a harness
/// directory by its path from the corpus root.
#[test]
fn test_strip_root() {
    let mut files = strip_module();
    with_tests(&mut files, ".x");
    with_tests(&mut files, "testdata/p");
    let module = stripped_module(&files);
    let step09_re = format!("^{}", regex::escape(STEP09_HD));
    let step09 = without(&files, &step09_re);
    let step09_out = removed(&format!("../{STEP09_HD}"), 16) + NEXT_LINE;
    let module_out = strip_all_out();
    let table: [(&str, &[&str], &str, &BTreeMap<String, String>); 11] = [
        ("", &["--root", "step09"], &step09_out, &step09),
        ("format", &["--root", "../step09"], &step09_out, &step09),
        ("step09", &[], &step09_out, &step09),
        ("step09/testdata", &[], &step09_out, &step09),
        ("step09/testdata", &["--root", ".."], &step09_out, &step09),
        ("a/b/c", &[], &module_out, &module),
        ("a/b", &[], &module_out, &module),
        (".x", &[], &module_out, &module),
        ("testdata/p", &[], &module_out, &module),
        ("a/b", &["--root", "../.."], &module_out, &module),
        ("step09", &["--root", ".."], &module_out, &module),
    ];
    for (dir, args, out, want) in table {
        let top = write_tree(&files);
        strip_ok(&top.path, dir, out, args);
        same_tree(&top.path, want);
    }
    // An absolute --root names the root as a relative one does.
    let abs = write_tree(&files);
    let abs_root = fs::join(&[abs.path.as_str(), "step09"]);
    strip_ok(&abs.path, "format", &step09_out, &["--root", &abs_root]);
    same_tree(&abs.path, &step09);

    // A directory no registry names is no corpus root, though it has
    // tests: from step09, with step09's harness directory gone, strip finds
    // the corpus root . above it.
    let no09 = without(&files, &step09_re);
    let top = write_tree(&no09);
    strip_ok(&top.path, "step09", &module_out, &[]);
    same_tree(&top.path, &stripped_module(&no09));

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
    // repository's top, is refused, and nothing is removed.
    let mut files = strip_module();
    let above = at(&files, &reg_path("format")).replacen(
        r#""corpusRoot": ".""#,
        r#""corpusRoot": "..""#,
        1,
    );
    files.insert(reg_path("format"), above);
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            "hypercase strip: testdata/hypercase/go/format/registry.json can't be read as a registry: it is not a registry: the corpus root \"..\" is no clean slash path from the repository's top, such as walkthrough/sheets or .. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
        ],
    );
    same_tree(&top.path, &files);

    // A corpus root inside a nested workspace is a corpus root like any
    // other: strip run in it strips it.
    let sub_manifest = format!("sub/{}", MANIFEST.rust);
    let mut nested = solo_root("sub/corp");
    nested.insert(sub_manifest, WORKSPACE_MANIFEST.to_owned());
    let mut files = strip_files();
    files.extend(nested);
    let files = harnessed(&files);
    let top = write_tree(&files);
    let corp_hd = harness_dir("sub/corp");
    strip_ok(
        &top.path,
        "sub/corp",
        &(removed(&format!("../../{corp_hd}"), 16) + NEXT_LINE),
        &[],
    );
    same_tree(
        &top.path,
        &without(&files, &format!("^{}", regex::escape(&corp_hd))),
    );

    // A directory at the top of a repository whose registries name no
    // corpus root at or above it fails strip run from it, and named with
    // --root is stripped as a corpus root with no registries.
    let bare = write_tree(&self::files(&[("testdata/sheet/twice.txtar", TWICE_HAND)]));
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
    gittest::in_no_repo(&out.path);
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
/// copy of one, as each of hypercase's fixtures is in place. strip run in
/// it, or below it, finds no corpus root: it refuses there, though the
/// registry at the outer top names the top as a corpus root, and removes
/// nothing, of the copy's harness directories or of the outer corpus
/// root's.
#[test]
fn test_strip_other_top() {
    let mut files = strip_module();
    with_tests(&mut files, "testdata/fx");
    files.insert(format!("testdata/fx/{}", reg_path(".")), solo_registry("."));
    files.insert(
        format!("testdata/fx/{ROOT_HD}sheet/twice.hypercase/out/evaluate/outcome"),
        "passed\n".to_owned(),
    );
    files.insert(
        "testdata/fx/testdata/sheet/twice.txtar".to_owned(),
        TWICE_HAND.to_owned(),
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

/// Go: TestStripRerun. Strip's line for a marked hypercase gives the command to
/// strip the hypercase, and that command, run from the same directory, strips
/// the same corpus root, and no other. It names the root with --root
/// unless strip, run there without it, finds the same root after the run.
/// Strip keeps the registries that name the corpus root while it leaves
/// any file, as it does the marked hypercase's, so strip run again finds the
/// root it finds before the run: from step09, from a/b/c below the corpus
/// root ., and at the root, the command names no root, and from step09
/// with --root .., which names another root than strip finds there, it
/// names that root.
#[test]
fn test_strip_rerun() {
    const GAPS: &str = "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n";
    let twice = TWICE_FULL.replacen(
        "-- out/evaluate/go/outcome --",
        &format!("{GAPS}-- out/evaluate/go/outcome --"),
        1,
    );
    let step09_out = format!("../{STEP09_HD}");
    // Each case's name, the directory strip runs in, its arguments, the
    // marked hypercase's command past hypercase strip, the harness directory
    // whose files of the marked hypercase the command strips, and the line for
    // it, by its path from the corpus root.
    let table: [(&str, &str, &[&str], &str, &str, &str); 4] = [
        (
            "from step09",
            "step09",
            &[],
            "--test evaluate/go --gaps",
            STEP09_HD,
            &step09_out,
        ),
        (
            "from a/b/c",
            "a/b/c",
            &[],
            "--test evaluate/go --gaps",
            ROOT_HD,
            ROOT_HD,
        ),
        (
            "from step09 with --root ..",
            "step09",
            &["--root", ".."],
            "--root .. --test evaluate/go --gaps",
            ROOT_HD,
            ROOT_HD,
        ),
        (
            "at the corpus root",
            "",
            &[],
            "--test evaluate/go --gaps",
            ROOT_HD,
            ROOT_HD,
        ),
    ];
    let twice = &twice;
    cases(
        table
            .into_iter()
            .map(|(name, dir, args, cmd, hd, out)| {
                let f: Box<dyn FnOnce() + '_> = Box::new(move || {
                    let files = harnessed(&with(
                        &strip_files(),
                        &[
                            ("step09/testdata/sheet/twice.txtar", twice),
                            ("testdata/sheet/twice.txtar", twice),
                        ],
                    ));
                    let top = write_tree(&files);
                    let r = strip_in(&top.path, dir, args);
                    let line = format!(
                        "testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip {cmd} strips it, and evaluate/go's other marked hypercases\n"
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
                    strip_ok(&top.path, dir, &(removed(out, 2) + NEXT_LINE), &fields);
                    same_tree(
                        &top.path,
                        &without(
                            &after,
                            &format!(r"^{}sheet/twice\.hypercase/out/evaluate/", regex::escape(hd)),
                        ),
                    );
                });
                (name.replace('/', "_"), f)
            }),
    );
}

/// The path of the program `name` in the first directory of $PATH that has
/// it as a file someone may execute, or None where none does. An empty
/// directory in $PATH is the current one. Go: exec.LookPath, for a name
/// with no slash, less its refusal of a path relative to the current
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
    let mut corp = solo_root("my corp");
    corp.insert(
        "my corp/testdata/sheet/twice.txtar".to_owned(),
        TWICE_FULL.replacen(
            "-- out/evaluate/go/outcome --",
            "-- gaps --\nevaluate/go Evaluates A1 to 6. Waits on sheets#4.\n-- out/evaluate/go/outcome --",
            1,
        ),
    );
    let mut files = strip_files();
    files.extend(corp);
    let files = harnessed(&files);
    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &["--root", "my corp"]);
    let re = Regex::new(
        r"left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip (.*) strips it, ",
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
    let hd = harness_dir("my corp");
    strip_ok(
        &top.path,
        "",
        &(removed(&format!("../{hd}"), 2) + NEXT_LINE),
        &args,
    );
    same_tree(
        &top.path,
        &without(
            &after,
            &format!(r"^{}sheet/twice\.hypercase/out/evaluate/", regex::escape(&hd)),
        ),
    );
}

/// Takes the write permission from the directory `rel`, under `top`, so
/// that no file in it can be removed, and returns the guard that gives it
/// back when dropped. It returns None, saying the test is skipped, where
/// that doesn't stop a removal, as for root, and the test returns. Go:
/// readOnly, which skips the test then.
#[must_use]
fn read_only(top: &str, rel: &str) -> Option<Chmod> {
    let dir = fs::join(&[top, rel]);
    osfs::chmod(&dir, FileMode(0o555)).unwrap_or_else(|err| panic!("{err}"));
    let restore = Chmod(dir.clone(), 0o755);
    let probe = fs::join(&[dir.as_str(), "probe"]);
    if osfs::write_file(&probe, b"", FileMode(0o644)).is_ok() {
        let _ = osfs::remove(&probe);
        eprintln!(
            "skipped: a directory with no write permission takes a new file here, as it does for root, so no removal fails in it"
        );
        return None;
    }
    Some(restore)
}

/// Go: TestStripFailedRemoval. A packed file whose rewrite fails keeps all
/// its members, with a line that says why, and a registry whose removal
/// fails is left, and strip exits 1 either way, having removed the rest. It
/// keeps the registries while it leaves a member, so that strip run again,
/// once what failed is fixed, reads them as this run did, and removes the
/// members, then them. A registry it leaves keeps the registry that records
/// the root-package check of its language, so that strip run again finds
/// the check. Each fails by taking the write permission from the directory
/// the file is in.
#[test]
fn test_strip_failed_removal() {
    let files = strip_module();
    let files = &files;
    let subtests: Vec<(String, Box<dyn FnOnce() + '_>)> = vec![
        (
            "a packed file".to_owned(),
            Box::new(move || {
                const DIR: &str = "sheet";
                const FILE: &str = "sheet/twice.hypercase";
                let top = write_tree(files);
                let Some(restore) = read_only(&top.path, &format!("{FORMAT_HD}{DIR}")) else {
                    return;
                };
                let r = strip_in(&top.path, "", &[]);
                let regs_kept = format!(
                    ": left in place, since this run left files in {FORMAT_HD}, so that strip run again reads the registries as this run did.\n"
                );
                let want = format!(
                    "{root_removed}{root}{regs_kept}{abc}{regs_kept}{fmt_removed}{fmt}{regs_kept}{FORMAT_HD}{FILE}: left its members in place: rewriting it without those to remove failed: remove {full}: permission denied. Fix what failed, then run hypercase strip again.\n{NEXT_LINE}",
                    abc = reg_path("a/b/c"),
                    fmt_removed = removed(FORMAT_HD, 1),
                    fmt = reg_path("format"),
                    full = fs::join(&[top.path.as_str(), FORMAT_HD, FILE]),
                    root_removed = removed(ROOT_HD, 24),
                    root = reg_path("."),
                );
                assert!(
                    r.code == 1 && r.stderr.is_empty() && r.stdout == want,
                    "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
                    r.code,
                    r.stderr,
                    diff::lines(want.as_bytes(), r.stdout.as_bytes())
                );
                let members: Vec<String> = files
                    .keys()
                    .filter(|p| p.starts_with(&format!("{FORMAT_HD}{FILE}/")))
                    .cloned()
                    .collect();
                assert!(
                    !members.is_empty(),
                    "the fixture has no member of {FORMAT_HD}{FILE}"
                );
                same_tree(&top.path, &kept(files, &members));
                drop(restore);
                strip_ok(
                    &top.path,
                    "",
                    &(removed(FORMAT_HD, members.len()) + NEXT_LINE),
                    &[],
                );
                same_tree(&top.path, &stripped_module(files));
            }),
        ),
        (
            "a registry".to_owned(),
            Box::new(move || {
                let top = write_tree(files);
                let Some(restore) = read_only(&top.path, ABC_HD) else {
                    return;
                };
                let r = strip_in(&top.path, "", &[]);
                let want = format!(
                    "{root_removed}{root}: left in place, since this run left another go registry, so that strip run again finds the root-package check this one records.\n{abc}: left in place: removing it failed: remove {full}: permission denied. Fix what failed, then run hypercase strip again.\n{fmt_removed}{NEXT_LINE}",
                    abc = reg_path("a/b/c"),
                    full = fs::join(&[top.path.as_str(), &reg_path("a/b/c")]),
                    fmt_removed = removed(FORMAT_HD, 7),
                    root_removed = removed(ROOT_HD, 24),
                    root = reg_path("."),
                );
                assert!(
                    r.code == 1 && r.stderr.is_empty() && r.stdout == want,
                    "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
                    r.code,
                    r.stderr,
                    diff::lines(want.as_bytes(), r.stdout.as_bytes())
                );
                let (root, abc) = (reg_path("."), reg_path("a/b/c"));
                same_tree(
                    &top.path,
                    &with(
                        &stripped_module(files),
                        &[(&root, at(files, &root)), (&abc, at(files, &abc))],
                    ),
                );
                drop(restore);
                strip_ok(&top.path, "", NEXT_LINE, &[]);
                same_tree(&top.path, &stripped_module(files));
            }),
        ),
    ];
    cases(subtests);
}

/// Go: TestStripUnknownEntries. With no flags, strip removes each entry of
/// a harness directory the layout has no place for, as no update writes
/// one: a file beside the registry, a directory whose name is no corpus's,
/// a file in a corpus's directory, a directory there, a packed file whose
/// name is no archive's, and a member of a packed file that is no member
/// of a hypercase or a perturbation's variant. With --test, it leaves them. No
/// two entries' names differ only in case, so the test runs the same on a
/// disk that doesn't tell case apart.
#[test]
fn test_strip_unknown_entries() {
    let entries: Vec<(String, &str)> = vec![
        (format!("{FORMAT_HD}notes.md"), "Notes.\n"),
        (
            format!("{FORMAT_HD}Old/twice.hypercase/out/resolve/outcome"),
            "passed\n",
        ),
        (format!("{FORMAT_HD}sheet/notes.md"), "Notes.\n"),
        (
            format!("{FORMAT_HD}sheet/twice/out/resolve/outcome"),
            "passed\n",
        ),
        (
            format!("{FORMAT_HD}sheet/Old.hypercase"),
            "== out/resolve/outcome 7 ==\npassed\n\n",
        ),
        (format!("{FORMAT_HD}sheet/twice.hypercase/notes.md"), "Notes.\n"),
    ];
    let changes: Vec<(&str, &str)> = entries.iter().map(|(p, d)| (p.as_str(), *d)).collect();
    let files = with(&strip_module(), &changes);
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 24) + &removed(FORMAT_HD, 13) + NEXT_LINE),
        &[],
    );
    same_tree(&top.path, &stripped_module(&files));

    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(FORMAT_HD, 6) + NEXT_LINE),
        &["--test", &go_test("resolve")],
    );
    same_tree(
        &top.path,
        &without(
            &files,
            &format!(
                r"^{}sheet/twice\.hypercase/(variant/[^/]+/|perturbation/[^/]+/)?out/resolve/",
                regex::escape(FORMAT_HD)
            ),
        ),
    );
}

/// Go: TestStripTempFiles. With no flags, strip removes the temp files an
/// update that stopped part way left, named as tempwrite names them: in a
/// corpus's directory, and beside a registry. With --test, it leaves them.
/// A member of a packed file whose name starts with the same prefix is a
/// member like any other: here an output of evaluate's hypercase, which strip
/// removes with the hypercase's other members, with --test evaluate/go too.
#[test]
fn test_strip_temp_files() {
    let temps: Vec<String> = vec![
        format!("{ROOT_HD}sheet/{}1", tempwrite::PREFIX),
        format!("{ROOT_HD}{}3", tempwrite::PREFIX),
    ];
    for p in &temps {
        assert!(archive::is_temp(fs::base(p)), "{p} is no temp file");
    }
    let member = format!(
        "{ROOT_HD}sheet/twice.hypercase/out/evaluate/{}2",
        tempwrite::PREFIX
    );
    let mut changes: Vec<(&str, &str)> = temps.iter().map(|p| (p.as_str(), "half\n")).collect();
    changes.push((&member, "whole\n"));
    let files = with(&strip_module(), &changes);
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 27) + &removed(FORMAT_HD, 7) + NEXT_LINE),
        &[],
    );
    same_tree(&top.path, &stripped_module(&files));

    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 13) + NEXT_LINE),
        &["--test", &go_test("evaluate")],
    );
    same_tree(
        &top.path,
        &without(
            &files,
            &format!(
                "^{}[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/",
                regex::escape(ROOT_HD)
            ),
        ),
    );
}

/// Go: TestStripStaleEntries. Strip removes the files no update writes any
/// longer, even where a gap marks the hypercase they would be files of: the
/// directory of an archive that is gone, that of an archive of a corpus no
/// registry declares, and the files of a test in the harness directory of a
/// package that doesn't own it, here format's of evaluate, where the gaps
/// fixture's gap marks evaluate/go of twice. --test removes those in the
/// harness directory of the package that owns the test, and leaves the
/// marked hypercase's files there.
#[test]
fn test_strip_stale_entries() {
    let format_evaluate = format!("{FORMAT_HD}sheet/twice.hypercase/out/evaluate/outcome");
    let gone = format!("{ROOT_HD}sheet/gone.hypercase/out/evaluate/outcome");
    let tsv = format!("{ROOT_HD}tsv/x.hypercase/out/evaluate/outcome");
    let files = with(
        &gaps_module(),
        &[
            (&gone, "passed\n"),
            (&tsv, "passed\n"),
            (&format_evaluate, "passed\n"),
        ],
    );
    let top = write_tree(&files);
    strip_ok(
        &top.path,
        "",
        &(removed(ROOT_HD, 12)
            + "testdata/sheet/twice.txtar: left the hypercase evaluate/go, which the gap on line 1 of gaps marks; hypercase strip --test evaluate/go --gaps strips it, and evaluate/go's other marked hypercases\n"
            + NEXT_LINE),
        &["--test", &go_test("evaluate")],
    );
    let left = gaps_left();
    same_tree(
        &top.path,
        &with(
            &without(
                &files,
                &format!(
                    "^{}[^/]+/[^/]+/(variant/[^/]+/|perturbation/[^/]+/)?out/evaluate/",
                    regex::escape(ROOT_HD)
                ),
            ),
            &[
                (&left[0], at(&files, &left[0])),
                (&left[1], at(&files, &left[1])),
                (&format_evaluate, at(&files, &format_evaluate)),
            ],
        ),
    );

    let top = write_tree(&files);
    let r = strip_in(&top.path, "", &[]);
    assert!(
        r.code == 0 && r.stderr.is_empty(),
        "strip exited {}:\n{}{}",
        r.code,
        r.stdout,
        r.stderr
    );
    same_tree(&top.path, &kept(&files, &left));
}

/// Go: TestStripLock. Strip takes the corpus root's lock exclusively to
/// remove files, so it waits for a run that has the lock shared, as a run
/// that reads the harness directories has it, and finishes once the run
/// releases it. With the test in place of the run, strip, with files to
/// remove, is still running a second after it starts. The test's lock and
/// strip's are each a descriptor of their own, as two processes' are.
#[test]
fn test_strip_lock() {
    let files = strip_module();
    let top = write_tree(&files);
    let lock = rootlock::shared(&root::lock_in(&top.path)).unwrap_or_else(|err| panic!("{err}"));
    let (done, finished) = mpsc::channel();
    let path = top.path.clone();
    let strip = std::thread::spawn(move || {
        let _ = done.send(strip_in(&path, "", &[]));
    });
    if let Ok(r) = finished.recv_timeout(Duration::from_secs(1)) {
        drop(lock);
        panic!(
            "strip finished while the test had the lock shared, exiting {}:\n{}{}",
            r.code, r.stdout, r.stderr
        );
    }
    drop(lock);
    let r = finished.recv().expect("strip's result");
    strip.join().expect("strip's thread");
    let want = strip_all_out();
    assert!(
        r.code == 0 && r.stderr.is_empty() && r.stdout == want,
        "strip exited {}, with stderr {:?}, and printed (-want +got):\n{}",
        r.code,
        r.stderr,
        diff::lines(want.as_bytes(), r.stdout.as_bytes())
    );
    same_tree(&top.path, &stripped_module(&files));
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
/// directory, an archive, nothing or itself. Nor is anything in a harness
/// directory, as every reader of one refuses a link, since a revision's
/// tree has no files under one: a directory of checks' findings and an
/// archive's packed file each fail strip too. A link in place of
/// testdata/hypercase/, the repository's registries at its top, fails strip
/// as a failure to read the registries. test_strip_testdata_link covers
/// testdata/ itself.
#[test]
fn test_strip_links() {
    const ONE: &str = ". Nothing was removed.\nRemove it, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n";
    let files = strip_module();
    let (checks, twice) = (
        format!("{FORMAT_HD}checks"),
        format!("{ROOT_HD}sheet/twice.hypercase"),
    );
    // Each link's path and target, where a target of "" names what the
    // link replaces, and what strip says.
    let table: [(&[(&str, &str)], String); 8] = [
        (
            &[("testdata/sheet", "")],
            format!("hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"),
        ),
        (
            &[("testdata/sheet/twice.txtar", "")],
            format!("hypercase strip: testdata/ holds no symbolic links: testdata/sheet/twice.txtar is one{ONE}"),
        ),
        (
            &[("testdata/hypercase", "")],
            "hypercase strip: reading the repository's registries failed: testdata/hypercase is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again.\n".to_owned(),
        ),
        (
            &[("testdata/sheet", "../shared/missing")],
            format!("hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"),
        ),
        (
            &[("testdata/sheet", "sheet")],
            format!("hypercase strip: testdata/ holds no symbolic links: testdata/sheet is one{ONE}"),
        ),
        (
            &[("testdata/csv", ""), ("testdata/sheet", "")],
            "hypercase strip: testdata/ holds no symbolic links: testdata/csv and testdata/sheet are links. Nothing was removed.\nRemove each, or replace it with a copy of what it names, if it names anything, then run hypercase strip again.\n".to_owned(),
        ),
        (
            &[(&checks, "")],
            format!("hypercase strip: testdata/ holds no symbolic links: {checks} is one{ONE}"),
        ),
        (
            &[(&twice, "")],
            format!("hypercase strip: testdata/ holds no symbolic links: {twice} is one{ONE}"),
        ),
    ];
    for (links, want) in &table {
        let top = write_tree(&files);
        for (rel, target) in *links {
            if !link_in(&top.path, rel, target) {
                return;
            }
        }
        strip_fails(&top.path, "", 1, &[], &[want]);
        for (rel, _) in *links {
            unlink_in(&top.path, rel);
        }
        same_tree(&top.path, &files);
    }
}

/// Go: TestStripTestdataLink. A symbolic link in place of the corpus root's
/// testdata/ fails strip, exit 1, before it reads anything through it,
/// whatever the link names: a directory, nothing, itself or a file. That is
/// so at a corpus root and below one, with --root and without, and the line
/// that says to run strip again names --root where strip run without it
/// would find another corpus root, or none. The repository's registries are
/// in its testdata/, which no reader reads through a link, so a link in
/// place of it fails strip of any corpus root, found or named with --root,
/// as a failure to read the registries. With no registry once the link is
/// gone, strip run again says that none names a corpus root.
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
    let files = strip_module();
    let files = &files;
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
                    let top = write_tree(files);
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
                    same_tree(&top.path, files);
                }),
            ));
        }
    }
    let found = &found;
    subtests.push((
        "testdata naming a directory, with no testdata/hypercase/".to_owned(),
        Box::new(move || {
            let files = self::files(&[("testdata/sheet/twice.txtar", TWICE_HAND)]);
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
    let out = removed(&format!("../{STEP09_HD}"), 16) + NEXT_LINE;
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
                &without(&files, &format!("^{}", regex::escape(STEP09_HD))),
            );
        });
        (names.to_owned(), f)
    }));
}

/// Go: TestStripRegistryUnread. A registry's file that can't be read fails
/// strip, which names it, and nothing is removed: a directory in its place,
/// and a file with no permissions.
#[test]
fn test_strip_registry_unread() {
    let reg = reg_path(".");
    let in_place = format!("{reg}/x");
    let files = with(&strip_module(), &[(&reg, ""), (&in_place, "x\n")]);
    let top = write_tree(&files);
    strip_fails(
        &top.path,
        "",
        1,
        &[],
        &[
            "hypercase strip: testdata/hypercase/go/_top/registry.json can't be read as a registry: it is no registry: a registry is a regular file. Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run hypercase strip again.\n",
        ],
    );
    same_tree(&top.path, &files);

    let files = strip_module();
    let top = write_tree(&files);
    let full = fs::join(&[top.path.as_str(), &reg]);
    osfs::chmod(&full, FileMode(0)).unwrap_or_else(|err| panic!("{err}"));
    let _restore = Chmod(full.clone(), 0o644);
    if osfs::read_file(&full).is_ok() {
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
            "hypercase strip: reading the repository's registries failed: reading testdata/hypercase/go/_top/registry.json: permission denied. Nothing was removed.\nFix what failed, then run hypercase strip again.\n",
        ],
    );
    osfs::chmod(&full, FileMode(0o644)).unwrap_or_else(|err| panic!("{err}"));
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

/// The harness directory of the toy's Rust package in `pkg`, a slash path
/// from the toy's directory, by its slash path from the repository's
/// testdata/hypercase/, ending in a slash. Go: the harness function of
/// TestStripToys, of the toy's Go packages.
fn toy_harness(pkg: &str) -> String {
    let hd = registry::dir_of(LANG.rust, &dir_at(&fs::join(&[TOY_AT, pkg])));
    format!(
        "{}/",
        hd.strip_prefix(&format!("{REGISTRIES}/")).unwrap_or(&hd)
    )
}

/// Go: TestStripToys. On a copy of the walkthrough's toy workspace,
/// stripping each of its corpus roots, then running the update over the
/// whole workspace until it changes nothing, gives back every file as it
/// was. Strip removes files of the harness directories and changes nothing
/// else. Stale files a person left are gone after strip: a removed suite's
/// files, in twice's directory in the harness directory of each root's
/// package at the root, and a findings file no check writes. The toy's
/// known gaps keep their files: step04's negative's are all of hypercases a gap
/// marks.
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

    let mut stale = BTreeMap::from([(
        format!("{}checks/gone.txt", toy_harness("step06")),
        "sheet/twice gone\n".to_owned(),
    )]);
    for r in &roots {
        let hd = toy_harness(r);
        assert!(
            want_regs.contains_key(&format!("{hd}{}", root::REGISTRY_FILE)),
            "the toy has no package at its corpus root {r}"
        );
        stale.insert(
            format!("{hd}sheet/twice.hypercase/out/gone/outcome"),
            "passed\n".to_owned(),
        );
    }
    for (p, data) in &stale {
        if let Some((file, name)) = subtree::split_member(p) {
            subtree::rewrite(&fs::join(&[regs.as_str(), file]), |m| {
                m.insert(name.to_owned(), data.as_bytes().to_vec());
            })
            .unwrap_or_else(|err| panic!("{err}"));
            continue;
        }
        let full = fs::join(&[regs.as_str(), p]);
        osfs::mkdir_all(&fs::dir(&full), FileMode(0o755)).unwrap_or_else(|err| panic!("{err}"));
        osfs::write_file(&full, data.as_bytes(), FileMode(0o644))
            .unwrap_or_else(|err| panic!("{err}"));
    }
    strip_toy(dir, &roots);
    same_tree(dir, &want);
    let stripped_regs = tree(&regs);
    let mut errs = Vec::new();
    for (p, data) in &stripped_regs {
        if want_regs.get(p) != Some(data) {
            errs.push(format!(
                "strip left {p}, which the toy doesn't commit, or changed it"
            ));
        }
    }
    let step04 = toy_harness("step04");
    let negative = Regex::new(&format!(
        r"^{}(~[^/]+)?/sheet/negative\.hypercase/",
        regex::escape(step04.strip_suffix('/').unwrap_or(&step04))
    ))
    .expect("a regexp");
    let mut n = 0;
    for p in want_regs.keys() {
        if negative.is_match(p) {
            n += 1;
            if !stripped_regs.contains_key(p) {
                errs.push(format!(
                    "strip removed {p}, a file of a hypercase of step04's negative, each of which a gap marks"
                ));
            }
        }
    }
    if n == 0 {
        errs.push("step04's negative has no files in a harness directory".to_owned());
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));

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
/// in the update before the packages that write prices' calc files back,
/// write every report as it was. A report test copies its corpus root as it
/// finds it, and in the update of the whole workspace, the other packages
/// over the root write their files back while it runs (#74). The report
/// tests run twice, each time with the committed reports removed: first
/// alone, with every corpus stripped, then after the update of their own
/// packages alone, as cargo test --workspace can order them, where prices
/// has the files of its own package's hypercases and none of calc's, which each
/// root's cli package writes.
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
    let files = tree(&toy.top);
    for pkg in &pkgs {
        let own = format!(
            "{REGISTRIES}/{}sheet/prices.hypercase/out/evaluate/outcome",
            toy_harness(pkg)
        );
        let calc = format!(
            "{REGISTRIES}/{}sheet/prices.hypercase/out/calc/outcome",
            toy_harness(&format!("{pkg}/cli"))
        );
        let (has_own, has_calc) = (files.contains_key(&own), files.contains_key(&calc));
        assert!(
            has_own && !has_calc,
            "after the update of {} alone, {own} is there: {has_own}, and {calc}: {has_calc}, where the report tests are to find the first and not the second",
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
