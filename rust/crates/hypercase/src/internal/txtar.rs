// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The txtar archive format, which hypercase's archives are written in, as
//! the Go implementation reads and writes it with
//! `golang.org/x/tools/txtar`: so that an archive the Rust implementation
//! writes is the same, byte for byte, as Go's.
//!
//! An archive is a comment, then a sequence of files. Each file starts with
//! a marker line, `-- NAME --`, and its data is the lines after it, up to
//! the next marker line or the end. A marker line starts with `-- ` and
//! ends with ` --`, and the name between them is trimmed of white space; a
//! line that ends with `\r\n` is a marker line where the line without the
//! `\r` is one. A marker line with an empty name is no marker, and is part
//! of the data. An archive whose last line has no newline reads as if it
//! had one, and the comment and each file's data are written with a final
//! newline when they have none. There are no syntax errors.
//!
//! [`fs`] is the archive as an [`Fs`], whose files are the archive's.

use std::collections::BTreeMap;

use jenny::Error;
use jenny::fs::{
    DirEntry, FileInfo, FileMode, Fs, Invalid, NotExist, PathError, base, dir, valid_path,
};
use jenny::quote::quote;

/// A collection of files, after a comment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Archive {
    pub comment: Vec<u8>,
    pub files: Vec<File>,
}

/// One file of an archive.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct File {
    /// The file's name, such as `in/a/sheet.txt`. A name that is not UTF-8
    /// is read with U+FFFD in place of its invalid bytes.
    pub name: String,
    pub data: Vec<u8>,
}

/// The start of a marker line.
const MARKER: &[u8] = b"-- ";
/// The end of a marker line.
const MARKER_END: &[u8] = b" --";

/// The archive's bytes: the comment, then each file's marker line and data,
/// each with a final newline where it has none. It assumes the archive can
/// be written: no line of the comment or a file's data is a marker line,
/// and no name is empty or holds a newline.
pub fn format(a: &Archive) -> Vec<u8> {
    let mut out = Vec::new();
    push_lines(&mut out, &a.comment);
    for f in &a.files {
        out.extend_from_slice(MARKER);
        out.extend_from_slice(f.name.as_bytes());
        out.extend_from_slice(MARKER_END);
        out.push(b'\n');
        push_lines(&mut out, &f.data);
    }
    out
}

/// Appends data to out, with a final newline where data is not empty and
/// has none.
fn push_lines(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(data);
    if data.last().is_some_and(|&c| c != b'\n') {
        out.push(b'\n');
    }
}

/// Parses an archive's bytes.
pub fn parse(data: &[u8]) -> Archive {
    let (comment, mut next) = until_marker(data);
    let mut a = Archive {
        comment,
        files: Vec::new(),
    };
    while let Some((name, rest)) = next {
        let (data, after) = until_marker(rest);
        a.files.push(File { name, data });
        next = after;
    }
    a
}

/// The bytes of data before its first marker line, with a final newline
/// where they run to the end of data and have none, and the name of the
/// marker line and the bytes after it, if there is one.
#[allow(clippy::type_complexity)]
fn until_marker(data: &[u8]) -> (Vec<u8>, Option<(String, &[u8])>) {
    let mut at = 0;
    loop {
        if let Some((name, after)) = marker(&data[at..]) {
            return (data[..at].to_vec(), Some((name, after)));
        }
        // The next line that may be a marker line.
        match find(&data[at..], b"\n-- ") {
            Some(i) => at += i + 1,
            None => {
                let mut before = Vec::with_capacity(data.len() + 1);
                push_lines(&mut before, data);
                return (before, None);
            }
        }
    }
}

/// The index of the first needle in hay.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// The name of the marker line that data starts with, and the bytes after
/// the line, if data starts with one.
fn marker(data: &[u8]) -> Option<(String, &[u8])> {
    if !data.starts_with(MARKER) {
        return None;
    }
    let (line, after) = match data.iter().position(|&c| c == b'\n') {
        Some(i) => {
            let line = &data[..i];
            (line.strip_suffix(b"\r").unwrap_or(line), &data[i + 1..])
        }
        None => (data, &data[data.len()..]),
    };
    if line.len() < MARKER.len() + MARKER_END.len() || !line.ends_with(MARKER_END) {
        return None;
    }
    let name = &line[MARKER.len()..line.len() - MARKER_END.len()];
    let name = String::from_utf8_lossy(name);
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    Some((name.to_owned(), after))
}

/// The mode of a file of a [`TxtarFs`].
const READ_ONLY: FileMode = FileMode(0o444);
/// The mode of a directory of a [`TxtarFs`].
const READ_ONLY_DIR: FileMode = FileMode(FileMode::DIR.0 | 0o444);

