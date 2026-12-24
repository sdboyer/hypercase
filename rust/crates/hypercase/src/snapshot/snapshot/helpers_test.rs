// Ported from github.com/sdboyer/hypercase/snapshot/helpers_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.
//
// The fixtures stand Cargo's facts in for Go's toolchain's, as
// crate::toolchain says: a workspace root holds a Cargo.toml where Go's
// module holds a go.mod, and a package has tests where it holds a
// Cargo.toml and a tests/*.rs file, where Go's holds a _test.go file.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::process::{Command, Stdio};

use jenny::fs::{DirEntry, FileInfo, FileMode, Fs, Invalid, NotExist, PathError, valid_path};

use super::serialize;
use crate::archive::{Archive, Name, Section, View};
use crate::decl::{CorpusType, CorpusView, Project, Type, UpdateVar};
use crate::internal::registry::{self, Registry};
use crate::internal::root as introot;
use crate::internal::testutil::TempDir;
use crate::internal::txtar;
use crate::root::{self, Corpus};
use crate::toolchain::{LANG, TEST_COMMAND, TEST_FILES};

/// The tests' update variable, which none of them sets but
/// test_create_during_update and test_rewrite_during_update, each in a
/// process of its own.
pub(super) const UPDATE_VAR: &str = "SNAPSHOT_TEST_UPDATE_GOLDEN";

