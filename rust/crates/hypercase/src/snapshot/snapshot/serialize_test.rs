// Ported from github.com/sdboyer/hypercase/snapshot/serialize_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::fs::{FileMode, Fs};
use jenny::quote::quote;

use super::helpers_test::{
    FailFs, ModeFs, Sheet, Temps, fails, format, names, new_format_value, project, read_file,
    serialized, sheet_format, tree, trees, write_file,
};
use super::{create, load, serialize};
use crate::archive::{self, Section, tree_sections};
use crate::decl::FormatType;
use crate::internal::osfs;

/// Trees serialize to in/a/…, in/a-b/… and in/b/…, sorted by name: not in
/// the walk's order, which visits x/ before x-z, nor tree by tree, which
/// puts in/a/ before in/a-b/. Serializing them again gives the same bytes.
/// Go: TestSerializeSorted.
#[test]
fn test_serialize_sorted() {
    let (b, ab, a) = (
        tree(&[("B1", b"3\n")]),
        tree(&[("C1", b"5\n")]),
        tree(&[("x/y", b"=B1*2\n"), ("x-z", b"4\n"), ("A1", b"1\n")]),
    );
    let ts: [(&str, &dyn Fs); 3] = [("b", &b), ("a-b", &ab), ("a", &a)];
    let ss = serialized(&ts);
    assert_eq!(
        names(&ss),
        ["in/a-b/C1", "in/a/A1", "in/a/x-z", "in/a/x/y", "in/b/B1"],
        "the sections Serialize gave"
    );
    let again = serialized(&ts);
    assert!(
        format(&again) == format(&ss),
        "serializing the trees again gave other bytes:\n{}\nnot\n{}",
        String::from_utf8_lossy(&format(&again)),
        String::from_utf8_lossy(&format(&ss))
    );
}

/// A file holding a line shaped like a section marker is refused, naming
/// its tree and path. Without the walk's read-back check, the archive
/// would split the file in two. Go: TestSerializeMarker.
#[test]
fn test_serialize_marker() {
    let data = b"=B1*2\n-- in/sheet/B1 --\n3\n";
    let t = tree(&[("A1", data)]);
    fails(
        serialize(&trees(&[("sheet", &t)])),
        &[
            "the tree sheet, at A1:",
            "its line 2 is shaped like a section marker",
        ],
    );
    let split = archive::parse(&format(&[Section {
        name: "in/sheet/A1".to_owned(),
        data: data.to_vec(),
    }]));
    assert_eq!(
        split.sections.len(),
        2,
        "written unchecked, the file reads back as other than the 2 sections it splits into"
    );
}

/// Serialize's sections for a tree are those the walk, tree_sections,
/// gives for it under in/<tree>/. Go: TestSerializeIsTheWalk.
#[test]
fn test_serialize_is_the_walk() {
    let t = tree(&[("A1", b"=B1*2\n"), ("B1", b"3\n"), ("notes/x", b"")]);
    let ss = serialized(&[("sheet", &t)]);
    let walked = tree_sections("in/sheet/", &t).unwrap_or_else(|err| panic!("{err}"));
    assert!(
        format(&ss) == format(&walked),
        "Serialize gave:\n{}\nand the walk:\n{}",
        String::from_utf8_lossy(&format(&ss)),
        String::from_utf8_lossy(&format(&walked))
    );
}

/// A file without a final newline either reads back byte for byte, through
/// create and load, or is refused by Serialize, naming it. It never reads
/// back changed. Go: TestSerializeFinalNewline.
#[test]
fn test_serialize_final_newline() {
    let t = Temps::default();
    for data in ["", "3", "=B1*2\n3", "3\n\n"] {
        let tr = tree(&[("A1", data.as_bytes())]);
        let ss = match serialize(&trees(&[("sheet", &tr)])) {
            Ok(ss) => ss,
            Err(err) => {
                fails(
                    Err::<(), _>(err),
                    &[
                        "the tree sheet, at A1:",
                        "it has no final newline, which an archive adds",
                    ],
                );
                assert!(
                    !data.ends_with('\n') && !data.is_empty(),
                    "Serialize refused {data:?}, which an archive holds"
                );
                continue;
            }
        };
        let path = create(&new_format_value(&t), &project(), &sheet_format(), "nonl", &ss)
            .unwrap_or_else(|err| panic!("{err}"));
        let s: Sheet = load(&sheet_format(), &path).unwrap_or_else(|err| panic!("{err}"));
        let got = s.view().read_file("sheet/A1");
        assert!(
            got.as_ref().is_ok_and(|g| g == data.as_bytes()),
            "{data:?} reads back as {got:?}"
        );
    }
}

