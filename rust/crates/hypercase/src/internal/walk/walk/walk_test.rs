// Ported from github.com/sdboyer/hypercase/internal/walk/walk_test.go (14b8f25f),
// and the corpus testdata/listings, which hypercase's own corpus runs in Go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};

use jenny::fs::{FileMode, NotExist, PathError};

use super::{
    Entry, EntryError, Listing, OsDir, archives_outside, inputs, is_file, link_reason, testdata,
};
use crate::archive::View;
use crate::internal::osfs;
use crate::internal::testutil::{TempDir, write};

/// `p` relative to `td`, with slashes, which on Unix it has already.
fn rel(td: &str, p: &str) -> String {
    osfs::rel(td, p).expect("a path under td")
}

/// testdata calls file with each file under testdata/, in lexical order,
/// past each directory below it whose manifest has a workspace table or
/// that is another corpus root, but not testdata/ itself, and returns the
/// walk's error, as for a testdata/ that doesn't exist. A directory whose
/// manifest is a package's alone is walked. Go: TestTestdata, with a
/// workspace's manifest for each go.mod.
#[test]
fn test_testdata() {
    let dir = TempDir::new();
    let td = dir.path();
    for (f, data) in [
        ("a/x.txtar", &b""[..]),
        ("a/y.txt", b""),
        ("b.txtar", b""),
        ("nested/Cargo.toml", b"[workspace]\n"),
        ("nested/z.txtar", b""),
        ("other/w.txtar", b""),
        ("other-not/v.txtar", b""),
        ("pkg/Cargo.toml", b"[package]\nname = \"pkg\"\n"),
        ("pkg/u.txtar", b""),
    ] {
        write(&dir.join(f), data);
    }
    let others = BTreeSet::from([jenny::fs::join(&[td, "other"])]);
    let mut got = Vec::new();
    let (links, err) = testdata(td, &others, &mut |p, _| got.push(rel(td, p)));
    let want = [
        "a/x.txtar",
        "a/y.txt",
        "b.txtar",
        "other-not/v.txtar",
        "pkg/Cargo.toml",
        "pkg/u.txtar",
    ];
    assert!(
        err.is_none() && links.is_empty() && got == want,
        "testdata visited {got:?}, with the links {links:?} and the error {err:?}; want {want:?}"
    );

    // A workspace's manifest directly in testdata/ makes no nested
    // workspace of testdata/ itself, which the walk reads whole.
    let mut got = Vec::new();
    let (_, err) = testdata(
        &jenny::fs::join(&[td, "nested"]),
        &BTreeSet::new(),
        &mut |p, _| got.push(jenny::fs::base(p).to_owned()),
    );
    let want = ["Cargo.toml", "z.txtar"];
    assert!(
        err.is_none() && got == want,
        "testdata of a testdata/ that holds a workspace's manifest visited {got:?}, with the error {err:?}; want {want:?}"
    );

    let mut got = Vec::new();
    let (_, err) = testdata(
        &jenny::fs::join(&[td, "missing"]),
        &BTreeSet::new(),
        &mut |p, _| got.push(p.to_owned()),
    );
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()) && got.is_empty(),
        "testdata of a missing directory visited {got:?}, with the error {err:?}; want none, and an error that it doesn't exist"
    );
}

