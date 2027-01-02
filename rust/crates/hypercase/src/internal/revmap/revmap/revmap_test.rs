// Ported from github.com/sdboyer/hypercase/internal/revmap/revmap_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::panic::{AssertUnwindSafe, catch_unwind};

use std::collections::BTreeMap;

use super::{File, Range, canonical, format, parse, plain, product, written};
use crate::archive::{DELETE, InputId, InputKind, Member, TestId, holds, holds_name};

fn file(path: &str) -> File {
    File {
        path: path.as_bytes().to_vec(),
        ..File::default()
    }
}

fn all(path: &str) -> File {
    File {
        all: true,
        ..file(path)
    }
}

fn ranges(path: &str, ranges: &[Range]) -> File {
    File {
        ranges: ranges.to_vec(),
        ..file(path)
    }
}

fn whole(section: &str) -> Range {
    Range {
        section: section.as_bytes().to_vec(),
        ..Range::default()
    }
}

fn lines(section: &str, start: usize, end: usize) -> Range {
    Range {
        section: section.as_bytes().to_vec(),
        start,
        end,
    }
}

/// One case per rule of the format. Files are in path order, bytewise, and
/// each file's ranges by section, then first line, then last. A repeated
/// range appears once, overlapping and adjacent line ranges of one section
/// merge, a whole section absorbs its line ranges, and a range of a
/// section's first lines stays one. A file with no ranges is its path line
/// alone, a hypercase with no files an empty file, and a file that depends on
/// all inputs reads "all inputs". A name that isn't plain is quoted. Go:
/// TestFormat.
#[test]
fn test_format() {
    let x = |s, e| lines("in/x", s, e);
    for (name, files, want) in [
        ("no files", vec![], ""),
        (
            "a file with no ranges",
            vec![file("error.txt")],
            "error.txt\n",
        ),
        (
            "files by path",
            vec![
                file("values.txt"),
                file("error.txt"),
                file("via/import/sheet/A1"),
            ],
            "error.txt\nvalues.txt\nvia/import/sheet/A1\n",
        ),
        (
            "bytewise",
            vec![file("b"), file("B"), file("a")],
            "B\na\nb\n",
        ),
        (
            "all inputs",
            vec![all("stdout.txt")],
            "stdout.txt\n  all inputs\n",
        ),
        (
            "all inputs absorbs ranges",
            vec![File {
                ranges: vec![whole("in/x")],
                ..all("stdout.txt")
            }],
            "stdout.txt\n  all inputs\n",
        ),
        (
            "ranges by section",
            vec![ranges("v", &[whole("in/sheet/B1"), whole("in/sheet/A1")])],
            "v\n  in/sheet/A1\n  in/sheet/B1\n",
        ),
        (
            "ranges by first line",
            vec![ranges("v", &[x(5, 5), x(2, 3)])],
            "v\n  in/x:2-3\n  in/x:5-5\n",
        ),
        (
            "a repeat appears once",
            vec![ranges("v", &[x(2, 3), x(2, 3)])],
            "v\n  in/x:2-3\n",
        ),
        (
            "a whole repeat appears once",
            vec![ranges("v", &[whole("in/x"), whole("in/x")])],
            "v\n  in/x\n",
        ),
        (
            "overlapping merge",
            vec![ranges("v", &[x(2, 4), x(3, 6)])],
            "v\n  in/x:2-6\n",
        ),
        (
            "contained merge",
            vec![ranges("v", &[x(2, 9), x(3, 4)])],
            "v\n  in/x:2-9\n",
        ),
        (
            "adjacent merge",
            vec![ranges("v", &[x(4, 5), x(2, 3)])],
            "v\n  in/x:2-5\n",
        ),
        (
            "a gap keeps two",
            vec![ranges("v", &[x(1, 2), x(4, 5)])],
            "v\n  in/x:1-2\n  in/x:4-5\n",
        ),
        (
            "other sections don't merge",
            vec![ranges("v", &[x(1, 2), lines("in/y", 3, 4)])],
            "v\n  in/x:1-2\n  in/y:3-4\n",
        ),
        (
            "a whole section absorbs its lines",
            vec![ranges("v", &[x(2, 3), whole("in/x"), lines("in/y", 1, 1)])],
            "v\n  in/x\n  in/y:1-1\n",
        ),
        (
            "a section's first lines stay lines",
            vec![ranges("v", &[x(1, 3)])],
            "v\n  in/x:1-3\n",
        ),
        (
            "a section that reads as a range is quoted",
            vec![ranges(
                "v",
                &[whole("in/sheet/A1:1-1"), lines("in/sheet/A1", 1, 1)],
            )],
            "v\n  in/sheet/A1:1-1\n  \"in/sheet/A1:1-1\"\n",
        ),
        (
            "a quoted section's lines",
            vec![ranges("v", &[lines("in/a b ", 1, 2)])],
            "v\n  \"in/a b \":1-2\n",
        ),
        (
            "a path that reads as a range is quoted",
            vec![file("  x")],
            "\"  x\"\n",
        ),
        (
            "a path shaped as a marker is quoted",
            vec![file("-- x --")],
            "\"-- x --\"\n",
        ),
        (
            "a path reading all inputs is quoted",
            vec![ranges("x", &[whole("all inputs")])],
            "x\n  \"all inputs\"\n",
        ),
        (
            "a name holding a quote is quoted",
            vec![file(r#"a"b"#)],
            "\"a\\\"b\"\n",
        ),
        ("non-ASCII is quoted", vec![file("café")], "\"café\"\n"),
        (
            "a space inside is plain",
            vec![file("a b.txt")],
            "a b.txt\n",
        ),
    ] {
        let got = format(&files);
        assert_eq!(
            String::from_utf8_lossy(&got),
            want,
            "{name}: format gives other bytes"
        );
        let back = parse(&got).unwrap_or_else(|err| panic!("{name}: parse({want:?}): {err}"));
        assert_eq!(back, canonical(&files), "{name}: parse(format)");
    }
}

/// canonical, and so format, refuses what the framework never gives it:
/// two maps of one file, an empty path or section, and a range that is
/// neither a whole section nor lines from 1, last at or after first. Go:
/// TestFormatPanics, whose range from -1 no `usize` holds.
#[test]
fn test_format_panics() {
    for files in [
        vec![file("a"), file("a")],
        vec![file("")],
        vec![ranges("a", &[whole("")])],
        vec![ranges("a", &[lines("in/x", 0, 1)])],
        vec![ranges("a", &[lines("in/x", 2, 1)])],
    ] {
        let r = catch_unwind(AssertUnwindSafe(|| format(&files)));
        assert!(r.is_err(), "format({files:?}) didn't panic");
    }
}

/// parse refuses every bytes format doesn't write. Go: TestParseRefuses.
#[test]
fn test_parse_refuses() {
    for data in [
        "v",                           // no final newline
        "  in/x\n",                    // a range before any path
        "v\n  in/x:\n",                // no lines after the colon
        "v\n  in/x:1\n",               // no last line
        "v\n  in/x:2-1\n",             // last before first
        "v\n  in/x:0-1\n",             // no line 0
        "v\n  in/x:01-1\n",            // a leading zero
        "v\n  in/x:+1-1\n",            // a sign
        "v\n  in/x:1-1x\n",            // trailing text
        "v\n  in/x\n  in/x\n",         // a repeat
        "v\n  in/x:1-2\n  in/x:3-4\n", // adjacent, unmerged
        "v\n  in/y\n  in/x\n",         // out of order
        "w\nv\n",                      // files out of order
        "v\nv\n",                      // one file twice
        "v\n  all inputs\n  in/x\n",   // all inputs, and a range
        "\"v\"\n",                     // a plain name quoted
        "\"v\n",                       // an unclosed quote
        "v w:x\n",                     // a colon in a plain path
        " v\n",                        // a leading space
        "v \n",                        // a trailing space
        "\n",                          // an empty path
        "\"\"\n",                      // an empty path, quoted
        "v\n  \"\"\n",                 // an empty section, quoted
        "v\n  \"\":1-1\n",             // an empty section's lines
        "v\n   in/x\n",                // three spaces
        "v\n  \"in/x\" \n",            // text after a quoted section
    ] {
        if let Ok(files) = parse(data.as_bytes()) {
            panic!("parse({data:?}) = {files:?}, and should refuse it");
        }
    }
}

/// A quoted name reads as its bytes, UTF-8 or not, and is written again
/// as it was read. Go has no case of it: its names are strings, which hold
/// any bytes.
#[test]
fn test_parse_quoted_bytes() {
    let data = b"\"\\xff\"\n  \"in/\\xfe\":1-2\n";
    let got = parse(data).unwrap_or_else(|err| panic!("parse({data:?}): {err}"));
    let want = vec![File {
        path: vec![0xff],
        ranges: vec![Range {
            section: b"in/\xfe".to_vec(),
            start: 1,
            end: 2,
        }],
        ..File::default()
    }];
    assert_eq!(got, want);
    assert_eq!(format(&got), data, "format(parse)");
}

/// The bytes don't depend on the order of the files or of their ranges:
/// every permutation of a set of ranges, and of a set of files, gives the
/// bytes of one. Go: TestPermutations.
#[test]
fn test_permutations() {
    let rs = [
        lines("in/x", 1, 2),
        lines("in/x", 3, 3),
        lines("in/x", 5, 7),
        whole("in/y"),
        lines("in/y", 2, 2),
        lines("via/l/go/y", 6, 9),
    ];
    let want = format(&[ranges("v", &rs)]);
    let mut n = 0;
    permute(rs.len(), &mut |order| {
        let ordered: Vec<Range> = order.iter().map(|&j| rs[j].clone()).collect();
        n += 1;
        let got = format(&[ranges("v", &ordered)]);
        assert!(
            got == want,
            "the ranges in the order {order:?} give\n{}\nwant\n{}",
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(&want)
        );
    });
    assert_eq!(n, 720, "permutations of {} ranges", rs.len());
    let files = [
        file("error.txt"),
        ranges("values.txt", &rs[..2]),
        all("stdout.txt"),
        file("via/l/go/a"),
    ];
    let want = format(&files);
    permute(files.len(), &mut |order| {
        let ordered: Vec<File> = order.iter().map(|&j| files[j].clone()).collect();
        let got = format(&ordered);
        assert!(
            got == want,
            "the files in the order {order:?} give\n{}\nwant\n{}",
            String::from_utf8_lossy(&got),
            String::from_utf8_lossy(&want)
        );
    });
}

/// Calls f with each permutation of 0 to n-1.
fn permute(n: usize, f: &mut dyn FnMut(&[usize])) {
    fn walk(i: usize, order: &mut [usize], used: &mut [bool], f: &mut dyn FnMut(&[usize])) {
        if i == order.len() {
            f(order);
            return;
        }
        for j in 0..order.len() {
            if !used[j] {
                used[j] = true;
                order[i] = j;
                walk(i + 1, order, used, f);
                used[j] = false;
            }
        }
    }
    walk(0, &mut vec![0; n], &mut vec![false; n], f);
}

/// What the generated names are made of: plain words and path separators,
/// and each kind of byte that makes a name not plain. Go: nameAtoms.
const NAME_ATOMS: &[&str] = &[
    "a",
    "in/sheet/A1",
    "/",
    " ",
    ":",
    "1-1",
    "\"",
    "\\",
    "-",
    "-- x --",
    "all inputs",
    "é",
    "\u{200b}",
    "\t",
    "\n",
];

/// Every name of one to three atoms, the empty one first.
fn names() -> Vec<String> {
    fn walk(prefix: &str, depth: usize, out: &mut Vec<String>) {
        if depth == 3 {
            return;
        }
        for a in NAME_ATOMS {
            let n = format!("{prefix}{a}");
            out.push(n.clone());
            walk(&n, depth + 1, out);
        }
    }
    let mut out = vec![String::new()];
    walk("", 0, &mut out);
    out
}

/// Over generated names holding colons, leading and trailing spaces,
/// quotes, a marker's shape, "all inputs" and bytes that aren't printable
/// ASCII, every name as a file's path and as a range's section reads back
/// from format's bytes as written, so no name reads as another, or as a
/// range. Every file format writes for names an archive holds is one an
/// archive holds, and the plain names are just those that need no quotes.
/// Go: TestRoundTrip.
#[test]
fn test_round_trip() {
    let ns = names();
    let mut held = 0;
    for (i, n) in ns.iter().enumerate() {
        if n.is_empty() {
            continue;
        }
        let mut other = ns[(i * 7 + 3) % ns.len()].as_str();
        if other.is_empty() || other == n {
            other = "in/x";
        }
        let files = [
            ranges(n, &[whole(n), lines(other, 1, 2)]),
            ranges(&format!("{n}/b"), &[lines(n, 2, 3)]),
            all(&format!("{n}/c")),
            file(&format!("{n}/d")),
        ];
        let data = format(&files);
        let back = parse(&data).unwrap_or_else(|err| {
            panic!("{n:?}: parse({:?}): {err}", String::from_utf8_lossy(&data))
        });
        assert_eq!(back, canonical(&files), "{n:?}: parse(format)");
        if holdable(n) && holdable(other) {
            held += 1;
            if let Err(err) = holds(&data) {
                panic!(
                    "{n:?}: an archive can't hold the inputs file\n{}\n{err}",
                    String::from_utf8_lossy(&data)
                );
            }
        }
        let got = !format(&[file(n)]).starts_with(b"\"");
        assert_eq!(
            got,
            plain(n.as_bytes()),
            "{n:?}: written unquoted, or plain"
        );
    }
    assert!(
        held >= 100,
        "only {held} of {} names are ones an archive holds",
        ns.len()
    );
}

/// Whether an archive holds a section of the name, as an output's or an
/// input's.
fn holdable(n: &str) -> bool {
    holds_name(&format!("out/c/{n}")).is_ok() && holds_name(n).is_ok()
}

/// The walkthrough's names, and the framework's sections, are written as
/// they are. Go: TestPlainNames.
#[test]
fn test_plain_names() {
    for n in [
        "values.txt",
        "error.txt",
        "stdout.txt",
        "in/sheet/A1",
        "variant/cycle/in/sheet/B1",
        "perturbation/looped/go/in/sheet/A1",
        "via/import/go/sheet/A1",
        "via/import/sheet/A1",
        "perturbation/looped/go/via/import/sheet/A1",
        "in/csv/prices.csv",
        "tables/a b.csv",
    ] {
        assert!(plain(n.as_bytes()), "{n:?} isn't plain");
    }
    for n in [
        &format!("{}:{}-{}", "in/x", 1, 1),
        " x",
        "x ",
        "-x",
        r#"a"b"#,
        r"a\b",
        "all inputs",
        "é",
        "",
    ] {
        assert!(!plain(n.as_bytes()), "{n:?} is plain");
    }
}

/// An inputs file names a file of a file morphism's product as
/// [`product`] writes it, without the language of the morphism's hypercase or
/// of a perturbation's variant, so a hypercase of every language writes the same
/// name, and [`File::resolve`] gives back, in the hypercase's language, the
/// section that commits the file: its path for a file of the hypercase's own
/// product, where the hypercase's test is a file morphism, and each range's
/// section for a file of any morphism's product, in any input. Generated
/// over the base, a hand-written variant and a perturbation's variant, made
/// by the hypercase's language, as every perturbation's variant a hypercase reads is,
/// two morphisms and the hypercase's test, nested paths and a path with a
/// space, in two languages, and checked against archive's names of the
/// sections. Go: TestProductResolve.
#[test]
fn test_product_resolve() {
    let mut n = 0;
    for lang in ["go", "rust"] {
        let test = TestId::new("parse", lang);
        for input in &[
            InputId::BASE,
            InputId::variant("cycle"),
            InputId::perturbation("looped", lang),
        ] {
            for morphism in ["parse", "import", "import-csv"] {
                for p in ["cells/A1", "sheet/sub/B1", "tables/a b.csv"] {
                    n += 1;
                    let name = product(input, morphism, p);
                    let pre = match input.kind() {
                        None => "",
                        Some(InputKind::Variant) => "variant/cycle/",
                        Some(InputKind::Perturbation) => "perturbation/looped/",
                    };
                    let want = format!("{pre}via/{morphism}/{p}");
                    assert_eq!(name, want, "product({input}, {morphism:?}, {p:?})");
                    assert!(
                        plain(name.as_bytes()),
                        "product({input}, {morphism:?}, {p:?}) = {name:?} isn't plain"
                    );
                    let section = input.via(&TestId::new(morphism, lang), p).to_string();
                    let f = ranges("parsed.txt", &[lines(&name, 1, 2), whole(&name)]);
                    let want = ranges("parsed.txt", &[lines(&section, 1, 2), whole(&section)]);
                    for product in [true, false] {
                        assert_eq!(
                            f.resolve(&test, product),
                            want,
                            "{name:?}, in a hypercase of {}/{}",
                            test.name(),
                            test.lang()
                        );
                    }
                }
            }
        }
        for p in ["cells/A1", "sheet/sub/B1"] {
            let f = all(&product(&InputId::BASE, test.name(), p));
            let want = all(&InputId::BASE.via(&test, p).to_string());
            assert_eq!(
                f.resolve(&test, true),
                want,
                "a file of {}/{}'s product",
                test.name(),
                test.lang()
            );
        }
    }
    assert_eq!(n, 2 * 3 * 3 * 3, "the grid's names");
}

/// [`written`] names each section of a hypercase's input view, and of a
/// product, as an inputs file writes it: without the language of a file
/// morphism's hypercase or of a perturbation's variant. [`File::resolve`], in a
/// hypercase of the language those name, gives back the section's name, and an
/// origin's name, as [`written`] writes it, of a range is the same in every
/// language. Generated over the base, a hand-written variant and a
/// perturbation's variant, an in/ file, a file of two morphisms' products
/// and the variant's other sections, in two languages. Go: TestWritten.
#[test]
fn test_written() {
    let mut n = 0;
    // section, its language replaced by L → its name as written writes it
    let mut names: BTreeMap<String, String> = BTreeMap::new();
    for lang in ["go", "rust"] {
        let test = TestId::new("parse", lang);
        for input in [
            InputId::BASE,
            InputId::variant("cycle"),
            InputId::perturbation("looped", lang),
        ] {
            let mut members = vec![
                input.r#in("sheet/A1"),
                input.r#in("sheet/sub/a b"),
                input.via(&TestId::new("parse", lang), "cells/A1"),
                input.via(&TestId::new("import", lang), "sheet/A1"),
            ];
            if !input.is_base() {
                members.push(input.section(DELETE));
            }
            for m in &members {
                n += 1;
                let name = written(m);
                assert!(
                    !name.contains(&format!("/{lang}/")),
                    "written({m}) = {name:?}, which names the language"
                );
                let f = ranges("parsed.txt", &[lines(&name, 1, 1)]);
                assert_eq!(
                    f.resolve(&test, false).ranges[0].section,
                    m.to_string().as_bytes(),
                    "written({m}) = {name:?}, which resolve, in a hypercase of {}/{}, takes elsewhere",
                    test.name(),
                    test.lang()
                );
                let key = m.to_string().replace(&format!("/{lang}/"), "/L/");
                if let Some(w) = names.get(&key) {
                    assert_eq!(
                        &name, w,
                        "written({m}), where the other language's is {w:?}"
                    );
                }
                names.insert(key, name);
            }
        }
    }
    assert_eq!(n, 2 * (4 + 5 + 5), "the grid's members");
    let cases: [(Member, &str); 5] = [
        (InputId::BASE.r#in("sheet/A1"), "in/sheet/A1"),
        (
            InputId::perturbation("looped", "go").r#in("sheet/A1"),
            "perturbation/looped/in/sheet/A1",
        ),
        (
            InputId::perturbation("looped", "rust").via(&TestId::new("parse", "rust"), "cells/A1"),
            "perturbation/looped/via/parse/cells/A1",
        ),
        (
            InputId::variant("cycle").via(&TestId::new("import", "go"), "sheet/A1"),
            "variant/cycle/via/import/sheet/A1",
        ),
        (
            InputId::perturbation("looped", "go").section(DELETE),
            "perturbation/looped/delete",
        ),
    ];
    for (m, want) in cases {
        assert_eq!(written(&m), want, "written({m})");
    }
}

/// [`File::resolve`] leaves every other name as it is: a path that is an
/// output's, or a file of another morphism's product, which no hypercase maps,
/// or a morphism's with no path below it, and every path where the hypercase's
/// test is no file morphism, whose outputs aren't its product; and a
/// range's section that is an input's, in the base or a hand-written
/// variant, or a via/ name with no morphism or no path below it, which
/// names no section. A name that isn't UTF-8, as no section's name is,
/// stays as it is too. Go: TestResolveLeaves.
#[test]
fn test_resolve_leaves() {
    let test = TestId::new("parse", "go");
    for p in [
        &b"values.txt"[..],
        b"error.txt",
        b"via/import/cells/A1",
        b"via/parse/",
        b"via/parse",
        b"via",
        b"out/via/parse/cells/A1",
        b"via/parse/cells/\xff",
    ] {
        let f = File {
            path: p.to_vec(),
            ..File::default()
        };
        assert_eq!(
            f.resolve(&test, true).path,
            p,
            "resolve takes the path {:?}, want it as it is",
            String::from_utf8_lossy(p)
        );
    }
    for p in ["via/parse/cells/A1", "via/parse/x", "values.txt"] {
        assert_eq!(
            file(p).resolve(&test, false).path,
            p.as_bytes(),
            "resolve, in a hypercase of no file morphism, takes the path {p:?}, want it as it is"
        );
    }
    for s in [
        &b"in/sheet/A1"[..],
        b"variant/cycle/in/sheet/A1",
        b"via",
        b"via/parse",
        b"via/parse/",
        b"via//cells/A1",
        b"variant/cycle/via/parse",
        b"variant/cycle",
        b"perturbation/looped",
        b"perturbation//in/sheet/A1",
        b"in/via/parse/cells/A1",
        b"via/parse/cells/\xff",
        b"perturbation/looped/in/\xff",
    ] {
        let f = File {
            path: b"v".to_vec(),
            ranges: vec![Range {
                section: s.to_vec(),
                ..Range::default()
            }],
            ..File::default()
        };
        assert_eq!(
            f.resolve(&test, true).ranges[0].section,
            s,
            "resolve takes the section {:?}, want it as it is",
            String::from_utf8_lossy(s)
        );
    }
}

/// Resolve takes no two paths of files to one, in a hypercase of a file
/// morphism or of any other test, in either language: over paths of its
/// own product, written as product writes them and with a language in
/// them, of another morphism's, of the hypercase's own files, and ones resolve
/// leaves as they are. An inputs file maps no path twice, as parse refuses
/// one, so a reader's map of an inputs file's files, by their resolved
/// paths, has one entry for each. Go: TestResolveOneToOne.
#[test]
fn test_resolve_one_to_one() {
    let mut paths: Vec<Vec<u8>> = Vec::new();
    for top in [
        &b""[..],
        b"via/",
        b"via/parse/",
        b"via/parse/go/",
        b"via/parse/rust/",
        b"via/parse/go/go/",
        b"via/import/",
        b"via/import/go/",
        b"out/",
        b"values.txt/",
    ] {
        for tail in [
            &b""[..],
            b"A1",
            b"go/A1",
            b"rust/A1",
            b"cells/A1",
            b"parse/A1",
            b"\xff",
            b"go/\xff",
        ] {
            paths.push([top, tail].concat());
        }
    }
    for p in [&b"via/parse"[..], b"via", b"via//A1"] {
        paths.push(p.to_vec());
    }
    for lang in ["go", "rust"] {
        let test = TestId::new("parse", lang);
        for product in [true, false] {
            let mut from: BTreeMap<Vec<u8>, &[u8]> = BTreeMap::new();
            for p in &paths {
                let f = File {
                    path: p.clone(),
                    ..File::default()
                };
                let r = f.resolve(&test, product).path;
                if let Some(q) = from.get(&r) {
                    assert!(
                        q == p,
                        "resolve, in a {lang} hypercase (product {product}), takes both {:?} and {:?} to {:?}",
                        String::from_utf8_lossy(q),
                        String::from_utf8_lossy(p),
                        String::from_utf8_lossy(&r)
                    );
                }
                from.insert(r, p);
            }
        }
    }
}

/// A name an inputs file wrote with a language in it, as one did before
/// registry version 22, resolves with its language given twice: a name no
/// section has, but where a product has a top-level directory of the
/// language's name. Go: TestResolveWithLanguage.
#[test]
fn test_resolve_with_language() {
    let test = TestId::new("parse", "go");
    for (written, want) in [
        ("via/import/go/sheet/A1", "via/import/go/go/sheet/A1"),
        (
            "variant/cycle/via/import/go/sheet/A1",
            "variant/cycle/via/import/go/go/sheet/A1",
        ),
        (
            "perturbation/looped/go/in/sheet/A1",
            "perturbation/looped/go/go/in/sheet/A1",
        ),
        (
            "perturbation/looped/go/via/import/go/sheet/A1",
            "perturbation/looped/go/go/via/import/go/sheet/A1",
        ),
        (
            "perturbation/looped/via/import/go/sheet/A1",
            "perturbation/looped/go/via/import/go/go/sheet/A1",
        ),
    ] {
        let f = ranges("v", &[whole(written)]);
        assert_eq!(
            f.resolve(&test, true).ranges[0].section,
            want.as_bytes(),
            "resolve takes the section {written:?}"
        );
    }
    let f = file("via/parse/go/cells/A1");
    assert_eq!(
        f.resolve(&test, true).path,
        b"via/parse/go/go/cells/A1",
        "resolve takes the path via/parse/go/cells/A1"
    );
}
