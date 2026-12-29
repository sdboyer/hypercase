// Ported from github.com/sdboyer/hypercase/archive/portable_test.go (76f55181).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use regex_syntax::hir::{ClassUnicode, ClassUnicodeRange};

use super::{unportable, LETTER, WINDOWS_NAMES};

/// Each rule of unportable refuses the names it names, and takes the names
/// beside them that every checkout keeps. Go: TestUnportable, whose row of
/// a name that isn't UTF-8 has no twin here, since a Rust string is always
/// UTF-8. The rows past Go's are of what this port does its own way:
/// quoting a character, lowering U+0130, and asking whether a character
/// beyond ASCII is a letter. Their messages are those Go's Unportable gives.
#[test]
fn test_unportable() {
    let table: &[(&[&str], &[&str])] = &[
        (
            &[
                "out/a/x.txt",
                "out/a/sub/Y.txt",
                "via/b/tree/résumé.txt",
                "out/a/.gitignore",
                "out/a/git~2",
                "out/a/con2",
                "out/a/com10",
            ],
            &[],
        ),
        (
            &["out/a/.git/x"],
            &[r#"out/a/.git/x: git commits no file whose path has an element named ".git""#],
        ),
        (
            &["out/a/.git"],
            &[r#"out/a/.git: git commits no file whose path has an element named ".git""#],
        ),
        (
            &["out/a/.GIT"],
            &[r#"out/a/.GIT: git commits no file whose path has an element named ".GIT""#],
        ),
        (
            &["out/a/GIT~1"],
            &[r#"out/a/GIT~1: git commits no file whose path has an element named "GIT~1""#],
        ),
        (
            &["out/a/.git /x"],
            &[r#"out/a/.git /x: git commits no file whose path has an element named ".git ""#],
        ),
        (
            &["out/a/git~1 "],
            &[r#"out/a/git~1 : git commits no file whose path has an element named "git~1 ""#],
        ),
        (
            &["out/a/x:y"],
            &["out/a/x:y: a Go module can't have a file of that name: it has the character ':'"],
        ),
        (
            &["out/a/x\ny"],
            &[
                r#""out/a/x\ny": a Go module can't have a file of that name: it has the character '\n'"#,
            ],
        ),
        (
            &["out/a/x."],
            &[
                r#"out/a/x.: a Go module can't have a file of that name: an element of its path, "x.", ends in a dot"#,
            ],
        ),
        (
            &["out/a/.../x"],
            &[
                r#"out/a/.../x: a Go module can't have a file of that name: an element of its path, "...", is only dots"#,
            ],
        ),
        (
            &["out/a//x"],
            &[
                "out/a//x: a Go module can't have a file of that name: an element of its path is empty",
            ],
        ),
        (
            &["out/a/Con.txt"],
            &[
                "out/a/Con.txt: a Go module can't have a file of that name: Windows reserves the name Con",
            ],
        ),
        (
            &["out/a/lpt9/x"],
            &[
                "out/a/lpt9/x: a Go module can't have a file of that name: Windows reserves the name lpt9",
            ],
        ),
        (
            &["out/a/.hypercase-tmp-x"],
            &[
                "out/a/.hypercase-tmp-x: its name starts with .hypercase-tmp-, a prefix hypercase reserves for the temp files of its writes",
            ],
        ),
        (
            &["perturbation/p/go/in/do/.hypercase-tmp-values.txt-123"],
            &[
                "perturbation/p/go/in/do/.hypercase-tmp-values.txt-123: its name starts with .hypercase-tmp-, a prefix hypercase reserves for the temp files of its writes",
            ],
        ),
        // A reader takes a file for a temp file by its name alone, so a
        // directory may have the prefix, and a name may have it later on.
        (&["out/a/.hypercase-tmp-x/y", "out/a/x.hypercase-tmp-"], &[]),
        (
            &["out/a/A1", "out/a/a1"],
            &[
                "out/a/a1: it differs from out/a/A1 only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (
            &["out/a/Sub/x", "out/a/sub/y"],
            &[
                "out/a/sub: it differs from out/a/Sub only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (
            &["out/a/sub", "out/a/SUB/y"],
            &[
                "out/a/SUB: it differs from out/a/sub only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (
            &["out/a/É", "out/a/é"],
            &[
                "out/a/é: it differs from out/a/É only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (&["out/a/x", "out/b/X"], &[]),
        // é composed and as e with a combining accent differ only in their
        // Unicode normal form, and a Go module refuses the accent, which is
        // no letter.
        (
            &["out/a/\u{e9}", "out/a/e\u{301}"],
            &["out/a/e\u{301}: a Go module can't have a file of that name: it has the character '\u{301}'"],
        ),
        // Names unportable passes, though a disk may not keep them as they
        // are: one that ends in a space, and two that differ only in their
        // Unicode normal form, the Hangul syllable 한 composed and as its
        // three letters. Whether it refuses them is open in hypercase#248.
        (&["out/a/x "], &[]),
        (&["out/a/\u{d55c}", "out/a/\u{1112}\u{1161}\u{11ab}"], &[]),
        // The rows past Go's.
        (
            &["out/a/x\"y"],
            &[r#"out/a/x"y: a Go module can't have a file of that name: it has the character '"'"#],
        ),
        (
            &["out/a/x'y"],
            &[r"out/a/x'y: a Go module can't have a file of that name: it has the character '\''"],
        ),
        (
            &["out/a/x\\y"],
            &[r"out/a/x\y: a Go module can't have a file of that name: it has the character '\\'"],
        ),
        (
            &["out/a/x\u{0}y"],
            &[
                r#""out/a/x\x00y": a Go module can't have a file of that name: it has the character '\x00'"#,
            ],
        ),
        (
            &["out/a/x\u{200b}y"],
            &[
                r#""out/a/x\u200by": a Go module can't have a file of that name: it has the character '\u200b'"#,
            ],
        ),
        (
            &["out/a/x\u{ad}y"],
            &[
                r#""out/a/x\u00ady": a Go module can't have a file of that name: it has the character '\u00ad'"#,
            ],
        ),
        (
            &["out/a/x?y"],
            &["out/a/x?y: a Go module can't have a file of that name: it has the character '?'"],
        ),
        (
            &["out/a/x\u{2160}y"],
            &[
                "out/a/x\u{2160}y: a Go module can't have a file of that name: it has the character '\u{2160}'",
            ],
        ),
        (&["out/a/\u{4e00}", "out/a/\u{10400}"], &[]),
        (
            &["out/a/\u{130}", "out/a/i"],
            &[
                "out/a/i: it differs from out/a/\u{130} only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (
            &["out/a/g\u{130}t~1"],
            &[
                "out/a/g\u{130}t~1: git commits no file whose path has an element named \"g\u{130}t~1\"",
            ],
        ),
        (
            &["out/a/ab\u{212a}", "out/a/abk"],
            &[
                "out/a/abk: it differs from out/a/ab\u{212a} only in case, and a disk that ignores case keeps the two as one",
            ],
        ),
        (&["out/a/\u{212a}on.txt"], &[]),
        (&["out/a/\u{17f}x"], &[]),
    ];
    for (names, want) in table {
        let names: Vec<String> = names.iter().map(|&n| n.to_owned()).collect();
        let got: Vec<String> = unportable(&names).iter().map(ToString::to_string).collect();
        assert_eq!(got.join("\n"), want.join("\n"), "unportable({names:?})");
    }
}

/// The characters up to U+04FF that golang.org/x/mod v0.42.0's
/// module.CheckFilePath takes inside a name, "a" before and "b" after, as
/// ranges, first and last: alone, and as the element after a directory, it
/// takes the same, less `.` and `/`.
#[rustfmt::skip]
const MODULE_OK: &[(u32, u32)] = &[
    (0x20, 0x21), (0x23, 0x26), (0x28, 0x29), (0x2b, 0x39), (0x3d, 0x3d), (0x40, 0x5b),
    (0x5d, 0x5f), (0x61, 0x7b), (0x7d, 0x7e), (0xaa, 0xaa), (0xb5, 0xb5), (0xba, 0xba),
    (0xc0, 0xd6), (0xd8, 0xf6), (0xf8, 0x2c1), (0x2c6, 0x2d1), (0x2e0, 0x2e4), (0x2ec, 0x2ec),
    (0x2ee, 0x2ee), (0x370, 0x374), (0x376, 0x377), (0x37a, 0x37d), (0x37f, 0x37f), (0x386, 0x386),
    (0x388, 0x38a), (0x38c, 0x38c), (0x38e, 0x3a1), (0x3a3, 0x3f5), (0x3f7, 0x481), (0x48a, 0x4ff),
];

/// The names past the characters up to U+04FF, and whether
/// golang.org/x/mod v0.42.0's module.CheckFilePath takes each: characters
/// beyond, alone, and names Windows reserves and others it judges by their
/// elements.
const MODULE_NAMES: &[(&str, bool)] = &[
    ("\u{2160}", false),
    ("\u{2070}", false),
    ("\u{4e00}", true),
    ("\u{10400}", true),
    ("\u{fffd}", false),
    ("\u{feff}", false),
    ("\u{200b}", false),
    ("\u{1f600}", false),
    ("con", false),
    ("CON.txt", false),
    ("con.tar.gz", false),
    ("aux", false),
    ("Nul", false),
    ("prn", false),
    ("COM1", false),
    ("com9.x", false),
    ("COM0", true),
    ("COM10", true),
    ("LPT1", false),
    ("lpt0", true),
    ("conx", true),
    ("x/aux/y", false),
    ("a.", false),
    ("..", false),
    ("...", false),
    ("a..b", true),
    (".a", true),
    ("", false),
    ("a//b", false),
    ("/a", false),
    ("a/", false),
    ("a b", true),
    (" a", true),
    ("a ", true),
    ("-a", true),
    ("~a~1", true),
];

/// The names unportable refuses for a Go module are those
/// golang.org/x/mod's module.CheckFilePath refuses, as [`MODULE_OK`] and
/// [`MODULE_NAMES`] give them, over each character up to U+04FF, alone,
/// inside a name and as the element after a directory, and over the names
/// past them. Go: TestUnportableGoModule, which asks module.CheckFilePath
/// itself, and whose characters beyond U+04FF are inside names and after a
/// directory too, where they are here alone.
#[test]
fn test_unportable_go_module() {
    let refused = |n: &str| {
        unportable(&[n.to_owned()])
            .iter()
            .any(|p| p.msg.contains("a Go module can't have"))
    };
    for u in 0..=0x4ffu32 {
        let c = char::from_u32(u).expect("no surrogate is below U+04FF");
        let inside = MODULE_OK.iter().any(|&(lo, hi)| lo <= u && u <= hi);
        let alone = inside && c != '.' && c != '/';
        for (n, ok) in [
            (c.to_string(), alone),
            (format!("a{c}b"), inside),
            (format!("x/{c}"), alone),
        ] {
            assert_eq!(refused(&n), !ok, "unportable refuses {n:?}");
        }
    }
    for &(n, ok) in MODULE_NAMES {
        assert_eq!(refused(n), !ok, "unportable refuses {n:?}");
    }
}

/// No character beyond ASCII folds to a letter of a name Windows reserves,
/// so that ASCII's case, which windows_reserved compares in, is Go's
/// strings.EqualFold for them: each letter's simple case folding is its
/// two ASCII cases alone.
#[test]
fn test_windows_names_fold_in_ascii() {
    for c in WINDOWS_NAMES.iter().flat_map(|n| n.chars()) {
        if !c.is_ascii_alphabetic() {
            continue;
        }
        let mut class = ClassUnicode::new([ClassUnicodeRange::new(c, c)]);
        class.case_fold_simple();
        let folds: Vec<char> = class
            .ranges()
            .iter()
            .flat_map(|r| r.start()..=r.end())
            .collect();
        let mut want = vec![c.to_ascii_uppercase(), c.to_ascii_lowercase()];
        want.sort_unstable();
        assert_eq!(folds, want, "the simple case folding of {c:?}");
    }
}

/// LETTER's ranges are in order, apart, and each first no later than its
/// last, as the binary search of is_letter needs them.
#[test]
fn test_letter_ranges_in_order() {
    for (i, &(lo, hi)) in LETTER.iter().enumerate() {
        assert!(lo <= hi, "range {i}, {lo:#x} to {hi:#x}");
        if i > 0 {
            assert!(
                LETTER[i - 1].1 + 1 < lo,
                "range {i}, {lo:#x}, after {:#x}",
                LETTER[i - 1].1
            );
        }
    }
}
