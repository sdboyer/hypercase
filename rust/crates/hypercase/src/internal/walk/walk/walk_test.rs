// Ported from github.com/sdboyer/hypercase/internal/walk/walk_test.go (14b8f25f),
// and the corpus testdata/listings, which hypercase's own corpus runs in Go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use jenny::fs::{FileMode, NotExist, PathError};

use super::{
    Entry, EntryError, Listing, OsDir, archives_outside, inputs, is_file, link_reason, links,
    others, testdata,
};
use crate::archive::View;
use crate::internal::testutil::{TempDir, write};
use crate::internal::{gitfs, gittest, osfs, root, txtar};

/// `p` relative to `td`, with slashes, which on Unix it has already.
fn rel(td: &str, p: &str) -> String {
    osfs::rel(td, p).expect("a path under td")
}

/// testdata calls file with each file under testdata/, in lexical order,
/// past the repository's registries, testdata/hypercase/, past each
/// directory below it that is another corpus root, as the registries name
/// them, and past each that is another repository's top, or a copy of
/// one, as a fixture is, one with a testdata/hypercase/ of its own, in any
/// language's layout, but not testdata/ itself. It knows no language: a
/// directory with a go.mod or a Cargo.toml, and one whose
/// testdata/hypercase is no directory, are read like any other. It returns
/// the walk's error, as for a testdata/ that doesn't exist. Go:
/// TestTestdata.
#[test]
fn test_testdata() {
    let dir = TempDir::new();
    let td = dir.path();
    for f in [
        "a/x.txtar",
        "a/y.txt",
        "b.txtar",
        "hypercase/go/..json",
        "hypercase/go/h.txtar",
        "nested/testdata/hypercase/go/..json",
        "nested/z.txtar",
        "deep/x/testdata/hypercase/rust/a.json",
        "deep/x/y.txtar",
        "deep/w.txtar",
        "mod/go.mod",
        "mod/m.txtar",
        "crate/Cargo.toml",
        "not-root/testdata/hypercase",
        "not-root/u.txtar",
        "other-not/v.txtar",
        "named/n.txtar",
        "named/x/o.txtar",
        "deep/named/p.txtar",
    ] {
        write(&dir.join(f), b"");
    }
    let mut got = Vec::new();
    let named = [
        dir.join("named"),
        dir.join("deep/named"),
        dir.join("missing"),
    ];
    let (links, err) = testdata(td, &named, &mut |p, _| got.push(rel(td, p)));
    let want = [
        "a/x.txtar",
        "a/y.txt",
        "b.txtar",
        "crate/Cargo.toml",
        "deep/w.txtar",
        "mod/go.mod",
        "mod/m.txtar",
        "not-root/testdata/hypercase",
        "not-root/u.txtar",
        "other-not/v.txtar",
    ];
    assert!(
        err.is_none() && links.is_empty() && got == want,
        "testdata visited {got:?}, with the links {links:?} and the error {err:?}; want {want:?}"
    );

    // testdata/ itself is read whole, though it has a testdata/hypercase/
    // of its own: only its hypercase/ is passed over.
    let mut got = Vec::new();
    let nested = jenny::fs::join(&[td, "nested"]);
    let (_, err) = testdata(&nested, &[], &mut |p, _| got.push(rel(&nested, p)));
    let want = ["testdata/hypercase/go/..json", "z.txtar"];
    assert!(
        err.is_none() && got == want,
        "testdata of a testdata/ that has a testdata/hypercase/ visited {got:?}, with the error {err:?}; want {want:?}"
    );

    let mut got = Vec::new();
    let (_, err) = testdata(&jenny::fs::join(&[td, "missing"]), &[], &mut |p, _| {
        got.push(p.to_owned())
    });
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()) && got.is_empty(),
        "testdata of a missing directory visited {got:?}, with the error {err:?}; want none, and an error that it doesn't exist"
    );
}

