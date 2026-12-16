// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus/types_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/tests/types_test.rs

use std::io;

use jenny::fs::{DirEntry, FileInfo, Fs, MapFs, PathError};
use jenny::quote::quote;

/// The ranges of Unicode's White_Space, first and last, in order: those of
/// Unicode 17.0.0, as Go 1.27.3's unicode.White_Space lists them.
const WHITE_SPACE: &[(char, char)] = &[
    ('\u{9}', '\u{d}'),
    ('\u{20}', '\u{20}'),
    ('\u{85}', '\u{85}'),
    ('\u{a0}', '\u{a0}'),
    ('\u{1680}', '\u{1680}'),
    ('\u{2000}', '\u{200a}'),
    ('\u{2028}', '\u{2029}'),
    ('\u{202f}', '\u{202f}'),
    ('\u{205f}', '\u{205f}'),
    ('\u{3000}', '\u{3000}'),
];

/// A view of each of the files, by slash path, with its data. Go:
/// fstest.MapFS.
fn map(files: &[(&str, &str)]) -> MapFs {
    files
        .iter()
        .map(|&(p, data)| (p.to_owned(), data.as_bytes().to_vec()))
        .collect()
}

/// A CSV export's data.
const CSV: &str = "4,6\n";

/// The refusals of test_import_input that are not of a name of one
/// character, each by its name, the files of its input, and the files the
/// error names.
#[rustfmt::skip]
const REFUSALS: &[(&str, &[(&str, &str)], &str)] = &[
    ("empty", &[], r#"[]"#),
    ("none", &[("notes/about", "no CSV\n")], r#"["notes/about"]"#),
    ("two", &[("csv/a.csv", CSV), ("csv/b.csv", CSV)], r#"["csv/a.csv" "csv/b.csv"]"#),
    ("upper", &[("csv/prices.CSV", CSV)], r#"["csv/prices.CSV"]"#),
    ("txt", &[("csv/prices.txt", CSV)], r#"["csv/prices.txt"]"#),
    ("nested", &[("csv/sub/a.csv", CSV)], r#"["csv/sub/a.csv"]"#),
    ("readme", &[("csv/a.csv", CSV), ("csv/README", CSV)], r#"["csv/README" "csv/a.csv"]"#),
    ("outside", &[("csv/a.csv", CSV), ("notes/about", CSV)], r#"["csv/a.csv" "notes/about"]"#),
    ("directory", &[("csv/x.csv/y", CSV)], r#"["csv/x.csv/y"]"#),
    ("unnamed", &[("csv/.csv", CSV)], r#"["csv/.csv"]"#),
    ("spaces", &[("csv/   .csv", CSV)], r#"["csv/   .csv"]"#),
    ("mixed", &[("csv/ \u{200b}\t.csv", CSV)], r#"["csv/ \u200b\t.csv"]"#),
];

/// Go: TestImportInput. import finds its CSV by its tree, and errs on an
/// input that breaks the corpus type's rule (one file, in/csv/<name>.csv,
/// whose name has a character that is neither white space nor a format
/// character). White space is Unicode's White_Space, and a format
/// character is one of its category Cf, such as a zero-width space. The
/// error is its own, not the importer's, so it carries no code. It gives
/// the path in the jenny's view, csv/<name>.csv, as it gives the files of
/// the input.
#[test]
fn test_import_input() {
    // The refusals, each by its name, the files of its input, and the files
    // the error names.
    let mut refusals: Vec<(String, MapFs, String)> = REFUSALS
        .iter()
        .map(|&(name, files, want)| (name.to_owned(), map(files), want.to_owned()))
        .collect();
    // A name of one character is refused for each character of White_Space
    // and of Cf, every one taken from the tables, so none is left out.
    for &(lo, hi) in WHITE_SPACE.iter().chain(step12::FORMAT_CHARACTERS) {
        for c in lo..=hi {
            let p = format!("csv/{c}.csv");
            refusals.push((
                format!("U+{:04X}", c as u32),
                map(&[(&p, CSV)]),
                format!("[{}]", quote(&p)),
            ));
        }
    }
    let importer = step12::importer::<MapFs>();
    let mut errs = Vec::new();
    for (name, input, files) in &refusals {
        let want = format!(
            "import: the input holds {files}, and a CSV export is one file, csv/<name>.csv, with a name holding a character that is neither white space nor a format character"
        );
        match importer.generate(std::slice::from_ref(input)) {
            Err(err) if err.to_string() == want => {
                if let Some(e) = err.find::<sheet::Error>() {
                    errs.push(format!(
                        "{name}: the error carries the importer's code {}",
                        e.code
                    ));
                }
            }
            Err(err) => errs.push(format!("{name}: got {err}, want {want}")),
            Ok(_) => errs.push(format!("{name}: got no error, want {want}")),
        }
    }
    // A name with a character that is neither white space nor a format
    // character imports, whatever else it has: one dot does, and so do a
    // letter between spaces and a letter after a zero-width space.
    for (name, path) in [
        ("word", "csv/one.csv"),
        ("dot", "csv/..csv"),
        ("letter", "csv/ a .csv"),
        ("zwsp-letter", "csv/\u{200b}a.csv"),
    ] {
        let files = match importer.generate(&[map(&[(path, CSV)])]) {
            Ok(files) => files,
            Err(err) => {
                errs.push(format!("{name}: {err}"));
                continue;
            }
        };
        let mut got = Vec::new();
        for f in files.iter() {
            match f.render() {
                Ok(data) => got.push(format!("{}={}", f.path(), String::from_utf8_lossy(&data))),
                Err(err) => errs.push(format!("{name}: rendering {}: {err}", f.path())),
            }
        }
        let want = ["sheet/A1=4\n", "sheet/B1=6\n"];
        if got != want {
            errs.push(format!("{name}: got {got:?}, want {want:?}"));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

/// The tables the refusals above take White_Space from are Rust's, which
/// the importer asks through char::is_whitespace: every character it says
/// is white space is one of Go's, and every one of Go's is white space.
#[test]
fn test_white_space_is_gos() {
    let rust: Vec<char> = (0..=char::MAX as u32)
        .filter_map(char::from_u32)
        .filter(|c| c.is_whitespace())
        .collect();
    let go: Vec<char> = WHITE_SPACE.iter().flat_map(|&(lo, hi)| lo..=hi).collect();
    assert_eq!(rust, go);
}

/// Go: TestImportReadFault. A CSV the importer can't read, or an input it
/// can't walk, gives the read's error, with no code: not the importer's own
/// error, so import's test takes it for a fault.
#[test]
fn test_import_read_fault() {
    let importer = step12::importer::<Unopenable>();
    for name in ["csv/a.csv", "csv"] {
        let input = Unopenable {
            files: map(&[("csv/a.csv", "4,6\n")]),
            name,
        };
        let err = match importer.generate(&[input]) {
            Ok(_) => panic!("{name}: got no error, want the open's error"),
            Err(err) => err,
        };
        assert!(
            err.any(|e: &io::Error| e.kind() == io::ErrorKind::PermissionDenied),
            "{name}: got {err}, want the open's error"
        );
        if let Some(e) = err.find::<sheet::Error>() {
            panic!(
                "{name}: the read's error carries the importer's code {}",
                e.code
            );
        }
    }
}

/// A view of csv/a.csv, in which one name, a file's or a directory's,
/// can't be opened: each operation on it fails with a permission error.
struct Unopenable {
    files: MapFs,
    name: &'static str,
}

impl Unopenable {
    fn open(&self, op: &str, name: &str) -> Result<(), jenny::Error> {
        if name == self.name {
            return Err(
                PathError::new(op, name, io::Error::from(io::ErrorKind::PermissionDenied)).into(),
            );
        }
        Ok(())
    }
}

impl Fs for Unopenable {
    fn read_file(&self, path: &str) -> Result<Vec<u8>, jenny::Error> {
        self.open("open", path)?;
        self.files.read_file(path)
    }

    fn read_dir(&self, path: &str) -> Result<Vec<DirEntry>, jenny::Error> {
        self.open("open", path)?;
        self.files.read_dir(path)
    }

    fn stat(&self, path: &str) -> Result<FileInfo, jenny::Error> {
        self.open("stat", path)?;
        self.files.stat(path)
    }
}