/// The tests' project, whose update variable is [`UPDATE_VAR`].
pub(super) fn project() -> Project {
    Project {
        update_var: UpdateVar::new(UPDATE_VAR),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}

/// The walkthrough's corpus type: a spreadsheet, one file per cell under
/// in/sheet/.
pub(super) struct Sheet(CorpusView);

/// Sheet as a Rust registry records it. Go: sheetTypeName.
pub(super) fn sheet_type_name() -> registry::TypeName {
    let path = std::any::type_name::<Sheet>();
    registry::TypeName {
        spelling: crate::regfile::spelling(path),
        path: path.to_owned(),
    }
}

impl CorpusType for Sheet {
    fn from_view(view: CorpusView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// The corpus type of the directory `dir`, of [`Sheet`].
pub(super) fn sheet_type_in(dir: Name) -> Type<Sheet> {
    Type {
        dir,
        description:
            "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula."
                .to_owned(),
        perturbations: Vec::new(),
    }
}

/// [`Sheet`]'s declaration. Go: sheetType.
pub(super) fn sheet_type() -> Type<Sheet> {
    sheet_type_in(Name::new("sheet"))
}

/// The archive the tests work on, testdata/sheet/twice.txtar: a base with
/// its comment, flaws, gaps and outputs; the hand-written variants
/// cycle, which replaces B1, adds C1 and deletes D1, and missing; and the
/// perturbation looped's variant. It is read from the Go tree.
pub(super) fn twice() -> Vec<u8> {
    read_file(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../snapshot/testdata/sheet/twice.txtar"
    ))
}

/// The temp dirs a test makes, each removed when the test drops this. Go:
/// the dirs t.TempDir makes, which the test's cleanup removes.
#[derive(Default)]
pub(super) struct Temps(RefCell<Vec<TempDir>>);

impl Temps {
    /// A new, empty directory, removed with the others. Go: t.TempDir.
    pub(super) fn dir(&self) -> String {
        let d = TempDir::new();
        let p = d.path().to_owned();
        self.0.borrow_mut().push(d);
        p
    }
}

/// Makes a workspace whose root package's registry, over the corpus root
/// corp, declares the corpus type sheet, and returns the workspace root.
/// Go: newModule.
pub(super) fn new_module(t: &Temps) -> String {
    let module = new_bare_module(t);
    write_registry(&module, "corp");
    module
}

/// Makes a workspace with no registry, the top of a git repository, as its
/// .git directory makes it, and returns its root. Go: newBareModule, whose
/// module has a go.mod.
pub(super) fn new_bare_module(t: &Temps) -> String {
    let module = t.dir();
    write_file(&join(&module, "Cargo.toml"), b"[workspace]\n");
    std::fs::create_dir(join(&module, ".git")).unwrap_or_else(|err| panic!("{err}"));
    module
}

/// The tests/*.rs file a fixture's package holds beside its registry, so
/// that what the registry records is tested. Go: testFile, the package's
/// corpus_test.go.
pub(super) const TEST_FILE: &str = "tests/corpus_test.rs";

/// Gives the package directory `pkg` its tests: its tests/*.rs file, and a
/// manifest, if it has none. Go writes the package's _test.go file.
pub(super) fn write_test_file(pkg: &str) {
    let manifest = join(pkg, "Cargo.toml");
    if std::fs::symlink_metadata(&manifest).is_err() {
        write_file(&manifest, b"[package]\n");
    }
    write_file(&join(pkg, TEST_FILE), b"");
}

/// Writes the registry of the package directory `pkg` over the corpus root
/// `rel`, a slash path from the package's workspace root, which declares
/// the corpus type sheet and records the root-package check, and gives the
/// package its tests. Go: writeRegistry.
pub(super) fn write_registry(pkg: &str, rel: &str) {
    write_registry_of(
        pkg,
        rel,
        &Registry {
            root_package: true,
            types: vec![registry::Type {
                dir: "sheet".to_owned(),
                r#type: sheet_type_name(),
                ..registry::Type::default()
            }],
            ..Registry::default()
        },
        true,
    );
}

/// Writes `g` as the Rust registry of the package directory `pkg` over the
/// corpus root `rel`, a slash path from the package's workspace root, which
/// it makes, where the package's run writes it, at the top of the
/// workspace's repository, recording the corpus root's path from there,
/// Rust's test file patterns and the update of the package's workspace, and
/// gives the package its tests when `tested` is set. It returns the
/// registry's path. Go: writeRegistryOf.
pub(super) fn write_registry_of(pkg: &str, rel: &str, g: &Registry, tested: bool) -> String {
    let mut g = g.clone();
    let module = introot::workspace(pkg).unwrap_or_else(|err| panic!("{err}"));
    let (top, _) = introot::repo_on_disk(&module).unwrap_or_else(|err| panic!("{err}"));
    let corpus_root = join(&module, rel);
    std::fs::create_dir_all(&corpus_root).unwrap_or_else(|err| panic!("{err}"));
    g.corpus_root = introot::parse_repo_dir(&introot::rel(&top, &corpus_root))
        .unwrap_or_else(|err| panic!("{err}"));
    let at = introot::parse_package(&introot::rel(&top, pkg)).unwrap_or_else(|err| panic!("{err}"));
    g.test_files = TEST_FILES.rust.iter().map(|p| p.to_string()).collect();
    g.update = registry::Update {
        dir: introot::parse_repo_dir(&introot::rel(&top, &module))
            .unwrap_or_else(|err| panic!("{err}")),
        command: format!("{UPDATE_VAR}=1 {}", TEST_COMMAND.rust),
    };
    let p = join(&top, &registry::path_of(LANG.rust, &at));
    write_file(&p, &g.marshal());
    if tested {
        write_test_file(pkg);
    }
    p
}

/// The corpus root `rel` of the workspace `module`. Go: corpusIn.
pub(super) fn corpus_in(module: &str, rel: &str) -> Corpus {
    root::find(module, rel).unwrap_or_else(|err| panic!("{err}"))
}

/// Makes a workspace with the corpus root corp, and no input in it, and
/// returns that root. Go: newCorpus.
pub(super) fn new_corpus(t: &Temps) -> Corpus {
    corpus_in(&new_module(t), "corp")
}

/// Makes a corpus root holding twice, and returns the root and the
/// archive's path. Go: corpus.
pub(super) fn corpus(t: &Temps) -> (Corpus, String) {
    let c = new_corpus(t);
    let path = join(&c.dir(), "testdata/sheet/twice.txtar");
    write_file(&path, &twice());
    (c, path)
}

/// The slash path `rel` under the directory `dir`. Go: filepath.Join of
/// the path's elements.
pub(super) fn join(dir: &str, rel: &str) -> String {
    jenny::fs::join(&[dir, rel])
}

/// Go: writeFile, which makes the file's directory first.
pub(super) fn write_file(path: &str, data: &[u8]) {
    if let Some(dir) = std::path::Path::new(path).parent() {
        std::fs::create_dir_all(dir).expect("make the file's directory");
    }
    std::fs::write(path, data).unwrap_or_else(|err| panic!("write {path}: {err}"));
}

/// Go: readFile.
pub(super) fn read_file(path: &str) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|err| panic!("read {path}: {err}"))
}

