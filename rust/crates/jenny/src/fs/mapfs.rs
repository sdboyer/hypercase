// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use super::fsys::{DirEntry, FileInfo, FileMode, Fs, Invalid, NotExist, PathError, valid_path};
use super::path::base;
use crate::Error;

/// An in-memory file system: a map from paths to the contents of the files
/// they name. Go: `testing/fstest.MapFS`, of which every file has only its
/// data, and so is a regular file of mode 0.
///
/// The map need not hold the directories its files are in: a path that
/// has files beneath it is a directory, of mode `FileMode::DIR | 0o555`,
/// unless it is a file itself. A path that is neither does not exist.
/// Reading a directory goes through the whole map, so a MapFs should
/// typically hold no more than a few hundred files.
#[derive(Clone, Debug, Default)]
pub struct MapFs {
    files: BTreeMap<String, Vec<u8>>,
}

impl FromIterator<(String, Vec<u8>)> for MapFs {
    fn from_iter<I: IntoIterator<Item = (String, Vec<u8>)>>(files: I) -> MapFs {
        MapFs {
            files: files.into_iter().collect(),
        }
    }
}

impl From<&'static [(&'static str, &'static [u8])]> for MapFs {
    fn from(files: &'static [(&'static str, &'static [u8])]) -> MapFs {
        files
            .iter()
            .map(|&(name, data)| (name.to_owned(), data.to_vec()))
            .collect()
    }
}

/// What a name in a [`MapFs`] is.
enum Node<'a> {
    /// A file, with its data.
    File(FileInfo, &'a [u8]),
    /// A directory, with its entries sorted by name.
    Dir(FileInfo, Vec<FileInfo>),
}

/// The mode of a directory that holds files of a [`MapFs`].
const DIR_MODE: FileMode = FileMode(FileMode::DIR.0 | 0o555);

impl MapFs {
    /// What name is: a file of the map, or a directory of files beneath it.
    /// Go: MapFS.Open.
    fn node(&self, name: &str) -> Result<Node<'_>, Error> {
        let not_exist = || PathError::new("open", name, NotExist).into();
        if !valid_path(name) {
            return Err(not_exist());
        }
        if let Some(data) = self.files.get(name) {
            return Ok(Node::File(file_info(name, data), data));
        }

        // The files directly in the directory, and the directories that
        // hold the files deeper down.
        let prefix = if name == "." {
            String::new()
        } else {
            format!("{name}/")
        };
        let mut files: BTreeMap<&str, FileInfo> = BTreeMap::new();
        let mut dirs: BTreeSet<&str> = BTreeSet::new();
        let from = (Bound::Included(prefix.as_str()), Bound::Unbounded);
        for (path, data) in self.files.range::<str, _>(from) {
            let Some(rest) = path.strip_prefix(prefix.as_str()) else {
                break;
            };
            match rest.split_once('/') {
                Some((dir, _)) => {
                    dirs.insert(dir);
                }
                // Go's MapFS lists no file named "." in its root.
                None if rest == "." && name == "." => {}
                None => {
                    files.insert(rest, file_info(rest, data));
                }
            }
        }
        if name != "." && files.is_empty() && dirs.is_empty() {
            return Err(not_exist());
        }
        // A name that is a file is listed as one, though files are beneath
        // it too.
        for dir in dirs {
            files
                .entry(dir)
                .or_insert_with(|| FileInfo::new(base(dir), 0, DIR_MODE));
        }
        Ok(Node::Dir(
            FileInfo::new(base(name), 0, DIR_MODE),
            files.into_values().collect(),
        ))
    }
}

/// The description of the regular file name of a MapFs, which holds data.
fn file_info(name: &str, data: &[u8]) -> FileInfo {
    FileInfo::new(base(name), data.len() as i64, FileMode(0))
}

impl Fs for MapFs {
    /// Go: `fs.ReadFile` of a MapFS, which opens the file and reads it. A
    /// directory can't be read.
    fn read_file(&self, name: &str) -> Result<Vec<u8>, Error> {
        match self.node(name)? {
            Node::File(_, data) => Ok(data.to_vec()),
            Node::Dir(..) => Err(PathError::new("read", name, Invalid).into()),
        }
    }