/// The archives outside a set of corpora are the files ending in .txtar
/// that testdata reaches, but those in the directory of a corpus of the set
/// or below it: one directly in testdata/, one in the directory of a corpus
/// not in the set, and one two directories down from one, in the walk's
/// order. Those of another corpus root the registries name, and of a
/// directory with registries of its own, as a copy of a project with its
/// own archives is, are none of them. It returns the links and the error
/// testdata does. Go: TestArchivesOutside.
#[test]
fn test_archives_outside() {
    let dir = TempDir::new();
    let td = dir.path();
    for f in [
        "a.txtar",
        "grid/notes.md",
        "grid/z.txtar",
        "hypercase/h.txtar",
        "nested/testdata/hypercase/go/..json",
        "nested/n.txtar",
        "nested/testdata/sheet/m.txtar",
        "other/o.txtar",
        "sheet/sub/y.txtar",
        "sheet/x.txtar",
        "sheetx/w.txtar",
        "x/y/v.txtar",
    ] {
        write(&dir.join(f), b"");
    }
    let link = dir.join("link");
    std::os::unix::fs::symlink("sheet", &link).expect("make a symbolic link");
    let (archives, links, err) = archives_outside(
        td,
        &[dir.join("other")],
        &BTreeSet::from(["sheet".to_owned()]),
    );
    let got: Vec<String> = archives.iter().map(|p| rel(td, p)).collect();
    let want = ["a.txtar", "grid/z.txtar", "sheetx/w.txtar", "x/y/v.txtar"];
    assert!(
        err.is_none() && got == want && links == [link.clone()],
        "archives_outside gave {got:?}, with the links {links:?} and the error {err:?}; want {want:?}, and the link"
    );
    let (_, _, err) = archives_outside(&dir.join("missing"), &[], &BTreeSet::new());
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()),
        "archives_outside of a missing directory gave the error {err:?}, want one that it doesn't exist"
    );
}

/// testdata follows no symbolic link, and returns each one under
/// testdata/, whatever it names and wherever it sits: a link to a
/// directory, to a file, to another corpus root, under testdata/checks/,
/// below a corpus's directory, one in place of testdata/hypercase/, one
/// that names nothing, a loop, and one in place of testdata/. It calls
/// file with none of them. Go: TestTestdataLinks.
#[test]
fn test_testdata_links() {
    let dir = TempDir::new();
    for f in [
        "shared/sheet/x.txtar",
        "shared/other/w.txtar",
        "td/a/z.txtar",
        "td/b.txtar",
        "td/checks/found.txt",
    ] {
        write(&dir.join(f), b"");
    }
    let td = dir.join("td");
    for (link, target) in [
        ("td/sheet", "../shared/sheet"),
        ("td/c.txtar", "b.txtar"),
        ("td/other", "../shared/other"),
        ("td/hypercase", "../shared/other"),
        ("td/checks/linked.txt", "found.txt"),
        ("td/a/old", "../../shared/sheet"),
        ("td/dangling", "../shared/missing"),
        ("td/loop", "loop"),
        ("linked", "td"),
    ] {
        std::os::unix::fs::symlink(target, dir.join(link)).expect("make a symbolic link");
    }
    let mut got = Vec::new();
    let (links, err) = testdata(&td, &[dir.join("td/other")], &mut |p, _| {
        got.push(rel(&td, p))
    });
    let rels: Vec<String> = links.iter().map(|l| rel(&td, l)).collect();
    let want = ["a/z.txtar", "b.txtar", "checks/found.txt"];
    let want_links = [
        "a/old",
        "c.txtar",
        "checks/linked.txt",
        "dangling",
        "hypercase",
        "loop",
        "other",
        "sheet",
    ];
    assert!(
        err.is_none() && got == want && rels == want_links,
        "testdata visited {got:?}, with the links {rels:?} and the error {err:?}; want {want:?}, with the links {want_links:?}"
    );

    let mut got = Vec::new();
    let linked = dir.join("linked");
    let (links, err) = testdata(&linked, &[], &mut |p, _| got.push(p.to_owned()));
    assert!(
        err.is_none() && got.is_empty() && links == [linked.clone()],
        "testdata of a link in place of testdata/ visited {got:?}, with the links {links:?} and the error {err:?}; want none, with the link alone"
    );
}

