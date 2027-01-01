// Ported from github.com/sdboyer/hypercase/cmd/hypercase/main_test.go (14b8f25f).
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

use hypercase::archive::{
    self, Archive, DECLINED, DELETE, IN, InputId, InputKind, Member, OUT, OUTCOME_FILE, SKIPPED,
    STOPPED, VIA,
};
use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::registry;
use hypercase::internal::registry::{
    Flaw, IssueLink, Path, RAW_INPUT, Registry, Suite, TypeName, Update,
};
use hypercase::internal::root::{
    self, RepoDir, package_of_harness_dir, parse_package, parse_repo_dir, top_dir,
};
use hypercase::internal::{diff, osfs, revmap, subtree};
use hypercase::toolchain::{LANG, MANIFEST, TEST_COMMAND, TEST_FILES};
use jenny::fs;

use crate::fixture_test::{SHEETS_LINK, sheets, strings};
use crate::model_test::normalized;
use crate::page_test::holds;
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
        write(g, files);
        commits.push(g.commit(&format!("revision {i}")));
    }
    commits
}

/// Writes files to the repository as [`Repo::write`] does, but a member of
/// a packed file, by its location, as [`subtree::split_member`] splits it,
/// into its packed file, then moves each section an update writes out of
/// each archive among them, into the archive's packed file in the harness
/// directory of the package whose update writes it, by the registries in
/// the repository, as an update leaves it: a perturbation's variant's input
/// in its owner's, a hypercase's files in its test's owner's, and the rest in
/// the first registry's of the file's language. So a fixture can give a
/// hypercase's files in its archive, and gives all of them: an archive with any
/// such file loses what its directory in each harness directory had. An
/// archive that doesn't end with a newline stays as it is, as one whose
/// name starts with . or _, which no corpus lists, does, and one under a
/// corpus root whose registries can't be read: no command reads an archive
/// there. Go: write.
pub(crate) fn write(g: &Repo, files: &BTreeMap<String, String>) {
    let mut plain: BTreeMap<String, String> = BTreeMap::new();
    // By packed file: the members to write, by name.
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
                plain.insert(p.clone(), data.clone());
            }
        }
    }
    g.write(&plain);
    let mut declared: BTreeMap<String, Option<registry::Declared>> = BTreeMap::new();
    let mut moved: BTreeMap<String, String> = BTreeMap::new();
    for (p, data) in &plain {
        let parts: Vec<&str> = p.split('/').collect();
        let Some(i) = parts.len().checked_sub(3) else {
            continue;
        };
        let Some(name) = parts[parts.len() - 1].strip_suffix(".txtar") else {
            continue;
        };
        if parts[i] != "testdata"
            || name.starts_with(['.', '_'])
            || !archive::valid_corpus_dir(parts[i + 1])
            || !data.ends_with('\n')
        {
            continue;
        }
        let mut dir = vec!["."];
        dir.extend(&parts[..i]);
        let (c, corpus) = (fs::join(&dir), parts[i + 1]);
        let d = declared.entry(c.clone()).or_insert_with(|| {
            registry::read_declared(&osfs::dir_fs(&g.dir), &dir_at(&c), false).ok()
        });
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
            members
                .entry(format!(
                    "{}/{}",
                    registry::dir_of(&w.lang, &w.dir),
                    subtree::packed_file(corpus, name)
                ))
                .or_default()
                .insert(m.harness_path(), sec.data.clone());
        }
        if hand.sections.len() < a.sections.len() {
            remove_harnessed(g, corpus, name);
        }
        moved.insert(
            p.clone(),
            String::from_utf8(hand.format()).expect("an archive of UTF-8"),
        );
    }
    g.write(&moved);
    for (file, ms) in members {
        let full = fs::join(&[g.dir.as_str(), &file]);
        subtree::rewrite(&full, |m| m.extend(ms)).unwrap_or_else(|err| panic!("{err}"));
    }
}

