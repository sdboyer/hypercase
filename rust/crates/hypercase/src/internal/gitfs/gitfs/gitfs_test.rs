// Ported from github.com/sdboyer/hypercase/internal/gitfs/gitfs_test.go and
// export_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::ops::Deref;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use jenny::fs::{FileMode, Fs, Step, walk_dir};

use super::{Eof, File, MODE_SUBMODULE, Repo, Tree, WorkTree, work_tree};
use crate::internal::{exec, gittest, osfs};

// export_test.go's Blob, which reads an object as a tree's files do, is
// the private Repo::blob, which this module reaches.

/// A repository opened for a test, which is closed when the test ends;
/// a failure to close fails the test. Go: open, with its cleanup.
struct Opened(Repo);

impl Deref for Opened {
    type Target = Repo;

    fn deref(&self) -> &Repo {
        &self.0
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if let Err(err) = self.0.close()
            && !std::thread::panicking()
        {
            panic!("{err}");
        }
    }
}

fn open(dir: &str) -> Opened {
    match Repo::open(dir, Some(&gittest::env())) {
        Ok(r) => Opened(r),
        Err(err) => panic!("{err}"),
    }
}

fn files(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|&(p, data)| (p.to_owned(), data.to_owned()))
        .collect()
}

/// A temp dir, removed when dropped. Go: t.TempDir.
struct TempDir(String);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let dir = jenny::fs::join(&[
            osfs::temp_dir().as_str(),
            &format!("hypercase-gitfs-test-{}-{n}", std::process::id()),
        ]);
        let _ = osfs::remove_all(&dir);
        std::fs::create_dir(&dir).expect("make a temp dir");
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = osfs::remove_all(&self.0);
    }
}

/// Go: fstest.TestFS, which is not ported, as far as it checks the files
/// it is told of and the tree it walks. Walking the tree from "." finds
/// each expected file. Each entry a directory lists is described as Stat
/// and Open describe it. A file reads the same through ReadFile, through
/// Open, and as Stat's size says. A directory lists the same entries,
/// sorted, through ReadDir and through Open's ReadDir, all at once or one
/// at a time, and can't be read as a file.
fn test_fs(tree: &Tree, expected: &[&str]) -> Result<(), String> {
    let fail = |msg: String| -> jenny::Error { jenny::Error::new(msg) };
    let mut found = Vec::new();
    walk_dir(tree, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        let d = d.expect("an entry without an error");
        let info = tree.stat(p)?;
        if p != "." && &info != d.info() {
            return Err(fail(format!(
                "{p}: Stat gives {info:?}, ReadDir {:?}",
                d.info()
            )));
        }
        let mut f = tree.open(p)?;
        if f.stat()? != info {
            return Err(fail(format!(
                "{p}: Open's Stat gives {:?}, Stat {info:?}",
                f.stat()?
            )));
        }
        match &mut f {
            File::Regular(_) => {
                let data = tree.read_file(p)?;
                if data.len() as i64 != info.size() {
                    return Err(fail(format!(
                        "{p}: read {} bytes, Stat gives {}",
                        data.len(),
                        info.size()
                    )));
                }
                let mut read = Vec::new();
                let mut buf = [0; 3];
                loop {
                    match f.read(&mut buf) {
                        Ok(n) => read.extend_from_slice(&buf[..n]),
                        Err(err) if err.downcast_ref::<Eof>().is_some() => break,
                        Err(err) => return Err(err),
                    }
                }
                if read != data {
                    return Err(fail(format!(
                        "{p}: Open reads {read:?}, ReadFile {data:?}"
                    )));
                }
                found.push(p.to_owned());
            }
            File::Dir(dir) => {
                let names: Vec<String> = tree
                    .read_dir(p)?
                    .iter()
                    .map(|e| e.name().to_owned())
                    .collect();
                if !names.is_sorted() {
                    return Err(fail(format!("{p}: ReadDir gives {names:?}, unsorted")));
                }
                let all: Vec<Vec<u8>> = dir
                    .read_dir(-1)?
                    .iter()
                    .map(|e| e.name().to_vec())
                    .collect();
                let mut one = Vec::new();
                let File::Dir(mut again) = tree.open(p)? else {
                    return Err(fail(format!("{p}: opened again, it is no directory")));
                };
                loop {
                    match again.read_dir(1) {
                        Ok(es) if es.len() == 1 => one.push(es[0].name().to_vec()),
                        Ok(es) => {
                            return Err(fail(format!("{p}: ReadDir(1) gives {} entries", es.len())));
                        }
                        Err(err) if err.downcast_ref::<Eof>().is_some() => break,
                        Err(err) => return Err(err),
                    }
                }
                let names: Vec<Vec<u8>> = names.into_iter().map(String::into_bytes).collect();
                if all != names || one != names {
                    return Err(fail(format!(
                        "{p}: ReadDir gives {names:?}, Open's ReadDir(-1) {all:?}, ReadDir(1) {one:?}"
                    )));
                }
                let want = format!("read {}: is a directory", info.name());
                match f.read(&mut [0; 1]) {
                    Err(err) if err.to_string() == want => {}
                    got => return Err(fail(format!("{p}: Read gives {got:?}, want {want}"))),
                }
            }
        }
        Ok(Step::Continue)
    })
    .map_err(|err| err.to_string())?;
    for e in expected {
        if !found.iter().any(|f| f == e) {
            return Err(format!("expected but not found: {e} (found {found:?})"));
        }
    }
    Ok(())
}