/// Checks a file holds what it held. Go: same.
#[track_caller]
pub(super) fn same(path: &str, before: &[u8]) {
    let got = read_file(path);
    assert!(
        got == before,
        "{path} changed:\n{}",
        String::from_utf8_lossy(&got)
    );
}

/// Checks nothing is at a path. Go: absent.
#[track_caller]
pub(super) fn absent(path: &str) {
    assert!(
        std::fs::symlink_metadata(path).is_err(),
        "{path} exists, and nothing should"
    );
}

/// Checks `r` is a failure whose message holds each of `want`, and whose
/// last line says what to do: a sentence of its own. Go: fails.
#[track_caller]
pub(super) fn fails<T>(r: Result<T, jenny::Error>, want: &[&str]) {
    let Err(err) = r else {
        panic!("no error, and want one holding {want:?}");
    };
    let msg = err.to_string();
    let mut problems = Vec::new();
    for w in want {
        if !msg.contains(w) {
            problems.push(format!("the error doesn't hold {w:?}:\n{msg}"));
        }
    }
    let lines: Vec<&str> = msg.split('\n').collect();
    let last = lines[lines.len() - 1];
    if lines.len() < 2
        || !last.chars().next().is_some_and(char::is_uppercase)
        || !last.ends_with('.')
    {
        problems.push(format!(
            "the error doesn't end with what to do, a sentence on a line of its own:\n{msg}"
        ));
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// Fails the test unless `r` is an error whose message is `want`. Go: is.
#[track_caller]
pub(super) fn is<T>(r: &Result<T, jenny::Error>, want: &str) {
    let msg = r.as_ref().err().map(jenny::Error::to_string);
    assert!(
        msg.as_deref() == Some(want),
        "the error is:\n{msg:?}\nwant:\n{want}"
    );
}

/// The archive of the sections alone, formatted. Go: format.
pub(super) fn format(ss: &[Section]) -> Vec<u8> {
    Archive {
        comment: Vec::new(),
        sections: ss.to_vec(),
    }
    .format()
}

/// The trees, by name, as serialize takes them. Go: a map[string]fs.FS
/// literal.
pub(super) fn trees<'a>(ts: &[(&str, &'a dyn Fs)]) -> BTreeMap<String, &'a dyn Fs> {
    ts.iter().map(|&(n, t)| (n.to_owned(), t)).collect()
}

/// What [`serialize`] makes of the trees, which it is expected to take.
/// Go: serialize.
#[track_caller]
pub(super) fn serialized(ts: &[(&str, &dyn Fs)]) -> Vec<Section> {
    serialize(&trees(ts)).unwrap_or_else(|err| panic!("{err}"))
}

/// A tree of the files, by path and data. Go: fstest.MapFS, of regular
/// files, whose directories are those its paths imply, as txtar's file
/// system's are.
pub(super) fn tree(files: &[(&str, &[u8])]) -> txtar::TxtarFs {
    txtar::fs(&txtar::Archive {
        comment: Vec::new(),
        files: files
            .iter()
            .map(|&(name, data)| txtar::File {
                name: name.to_owned(),
                data: data.to_vec(),
            })
            .collect(),
    })
    .expect("a tree of valid paths")
}

/// The tree of the base of twice: sheet's A1 and B1. Go: cells, the trees
/// by name, of which this is the one, sheet.
pub(super) fn cells() -> txtar::TxtarFs {
    tree(&[("A1", b"=B1*2\n"), ("B1", b"3\n")])
}

/// The sections' names. Go: names.
pub(super) fn names(ss: &[Section]) -> Vec<String> {
    ss.iter().map(|s| s.name.clone()).collect()
}

/// A tree of files of the given modes, by path: Go's fstest.MapFS, whose
/// MapFiles have modes, as the regular files of [`tree`] don't. A file's
/// directories need not be listed, and are synthesized as fstest.MapFS
/// synthesizes them.
pub(super) struct ModeFs(BTreeMap<String, (Vec<u8>, FileMode)>);

impl ModeFs {
    pub(super) fn new(files: &[(&str, &[u8], FileMode)]) -> ModeFs {
        ModeFs(
            files
                .iter()
                .map(|&(p, d, m)| (p.to_owned(), (d.to_vec(), m)))
                .collect(),
        )
    }