/// The bytes of the member at `p`, a member's location from the top of
/// `g`, as [`subtree::split_member`] splits it, or an error that is a
/// not-exist error where its packed file has no such member. Go:
/// readMember.
pub(crate) fn read_member(g: &Repo, p: &str) -> Result<Vec<u8>, jenny::Error> {
    let (file, name) =
        subtree::split_member(p).unwrap_or_else(|| panic!("{p} is no member's location"));
    let data = osfs::read_file(&fs::join(&[g.dir.as_str(), file]))?;
    let ms = subtree::unpack(&data).unwrap_or_else(|err| panic!("{err}"));
    ms.into_iter()
        .find(|m| m.name == name)
        .map(|m| m.data)
        .ok_or_else(|| jenny::Error::wrap(p, jenny::Error::typed(jenny::fs::NotExist)))
}

/// Removes the member at `p`, a member's location from the top of `g`, from
/// its packed file. Go: removeMember.
pub(crate) fn remove_member(g: &Repo, p: &str) {
    let (file, name) =
        subtree::split_member(p).unwrap_or_else(|| panic!("{p} is no member's location"));
    subtree::rewrite(&fs::join(&[g.dir.as_str(), file]), |m| {
        m.remove(name);
    })
    .unwrap_or_else(|err| panic!("{err}"));
}

/// Removes the packed file of the archive of the given name in the corpus
/// from every harness directory in the repository. Go: removeHarnessed.
pub(crate) fn remove_harnessed(g: &Repo, corpus: &str, name: &str) {
    let regs = fs::join(&[g.dir.as_str(), root::REGISTRIES]);
    let Ok(langs) = osfs::read_dir(&regs) else {
        return;
    };
    for l in &langs {
        let Ok(harnesses) = osfs::read_dir(&fs::join(&[regs.as_str(), l.name()])) else {
            continue;
        };
        for h in &harnesses {
            let f = fs::join(&[
                regs.as_str(),
                l.name(),
                h.name(),
                &subtree::packed_file(corpus, name),
            ]);
            if osfs::lstat(&f).is_ok() {
                osfs::remove(&f).unwrap_or_else(|err| panic!("{err}"));
            }
        }
    }
}

/// Removes the archive at `p`, a slash path from the top, and its packed
/// file in every harness directory, as removing the archive and running the
/// updates leaves the tree. Go: removeArchive.
pub(crate) fn remove_archive(g: &Repo, p: &str) {
    g.remove(&[p]);
    let name = fs::base(p);
    remove_harnessed(
        g,
        fs::base(&fs::dir(p)),
        name.strip_suffix(".txtar").unwrap_or(name),
    );
}

/// The location, from the top of `g`, of the member, as the archive's
/// grammar names it, of the archive at `p`, a slash path from the top: in
/// its packed file in the harness directory of the package whose update
/// writes it, as [`write`] puts it, and as [`subtree::split_member`] splits
/// it. Go: harnessFile.
pub(crate) fn harness_file(g: &Repo, p: &str, member: &str) -> String {
    let m = archive::parse_member(member).unwrap_or_else(|err| panic!("{err}"));
    let parts: Vec<&str> = p.split('/').collect();
    let (corpus, file) = (parts[parts.len() - 2], parts[parts.len() - 1]);
    let name = file.strip_suffix(".txtar").unwrap_or(file);
    let mut dir = vec!["."];
    dir.extend(&parts[..parts.len() - 3]);
    let d = registry::read_declared(&osfs::dir_fs(&g.dir), &dir_at(&fs::join(&dir)), false)
        .unwrap_or_else(|err| panic!("{err:?}"));
    let w = writer_of(&d, corpus, &m);
    format!(
        "{}/{}/{}",
        registry::dir_of(&w.lang, &w.dir),
        subtree::packed_file(corpus, name),
        m.harness_path()
    )
}

/// The registry, of `d`, of the package whose update writes the file of the
/// member `m` of an archive of the corpus, as [`write`] says. Go: writerOf.
pub(crate) fn writer_of(d: &registry::Declared, corpus: &str, m: &Member) -> registry::Reg {
    let (input, top) = (m.input(), m.top());
    let mut lang = m.test().lang();
    if input.kind() == Some(InputKind::Perturbation) && [IN, DELETE, DECLINED].contains(&top) {
        lang = input.lang();
        if let Some(cp) = d
            .corpus(corpus)
            .and_then(|c| c.perturbations.iter().find(|cp| cp.id == *input))
        {
            return cp.owner.clone();
        }
    } else if let Some(owner) = d.test(m.test()).and_then(|t| t.owner.as_ref()) {
        return owner.clone();
    }
    d.regs
        .iter()
        .find(|g| g.lang == lang)
        .cloned()
        .unwrap_or_else(|| panic!("no {lang} registry for the harness directory of {m}"))
}