/// The archive a as a file system, whose files are a's, read-only, and
/// whose directories are those that hold them. A file's name that is not a
/// valid path, or that names a file twice or a file that is also a
/// directory, is an error. Go: `txtar.FS`.
pub fn fs(a: &Archive) -> Result<TxtarFs, Error> {
    let mut nodes = BTreeMap::from([(".".to_owned(), Node::Dir(Vec::new()))]);
    for (i, f) in a.files.iter().enumerate() {
        if !valid_path(&f.name) {
            return Err(cannot(format!(
                "file {} is an invalid path",
                quote(&f.name)
            )));
        }
        insert(&mut nodes, f.name.clone(), Node::File(i)).map_err(cannot)?;
    }
    Ok(TxtarFs {
        files: a.files.clone(),
        nodes,
    })
}

/// The error of [`fs`], for the reason msg.
fn cannot(msg: String) -> Error {
    Error::new(format!("cannot create fs.FS from txtar.Archive: {msg}"))
}

/// Adds the node n at path p, and the directories above it that are not
/// there yet, or the reason it can't.
fn insert(nodes: &mut BTreeMap<String, Node>, p: String, n: Node) -> Result<(), String> {
    if nodes.contains_key(&p) {
        return Err(format!("duplicate path {}", quote(&p)));
    }
    nodes.insert(p.clone(), n);
    let parent = dir(&p);
    if !matches!(nodes.get(&parent), Some(Node::Dir(_))) {
        insert(nodes, parent.clone(), Node::Dir(Vec::new()))?;
    }
    if let Some(Node::Dir(entries)) = nodes.get_mut(&parent) {
        entries.push(p);
    }
    Ok(())
}

/// The file system of an archive, as [`fs`] makes it. Go: the `fs.FS` of
/// `txtar.FS`.
#[derive(Clone, Debug)]
pub struct TxtarFs {
    files: Vec<File>,
    nodes: BTreeMap<String, Node>,
}

/// A file or a directory of a [`TxtarFs`], by its path.
#[derive(Clone, Debug)]
enum Node {
    /// A file, by its index in the archive's files.
    File(usize),
    /// A directory, with the paths of its entries.
    Dir(Vec<String>),
}

impl TxtarFs {
    /// The node of name, as Go's Open finds it.
    fn open(&self, name: &str) -> Result<&Node, Error> {
        if !valid_path(name) {
            return Err(PathError::new("open", name, Invalid).into());
        }
        self.nodes
            .get(name)
            .ok_or_else(|| PathError::new("open", name, NotExist).into())
    }

    /// The description of the node n at the path p.
    fn info(&self, p: &str, n: &Node) -> FileInfo {
        match n {
            Node::File(i) => FileInfo::new(base(p), self.files[*i].data.len() as i64, READ_ONLY),
            Node::Dir(_) => FileInfo::new(base(p), 0, READ_ONLY_DIR),
        }
    }
}

