// Ported from github.com/sdboyer/hypercase/typecheck_test.go (368a072):
// TestTypeCheckIgnored, whose loader is in source/.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The source checks read every file the crate compiles.
//!
//! Go's TestTypeCheckIgnored checks that its loader refuses a non-test
//! file that build constraints exclude, which the type checker can't read,
//! and reads a package whose only excluded files are tests. Rust has no
//! build constraints on files: a file is compiled only when a `mod` item
//! reaches it, so the loader refuses a `.rs` file under src/ that none
//! reaches, which nothing compiles and no check would read, and reads one
//! that only a `#[cfg(test)]` module item reaches, as test code.

mod source;

use source::{TempCrate, load_source, type_check};

/// Every `.rs` file under hypercase's src/ is reached by a `mod` item from
/// src/lib.rs.
#[test]
fn every_file_is_reached() {
    let s = load_source();
    assert!(
        s.files.iter().any(|f| f.rel == "src/closing.rs" && !f.test),
        "the source holds no src/closing.rs"
    );
    assert!(
        s.files
            .iter()
            .any(|f| f.rel == "src/closing/closing_text_test.rs" && f.test),
        "the source holds no test file src/closing/closing_text_test.rs"
    );
}

/// The loader reads a crate whose files a `mod` item each reaches, test
/// files among them, in either layout and through `#[path]`, and refuses
/// one with a file no `mod` item reaches, a test's or not.
#[test]
fn test_type_check_ignored() {
    let dir = TempCrate::new(&[
        (
            "src/lib.rs",
            "mod p;\nmod q;\n#[path = \"elsewhere/r.rs\"]\nmod r;\n#[cfg(test)]\nmod lib_test;\n",
        ),
        ("src/p.rs", "#[cfg(test)]\nmod p_test;\n"),
        ("src/p/p_test.rs", ""),
        ("src/q/mod.rs", "mod inner;\n"),
        ("src/q/inner.rs", ""),
        ("src/elsewhere/r.rs", ""),
        ("src/lib_test.rs", ""),
    ]);
    match type_check(&dir.0) {
        Ok(s) => {
            let got: Vec<(&str, bool)> = s.files.iter().map(|f| (f.rel.as_str(), f.test)).collect();
            assert_eq!(
                got,
                [
                    ("src/lib.rs", false),
                    ("src/p.rs", false),
                    ("src/p/p_test.rs", true),
                    ("src/q/mod.rs", false),
                    ("src/q/inner.rs", false),
                    ("src/elsewhere/r.rs", false),
                    ("src/lib_test.rs", true),
                ]
            );
        }
        Err(err) => panic!("parsing a crate whose every file a mod item reaches: {err}"),
    }
    let dir = TempCrate::new(&[
        ("src/lib.rs", "mod p;\n"),
        ("src/p.rs", ""),
        ("src/q.rs", ""),
        ("src/p/r_test.rs", ""),
    ]);
    match type_check(&dir.0) {
        Err(err)
            if err.contains("no mod item reaches src/p/r_test.rs, src/q.rs from src/lib.rs") => {}
        got => panic!(
            "parsing a crate with src/q.rs and src/p/r_test.rs, which no mod item reaches, gives {:?}",
            got.map(|_| ())
        ),
    }
}