/// The workspace manifest every fixture's root holds. Go: the go.mod of
/// module example.com/m.
pub(crate) const WORKSPACE_MANIFEST: &str = "[workspace]\n";

/// Makes the directory `dir` of `files`, a slash path from the workspace
/// root, a package with tests, as the update writes a registry only in one:
/// gives it a file in its tests directory, and a manifest, if it has none.
/// Go: the package's _test.go file, such as m_test.go.
pub(crate) fn with_tests(files: &mut BTreeMap<String, String>, dir: &str) {
    files
        .entry(fs::join(&[dir, MANIFEST.rust]))
        .or_insert_with(|| "[package]\n".to_owned());
    files.insert(fs::join(&[dir, "tests/x.rs"]), String::new());
}

/// A workspace whose corpus root is its root, with one registry, over the
/// corpus sheet, of a package at the root with tests, by [`with_tests`], as
/// the update writes one, and the archives given by name, each with the
/// inputs files of [`mapped`]. Go: module.
pub(crate) fn module(archives: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (reg_path("."), reg_in(".", &module_registry())),
    ]);
    with_tests(&mut files, ".");
    for (name, data) in archives {
        files.insert(format!("testdata/sheet/{name}.txtar"), mapped(data));
    }
    files
}

/// `files`, those of a workspace whose corpus root is its root and the top
/// of its repository, as they are with the workspace in `dir`, a slash path
/// from the top, below a workspace at the top: each file under `dir`, and
/// each harness directory's at the top, named by its package's path from
/// there, its registry recording its corpus root's. Go: under.
pub(crate) fn under(dir: &str, files: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]);
    let prefix = format!("{}/", root::REGISTRIES);
    for (p, data) in files {
        let parts: Vec<&str> = p
            .strip_prefix(&prefix)
            .map_or(Vec::new(), |rest| rest.splitn(3, '/').collect());
        let [l, harness, rest] = parts[..] else {
            out.insert(format!("{dir}/{p}"), data.clone());
            continue;
        };
        let pkg = package_of_harness_dir(harness)
            .unwrap_or_else(|| panic!("{p} is in no package's harness directory"));
        let moved = registry::dir_of(l, &dir_at(&fs::join(&[dir, pkg.dir()])));
        if rest != root::REGISTRY_FILE {
            out.insert(format!("{moved}/{rest}"), data.clone());
            continue;
        }
        let mut g = registry::parse(data.as_bytes())
            .unwrap_or_else(|err| panic!("the registry {p}: {err}"));
        g.corpus_root = dir_at(&fs::join(&[dir, g.corpus_root.dir()]));
        out.insert(format!("{moved}/{rest}"), marshal(&g));
    }
    out
}

/// The registry `r`, as the update of a package over the corpus root `c`, a
/// slash path from the repository's top, writes it: with `c` as its corpus
/// root, and Rust's test file patterns, which [`with_tests`] gives a file
/// of. Go: regIn.
pub(crate) fn reg_in(c: &str, r: &Registry) -> String {
    let mut r = r.clone();
    r.corpus_root = dir_at(c);
    r.test_files = TEST_FILES.rust.iter().map(|p| p.to_string()).collect();
    marshal(&r)
}

/// The path of the Go registry of the package in `dir`, a slash path from
/// the repository's top, from the top. Go: regPath.
pub(crate) fn reg_path(dir: &str) -> String {
    registry::path_of(
        LANG.go,
        &parse_package(dir).unwrap_or_else(|err| panic!("{err}")),
    )
}

/// The update the tests' registries record, of a workspace at the
/// repository's top. Go: mUpdate.
pub(crate) fn m_update() -> Update {
    Update {
        dir: top_dir(),
        command: format!("M_UPDATE_GOLDEN=1 {}", TEST_COMMAND.rust),
    }
}