/// links returns each symbolic link under a directory, in lexical order,
/// and passes over no directory: it returns the links in the repository's
/// registries, testdata/hypercase/, and in another corpus root below it,
/// which testdata passes over, besides the one testdata returns too. It
/// returns a link in place of the directory alone, and the walk's error,
/// as for a directory that doesn't exist. Go: TestLinks.
#[test]
fn test_links() {
    let dir = TempDir::new();
    for f in [
        "td/a/x.txtar",
        "td/hypercase/go/..json",
        "td/nested/testdata/hypercase/go/..json",
        "td/nested/m.txtar",
    ] {
        write(&dir.join(f), b"");
    }
    let td = dir.join("td");
    for (link, target) in [
        ("td/a/y.txtar", "x.txtar"),
        ("td/hypercase/go/b.json", "..json"),
        ("td/nested/n.txtar", "m.txtar"),
        ("linked", "td"),
    ] {
        std::os::unix::fs::symlink(target, dir.join(link)).expect("make a symbolic link");
    }
    let rels = |links: &[String]| -> Vec<String> { links.iter().map(|l| rel(&td, l)).collect() };
    let (got, err) = links(&td);
    let want = ["a/y.txtar", "hypercase/go/b.json", "nested/n.txtar"];
    assert!(
        err.is_none() && rels(&got) == want,
        "links gave {:?} and the error {err:?}; want {want:?}",
        rels(&got)
    );
    let (got, err) = testdata(&td, &[], &mut |_, _| {});
    let want = ["a/y.txtar"];
    assert!(
        err.is_none() && rels(&got) == want,
        "testdata gave the links {:?} and the error {err:?}; want {want:?}",
        rels(&got)
    );

    let linked = dir.join("linked");
    let (got, err) = links(&linked);
    assert!(
        err.is_none() && got == [linked.clone()],
        "links of a link in place of the directory gave {got:?} and the error {err:?}; want the link alone"
    );
    let (_, err) = links(&dir.join("missing"));
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()),
        "links of a missing directory gave the error {err:?}, want one that it doesn't exist"
    );
}

/// The other corpus roots of a repository are those its registries name
/// but the one walked, on disk. Go: TestOthers.
#[test]
fn test_others() {
    let roots: Vec<root::RepoDir> = [".", "a", "a/testdata/b"]
        .into_iter()
        .map(|s| root::parse_repo_dir(s).unwrap_or_else(|err| panic!("{err}")))
        .collect();
    let top = "x/top";
    let got = others(top, &roots[1], &roots);
    let want = [top.to_owned(), "x/top/a/testdata/b".to_owned()];
    assert_eq!(got, want, "others");
    assert_eq!(
        others(top, &roots[0], &roots[..1]),
        Vec::<String>::new(),
        "others of the one corpus root"
    );
}

/// A link in place of testdata/ is worded on its own, one link under it as
/// one, and more as a list, which the fix's word, "each", matches. Go:
/// TestLinkReason.
#[test]
fn test_link_reason() {
    // Go's filepath.ToSlash, the identity on Unix.
    let name = |p: &str| p.to_owned();
    for (links, reason, it) in [
        (
            &["td"][..],
            "td is a symbolic link, and a corpus root's testdata/ is a directory that holds none",
            "it",
        ),
        (
            &["td/sheet"],
            "testdata/ holds no symbolic links: td/sheet is one",
            "it",
        ),
        (
            &["td/a", "td/b"],
            "testdata/ holds no symbolic links: td/a and td/b are links",
            "each",
        ),
        (
            &["td/a", "td/b", "td/c"],
            "testdata/ holds no symbolic links: td/a, td/b and td/c are links",
            "each",
        ),
    ] {
        let links: Vec<String> = links.iter().map(|l| (*l).to_owned()).collect();
        assert_eq!(
            link_reason("td", &links, &name),
            (reason.to_owned(), it),
            "link_reason(td, {links:?})"
        );
    }
}

/// A regular file is one, and a directory and a missing path aren't. Go:
/// TestIsFile.
#[test]
fn test_is_file() {
    let dir = TempDir::new();
    let f = dir.join("Cargo.toml");
    write(&f, b"");
    for (p, want) in [
        (f.clone(), true),
        (dir.path().to_owned(), false),
        (dir.join("missing"), false),
    ] {
        assert_eq!(is_file(&p), want, "is_file({p})");
    }
}