    /// The description of the file or directory `name`, if the tree has
    /// one.
    fn info(&self, name: &str) -> Option<FileInfo> {
        let base = jenny::fs::base(name);
        if let Some((data, mode)) = self.0.get(name) {
            return Some(FileInfo::new(base, data.len() as i64, *mode));
        }
        let prefix = format!("{name}/");
        (name == "." || self.0.keys().any(|k| k.starts_with(&prefix)))
            .then(|| FileInfo::new(base, 0, FileMode::DIR | FileMode(0o555)))
    }
}

impl Fs for ModeFs {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        match self.0.get(name) {
            Some((data, mode)) if mode.is_regular() => Ok(data.clone()),
            Some(_) => Err(PathError::new("read", name, jenny::Error::from(Invalid)).into()),
            None => Err(PathError::new("open", name, jenny::Error::from(NotExist)).into()),
        }
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        if !valid_path(name) || !self.info(name).is_some_and(|fi| fi.is_dir()) {
            return Err(PathError::new("open", name, jenny::Error::from(NotExist)).into());
        }
        let prefix = if name == "." {
            String::new()
        } else {
            format!("{name}/")
        };
        let kids: BTreeSet<String> = self
            .0
            .keys()
            .filter_map(|k| k.strip_prefix(&prefix))
            .map(|rest| rest.split('/').next().unwrap_or(rest).to_owned())
            .collect();
        Ok(kids
            .iter()
            .map(|k| {
                let info = self
                    .info(&format!("{prefix}{k}"))
                    .expect("an entry the tree holds");
                DirEntry::from(info)
            })
            .collect())
    }

    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        self.info(name)
            .ok_or_else(|| PathError::new("open", name, jenny::Error::from(NotExist)).into())
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// A tree whose reads of one path fail. Go: failFS, whose Open fails for
/// the path; fs.ReadFile and fs.Stat open the file they read.
pub(super) struct FailFs<'a> {
    pub(super) fs: &'a dyn Fs,
    pub(super) path: &'a str,
}

impl FailFs<'_> {
    fn fail(&self, name: &str) -> Result<(), jenny::Error> {
        if name == self.path {
            return Err(PathError::new(
                "open",
                name,
                jenny::Error::new("the disk is unreadable here"),
            )
            .into());
        }
        Ok(())
    }
}

impl Fs for FailFs<'_> {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, jenny::Error> {
        self.fail(name)?;
        self.fs.read_file(name)
    }

    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        self.fail(name)?;
        self.fs.read_dir(name)
    }

    fn stat(&self, name: &str) -> Result<FileInfo, jenny::Error> {
        self.fail(name)?;
        self.fs.stat(name)
    }

    fn os_root(&self) -> Option<&str> {
        None
    }
}

/// Whether the tests run as root, for whom permissions don't deny access:
/// the owner of a file they create. Go: os.Geteuid() == 0.
pub(super) fn is_root(t: &Temps) -> bool {
    use std::os::unix::fs::MetadataExt;
    let probe = join(&t.dir(), "uid");
    write_file(&probe, b"");
    std::fs::metadata(&probe).expect("stat the file").uid() == 0
}

/// Marks a process of this test binary that a test started to run itself
/// again, in a working directory or an environment of its own. Go's test
/// changes the working directory with t.Chdir, or the environment with
/// t.Setenv; the tests of a Rust test binary share both, so such a test
/// runs again in a process of its own, where it makes the change.
pub(super) const CHILD: &str = "HYPERCASE_SNAPSHOT_CHILD";

/// Whether this process is one that [`rerun`] started.
pub(super) fn is_child() -> bool {
    std::env::var_os(CHILD).is_some()
}

/// Runs the test `name` of the test module `module`, as `module_path!()`
/// gives it, in a process of this test binary, with [`CHILD`] set and the
/// variables of `envs`, and fails unless it passes.
#[track_caller]
pub(super) fn rerun(module: &str, name: &str, envs: &[(&str, &str)]) {
    let test = format!(
        "{}::{name}",
        module.split_once("::").expect("a crate's module").1
    );
    let exe = std::env::current_exe().expect("the test binary");
    let out = Command::new(exe)
        .args([
            test.as_str(),
            "--exact",
            "--include-ignored",
            "--test-threads=1",
        ])
        .env(CHILD, "1")
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .output()
        .expect("run the test binary");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success() && stdout.contains("running 1 test"),
        "{test} in a process of its own: {}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        out.status
    );
}