    /// Go: `fs.ReadDir` of a MapFS, which opens the directory, reads its
    /// entries, and sorts them by name. A file has none to read.
    fn read_dir(&self, name: &str) -> Result<Vec<DirEntry>, Error> {
        match self.node(name)? {
            Node::File(..) => {
                Err(PathError::new("readdir", name, Error::new("not implemented")).into())
            }
            Node::Dir(_, entries) => {
                let mut entries: Vec<DirEntry> = entries.into_iter().map(DirEntry::from).collect();
                entries.sort_by(|a, b| a.name().cmp(b.name()));
                Ok(entries)
            }
        }
    }

    /// Go: `fs.Stat` of a MapFS, which opens the file and stats it.
    fn stat(&self, name: &str) -> Result<FileInfo, Error> {
        match self.node(name)? {
            Node::File(info, _) | Node::Dir(info, _) => Ok(info),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(entries: &[DirEntry]) -> Vec<(&str, bool)> {
        entries.iter().map(|e| (e.name(), e.is_dir())).collect()
    }

    #[test]
    fn map_fs() {
        const FILES: &[(&str, &[u8])] = &[
            ("a.txt", b"a"),
            ("d/b.txt", b"bb"),
            ("d/e/c.txt", b"ccc"),
            ("d-x", b""),
            ("f", b"f"),
            ("f/g", b"g"),
        ];
        let fsys = MapFs::from(FILES);
        assert_eq!(
            names(&fsys.read_dir(".").unwrap()),
            [("a.txt", false), ("d", true), ("d-x", false), ("f", false)]
        );
        assert_eq!(
            names(&fsys.read_dir("d").unwrap()),
            [("b.txt", false), ("e", true)]
        );
        assert_eq!(fsys.read_file("d/e/c.txt").unwrap(), b"ccc");
        assert_eq!(fsys.read_file("f/g").unwrap(), b"g");

        let info = fsys.stat("d/b.txt").unwrap();
        assert_eq!(info, FileInfo::new("b.txt", 2, FileMode(0)));
        assert_eq!(fsys.stat("d/e").unwrap(), FileInfo::new("e", 0, DIR_MODE));
        assert_eq!(fsys.stat(".").unwrap(), FileInfo::new(".", 0, DIR_MODE));
        assert!(fsys.read_dir("d").unwrap()[1].is_dir());

        for (err, want) in [
            (fsys.read_file("x/y"), "open x/y: file does not exist"),
            (fsys.read_file("/a.txt"), "open /a.txt: file does not exist"),
            (fsys.read_file("d"), "read d: invalid argument"),
            (fsys.read_file("d/"), "open d/: file does not exist"),
        ] {
            let err = err.unwrap_err();
            assert_eq!(err.to_string(), want);
            assert_eq!(err.is_not_exist(), want.ends_with("does not exist"));
        }
        assert_eq!(
            fsys.read_dir("a.txt").unwrap_err().to_string(),
            "readdir a.txt: not implemented"
        );
        assert_eq!(
            fsys.stat("e").unwrap_err().to_string(),
            "open e: file does not exist"
        );
        assert!(MapFs::default().read_dir(".").unwrap().is_empty());
    }

    /// A MapFs has no symbolic links: read_link refuses every name, as Go's
    /// MapFS refuses what is no link, and lstat is stat.
    #[test]
    fn map_fs_no_links() {
        const FILES: &[(&str, &[u8])] = &[("d/b.txt", b"bb")];
        let fsys = MapFs::from(FILES);
        assert_eq!(
            fsys.read_link("d/b.txt").unwrap_err().to_string(),
            "readlink d/b.txt: invalid argument"
        );
        assert_eq!(
            fsys.lstat("d/b.txt").unwrap(),
            fsys.stat("d/b.txt").unwrap()
        );
        assert_eq!(fsys.lstat("d").unwrap(), fsys.stat("d").unwrap());
    }
}