/// The directory `dir` of the repository, which parse_repo_dir accepts. Go:
/// dirAt.
pub(crate) fn dir_at(dir: &str) -> RepoDir {
    parse_repo_dir(dir).unwrap_or_else(|err| panic!("{err}"))
}

/// Why a reader refuses a stale registry of Rust's, whose test file
/// patterns, as [`reg_in`] records them, match no file.
pub(crate) fn stale_why() -> String {
    format!(
        "its test file patterns, {}, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers",
        TEST_FILES.rust.join(" and ")
    )
}

/// A registry's file, as Go's string(r.Marshal()).
pub(crate) fn marshal(r: &Registry) -> String {
    String::from_utf8(r.marshal()).expect("a registry is UTF-8")
}

/// An archive with an inputs file for each hypercase that ran and has none, as the
/// update writes one for a hypercase whose output declarations give no ranges: each
/// of the hypercase's files, its product's named as [`revmap::product`] names them,
/// by its path line alone. So a fixture written without inputs files is what an
/// update would commit, and the report finds no hypercase that ran without one. Each
/// inputs file is added after the archive's last section, and an archive that
/// doesn't end with a newline is returned as it is. A skipped hypercase gets none,
/// as from the update, which writes skipped only where a probe skips the hypercase:
/// a fixture that commits one gives its test a probe, since the loader reads a
/// skipped hypercase in a test with none as one a run runs, which has an inputs
/// file.
/// Go: mapped.
pub(crate) fn mapped(data: &str) -> String {
    if !data.ends_with('\n') {
        return data.to_owned();
    }
    #[derive(Default)]
    struct Hypercase {
        ran: bool,
        has: bool,
        files: Vec<revmap::File>,
    }
    // By the hypercase's directory, <prefix>out/<test>/<lang>/.
    let mut hypercases: BTreeMap<String, Hypercase> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    fn hypercase_of<'a>(
        hypercases: &'a mut BTreeMap<String, Hypercase>,
        order: &mut Vec<String>,
        m: &Member,
    ) -> &'a mut Hypercase {
        let dir = m.input().out_dir(m.test());
        if !hypercases.contains_key(&dir) {
            order.push(dir.clone());
        }
        hypercases.entry(dir).or_default()
    }
    for s in archive::parse(data.as_bytes()).sections {
        let Ok(m) = archive::parse_member(&s.name) else {
            continue; // a section no hypercase has
        };
        if m.path().is_empty() {
            continue;
        }
        if m.top() == OUT {
            let c = hypercase_of(&mut hypercases, &mut order, &m);
            if m.path() == OUTCOME_FILE {
                c.ran = archive::parse_outcome(&s.data)
                    .is_ok_and(|o| o.state() != SKIPPED && o.state() != STOPPED);
            } else if m.path() == revmap::NAME {
                c.has = true;
            } else {
                c.files.push(revmap::File {
                    path: m.path().as_bytes().to_vec(),
                    ..revmap::File::default()
                });
            }
        } else if m.top() == VIA {
            let c = hypercase_of(&mut hypercases, &mut order, &m);
            c.files.push(revmap::File {
                path: revmap::product(&InputId::BASE, m.test().name(), m.path()).into_bytes(),
                ..revmap::File::default()
            });
        }
    }
    let mut data = data.to_owned();
    for dir in &order {
        let c = &hypercases[dir];
        if c.ran && !c.has {
            data.push_str(&format!("-- {dir}{} --\n", revmap::NAME));
            data.push_str(&String::from_utf8(revmap::format(&c.files)).expect("UTF-8 paths"));
        }
    }
    data
}

/// A test over the corpus `corpus` that reads its raw input, and
/// probes nothing. Go: the registry.Suite literals of the tests, each with
/// Consumes registry.RawInput and Probe new(false).
pub(crate) fn suite(name: &str, description: &str, corpus: &str) -> Suite {
    Suite {
        name: name.to_owned(),
        description: description.to_owned(),
        consumes: raw_input(),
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
        update: m_update(),
        root_package: true,
        issue_links: vec![IssueLink {
            pattern: r"sheets#(\d+)".to_owned(),
            url: SHEETS_LINK.to_owned(),
        }],
        flaws: vec![Flaw {
            name: "circular".to_owned(),
            description: "A loop.".to_owned(),
        }],
        suites: vec![
            // calc has a probe, which skips the fixtures' sheets with no
            // formulas.
            Suite {
                probe: Some(true),
                ..suite("calc", "Runs calc.", "sheet")
            },
            suite("evaluate", "Evaluates.", "sheet"),
        ],
        ..Registry::default()
    }
}