/// A tree of files of the given modes, as Go's fstest.MapFS is with each
/// file's Mode, which [`View`] has none of: a file's directories are
/// directories.
struct Modes(BTreeMap<&'static str, FileMode>);

impl Modes {
    fn dir_mode(&self, name: &str) -> Option<FileMode> {
        let prefix = format!("{name}/");
        (name == "." || self.0.keys().any(|p| p.starts_with(&prefix))).then_some(FileMode::DIR)
    }
}

impl Listing for Modes {
    fn lstat(&self, name: &str) -> Result<FileMode, jenny::Error> {
        match self.0.get(name).copied().or_else(|| self.dir_mode(name)) {
            Some(mode) => Ok(mode),
            None => Err(PathError::new("lstat", name, NotExist).into()),
        }
    }

    fn read_dir(&self, name: &str) -> Result<Vec<Entry>, jenny::Error> {
        if self.dir_mode(name).is_none() {
            return Err(
                PathError::new("readdir", name, jenny::Error::new("not a directory")).into(),
            );
        }
        let prefix = if name == "." {
            String::new()
        } else {
            format!("{name}/")
        };
        let mut entries: BTreeMap<String, FileMode> = BTreeMap::new();
        for (p, mode) in &self.0 {
            if let Some(rest) = p.strip_prefix(&prefix) {
                match rest.split_once('/') {
                    Some((d, _)) => entries.insert(d.to_owned(), FileMode::DIR),
                    None => entries.insert(rest.to_owned(), *mode),
                };
            }
        }
        Ok(entries
            .into_iter()
            .map(|(name, mode)| Entry {
                name: name.into_bytes(),
                is_dir: mode == FileMode::DIR,
                r#type: mode & FileMode::TYPE,
            })
            .collect())
    }
}

/// What an archive's in/ tree can't carry, which the corpus
/// testdata/listings/ can't show. A symbolic link on disk, read through
/// [`OsDir`], and one in a tree, are refused, and so is a file that is not
/// regular. A directory that doesn't exist lists no input, and one that
/// can't be listed fails as it is. Go: TestInputsEntries.
#[test]
fn test_inputs_entries() {
    let dir = TempDir::new();
    write(&dir.join("a.txtar"), b"");
    std::os::unix::fs::symlink("a.txtar", dir.join("b.txtar")).expect("make a symbolic link");
    // A corpus's directory that is a link to a directory of archives.
    write(&dir.join("real/a.txtar"), b"");
    std::os::unix::fs::symlink("real", dir.join("sheet")).expect("make a symbolic link");
    let on_disk = OsDir(dir.path());
    let regular = FileMode(0);
    let link_in_tree = Modes(BTreeMap::from([
        ("sheet/a.txtar", regular),
        ("sheet/b.txtar", FileMode::SYMLINK),
    ]));
    let pipe = Modes(BTreeMap::from([
        ("sheet/a.txtar", regular),
        ("sheet/b.txtar", FileMode::NAMED_PIPE),
    ]));
    let dir_link_in_tree = Modes(BTreeMap::from([
        ("real/a.txtar", regular),
        ("sheet", FileMode::SYMLINK),
    ]));
    const LINK: &str = "is no archive a run reads: it is a symbolic link, and an archive is a regular file.\nRemove it, or replace it with a copy of what it names, if it names anything.";
    const DIR_LINK: &str = "testdata/ holds no symbolic links: sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything.";
    for (what, fsys, d, want) in [
        ("a link on disk", &on_disk as &dyn Listing, ".", format!("b.txtar {LINK}")),
        ("a link in a tree", &link_in_tree, "sheet", format!("sheet/b.txtar {LINK}")),
        (
            "a named pipe",
            &pipe,
            "sheet",
            "sheet/b.txtar is no archive a run reads: it is not a regular file, and an archive is one.\nMove it out of the corpus's directory, or delete it.".to_owned(),
        ),
        (
            "a corpus's directory that is a link on disk",
            &on_disk,
            "sheet",
            DIR_LINK.to_owned(),
        ),
        (
            "a corpus's directory that is a link in a tree",
            &dir_link_in_tree,
            "sheet",
            DIR_LINK.to_owned(),
        ),
    ] {
        let got = inputs(fsys, d, false);
        let ok = matches!(&got, Err(err) if err.find::<EntryError>().is_some() && err.to_string() == want);
        assert!(
            ok,
            "inputs of {what} gave {got:?}; want none, and the error {want:?}"
        );
    }

    let none = Modes(BTreeMap::from([("other/a.txtar", regular)]));
    let got = inputs(&none, "sheet", false);
    assert!(
        matches!(&got, Ok(v) if v.is_empty()),
        "inputs of a directory that doesn't exist gave {got:?}; want none, and no error"
    );
    let file = Modes(BTreeMap::from([("sheet", regular)]));
    let got = inputs(&file, "sheet", false);
    assert!(
        matches!(&got, Err(err) if err.find::<EntryError>().is_none()),
        "inputs of a file in place of the directory gave {got:?}; want the error of listing it"
    );
}

/// A submodule in a corpus's directory is refused in a commit's tree, as
/// an entry that is no regular file, as it is on disk and in the working
/// tree, where it is a directory. The commit records only the submodule's
/// commit, whose files are in another repository, so a reader of the
/// commit can't read it as the readers of the disk can't. Go:
/// TestInputsSubmodule.
#[test]
fn test_inputs_submodule() {
    let g = gittest::Repo::new();
    g.write(&BTreeMap::from([
        ("sheet/a.txtar".to_owned(), String::new()),
        ("sheet/sub/b.txtar".to_owned(), String::new()),
    ]));
    g.git(&[
        "-C",
        "sheet/sub",
        "init",
        "-q",
        "-b",
        "main",
        "--object-format=sha1",
    ]);
    g.git(&["-C", "sheet/sub", "add", "-A"]);
    g.git(&["-C", "sheet/sub", "commit", "-q", "-m", "sub"]);
    let commit = g.commit("a submodule in a corpus's directory");
    let repo =
        gitfs::Repo::open(&g.dir, Some(&gittest::env())).unwrap_or_else(|err| panic!("{err}"));
    let tree = repo.tree(&commit).unwrap_or_else(|err| panic!("{err}"));
    const MOVE_OUT: &str = "Move it out of the corpus's directory, or delete it.";
    let dir = format!(
        "sheet/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\n{MOVE_OUT}"
    );
    let irregular = format!(
        "sheet/sub is no archive a run reads: it is not a regular file, and an archive is one.\n{MOVE_OUT}"
    );
    let trees: [(&str, &dyn Listing, &str); 3] = [
        ("on disk", &OsDir(&g.dir), &dir),
        ("in the working tree", &gitfs::work_tree(&g.dir), &dir),
        ("in a commit", &tree, &irregular),
    ];
    for (what, fsys, want) in trees {
        let got = inputs(fsys, "sheet", false);
        let ok = matches!(&got, Err(err) if err.find::<EntryError>().is_some() && err.to_string() == want);
        assert!(
            ok,
            "inputs {what} of a corpus's directory with a submodule gave {got:?}; want none, and the error {want:?}"
        );
    }
    repo.close().unwrap_or_else(|err| panic!("{err}"));
}

/// Go's `testdata/listings/<name>.txtar`, read from the repository: the
/// files of its in/ tree, by their paths there, and the listing.txt its Go
/// case commits.
fn listing(name: &str) -> (Vec<(String, Vec<u8>)>, String) {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../testdata/listings")
        .join(format!("{name}.txtar"));
    let data = std::fs::read(&p).unwrap_or_else(|err| panic!("reading {}: {err}", p.display()));
    let (mut files, mut want) = (Vec::new(), None);
    for f in txtar::parse(&data).files {
        if let Some(rest) = f.name.strip_prefix("in/") {
            files.push((rest.to_owned(), f.data));
        } else if f.name == "out/listing/go/listing.txt" {
            want = Some(String::from_utf8(f.data).expect("a listing is UTF-8"));
        }
    }
    let want = want.unwrap_or_else(|| panic!("{name}: no out/listing/go/listing.txt"));
    (files, want)
}

/// Lists dir/ of the in/ tree of Go's `testdata/listings/<what>.txtar` as
/// a normal run lists it and as an update does, and compares the record
/// with the one the archive commits. Go: listingSuite's Run.
fn check_listing(what: &str) {
    let (files, want) = listing(what);
    let view = View::new(files.into_iter().collect());
    let mut b = String::new();
    for (when, in_flight) in [("outside an update", false), ("during an update", true)] {
        b += &format!("{when}:\n");
        match inputs(&view, "dir", in_flight) {
            Err(err) => {
                let e = err
                    .find::<EntryError>()
                    .unwrap_or_else(|| panic!("{what}: listing dir/: {err}"));
                b += &format!("  refused: {}\n", e.message(&e.path).replace('\n', "\n  "));
            }
            Ok(listed) if listed.is_empty() => b += "  no input\n",
            Ok(listed) => {
                for i in listed {
                    b += &format!("  {}, at {}\n", i.name, i.path);
                }
            }
        }
    }
    assert_eq!(b, want, "{what}");
}

/// Go: the listing suite over testdata/listings/archives.txtar.
#[test]
fn test_listing_archives() {
    check_listing("archives");
}

/// Go: the listing suite over testdata/listings/bad-name.txtar.
#[test]
fn test_listing_bad_name() {
    check_listing("bad-name");
}

/// Go: the listing suite over testdata/listings/directory.txtar.
#[test]
fn test_listing_directory() {
    check_listing("directory");
}

/// Go: the listing suite over testdata/listings/first-refused.txtar.
#[test]
fn test_listing_first_refused() {
    check_listing("first-refused");
}

/// Go: the listing suite over testdata/listings/no-directory.txtar.
#[test]
fn test_listing_no_directory() {
    check_listing("no-directory");
}

/// Go: the listing suite over testdata/listings/other-file.txtar.
#[test]
fn test_listing_other_file() {
    check_listing("other-file");
}

/// Go: the listing suite over testdata/listings/temp.txtar.
#[test]
fn test_listing_temp() {
    check_listing("temp");
}