impl Fs for TxtarFs {
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        match self.open(name)? {
            Node::File(i) => Ok(self.files[*i].data.clone()),
            Node::Dir(_) => Err(PathError::new("read", name, Invalid).into()),
        }
    }

    /// Go: `fs.ReadDir`, which reads the open directory's entries and sorts
    /// them by name. An open file has no entries to read.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        match self.open(name)? {
            Node::File(_) => {
                Err(PathError::new("readdir", name, Error::new("not implemented")).into())
            }
            Node::Dir(entries) => {
                let mut list: Vec<DirEntry> = entries
                    .iter()
                    .map(|p| DirEntry::from(self.info(p, &self.nodes[p])))
                    .collect();
                list.sort_by(|a, b| a.name().cmp(b.name()));
                Ok(list)
            }
        }
    }

    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        let n = self.open(name)?;
        Ok(self.info(name, n))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, data: &str) -> File {
        File {
            name: name.to_owned(),
            data: data.as_bytes().to_vec(),
        }
    }

    /// Each want is what Go's txtar.Parse gives.
    #[test]
    fn parse_cases() {
        for (data, comment, files) in [
            ("", "", vec![]),
            ("comment", "comment\n", vec![]),
            (
                "comment1\ncomment2\n-- file1 --\nFile 1 text.\n-- foo ---\nMore file 1 text.\n-- file 2 --\nFile 2 text.\n-- empty --\n-- noNL --\nhello world\n-- empty filename line --\nsome content\n-- --\n",
                "comment1\ncomment2\n",
                vec![
                    file("file1", "File 1 text.\n-- foo ---\nMore file 1 text.\n"),
                    file("file 2", "File 2 text.\n"),
                    file("empty", ""),
                    file("noNL", "hello world\n"),
                    file("empty filename line", "some content\n-- --\n"),
                ],
            ),
            (
                "-- a --\r\nA\r\n--  b \t --\r\nB",
                "",
                vec![file("a", "A\r\n"), file("b", "B\n")],
            ),
            ("-- a --", "", vec![file("a", "")]),
            (
                "x\n-- a --\n-- a --\n",
                "x\n",
                vec![file("a", ""), file("a", "")],
            ),
            ("--  --\n-- a --x\n", "--  --\n-- a --x\n", vec![]),
            ("-- \u{a0}a\u{2003} --\n", "", vec![file("a", "")]),
        ] {
            let got = parse(data.as_bytes());
            let want = Archive {
                comment: comment.as_bytes().to_vec(),
                files,
            };
            assert_eq!(got, want, "parse({data:?})");
        }
        // Go's name keeps a byte that isn't UTF-8; a name here is a String,
        // in which it reads as U+FFFD.
        let got = parse(b"-- a\xff --\n");
        assert_eq!(got.files, [file("a\u{fffd}", "")]);
    }

    /// Each want is what Go's txtar.Format gives.
    #[test]
    fn format_cases() {
        let a = Archive {
            comment: b"comment1\ncomment2".to_vec(),
            files: vec![
                file("file1", "File 1 text.\n-- foo ---\nMore file 1 text.\n"),
                file("file 2", "File 2 text."),
                file("empty", ""),
                file("noNL", "hello world"),
            ],
        };
        let want = "comment1\ncomment2\n-- file1 --\nFile 1 text.\n-- foo ---\nMore file 1 text.\n-- file 2 --\nFile 2 text.\n-- empty --\n-- noNL --\nhello world\n";
        assert_eq!(String::from_utf8(format(&a)).unwrap(), want);
        assert_eq!(format(&Archive::default()), b"");
    }

    #[test]
    fn file_system() {
        let a = parse(b"-- a/b.txt --\nb\n-- a/c/d.txt --\ndd\n-- e --\n");
        let fsys = fs(&a).unwrap();
        let names = |name: &str| -> Vec<(String, bool)> {
            fsys.read_dir(name)
                .unwrap()
                .iter()
                .map(|e| (e.name().to_owned(), e.is_dir()))
                .collect()
        };
        assert_eq!(
            names("."),
            [("a".to_owned(), true), ("e".to_owned(), false)]
        );
        assert_eq!(
            names("a"),
            [("b.txt".to_owned(), false), ("c".to_owned(), true)]
        );
        assert_eq!(fsys.read_file("a/c/d.txt").unwrap(), b"dd\n");
        assert_eq!(
            fsys.stat("a/c/d.txt").unwrap(),
            FileInfo::new("d.txt", 3, READ_ONLY)
        );
        assert_eq!(
            fsys.stat("a/c").unwrap(),
            FileInfo::new("c", 0, READ_ONLY_DIR)
        );
        assert_eq!(
            fsys.stat(".").unwrap(),
            FileInfo::new(".", 0, READ_ONLY_DIR)
        );
        for (err, want) in [
            (fsys.read_file("x").err(), "open x: file does not exist"),
            (fsys.read_file("/a").err(), "open /a: invalid argument"),
            (fsys.read_file("a").err(), "read a: invalid argument"),
            (fsys.read_dir("e").err(), "readdir e: not implemented"),
            (fsys.stat("a/x").err(), "open a/x: file does not exist"),
        ] {
            assert_eq!(err.map(|e| e.to_string()).as_deref(), Some(want));
        }
        assert!(fsys.read_file("x").unwrap_err().is_not_exist());

        // Each want is what Go's txtar.FS gives.
        for (data, want) in [
            (
                &b"-- a/../b --\n"[..],
                "cannot create fs.FS from txtar.Archive: file \"a/../b\" is an invalid path",
            ),
            (
                b"-- a --\n-- a --\n",
                "cannot create fs.FS from txtar.Archive: duplicate path \"a\"",
            ),
            (
                b"-- a --\n-- a/b --\n",
                "cannot create fs.FS from txtar.Archive: duplicate path \"a\"",
            ),
            (
                b"-- a/b --\n-- a --\n",
                "cannot create fs.FS from txtar.Archive: duplicate path \"a\"",
            ),
        ] {
            let err = fs(&parse(data)).unwrap_err();
            assert_eq!(err.to_string(), want);
        }
    }
}