/// The archives outside a set of corpora are the files ending in .txtar
/// that testdata reaches, but those in the directory of a corpus of the set
/// or below it: one directly in testdata/, one in the directory of a corpus
/// not in the set, and one two directories down from one, in the walk's
/// order. It returns the links and the error testdata does. Go:
/// TestArchivesOutside, with a workspace's manifest for the go.mod.
#[test]
fn test_archives_outside() {
    let dir = TempDir::new();
    let td = dir.path();
    for (f, data) in [
        ("a.txtar", &b""[..]),
        ("grid/notes.md", b""),
        ("grid/z.txtar", b""),
        ("nested/Cargo.toml", b"[workspace]\n"),
        ("nested/n.txtar", b""),
        ("other/o.txtar", b""),
        ("sheet/sub/y.txtar", b""),
        ("sheet/x.txtar", b""),
        ("sheetx/w.txtar", b""),
        ("x/y/v.txtar", b""),
    ] {
        write(&dir.join(f), data);
    }
    let link = dir.join("link");
    std::os::unix::fs::symlink("sheet", &link).expect("make a symbolic link");
    let (archives, links, err) = archives_outside(
        td,
        &BTreeSet::from([dir.join("other")]),
        &BTreeSet::from(["sheet".to_owned()]),
    );
    let got: Vec<String> = archives.iter().map(|p| rel(td, p)).collect();
    let want = ["a.txtar", "grid/z.txtar", "sheetx/w.txtar", "x/y/v.txtar"];
    assert!(
        err.is_none() && got == want && links == [link.clone()],
        "archives_outside gave {got:?}, with the links {links:?} and the error {err:?}; want {want:?}, and the link"
    );
    let (_, _, err) = archives_outside(&dir.join("missing"), &BTreeSet::new(), &BTreeSet::new());
    assert!(
        err.as_ref().is_some_and(|err| err.is_not_exist()),
        "archives_outside of a missing directory gave the error {err:?}, want one that it doesn't exist"
    );
}

/// testdata follows no symbolic link, and returns each one under
/// testdata/, whatever it names and wherever it sits: a link to a
/// directory, to a file, to another corpus root, under testdata/checks/,
/// below a corpus's directory, one that names nothing, a loop, and one in
/// place of testdata/. It calls file with none of them. Go:
/// TestTestdataLinks.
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
        ("td/checks/linked.txt", "found.txt"),
        ("td/a/old", "../../shared/sheet"),
        ("td/dangling", "../shared/missing"),
        ("td/loop", "loop"),
        ("linked", "td"),
    ] {
        std::os::unix::fs::symlink(target, dir.join(link)).expect("make a symbolic link");
    }
    let others = BTreeSet::from([jenny::fs::join(&[&td, "other"])]);
    let mut got = Vec::new();
    let (links, err) = testdata(&td, &others, &mut |p, _| got.push(rel(&td, p)));
    let rels: Vec<String> = links.iter().map(|l| rel(&td, l)).collect();
    let want = ["a/z.txtar", "b.txtar", "checks/found.txt"];
    let want_links = [
        "a/old",
        "c.txtar",
        "checks/linked.txt",
        "dangling",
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
    let (links, err) = testdata(&linked, &BTreeSet::new(), &mut |p, _| {
        got.push(p.to_owned())
    });
    assert!(
        err.is_none() && got.is_empty() && links == [linked.clone()],
        "testdata of a link in place of testdata/ visited {got:?}, with the links {links:?} and the error {err:?}; want none, with the link alone"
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

/// Lists dir/ of a corpus's in/ tree as a normal run lists it and as an
/// update does, and compares the record with the one the corpus commits.
/// Go: listingSuite's Run.
fn check_listing(what: &str, (files, want): (&[(&str, &str)], &str)) {
    let view = View::new(
        files
            .iter()
            .map(|(p, d)| ((*p).to_owned(), d.as_bytes().to_vec()))
            .collect(),
    );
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
    check_listing("archives", LISTING_ARCHIVES);
}

/// Go: the listing suite over testdata/listings/bad-name.txtar.
#[test]
fn test_listing_bad_name() {
    check_listing("bad-name", LISTING_BAD_NAME);
}

/// Go: the listing suite over testdata/listings/directory.txtar.
#[test]
fn test_listing_directory() {
    check_listing("directory", LISTING_DIRECTORY);
}

/// Go: the listing suite over testdata/listings/first-refused.txtar.
#[test]
fn test_listing_first_refused() {
    check_listing("first-refused", LISTING_FIRST_REFUSED);
}

/// Go: the listing suite over testdata/listings/no-directory.txtar.
#[test]
fn test_listing_no_directory() {
    check_listing("no-directory", LISTING_NO_DIRECTORY);
}

/// Go: the listing suite over testdata/listings/other-file.txtar.
#[test]
fn test_listing_other_file() {
    check_listing("other-file", LISTING_OTHER_FILE);
}

/// Go: the listing suite over testdata/listings/temp.txtar.
#[test]
fn test_listing_temp() {
    check_listing("temp", LISTING_TEMP);
}

/// testdata/listings/archives.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_ARCHIVES: (&[(&str, &str)], &str) = (
    &[
        ("dir/a.txtar", "An archive.\n"),
        ("dir/b-2.txtar", "Another archive.\n"),
        ("dir/.DS_Store", "Finder's settings.\n"),
        ("dir/._a.txtar", "a.txtar's metadata.\n"),
        ("dir/.#a.txtar", "someone@host.1234:1700000000\n"),
        ("dir/_drafts/c.txtar", "A draft.\n"),
    ],
    r#"outside an update:
  a, at dir/a.txtar
  b-2, at dir/b-2.txtar
during an update:
  a, at dir/a.txtar
  b-2, at dir/b-2.txtar
"#,
);

/// testdata/listings/bad-name.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_BAD_NAME: (&[(&str, &str)], &str) = (
    &[
        ("dir/Prices.txtar", "An archive.\n"),
        ("dir/a.txtar", "Another archive.\n"),
    ],
    r#"outside an update:
  refused: dir/Prices.txtar is no archive a run reads: the archive's name, "Prices", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so none of its cases run, and no update writes it.
  Rename the archive.
during an update:
  refused: dir/Prices.txtar is no archive a run reads: the archive's name, "Prices", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter, so none of its cases run, and no update writes it.
  Rename the archive.
"#,
);