/// A tree whose reads fail for one file fails Serialize, naming the tree
/// and the path. Go: TestSerializeReadError, whose tree's Open fails.
#[test]
fn test_serialize_read_error() {
    let inner = tree(&[("A1", b"1\n"), ("B1", b"3\n")]);
    let t = FailFs {
        fs: &inner,
        path: "B1",
    };
    fails(
        serialize(&trees(&[("sheet", &t)])),
        &["the tree sheet, at B1:", "the disk is unreadable here"],
    );
}

/// An empty directory, a symlink, a file whose name an archive doesn't hold
/// as written, and a tree with no files are each refused, naming the tree
/// and the path. Go: TestSerializeRefusesWhatCantRoundTrip.
#[test]
fn test_serialize_refuses_what_cant_round_trip() {
    let reg = FileMode(0);
    let cases: [(ModeFs, &[&str]); 5] = [
        (
            ModeFs::new(&[("A1", b"1\n", reg), ("notes", b"", FileMode::DIR)]),
            &["the tree sheet, at notes:", "an empty directory"],
        ),
        (
            ModeFs::new(&[("A1", b"1\n", reg), ("x/notes", b"", FileMode::DIR)]),
            &["the tree sheet, at x/notes:", "an empty directory"],
        ),
        (
            ModeFs::new(&[("A1", b"1\n", reg), ("B1", b"A1", FileMode::SYMLINK)]),
            &["the tree sheet, at B1:", "a symlink, not a regular file"],
        ),
        (
            ModeFs::new(&[("A1 ", b"1\n", reg)]),
            &[
                "the tree sheet, at A1 :",
                r#"its section, "in/sheet/A1 ", can't be held in an archive: its name reads back as "in/sheet/A1", since an archive trims the spaces around a section's name"#,
            ],
        ),
        (ModeFs::new(&[]), &["the tree sheet holds no files"]),
    ];
    for (tr, want) in &cases {
        let r = serialize(&trees(&[("sheet", tr)]));
        if let Ok(ss) = &r {
            panic!("Serialize failed, and gave sections: {:?}", names(ss));
        }
        fails(r, want);
    }
}

/// params, a/b, ., .. and the empty name are each refused, naming the
/// tree; so is no tree at all. Go: TestSerializeTreeNames, which refuses a
/// nil tree too, which a &dyn Fs never is.
#[test]
fn test_serialize_tree_names() {
    let t = tree(&[("A1", b"1\n")]);
    for name in ["params", "a/b", ".", "..", ""] {
        let r = serialize(&trees(&[(name, &t)]));
        if name == "params" {
            fails(r, &["the tree name params is reserved"]);
        } else {
            fails(
                r,
                &[&format!("the tree name \"{name}\" isn't one path element")],
            );
        }
    }
    // A name the section markers can't hold is the tree's to blame, not
    // its files'.
    for name in ["a\nb", "sheet\n"] {
        fails(
            serialize(&trees(&[(name, &t)])),
            &[&format!(
                "the tree name {} can't be held in an archive, in the names of its sections: its name holds a newline, which ends a section's marker line.",
                quote(name)
            )],
        );
    }
    fails(serialize(&trees(&[])), &["there are no trees to serialize"]);
}

/// A 1 MiB file is written whole, and reads back identical. Go:
/// TestSerializeLarge.
#[test]
fn test_serialize_large() {
    let t = Temps::default();
    let data = b"0123456789abcde\n".repeat(1 << 16);
    let tr = tree(&[("A1", &data)]);
    let ss = serialized(&[("sheet", &tr)]);
    let path = create(&new_format_value(&t), &project(), &sheet_format(), "large", &ss)
        .unwrap_or_else(|err| panic!("{err}"));
    let got = archive::parse(&read_file(&path));
    assert!(
        got.sections.len() == 1 && got.sections[0].data == data,
        "the 1 MiB file doesn't read back whole"
    );
}

/// A tree on disk serializes as its files, and a symlink in it is refused.
/// Go: TestSerializeDirFS.
#[test]
fn test_serialize_dir_fs() {
    let t = Temps::default();
    let dir = t.dir();
    write_file(&format!("{dir}/A1"), b"=B1*2\n");
    write_file(&format!("{dir}/B1"), b"3\n");
    let disk = osfs::dir_fs(&dir);
    let ss = serialized(&[("sheet", &disk)]);
    let want = "-- in/sheet/A1 --\n=B1*2\n-- in/sheet/B1 --\n3\n";
    assert!(
        format(&ss) == want.as_bytes(),
        "the tree on disk serializes as:\n{}",
        String::from_utf8_lossy(&format(&ss))
    );
    osfs::symlink("A1", &format!("{dir}/C1")).unwrap_or_else(|err| panic!("{err}"));
    fails(
        serialize(&trees(&[("sheet", &disk)])),
        &["the tree sheet, at C1:", "a symlink"],
    );
}