/// TestTreeIsTheCommit: a tree holds the files the commit holds, whatever
/// the working tree holds now.
#[test]
fn test_tree_is_the_commit() {
    let g = gittest::Repo::new();
    g.write(&files(&[
        ("go.mod", "module x\n"),
        ("a/b/c.txt", "c\n"),
        ("a/d.txt", "d\n"),
        ("empty.txt", ""),
        ("no-newline.txt", "end"),
        ("a/b/deeper/e.go", "package deeper\n"),
    ]));
    let first = g.commit("first");
    g.write(&files(&[("a/d.txt", "changed\n"), ("a/new.txt", "new\n")]));
    g.remove(&["a/b"]);
    let second = g.commit("second");
    g.write(&files(&[
        ("a/d.txt", "uncommitted\n"),
        ("wt.txt", "only in the working tree\n"),
    ]));

    let r = open(&g.dir);
    let tree = r.tree(&first).unwrap_or_else(|err| panic!("{err}"));
    let mut failures = Vec::new();
    if let Err(err) = test_fs(
        &tree,
        &[
            "go.mod",
            "a/b/c.txt",
            "a/d.txt",
            "empty.txt",
            "no-newline.txt",
            "a/b/deeper/e.go",
        ],
    ) {
        failures.push(err);
    }
    for (name, want) in [
        ("a/d.txt", "d\n"),
        ("no-newline.txt", "end"),
        ("empty.txt", ""),
    ] {
        match tree.read_file(name) {
            Ok(got) if got == want.as_bytes() => {}
            got => failures.push(format!(
                "{name} at the first commit: got {got:?}; want {want:?}"
            )),
        }
    }
    for name in ["a/new.txt", "wt.txt"] {
        match tree.stat(name) {
            Err(err) if err.is_not_exist() => {}
            got => failures.push(format!(
                "{name} at the first commit: got {got:?}, want it not to exist"
            )),
        }
    }

    let tree = r.tree(&second).unwrap_or_else(|err| panic!("{err}"));
    if let Err(err) = test_fs(&tree, &["go.mod", "a/d.txt", "a/new.txt"]) {
        failures.push(err);
    }
    let got = tree.read_file("a/d.txt").unwrap_or_default();
    if got != b"changed\n" {
        failures.push(format!("a/d.txt at the second commit: got {got:?}"));
    }
    for name in ["a/b", "a/b/c.txt", "wt.txt"] {
        match tree.stat(name) {
            Err(err) if err.is_not_exist() => {}
            got => failures.push(format!(
                "{name} at the second commit: got {got:?}, want it not to exist"
            )),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// TestSymlink: a symbolic link is listed with its mode, and not followed:
/// reading it is refused, and read_link gives its target, which read_link
/// of what is no link refuses.
#[test]
fn test_symlink() {
    let g = gittest::Repo::new();
    g.write(&files(&[("target.txt", "t\n")]));
    let link = jenny::fs::join(&[g.dir.as_str(), "link.txt"]);
    if let Err(err) = osfs::symlink("target.txt", &link) {
        eprintln!("skipped: no symbolic links here: {err}");
        return;
    }
    let c = g.commit("link");
    let r = open(&g.dir);
    let tree = r.tree(&c).unwrap_or_else(|err| panic!("{err}"));
    match tree.stat("link.txt") {
        Ok(fi) if fi.mode() & FileMode::SYMLINK != FileMode(0) => {}
        got => panic!("link.txt: got {got:?}; want a symbolic link"),
    }
    match tree.read_file("link.txt") {
        Err(err) if err.to_string().contains("symbolic link") => {}
        got => panic!("reading link.txt: got {got:?}, want a refusal"),
    }
    match tree.read_link("link.txt") {
        Ok(target) if target == "target.txt" => {}
        got => panic!("the target of link.txt: got {got:?}; want target.txt"),
    }
    match tree.lstat("link.txt") {
        Ok(fi) if fi.mode() & FileMode::SYMLINK != FileMode(0) => {}
        got => panic!("link.txt, not followed: got {got:?}; want a symbolic link"),
    }
    match tree.read_link("target.txt") {
        Err(err) if err.to_string() == "readlink target.txt: invalid argument" => {}
        got => panic!("the target of target.txt, which is no link: got {got:?}, want a refusal"),
    }
}

/// TestSubmodule: a submodule is listed with its mode, [`MODE_SUBMODULE`],
/// and size 0, and none of its files is in the tree: they are in another
/// repository. Reading it is refused, and it is no directory.
#[test]
fn test_submodule() {
    let g = gittest::Repo::new();
    g.write(&files(&[("a.txt", "a\n"), ("sub/b.txt", "b\n")]));
    g.git(&[
        "-C",
        "sub",
        "init",
        "-q",
        "-b",
        "main",
        "--object-format=sha1",
    ]);
    g.git(&["-C", "sub", "add", "-A"]);
    g.git(&["-C", "sub", "commit", "-q", "-m", "sub"]);
    let c = g.commit("a submodule");
    let r = open(&g.dir);
    let tree = r.tree(&c).unwrap_or_else(|err| panic!("{err}"));
    for (name, got) in [("stat", tree.stat("sub")), ("lstat", tree.lstat("sub"))] {
        match got {
            Ok(fi)
                if fi.name() == "sub"
                    && fi.mode() == MODE_SUBMODULE
                    && fi.size() == 0
                    && !fi.is_dir() => {}
            got => panic!("{name} of sub: got {got:?}; want a submodule"),
        }
    }
    let got: Vec<(String, FileMode, Option<FileMode>)> = tree
        .read_dir_entries(".")
        .unwrap_or_else(|err| panic!("{err}"))
        .iter()
        .map(|e| {
            (
                String::from_utf8_lossy(e.name()).into_owned(),
                e.r#type(),
                e.info().ok().map(|fi| fi.mode()),
            )
        })
        .collect();
    let want = vec![
        ("a.txt".to_owned(), FileMode(0), Some(FileMode(0o444))),
        ("sub".to_owned(), MODE_SUBMODULE, Some(MODE_SUBMODULE)),
    ];
    assert_eq!(got, want, "the tree's top");
    match tree.read_file("sub") {
        Err(err)
            if err.to_string()
                == "readfile sub: is a submodule, whose files are in another repository" => {}
        got => panic!("reading sub: got {got:?}, want a refusal"),
    }
    match tree.open("sub") {
        Err(err)
            if err.to_string()
                == "open sub: is a submodule, whose files are in another repository" => {}
        Err(err) => panic!("opening sub: got {err}, want a refusal"),
        Ok(_) => panic!("opening sub: got a file, want a refusal"),
    }
    for name in ["sub/b.txt", "sub/.git"] {
        match tree.stat(name) {
            Err(err) if err.is_not_exist() => {}
            got => panic!("{name}: got {got:?}, want it not to exist"),
        }
    }
    match tree.read_dir("sub") {
        Err(err) if err.is_not_exist() => {}
        got => panic!("listing sub: got {got:?}, want no directory"),
    }
}

/// TestPrefixAndResolve: a repository opened below its top knows where it
/// was opened, and a revision resolves to its commit, or fails by name.
#[test]
fn test_prefix_and_resolve() {
    let g = gittest::Repo::new();
    g.write(&files(&[("sub/dir/f.txt", "f\n")]));
    let c = g.commit("first");
    g.write(&files(&[("sub/dir/f.txt", "g\n")]));
    let d = g.commit("second");

    let mut failures = Vec::new();
    let top = open(&g.dir);
    if top.prefix() != b"." {
        failures.push(format!(
            "Prefix at the top = {:?}, want .",
            String::from_utf8_lossy(top.prefix())
        ));
    }
    let sub = open(&jenny::fs::join(&[g.dir.as_str(), "sub", "dir"]));
    if sub.prefix() != b"sub/dir" {
        failures.push(format!(
            "Prefix below the top = {:?}, want sub/dir",
            String::from_utf8_lossy(sub.prefix())
        ));
    }
    for rev in ["main~1", "HEAD~", c.as_str(), &c[..10]] {
        match sub.resolve(rev) {
            Ok(got) if got == c => {}
            got => failures.push(format!("Resolve({rev:?}) = {got:?}; want {c}")),
        }
    }
    // A range is no commit, though rev-parse prints the commits it names
    // before it exits 1.
    let out = g.git(&["rev-parse", &format!("{c}..{d}")]);
    assert!(
        out.contains(&c),
        "git rev-parse {c}..{d} printed {out:?}, and this test wants it to print the range's commits"
    );
    for rev in [
        "nope".to_owned(),
        "--all".to_owned(),
        "-x".to_owned(),
        "HEAD~5".to_owned(),
        format!("{c}..{d}"),
        format!("{c}...{d}"),
        "main..HEAD".to_owned(),
    ] {
        let want = format!("{rev} names no commit in this repository");
        match sub.resolve(&rev) {
            Err(err) if err.to_string() == want => {}
            got => failures.push(format!("Resolve({rev:?}): got {got:?}")),
        }
    }
    let outside = TempDir::new();
    if Repo::open(&outside.0, Some(&gittest::env())).is_ok() {
        failures.push("Open outside a repository: got no error".to_owned());
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// TestSubject: a commit's subject is the first paragraph of its message,
/// its lines joined, whichever revision names the commit.
#[test]
fn test_subject() {
    let g = gittest::Repo::new();
    g.write(&files(&[("f.txt", "f\n")]));
    let c = g.commit("Add f\nand its line\n\nThe body, which is no part of it.");
    g.write(&files(&[("f.txt", "g\n")]));
    let d = g.commit("Change f");
    let r = open(&g.dir);
    let mut failures = Vec::new();
    for (commit, want) in [(c.as_str(), "Add f and its line"), (&d, "Change f")] {
        match r.subject(commit) {
            Ok(got) if got == want => {}
            got => failures.push(format!("Subject({commit}) = {got:?}; want {want:?}")),
        }
    }
    if r.subject("nope").is_ok() {
        failures.push("Subject of no commit: got no error".to_owned());
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The top of the working tree is git's, from any directory in it: the
/// path with every symbolic link resolved, as macOS's temp dir has one.
/// Not in Go's tests.
#[test]
fn test_top() {
    let g = gittest::Repo::new();
    g.write(&files(&[("sub/dir/f.txt", "f\n")]));
    g.commit("first");
    let want = std::fs::canonicalize(&g.dir).expect("the top's real path");
    let want = want.to_str().expect("a UTF-8 temp dir");
    for dir in [
        g.dir.clone(),
        jenny::fs::join(&[g.dir.as_str(), "sub", "dir"]),
    ] {
        match open(&dir).top() {
            Ok(got) if got == want => {}
            got => panic!("Top from {dir} = {got:?}; want {want}"),
        }
    }
}

/// TestMissingBlob: a blob the object store has lost is an error that says
/// so, never an absent or empty file.
#[test]
fn test_missing_blob() {
    let g = gittest::Repo::new();
    g.write(&files(&[("kept.txt", "kept\n"), ("lost.txt", "lost\n")]));
    let c = g.commit("first");
    let hash = g.git(&["rev-parse", &format!("{c}:lost.txt")]);
    let hash = hash.trim();
    let object = jenny::fs::join(&[g.dir.as_str(), ".git", "objects", &hash[..2], &hash[2..]]);
    if let Err(err) = osfs::remove(&object) {
        panic!("{err}");
    }
    let r = open(&g.dir);
    let tree = r.tree(&c).unwrap_or_else(|err| panic!("{err}"));
    let mut failures = Vec::new();
    match tree.read_file("kept.txt") {
        Ok(got) if got == b"kept\n" => {}
        got => failures.push(format!("kept.txt: got {got:?}")),
    }
    let want = format!("readfile lost.txt: git cat-file finds no object {hash} in the repository");
    match tree.read_file("lost.txt") {
        Err(err) if err.to_string() == want => {}
        got => failures.push(format!("lost.txt: got {got:?}, want {want:?}")),
    }
    match tree.stat("lost.txt") {
        Err(err) if err.to_string().contains(&format!("finds no object {hash}")) => {}
        got => failures.push(format!("stat lost.txt: got {got:?}")),
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// TestNotABlob: an object that cat-file gives as another kind than a blob,
/// such as a tree, is an error, and the read goes past its content, so the
/// next read gets its own object.
#[test]
fn test_not_a_blob() {
    let g = gittest::Repo::new();
    g.write(&files(&[("a.txt", "a\n"), ("dir/b.txt", "b\n")]));
    let c = g.commit("first");
    let r = open(&g.dir);
    let tree_hash = g.git(&["rev-parse", &format!("{c}^{{tree}}")]);
    let tree_hash = tree_hash.trim();
    let blob_hash = g.git(&["rev-parse", &format!("{c}:a.txt")]);
    let blob_hash = blob_hash.trim();
    let want = format!("git cat-file gives a tree, not a blob, for {tree_hash}");
    let mut failures = Vec::new();
    for _ in 0..2 {
        match r.blob(tree_hash.as_bytes()) {
            Err(err) if err.to_string() == want => {}
            got => failures.push(format!("Blob(tree): got {got:?}, want {want:?}")),
        }
        match r.blob(blob_hash.as_bytes()) {
            Ok(got) if &*got == b"a\n" => {}
            got => failures.push(format!("Blob(a.txt) after the tree: got {got:?}")),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Names that git records are bytes, which need not be UTF-8. A tree
/// keeps them: a directory lists such a name as its bytes, and Fs's
/// listing with U+FFFD in place of them; and no path reaches it, as
/// fs.ValidPath lets no such path through in Go, so that U+FFFD never
/// names another file. Not in Go's tests: the tree is made with git's
/// plumbing, since a file system such as APFS holds only UTF-8 names.
#[test]
fn test_names_not_utf8() {
    let g = gittest::Repo::new();
    g.write(&files(&[("x.txt", "x\n"), ("d\u{FFFD}/y.txt", "y\n")]));
    let c = g.commit("first");
    let x = g.git(&["rev-parse", &format!("{c}:x.txt")]);
    let x = x.trim().as_bytes();
    // git mktree -z: a subtree "d\xff" holding "z.txt", beside the
    // commit's own entries.
    let mut sub = b"100644 blob ".to_vec();
    sub.extend_from_slice(x);
    sub.extend_from_slice(b"\tz.txt\0");
    let sub = git_stdin(&g, &["mktree", "-z"], &sub);
    let mut top = b"100644 blob ".to_vec();
    top.extend_from_slice(x);
    top.extend_from_slice(b"\tx.txt\x00040000 tree ");
    top.extend_from_slice(sub.as_bytes());
    top.extend_from_slice(b"\td\xff\0");
    let ufffd = g.git(&["rev-parse", &format!("{c}:d\u{FFFD}")]);
    top.extend_from_slice(b"040000 tree ");
    top.extend_from_slice(ufffd.trim().as_bytes());
    top.extend_from_slice("\td\u{FFFD}\0".as_bytes());
    let root = git_stdin(&g, &["mktree", "-z"], &top);
    let commit = g.git(&["commit-tree", &root, "-m", "bytes"]);
    let commit = commit.trim();

    let r = open(&g.dir);
    let tree = r.tree(commit).unwrap_or_else(|err| panic!("{err}"));
    let names: Vec<Vec<u8>> = tree
        .read_dir_entries(".")
        .unwrap()
        .iter()
        .map(|e| e.name().to_vec())
        .collect();
    assert_eq!(
        names,
        [
            "d\u{FFFD}".as_bytes().to_vec(),
            b"d\xff".to_vec(),
            b"x.txt".to_vec()
        ]
    );
    let listed: Vec<String> = tree
        .read_dir(".")
        .unwrap()
        .iter()
        .map(|e| e.name().to_owned())
        .collect();
    assert_eq!(listed, ["d\u{FFFD}", "d\u{FFFD}", "x.txt"]);
    // "d\u{FFFD}" names the directory of that name, never "d\xff".
    let got = tree.read_dir("d\u{FFFD}").unwrap();
    assert_eq!(got.iter().map(|e| e.name()).collect::<Vec<_>>(), ["y.txt"]);
    assert_eq!(tree.read_file("d\u{FFFD}/y.txt").unwrap(), b"y\n");
    let err = tree.read_file("d\u{FFFD}/z.txt").unwrap_err();
    assert!(err.is_not_exist(), "{err}");
}

/// Runs git in the repository with `input` on its stdin, and returns its
/// stdout less the space at either end.
fn git_stdin(g: &gittest::Repo, args: &[&str], input: &[u8]) -> String {
    let git = exec::look_path("git").unwrap_or_else(|err| panic!("{err}"));
    let mut child = Command::new(git)
        .args(args)
        .current_dir(&g.dir)
        .env_clear()
        .envs(gittest::env().iter().filter_map(|kv| kv.split_once('=')))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start git");
    child
        .stdin
        .take()
        .expect("git's stdin")
        .write_all(input)
        .expect("write git's stdin");
    let out = child.wait_with_output().expect("wait for git");
    assert!(
        out.status.success(),
        "git {}: {}",
        args.join(" "),
        out.status
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

/// The variable that marks a process of this test binary that runs one of
/// TestStderr's subtests under the PATH its parent gave it, and names it.
const CHILD: &str = "HYPERCASE_GITFS_STDERR";

/// The variable that gives a subtest's process the directory its PATH
/// starts with, where it writes its git wrapper.
const WRAPPER_DIR: &str = "HYPERCASE_GITFS_WRAPPER_DIR";

/// The variable that gives a subtest's process the real git, which its
/// wrapper runs as $GIT.
const REAL_GIT: &str = "HYPERCASE_GITFS_GIT";

/// How long a subtest's process may run before the test gives up on it:
/// longer than the minute the subtests that wait on a read give it.
const CHILD_DEADLINE: Duration = Duration::from_secs(120);

/// The state of TestStderr that each subtest's process reads: the
/// repository, its commit, and the blobs of a.txt and dir/b.txt.
struct StderrRepo {
    dir: String,
    c: String,
    a: String,
    b: String,
}

/// Runs TestStderr's subtest `name` in a process of this test binary
/// whose PATH has, first, a new directory, where that process writes its
/// git wrapper before it runs the subtest, by [`wrap_git`]. Go: wrapGit
/// and t.Run. Go sets PATH with t.Setenv; Rust's tests share one process,
/// whose environment a test can't change without changing every other
/// test's, so each subtest runs in a process of its own. Its failure is
/// returned.
fn run_wrapped(name: &str, g: &StderrRepo) -> Option<String> {
    let real = exec::look_path("git").unwrap_or_else(|err| panic!("{err}"));
    let dir = TempDir::new();
    let test = format!(
        "{}::test_stderr",
        module_path!().split_once("::").expect("a crate's module").1
    );
    // Go: filepath.ListSeparator, which is ':' on Unix.
    let path = format!("{}:{}", dir.0, osfs::getenv("PATH"));
    let mut child = Command::new(std::env::current_exe().expect("the test binary"))
        .args([test.as_str(), "--exact", "--test-threads=1", "--nocapture"])
        .env("PATH", path)
        .env(CHILD, name)
        .env(WRAPPER_DIR, &dir.0)
        .env(REAL_GIT, &real)
        .env("HYPERCASE_GITFS_DIR", &g.dir)
        .env("HYPERCASE_GITFS_C", &g.c)
        .env("HYPERCASE_GITFS_A", &g.a)
        .env("HYPERCASE_GITFS_B", &g.b)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run the test binary");
    let mut stdout = child.stdout.take().expect("piped");
    let mut stderr = child.stderr.take().expect("piped");
    let out = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stdout, &mut b);
        b
    });
    let errs = std::thread::spawn(move || {
        let mut b = Vec::new();
        let _ = std::io::Read::read_to_end(&mut stderr, &mut b);
        b
    });
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("wait for the test binary") {
            break Some(status);
        }
        if start.elapsed() > CHILD_DEADLINE {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let out = String::from_utf8_lossy(&out.join().unwrap_or_default()).into_owned();
    let errs = String::from_utf8_lossy(&errs.join().unwrap_or_default()).into_owned();
    match status {
        Some(status) if status.success() && out.contains("running 1 test") => None,
        Some(status) => Some(format!("{name}: {status}\nstdout:\n{out}\nstderr:\n{errs}")),
        None => Some(format!(
            "{name}: still running after {CHILD_DEADLINE:?}\nstdout:\n{out}\nstderr:\n{errs}"
        )),
    }
}

/// Writes, as git in `dir`, the wrapper of TestStderr's subtest `name`: a
/// shell script that runs the subtest's script, given `real`, the real
/// git, as $GIT, before git's arguments. Go: wrapGit. The subtest's own
/// process writes it, before it starts any process, as Go's subtest does.
/// Linux refuses to run a file that any process holds open for writing,
/// and a process started while the file is open holds it open until that
/// process runs its own program: written by the test's process, where the
/// other subtests' threads, and other tests, start processes at any time,
/// the wrapper could be held open when the subtest runs git.
fn wrap_git(dir: &str, real: &str, name: &str) {
    let (_, script) = stderr_subtests()
        .into_iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no subtest named {name}"));
    let body = format!("#!/bin/sh\nGIT='{real}'\n{script}");
    let wrapper = jenny::fs::join(&[dir, "git"]);
    if let Err(err) = osfs::write_file(&wrapper, body.as_bytes(), FileMode(0o755)) {
        panic!("{err}");
    }
}

/// Exits the process with a failure if `what` hasn't returned within a
/// minute: Go's select on a channel and time.After, for a read or a Close
/// that may never return.
fn deadline(what: &'static str) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        eprintln!("{what} never returned: git cat-file is blocked writing what no read takes");
        std::process::exit(1);
    });
}

/// answer has the wrapper answer one read as git does, which starts
/// cat-file and every process the wrapper starts. more then writes more
/// than a pipe holds, which no read takes, and starts no process: with
/// SIGPIPE ignored, each write after the pipe is closed fails, and the
/// loop ends.
const ANSWER: &str = "read -r line; printf '%s\\n' \"$line\" | \"$GIT\" cat-file --batch\n";
const MORE: &str = "trap '' PIPE; s=0123456789abcdef; s=$s$s$s$s; s=$s$s$s$s; s=$s$s; i=0
while [ $i -lt 2048 ]; do echo \"$s\"; i=$((i+1)); done 2>/dev/null
while read -r line; do :; done; exit 0
";

/// TestStderr's subtests: each one's name, and the script of its wrapper.
fn stderr_subtests() -> Vec<(String, String)> {
    let mut subtests = vec![(
        "noise".to_owned(),
        "echo \"noise on stderr from git $1\" >&2
\"$GIT\" \"$@\"
status=$?
echo \"more noise from git $1\" >&2
exit $status
"
        .to_owned(),
    )];
    for cmd in ["rev-parse", "ls-tree", "cat-file"] {
        subtests.push((
            cmd.to_owned(),
            format!(
                "if [ \"$1\" = {cmd} ]; then echo \"the wrapper fails $1\" >&2; exit 3; fi
exec \"$GIT\" \"$@\"
"
            ),
        ));
    }
    subtests.push((
        "resolve".to_owned(),
        "if [ \"$1\" = rev-parse ] && [ \"$2\" = --verify ]; then echo \"the wrapper fails $1\" >&2; exit 3; fi
exec \"$GIT\" \"$@\"
"
        .to_owned(),
    ));
    subtests.push((
        "header".to_owned(),
        "if [ \"$1\" = cat-file ]; then while read -r line; do echo \"nonsense\"; done; exit 0; fi
exec \"$GIT\" \"$@\"
"
        .to_owned(),
    ));
    subtests.push((
        "header and stderr".to_owned(),
        "if [ \"$1\" = cat-file ]; then read -r line; echo \"nonsense\"; echo \"fatal: the wrapper's reason\" >&2; exit 3; fi
exec \"$GIT\" \"$@\"
"
        .to_owned(),
    ));
    subtests.push((
        "header then more".to_owned(),
        format!(
            "if [ \"$1\" = cat-file ]; then
{ANSWER}read -r line; echo \"nonsense\"
{MORE}fi
exec \"$GIT\" \"$@\"
"
        ),
    ));
    subtests.push((
        "answer then more".to_owned(),
        format!(
            "if [ \"$1\" = cat-file ]; then
{ANSWER}{MORE}fi
exec \"$GIT\" \"$@\"
"
        ),
    ));
    // Not in Go's tests: a header that claims the largest size for a tree
    // reads past nothing, as Go's int64(size)+1 wraps, so the next read
    // gets the next answer.
    subtests.push((
        "largest size".to_owned(),
        "if [ \"$1\" = cat-file ]; then
read -r line; echo \"$line tree 9223372036854775807\"
read -r line; echo \"$line missing\"
while read -r line; do :; done; exit 0
fi
exec \"$GIT\" \"$@\"
"
        .to_owned(),
    ));
    // Not in Go's tests: a top of the working tree that isn't UTF-8 is an
    // error, since no &str path names it.
    subtests.push((
        "top not UTF-8".to_owned(),
        "if [ \"$1\" = rev-parse ] && [ \"$2\" = --show-toplevel ]; then printf '/top\\377\\n'; exit 0; fi
exec \"$GIT\" \"$@\"
"
        .to_owned(),
    ));
    subtests
}

/// TestStderr: git's stderr never reaches a file's content, and a git
/// command that fails is an error that names the command and holds its
/// stderr. Each subtest sets PATH, so it runs in a process of its own.
#[test]
fn test_stderr() {
    if let Some(name) = std::env::var_os(CHILD) {
        let name = name.to_str().expect("a subtest's name");
        wrap_git(&osfs::getenv(WRAPPER_DIR), &osfs::getenv(REAL_GIT), name);
        let g = StderrRepo {
            dir: osfs::getenv("HYPERCASE_GITFS_DIR"),
            c: osfs::getenv("HYPERCASE_GITFS_C"),
            a: osfs::getenv("HYPERCASE_GITFS_A"),
            b: osfs::getenv("HYPERCASE_GITFS_B"),
        };
        stderr_subtest(name, &g);
        return;
    }
    let g = gittest::Repo::new();
    g.write(&stderr_files());
    let c = g.commit("first");
    let blob = |p: &str| g.git(&["rev-parse", &format!("{c}:{p}")]).trim().to_owned();
    let repo = StderrRepo {
        dir: g.dir.clone(),
        a: blob("a.txt"),
        b: blob("dir/b.txt"),
        c: c.clone(),
    };
    // Go runs the subtests one after another, as each sets PATH; here
    // each has a process and a PATH of its own, so they run together.
    let subtests = stderr_subtests();
    let failures: Vec<String> = std::thread::scope(|s| {
        let running: Vec<_> = subtests
            .iter()
            .map(|(name, _)| s.spawn(|| run_wrapped(name, &repo)))
            .collect();
        running
            .into_iter()
            .filter_map(|t| t.join().expect("a subtest's thread"))
            .collect()
    });
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn stderr_files() -> BTreeMap<String, String> {
    files(&[("a.txt", "a\n"), ("dir/b.txt", "b\n"), ("empty.txt", "")])
}

/// One of TestStderr's subtests, in its own process, under its wrapper.
fn stderr_subtest(name: &str, g: &StderrRepo) {
    let c = g.c.as_str();
    match name {
        "noise" => {
            let r = open(&g.dir);
            match r.resolve("HEAD") {
                Ok(got) if got == c => {}
                got => panic!("Resolve(HEAD) = {got:?}"),
            }
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            let mut failures = Vec::new();
            for (name, want) in stderr_files() {
                match tree.read_file(&name) {
                    Ok(got) if got == want.as_bytes() => {}
                    got => failures.push(format!("{name}: got {got:?}; want {want:?}")),
                }
            }
            assert!(failures.is_empty(), "{failures:#?}");
        }
        "rev-parse" | "ls-tree" | "cat-file" => {
            let cmd = name;
            let want = format!("git {cmd}: the wrapper fails {cmd}");
            let r = Repo::open(&g.dir, Some(&gittest::env()));
            if cmd == "rev-parse" {
                match r {
                    Err(err) if err.to_string() == want => {}
                    got => panic!("Open: got {:?}, want {want:?}", got.err()),
                }
                return;
            }
            let r = r.unwrap_or_else(|err| panic!("{err}"));
            let tree = r.tree(c);
            if cmd == "ls-tree" {
                match tree {
                    Err(err) if err.to_string() == want => {}
                    got => panic!("Tree: got {:?}, want {want:?}", got.err()),
                }
                let _ = r.close();
                return;
            }
            let tree = tree.unwrap_or_else(|err| panic!("{err}"));
            // the failure holds for every read after it
            let mut failures = Vec::new();
            for _ in 0..2 {
                let want = format!("readfile a.txt: {want}");
                match tree.read_file("a.txt") {
                    Err(err) if err.to_string() == want => {}
                    got => failures.push(format!("ReadFile: got {got:?}, want {want:?}")),
                }
            }
            let _ = r.close();
            assert!(failures.is_empty(), "{failures:#?}");
        }
        // A revision git resolves to no commit writes nothing on stderr, and
        // a rev-parse that fails otherwise is the failure, with its stderr.
        "resolve" => {
            let r = open(&g.dir);
            let want = "git rev-parse: the wrapper fails rev-parse";
            match r.resolve("HEAD") {
                Err(err) if err.to_string() == want => {}
                got => panic!("Resolve(HEAD): got {got:?}, want {want:?}"),
            }
        }
        // A header that says nothing of how much content follows leaves no
        // later read able to find its own: each gives the first one's error.
        "header" => {
            let r = open(&g.dir);
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            let err = match tree.read_file("a.txt") {
                Err(err)
                    if err
                        .to_string()
                        .contains("git cat-file gave \"nonsense\" for the blob ") =>
                {
                    err
                }
                got => panic!("ReadFile(a.txt): got {got:?}"),
            };
            let msg = err.to_string();
            let first = msg.strip_prefix("readfile a.txt: ").unwrap_or(&msg);
            let want = format!("readfile dir/b.txt: {first}");
            match tree.read_file("dir/b.txt") {
                Err(err) if err.to_string() == want => {}
                got => panic!("ReadFile(dir/b.txt): got {got:?}, want {want:?}"),
            }
        }
        // A bad header and a failure on stderr: the error holds both, for
        // every read after it.
        "header and stderr" => {
            let r = open(&g.dir);
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            let want = format!(
                "git cat-file gave \"nonsense\" for the blob {}: fatal: the wrapper's reason",
                g.a
            );
            let mut failures = Vec::new();
            for name in ["a.txt", "dir/b.txt"] {
                let want = format!("readfile {name}: {want}");
                match tree.read_file(name) {
                    Err(err) if err.to_string() == want => {}
                    got => failures.push(format!("ReadFile({name}): got {got:?}, want {want:?}")),
                }
            }
            assert!(failures.is_empty(), "{failures:#?}");
        }
        // A bad header, then more than a pipe holds: stopping cat-file
        // closes the pipe it writes to, so it exits, and the read doesn't
        // wait on it. The read before it has started every process, so the
        // deadline fails only a read that never returns.
        "header then more" => {
            // Not open's Close, which would wait on a read that never
            // returns.
            let r = Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            match tree.read_file("a.txt") {
                Ok(got) if got == b"a\n" => {}
                got => panic!("ReadFile(a.txt) = {got:?}"),
            }
            deadline("ReadFile(dir/b.txt)");
            let want = format!(
                "readfile dir/b.txt: git cat-file gave \"nonsense\" for the blob {}",
                g.b
            );
            match tree.read_file("dir/b.txt") {
                Err(err) if err.to_string() == want => {}
                got => panic!("ReadFile(dir/b.txt): got {got:?}, want {want:?}"),
            }
        }
        // An answer, then more than a pipe holds: Close closes the pipe
        // cat-file writes to before it waits, so it exits, and Close
        // doesn't wait on it. The read before it has started every process,
        // so the deadline fails only a Close that never returns.
        "answer then more" => {
            let r = Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            match tree.read_file("a.txt") {
                Ok(got) if got == b"a\n" => {}
                got => panic!("ReadFile(a.txt) = {got:?}"),
            }
            deadline("Close");
            if let Err(err) = r.close() {
                panic!("Close: {err}");
            }
        }
        "largest size" => {
            let r = open(&g.dir);
            let tree = r.tree(c).unwrap_or_else(|err| panic!("{err}"));
            let want = format!(
                "readfile a.txt: git cat-file gives a tree, not a blob, for {}",
                g.a
            );
            match tree.read_file("a.txt") {
                Err(err) if err.to_string() == want => {}
                got => panic!("ReadFile(a.txt): got {got:?}, want {want:?}"),
            }
            let want = format!(
                "readfile dir/b.txt: git cat-file finds no object {} in the repository",
                g.b
            );
            match tree.read_file("dir/b.txt") {
                Err(err) if err.to_string() == want => {}
                got => panic!("ReadFile(dir/b.txt): got {got:?}, want {want:?}"),
            }
        }
        "top not UTF-8" => {
            let r = open(&g.dir);
            let want = r#"git rev-parse gives the top of the working tree as "/top\xff", which isn't UTF-8"#;
            match r.top() {
                Err(err) if err.to_string() == want => {}
                got => panic!("Top: got {got:?}, want {want:?}"),
            }
        }
        _ => panic!("no subtest {name}"),
    }
}

/// A file system that [`work_tree_read`] reads: a commit's tree or a
/// working tree, each of which opens a file as its own type.
trait Opens: Fs {
    /// Opens name, and closes it.
    fn opens(&self, name: &str) -> Result<(), jenny::Error>;
}

impl Opens for Tree {
    fn opens(&self, name: &str) -> Result<(), jenny::Error> {
        self.open(name)?.close()
    }
}

impl Opens for WorkTree {
    fn opens(&self, name: &str) -> Result<(), jenny::Error> {
        self.open(name).map(drop)
    }
}

/// A mode's type bits, as Go's FileMode.String writes them: the letter of
/// each type bit set, or `-`, then nine `-` for the permissions, which
/// type bits have none of.
fn mode_type(m: FileMode) -> String {
    let mut s = String::new();
    for (i, c) in "dalTLDpSugct?".chars().enumerate() {
        if m.0 & (1 << (31 - i)) != 0 {
            s.push(c);
        }
    }
    if s.is_empty() {
        s.push('-');
    }
    s + "---------"
}

/// How an Fs failed: with nothing there, as a symbolic link, or otherwise.
/// Go: failure.
fn failure(err: &jenny::Error) -> &'static str {
    if err.is_not_exist() {
        "not there"
    } else if err.to_string().contains("symbolic link") {
        "a symbolic link"
    } else {
        "failed"
    }
}

/// What the Fs gives for name: its mode type, by stat and by lstat, a
/// link's target, its bytes, whether it opens, and a directory's entries,
/// or how each fails. Go: TestWorkTreeAgrees' read.
fn work_tree_read(fsys: &impl Opens, name: &str) -> String {
    let mut b = String::new();
    match fsys.stat(name) {
        Ok(fi) => b += &format!("stat: {}; ", mode_type(fi.mode().type_bits())),
        Err(err) => b += &format!("stat: {}; ", failure(&err)),
    }
    match fsys.lstat(name) {
        Ok(fi) => b += &format!("lstat: {}; ", mode_type(fi.mode().type_bits())),
        Err(err) => b += &format!("lstat: {}; ", failure(&err)),
    }
    match fsys.read_link(name) {
        Ok(target) => b += &format!("readlink: {}; ", jenny::quote::quote(&target)),
        Err(err) => b += &format!("readlink: {}; ", failure(&err)),
    }
    match fsys.read_file(name) {
        Ok(data) => b += &format!("read: {}; ", jenny::quote::quote_bytes(&data)),
        Err(err) => b += &format!("read: {}; ", failure(&err)),
    }
    match fsys.opens(name) {
        Ok(()) => b += "open: ok; ",
        Err(err) => b += &format!("open: {}; ", failure(&err)),
    }
    match fsys.read_dir(name) {
        Ok(entries) => {
            b += "readdir:";
            for e in entries {
                b += &format!(" {} {},", e.name(), mode_type(e.type_bits()));
            }
        }
        Err(err) => b += &format!("readdir: {}", failure(&err)),
    }
    b
}

/// TestWorkTreeAgrees: a clean checkout's symbolic links read in its
/// working tree as in its commit's tree: a link is a file of its mode,
/// which open and read_file refuse, read_dir doesn't list into, and
/// read_link gives the target of, and no path goes through one, to a file
/// or to a directory. A top reached through a link is the tree's root all
/// the same.
#[test]
fn test_work_tree_agrees() {
    let g = gittest::Repo::new();
    g.write(&files(&[
        ("go.mod", "module x\n"),
        ("dir/a.txt", "a\n"),
        ("dir/sub/b.txt", "b\n"),
    ]));
    for (link, target) in [("link.txt", "go.mod"), ("dirlink", "dir"), ("dir/up", "..")] {
        if let Err(err) = osfs::symlink(target, &jenny::fs::join(&[g.dir.as_str(), link])) {
            eprintln!("skipped: no symbolic links here: {err}");
            return;
        }
    }
    let r = open(&g.dir);
    let commit = r
        .tree(&g.commit("links"))
        .unwrap_or_else(|err| panic!("{err}"));
    let work = work_tree(&g.dir);
    let mut failures = Vec::new();
    for name in [
        "go.mod",
        "dir",
        "dir/a.txt",
        "dir/sub",
        "link.txt",
        "dirlink",
        "dirlink/a.txt",
        "dirlink/sub/b.txt",
        "dir/up",
        "dir/up/go.mod",
        "go.mod/x",
    ] {
        let (got, want) = (work_tree_read(&work, name), work_tree_read(&commit, name));
        if got != want {
            failures.push(format!(
                "{name}: the working tree gives\n{got}\nwant the commit's\n{want}"
            ));
        }
    }
    let got = work_tree_read(&work, "dir");
    if !got.contains("up L---------") {
        failures.push(format!(
            "dir: the working tree gives {got}, want the link up listed as a link"
        ));
    }
    let got = work_tree_read(&work, "dir/up");
    if !got.contains(r#"readlink: "..""#) {
        failures.push(format!(
            "dir/up: the working tree gives {got}, want the link's target"
        ));
    }
    let outside = TempDir::new();
    let top = jenny::fs::join(&[outside.0.as_str(), "top"]);
    if let Err(err) = osfs::symlink(&g.dir, &top) {
        panic!("{err}");
    }
    for name in [".", "go.mod", "dir/a.txt"] {
        let (got, want) = (
            work_tree_read(&work_tree(&top), name),
            work_tree_read(&work, name),
        );
        if got != want {
            failures.push(format!(
                "{name}, through a top that is a link: the working tree gives\n{got}\nwant what it gives at the top itself\n{want}"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// TestWorkTreeKnownGaps records where the working tree still reads unlike
/// a commit's tree, each a gap of #123. Each check fails once its gap is
/// closed, to be removed then.
#[test]
fn test_work_tree_known_gaps() {
    let g = gittest::Repo::new();
    g.write(&files(&[("go.mod", "module x\n")]));
    let r = open(&g.dir);
    let commit = r
        .tree(&g.commit("init"))
        .unwrap_or_else(|err| panic!("{err}"));
    let work = work_tree(&g.dir);
    let mut failures = Vec::new();

    // The root's name: a commit's root is named ".", and the working
    // tree's is named for its top.
    let fi = commit.stat(".").unwrap_or_else(|err| panic!("{err}"));
    let wi = work.stat(".").unwrap_or_else(|err| panic!("{err}"));
    let got = [fi.name(), wi.name()];
    let want = [".", jenny::fs::base(&g.dir)];
    if got != want {
        failures.push(format!(
            "the roots of the commit and the working tree are named {got:?}, want {want:?}"
        ));
    }

    // A named pipe: a commit has no named pipe. The working tree has one
    // where the disk does, and opening it waits for a writer.
    let fifo = jenny::fs::join(&[g.dir.as_str(), "pipe"]);
    let made = Command::new("mkfifo").arg(&fifo).status();
    if !made.as_ref().is_ok_and(|s| s.success()) {
        eprintln!("skipped a named pipe: no named pipes here: {made:?}");
        assert!(failures.is_empty(), "{}", failures.join("\n"));
        return;
    }
    match commit.stat("pipe") {
        Err(err) if err.is_not_exist() => {}
        got => panic!("the commit's pipe: got {got:?}, want nothing there"),
    }
    match work.stat("pipe") {
        Ok(fi) if fi.mode().type_bits() == FileMode::NAMED_PIPE => {}
        got => failures.push(format!(
            "the working tree's pipe: got {got:?}; want a named pipe"
        )),
    }
    let (tx, rx) = mpsc::channel();
    let dir = g.dir.clone();
    std::thread::spawn(move || {
        let _ = tx.send(work_tree(&dir).open("pipe").map(drop));
    });
    match rx.recv_timeout(Duration::from_millis(200)) {
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        got => {
            failures.push(format!(
                "open of the pipe returned {got:?} with no writer, want it to wait for one"
            ));
            assert!(failures.is_empty(), "{}", failures.join("\n"));
            return;
        }
    }
    let w = std::fs::OpenOptions::new()
        .write(true)
        .open(&fifo)
        .unwrap_or_else(|e| panic!("{}", jenny::fs::OsError(e)));
    drop(w);
    match rx.recv() {
        Ok(Ok(())) => {}
        got => failures.push(format!("open of the pipe, once it had a writer: {got:?}")),
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
