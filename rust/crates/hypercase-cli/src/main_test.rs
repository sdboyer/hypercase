// Ported from github.com/sdboyer/hypercase/cmd/hypercase/main_test.go (6e78c84).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// Go's tests of the command call its run function in the package, as these
// call crate::run. Their fixtures are Go modules, marked by a go.mod; here
// each is a Cargo workspace, marked by a manifest with a workspace table, as
// hypercase::toolchain says. Go's messages name Go's toolchain: the module
// root, the module-root corpus and the update, go test ./.... Here they name
// what stands for each, as hypercase::toolchain says: the workspace root,
// the workspace-root corpus and cargo test --workspace.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use hypercase::archive::{self, OUT, OUTCOME_FILE, SKIPPED, STOPPED, VIA};
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry::{IssueLink, Path, Property, RAW_INPUT, Registry, Suite};
use hypercase::internal::{diff, osfs, revmap};
use hypercase::toolchain::MANIFEST;
use jenny::fs;

use crate::fixture_test::{SHEETS_LINK, sheets, strings};
use crate::run;

/// Runs each case of a table, and then fails the test if any case failed,
/// naming each that did. A case fails by panicking, and the cases after it
/// run all the same. Go: a table's subtests, each run with t.Run.
#[track_caller]
pub(crate) fn cases<'a>(cases: impl IntoIterator<Item = (String, Box<dyn FnOnce() + 'a>)>) {
    let mut failed = Vec::new();
    for (name, f) in cases {
        if catch_unwind(AssertUnwindSafe(f)).is_err() {
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "failed cases: {}", failed.join("; "));
}

/// A new, empty directory under the temp dir, which the caller removes.
pub(crate) fn temp_dir() -> String {
    static N: AtomicUsize = AtomicUsize::new(0);
    loop {
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = fs::join(&[
            osfs::temp_dir().as_str(),
            &format!("hypercase-cli-test-{}-{n}", std::process::id()),
        ]);
        match std::fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("TempDir: {e}"),
        }
    }
}

/// Commits each set of files in turn, as the whole working tree, and
/// returns the commits. Go: revisions.
pub(crate) fn revisions(g: &Repo, revs: &[BTreeMap<String, String>]) -> Vec<String> {
    let mut commits = Vec::new();
    for (i, files) in revs.iter().enumerate() {
        let entries = osfs::read_dir(&g.dir).unwrap_or_else(|err| panic!("{err}"));
        for e in &entries {
            if e.name() != ".git" {
                g.remove(&[e.name()]);
            }
        }
        g.write(files);
        commits.push(g.commit(&format!("revision {i}")));
    }
    commits
}

/// The workspace manifest every fixture's root holds. Go: the go.mod of
/// module example.com/m.
pub(crate) const WORKSPACE_MANIFEST: &str = "[workspace]\n";

/// A workspace whose corpus root is its root, with one registry, over the
/// corpus sheet, and the archives given by name, each with the inputs files
/// of [`mapped`]. Go: module.
pub(crate) fn module(archives: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (
            "testdata/hypercase.json".to_owned(),
            marshal(&module_registry()),
        ),
    ]);
    for (name, data) in archives {
        files.insert(format!("testdata/sheet/{name}.txtar"), mapped(data));
    }
    files
}

/// A registry's file, as Go's string(r.Marshal()).
pub(crate) fn marshal(r: &Registry) -> String {
    String::from_utf8(r.marshal()).expect("a registry is UTF-8")
}

/// An archive with an inputs file for each cell that ran and has none, as
/// the update writes one for a cell whose output declarations give no
/// ranges: each of the cell's files, its product's named via/<lift>/<path>,
/// by its path line alone. So a fixture written without inputs files is
/// what an update would commit, and the report finds no cell that ran
/// without one. Each inputs file is added after the archive's last section,
/// and an archive that doesn't end with a newline is returned as it is. Go:
/// mapped.
pub(crate) fn mapped(data: &str) -> String {
    if !data.ends_with('\n') {
        return data.to_owned();
    }
    #[derive(Default)]
    struct Cell {
        ran: bool,
        has: bool,
        files: Vec<revmap::File>,
    }
    let mut cells: BTreeMap<String, Cell> = BTreeMap::new(); // by the cell's directory, <prefix>out/<column>/
    let mut order: Vec<String> = Vec::new();
    fn cell_of<'a>(
        cells: &'a mut BTreeMap<String, Cell>,
        order: &mut Vec<String>,
        dir: String,
    ) -> &'a mut Cell {
        if !cells.contains_key(&dir) {
            order.push(dir.clone());
        }
        cells.entry(dir).or_default()
    }
    for s in archive::parse(data.as_bytes()).sections {
        let (case, rest) = archive::split_case(&s.name);
        let prefix = match case {
            Some((_, "")) => continue, // a section no case holds
            Some((kind, name)) => format!("{}/{name}/", kind.as_str()),
            None => String::new(),
        };
        let (top, below) = rest.split_once('/').unwrap_or((rest, ""));
        let (col, file) = below.split_once('/').unwrap_or((below, ""));
        if col.is_empty() || file.is_empty() {
            continue;
        }
        if top == OUT {
            let c = cell_of(&mut cells, &mut order, format!("{prefix}{OUT}/{col}/"));
            if file == OUTCOME_FILE {
                c.ran = archive::parse_outcome(&s.data)
                    .is_ok_and(|o| o.state() != SKIPPED && o.state() != STOPPED);
            } else if file == revmap::NAME {
                c.has = true;
            } else {
                c.files.push(revmap::File {
                    path: file.as_bytes().to_vec(),
                    ..revmap::File::default()
                });
            }
        } else if top == VIA {
            let c = cell_of(&mut cells, &mut order, format!("{prefix}{OUT}/{col}/"));
            c.files.push(revmap::File {
                path: rest.as_bytes().to_vec(),
                ..revmap::File::default()
            });
        }
    }
    let mut data = data.to_owned();
    for dir in &order {
        let c = &cells[dir];
        if c.ran && !c.has {
            data.push_str(&format!("-- {dir}{} --\n", revmap::NAME));
            data.push_str(&String::from_utf8(revmap::format(&c.files)).expect("UTF-8 paths"));
        }
    }
    data
}