/// `r` with each of its suites over the raw input of `testdata/sheet/`
/// consuming `go_type`, the corpus type of sheet, as a tree whose
/// registries declare that type needs: registries that give a directory
/// both a corpus type and suites over its raw input disagree, which fails
/// every reader of them. Go: consuming.
pub(crate) fn consuming(mut r: Registry, go_type: &TypeName) -> Registry {
    for s in &mut r.suites {
        if s.raw() && s.corpora.iter().any(|c| c == "sheet") {
            s.consumes = go_type.clone();
        }
    }
    r
}

/// A type as a registry records it, by its spelling and its path.
pub(crate) fn type_name(spelling: &str, path: &str) -> TypeName {
    TypeName {
        spelling: spelling.to_owned(),
        path: path.to_owned(),
    }
}

/// The raw input view as a Go suite's input records it. Go: rawInput.
pub(crate) fn raw_input() -> TypeName {
    type_name(RAW_INPUT, "io/fs.FS")
}

/// The corpus type of the sheet corpus, m.Sheet, as a Go registry records
/// it.
pub(crate) fn m_sheet() -> TypeName {
    type_name("m.Sheet", "example.com/m.Sheet")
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
/// Go's, read from the Go tree, which no test here rewrites.
#[track_caller]
pub(crate) fn golden(name: &str, got: &str) {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../cmd/hypercase/testdata")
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
fn test_text() {
    let (g, a, b) = sheets();
    golden(
        "sheets.txt",
        &ok(&g, "step09", &["report", "--format", "text", &a, &b]),
    );
}

/// The URL of a view that the Markdown report of the sheets fixture links
/// to.
const SHEETS_VIEW: &str = "https://example.com/view/sheets.html";

/// Go: TestMarkdown. The Markdown report of the sheets fixture, with a link
/// to a view, is its head alone, the same on every run: the head of the
/// report with no view, with the link before the revisions. With no view,
/// the report has its details. The goldens record both, with Go's commits
/// (see [`normalized`]).
#[test]
fn test_markdown() {
    let (g, a, b) = sheets();
    let args = [
        "report",
        "--format",
        "markdown",
        "--view-url",
        SHEETS_VIEW,
        &a,
        &b,
    ];
    let md = ok(&g, "step09", &args);
    assert!(
        ok(&g, "step09", &args) == md,
        "two runs over the same revisions wrote different reports"
    );
    golden("sheets.md", &normalized(&md, &a, &b));
    let full = ok(&g, "step09", &["report", "--format", "markdown", &a, &b]);
    golden("sheets-details.md", &normalized(&full, &a, &b));
    let link = format!("[The view of this change](<{SHEETS_VIEW}>)\n\n");
    let head = md.replacen(&link, "", 1);
    assert!(
        head.strip_suffix('\n')
            .is_some_and(|head| full.starts_with(&format!("{head}\n\n<details>"))),
        "the report with a view, less its link, is no head of the report with none, before its details:\n{md}"
    );
}

/// Go: TestMarkdownCut. The Markdown report of the sheets fixture, with no
/// view and capped below its length, keeps its state, and stops its details
/// before the first entry that doesn't fit, with a line that says so and
/// names the HTML page. It is no longer than the cap.
#[test]
fn test_markdown_cut() {
    let (g, a, b) = sheets();
    const LIMIT: usize = 1650;
    let md = ok(
        &g,
        "step09",
        &[
            "report",
            "--format",
            "markdown",
            "--max-bytes",
            &LIMIT.to_string(),
            &a,
            &b,
        ],
    );
    assert!(
        md.len() <= LIMIT,
        "the report is {} bytes, over the cap of {LIMIT}",
        md.len()
    );
    // The golden records a known gap, #130: a rank's heading gives the
    // rank's whole count, here bytes changed: 4, over the three of its hypercases
    // shown before the details stop. Go's commits, in place of this run's,
    // are as long, so the report is cut where Go's is.
    golden("sheets-cut.md", &normalized(&md, &a, &b));
}

/// The command passes --view-url through: the Markdown report of two revisions
/// with a view links to it and is the head of the report with none, before its
/// details. test_markdown shows it of the sheets fixture; this shows it of a
/// module of its own. Go has no such test.
#[test]
fn test_markdown_view_url() {
    const VIEW: &str = "https://example.com/view/x.html";
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\nskipped no formulas\n",
            )]),
        ],
    );
    let md = ok(
        &g,
        "",
        &[
            "report",
            "--format",
            "markdown",
            "--view-url",
            VIEW,
            &c[0],
            &c[1],
        ],
    );
    let full = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    let link = format!("[The view of this change](<{VIEW}>)\n\n");
    assert!(
        md.contains(&link) && !md.contains("<details>") && full.contains("<details>"),
        "the report with a view has its link and no details, and the one with none has details:\n{md}\n---\n{full}"
    );
    let head = md.replacen(&link, "", 1);
    assert!(
        head.strip_suffix('\n')
            .is_some_and(|head| full.starts_with(&format!("{head}\n\n<details>"))),
        "the report with a view, less its link, is no head of the report with none, before its details:\n{md}\n---\n{full}"
    );
}