/// testdata/listings/directory.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_DIRECTORY: (&[(&str, &str)], &str) = (
    &[
        ("dir/a.txtar", "An archive.\n"),
        ("dir/old/b.txtar", "An old archive.\n"),
    ],
    r#"outside an update:
  refused: dir/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.
  Move it out of the corpus's directory, or delete it.
during an update:
  refused: dir/old is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.
  Move it out of the corpus's directory, or delete it.
"#,
);

/// testdata/listings/first-refused.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_FIRST_REFUSED: (&[(&str, &str)], &str) = (
    &[
        ("dir/a-notes.md", "Notes.\n"),
        ("dir/b/x.txtar", "An archive in a directory.\n"),
        ("dir/c.txtar", "An archive.\n"),
    ],
    r#"outside an update:
  refused: dir/a-notes.md is no archive a run reads: an archive's file name ends in .txtar, and a-notes.md doesn't.
  If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.
during an update:
  refused: dir/a-notes.md is no archive a run reads: an archive's file name ends in .txtar, and a-notes.md doesn't.
  If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.
"#,
);

/// testdata/listings/no-directory.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_NO_DIRECTORY: (&[(&str, &str)], &str) = (
    &[("other/a.txtar", "An archive elsewhere.\n")],
    r#"outside an update:
  no input
during an update:
  no input
"#,
);

/// testdata/listings/other-file.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_OTHER_FILE: (&[(&str, &str)], &str) = (
    &[
        ("dir/a.txtar", "An archive.\n"),
        ("dir/notes.md", "Notes on the corpus.\n"),
    ],
    r#"outside an update:
  refused: dir/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't.
  If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.
during an update:
  refused: dir/notes.md is no archive a run reads: an archive's file name ends in .txtar, and notes.md doesn't.
  If it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it.
"#,
);

/// testdata/listings/temp.txtar: its in/ tree, and the listing.txt it
/// records.
const LISTING_TEMP: (&[(&str, &str)], &str) = (
    &[
        ("dir/a.txtar", "An archive.\n"),
        (
            "dir/.hypercase-tmp-a.txtar-1234",
            "Part of a new a.txtar.\n",
        ),
    ],
    r#"outside an update:
  refused: dir/.hypercase-tmp-a.txtar-1234 is a temp file left by a write that was cut short.
  Delete it.
during an update:
  a, at dir/a.txtar
"#,
);