/// A column over the corpus `corpus` that reads its raw input, and
/// probes nothing. Go: the registry.Suite literals of the tests, each with
/// Consumes registry.RawInput and Probe new(false).
pub(crate) fn suite(name: &str, description: &str, corpus: &str) -> Suite {
    Suite {
        name: name.to_owned(),
        description: description.to_owned(),
        consumes: RAW_INPUT.to_owned(),
        corpora: strings(&[corpus]),
        paths: vec![Path {
            corpus: corpus.to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        ..Suite::default()
    }
}

/// The registry of [`module`]. Go: moduleRegistry.
pub(crate) fn module_registry() -> Registry {
    Registry {
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: ".".to_owned(),
        root_package: true,
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: SHEETS_LINK.to_owned(),
        }],
        properties: vec![Property {
            name: "circular".to_owned(),
            description: "A loop.".to_owned(),
        }],
        suites: vec![
            suite("calc", "Runs calc.", "sheet"),
            suite("evaluate", "Evaluates.", "sheet"),
        ],
        ..Registry::default()
    }
}

/// What a run of the command wrote, and its exit code. Go: result.
#[derive(Clone, Debug, Default)]
pub(crate) struct Output {
    pub(crate) stdout: String,
    pub(crate) stderr: String,
    pub(crate) code: i32,
}

/// Runs the command in the directory `dir` of `top`, by slash path relative
/// to it, with git's environment `env`, or this process's when `None`.
pub(crate) fn run_in(top: &str, dir: &str, env: Option<&[String]>, args: &[&str]) -> Output {
    let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
    let (mut out, mut errb) = (Vec::new(), Vec::new());
    let code = run(&fs::join(&[top, dir]), env, &args, &mut out, &mut errb);
    Output {
        stdout: String::from_utf8(out).expect("stdout is UTF-8"),
        stderr: String::from_utf8(errb).expect("stderr is UTF-8"),
        code,
    }
}

/// Runs the command in a directory of the repository, relative to its top.
/// Go: hypercase.
pub(crate) fn hypercase(g: &Repo, dir: &str, args: &[&str]) -> Output {
    run_in(&g.dir, dir, Some(&gittest::env()), args)
}

/// Runs the command and fails the test unless it succeeds, writing nothing
/// on stderr. Go: ok.
#[track_caller]
pub(crate) fn ok(g: &Repo, dir: &str, args: &[&str]) -> String {
    let r = hypercase(g, dir, args);
    assert!(
        r.code == 0,
        "hypercase {} exited {}:\n{}",
        args.join(" "),
        r.code,
        r.stderr
    );
    assert!(
        r.stderr.is_empty(),
        "hypercase {} wrote to stderr:\n{}",
        args.join(" "),
        r.stderr
    );
    r.stdout
}

/// Runs the command and fails the test unless it exits with `code`, saying
/// each of `want` on stderr, and writing nothing on stdout. Go: fails.
#[track_caller]
pub(crate) fn fails(g: &Repo, dir: &str, code: i32, args: &[&str], want: &[&str]) {
    let r = hypercase(g, dir, args);
    assert!(
        r.code == code,
        "hypercase {} exited {}, want {code}:\n{}",
        args.join(" "),
        r.code,
        r.stderr
    );
    assert!(
        r.stdout.is_empty(),
        "hypercase {} wrote to stdout:\n{}",
        args.join(" "),
        r.stdout
    );
    for w in want {
        assert!(
            r.stderr.contains(w),
            "hypercase {}: stderr doesn't hold {:?}:\n{}",
            args.join(" "),
            w,
            r.stderr
        );
    }
}

/// Fails the test unless `got` is the golden `name`. Go: golden, which
/// rewrites the golden under HYPERCASE_UPDATE_GOLDEN=1. The goldens are
/// Go's, vendored, which no test here rewrites.
#[track_caller]
pub(crate) fn golden(name: &str, got: &str) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../third_party/hypercase/cmd/hypercase/testdata")
        .join(name);
    let want = std::fs::read_to_string(&p).unwrap_or_else(|err| panic!("{}: {err}", p.display()));
    if want != got {
        panic!(
            "testdata/{name} differs (-golden +got):\n{}",
            diff::lines(want.as_bytes(), got.as_bytes())
        );
    }
}

/// Go: TestText. The plain-text report of the sheets fixture, whose change
/// is the walkthrough's, with one change of each rank.
#[test]
#[ignore = "catch-up: C5"]
fn test_text() {
    let (g, a, b) = sheets();
    golden(
        "sheets.txt",
        &ok(&g, "step09", &["report", "-text", &a, &b]),
    );
}