/// Go: TestMarkdownNoChange. The Markdown report of two revisions whose
/// corpus is the same says that no hypercase changed, and has no details but
/// the hypercases the run fails, with no link where no view is given.
#[test]
fn test_markdown_no_change() {
    let same = module(&[
        ("x", "An input.\n-- out/evaluate/go/outcome --\npassed\n"),
        (
            "y",
            "Another input.\n-- out/evaluate/go/error.txt --\nboom\n-- out/evaluate/go/outcome --\nfailed\n",
        ),
    ]);
    let g = Repo::new();
    let c = revisions(&g, &[same.clone(), same]);
    let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    // The golden names Go's commits, which differ from this run's as
    // normalized says, in short.
    golden(
        "nochange.md",
        &md.replace(&c[0][..12], "f8653ea2e6d7")
            .replace(&c[1][..12], "b926b9818463"),
    );
}

/// Go: TestMarkdownSameName. Where both revisions go by one name, the state
/// counts the problems the report found at each apart, though both have the
/// name. Both are one commit here, so the counts match; that a problem
/// found only at `<b>` counts as `<b>`'s is test_markdown_misplaced_gap's.
/// The two labels read alike, a known gap of the same-name case, #130.
#[test]
fn test_markdown_same_name() {
    let g = Repo::new();
    let same = module(&[(
        "x",
        "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\nskipped no formulas\n",
    )]);
    let c = revisions(&g, &[same.clone(), same]);
    let md = ok(&g, "", &["report", "--format", "markdown", &c[1], &c[1]]);
    holds(
        "the report",
        &md,
        &[&format!(
            "0 hypercases fail · 0 hypercases changed · 1 problem · 1 problem at `{}`\n",
            &c[1][..12]
        )],
    );
}

/// Go: TestMarkdownMisplacedGap. A gap on a hypercase that ran nothing, here one
/// the probe skipped, which the run refuses, is a problem of the report,
/// which the state counts and the details list, as the view lists it; the
/// hypercase, which appeared, is listed with the gap, labelled a misplaced gap.
#[test]
fn test_markdown_misplaced_gap() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[]),
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\nskipped no formulas\n",
            )]),
        ],
    );
    let md = ok(&g, "", &["report", "--format", "markdown", &c[0], &c[1]]);
    holds(
        "the report",
        &md,
        &[
            "0 hypercases fail · 0 hypercases changed · 1 hypercase appeared · 1 problem\n",
            "- `sheet/x` `calc/go`: `skipped no formulas`, misplaced gap: Waits on [sheets\\#1](<https://example.com/sheets/issues/1>)\\.\n",
            concat!(
                "- `testdata/sheet/x.txtar, gaps, line 1`: ",
                r"the line marks sheet\/x under calc\/go\, and the test\'s probe skipped it\: no formulas\, so the test ran nothing on it\. A gap marks a hypercase whose test fails\, so the run refuses this one\.",
                "\n",
            ),
        ],
    );
}
