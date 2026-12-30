// Ported from github.com/sdboyer/hypercase/archive/archive_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::rc::Rc;

use jenny::fs::Fs;

use super::{Section, holds, holds_name, parse};
use crate::archive::{
    Difference, InputId, Statement, TestId, check_via, is_temp, is_temp_of, parse_differences,
    parse_differences_in, parse_properties, paths, unpackable, valid_name, write, write_file,
};
use crate::internal::hooks;
use crate::internal::testutil::{TempDir, test_fs};

/// valid_name accepts what the naming rule's regular expression matches,
/// and nothing else, over every string of up to five characters drawn from
/// letters, digits, a hyphen, and characters the rule refuses: an uppercase
/// letter, an underscore, a dot, and a letter outside ASCII. Go:
/// TestValidName, whose alphabet has the letter's first byte alone, which
/// no `&str` has.
#[test]
fn test_valid_name() {
    let rule = regex::Regex::new("^[a-z][a-z0-9]*(-[a-z0-9]+)*$").expect("the rule compiles");
    const ALPHABET: [&str; 9] = ["a", "z", "0", "9", "-", "A", "_", ".", "\u{e9}"];
    fn each(rule: &regex::Regex, s: &mut String, len: usize) {
        assert_eq!(
            valid_name(s),
            rule.is_match(s),
            "valid_name({s:?}), and the rule's match"
        );
        if len == 5 {
            return;
        }
        for c in ALPHABET {
            s.push_str(c);
            each(rule, s, len + 1);
            s.truncate(s.len() - c.len());
        }
    }
    each(&rule, &mut String::new(), 0);
}

const WELL_FORMED: &str = "Pancakes for two.
-- in/recipe/pancakes.txt --
serves: 2
flour: 100 g
-- out/scale/go/card.txt --
serves: 4
flour: 200 g
-- out/scale/go/empty --
";

/// Go: TestRoundTrip.
#[test]
fn test_round_trip() {
    let a = parse(WELL_FORMED.as_bytes());
    let got = a.format();
    assert!(
        got == WELL_FORMED.as_bytes(),
        "formatting a parsed archive changed it:\n{}",
        String::from_utf8_lossy(&got)
    );
    if let Err(ps) = a.check_with_written() {
        panic!("a well-formed archive has problems: {ps:?}");
    }
    assert!(
        placed(WELL_FORMED.as_bytes()),
        "a well-formed archive isn't placed"
    );
}

/// An append to the comment, or to a section, leaves every other section
/// as it was. Go: TestParseDoesNotAlias, of Go's slices, which share their
/// arrays; each Vec owns its own.
#[test]
fn test_parse_does_not_alias() {
    let mut a = parse(WELL_FORMED.as_bytes());
    a.comment
        .extend_from_slice(b"A longer comment, long enough to run over the next section.\n");
    assert_eq!(
        a.sections[0].data, b"serves: 2\nflour: 100 g\n",
        "an append to the comment changed the first section"
    );
    a.sections[0]
        .data
        .extend_from_slice(b"A longer line, long enough to run over the next section.\n");
    assert_eq!(
        a.sections[1].data, b"serves: 4\nflour: 200 g\n",
        "an append to the first section changed the second"
    );
}

/// Go: TestHolds.
#[test]
fn test_holds() {
    for (data, want) in [
        ("", ""),
        ("a\n", ""),
        ("a\n\n", ""),
        ("a\r\n", ""),
        ("a", "it has no final newline"),
        ("a\n-- b --\n", "its line 2 is shaped like a section marker"),
        ("-- b --\n", "its line 1 is shaped like a section marker"),
        (
            "a\n-- b --\r\n",
            "its line 2 is shaped like a section marker",
        ),
        // An empty name is no marker,
        ("a\n--  --\n", ""),
        // nor is a line without the closing --,
        ("a\n-- b -\n", ""),
        // nor one that doesn't start the line.
        ("a\n -- b --\n", ""),
    ] {
        check_holds("holds", data, holds(data.as_bytes()), want);
    }
}

/// Fails unless `err` is none, for an empty `want`, or holds `want`.
fn check_holds(f: &str, arg: &str, err: Result<(), jenny::Error>, want: &str) {
    match err {
        Ok(()) if want.is_empty() => {}
        Err(err) if !want.is_empty() && err.to_string().contains(want) => {}
        Ok(()) => panic!("{f}({arg:?}) = nil, want {want:?}"),
        Err(err) if want.is_empty() => panic!("{f}({arg:?}) = {err}, want nil"),
        Err(err) => panic!("{f}({arg:?}) = {err}, want {want:?}"),
    }
}

/// Go: TestHoldsName.
#[test]
fn test_holds_name() {
    for (name, want) in [
        ("via/import/go/sheet/A1", ""),
        ("via/import/go/sheet/A 1", ""),
        (
            "via/import/go/sheet/A1 ",
            r#"its name reads back as "via/import/go/sheet/A1", since an archive trims the spaces around a section's name"#,
        ),
        (
            " via/import/go/sheet/A1",
            r#"its name reads back as "via/import/go/sheet/A1""#,
        ),
        (
            "via/import/go/sheet/A1\t",
            r#"its name reads back as "via/import/go/sheet/A1""#,
        ),
        (
            "via/import/go/sheet/A1\nB1",
            "its name holds a newline, which ends a section's marker line",
        ),
        ("via/import/go/sheet/A1\n", "its name holds a newline"),
    ] {
        check_holds("holds_name", name, holds_name(name), want);
    }
}

/// The names of the entries of `dir`. Go: os.ReadDir, of which the tests
/// print the entries.
fn entries(dir: &str) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read the directory")
        .map(|e| {
            e.expect("an entry")
                .file_name()
                .to_str()
                .expect("a UTF-8 name")
                .to_owned()
        })
        .collect();
    names.sort();
    names
}

/// A section name with a newline is one no packed file can have the member
/// of, reported quoted, and a name of other odd characters is one it can
/// have. check_via reports it for a product's file. A name that isn't
/// UTF-8, which Go's twin reports too, is no `String`. Go: TestUnpackable.
#[test]
fn test_unpackable() {
    const MSG: &str = "a packed file can't have a member of that name: it has a newline, which would end the member's header";
    let names: Vec<String> = [
        "out/x/rust/a",
        "out/x/rust/a\nb",
        "out/x/rust/ a:b?",
        "out/x/rust/.hypercase-tmp-1",
    ]
    .iter()
    .map(|n| (*n).to_owned())
    .collect();
    let got: Vec<(String, String)> = unpackable(&names)
        .into_iter()
        .map(|p| (p.section, p.msg))
        .collect();
    assert_eq!(
        got,
        [(r#""out/x/rust/a\nb""#.to_owned(), MSG.to_owned())],
        "unpackable"
    );
    let got: Vec<(String, String)> = check_via(
        &InputId::default(),
        &TestId::new("import", "rust"),
        &["quote/a".to_owned(), "quote/a\nb".to_owned()],
    )
    .into_iter()
    .map(|p| (p.section, p.msg))
    .collect();
    assert_eq!(
        got,
        [(r#""via/import/rust/quote/a\nb""#.to_owned(), MSG.to_owned())],
        "check_via"
    );
}

/// Go: TestWriteRefusesWhatReadsBackDifferently.
#[test]
fn test_write_refuses_what_reads_back_differently() {
    let dir = TempDir::new();
    let name = dir.join("x.txtar");
    std::fs::write(&name, WELL_FORMED).expect("write the archive");
    for data in ["no newline", "a\n-- b --\n"] {
        let mut a = parse(WELL_FORMED.as_bytes());
        a.sections.push(Section {
            name: "out/scale/go/x".to_owned(),
            data: data.as_bytes().to_vec(),
        });
        assert!(write(&name, &a).is_err(), "write of {data:?} succeeded");
        let got = std::fs::read(&name).expect("read the archive");
        assert!(
            got == WELL_FORMED.as_bytes(),
            "a refused write changed the file:\n{}",
            String::from_utf8_lossy(&got)
        );
    }
    let left = entries(dir.path());
    assert_eq!(left.len(), 1, "a refused write left files: {left:?}");
}

/// Go: TestFailedWriteLeavesTheFile.
#[test]
fn test_failed_write_leaves_the_file() {
    let dir = TempDir::new();
    let name = dir.join("x.txtar");
    std::fs::write(&name, WELL_FORMED).expect("write the archive");
    let mut a = parse(WELL_FORMED.as_bytes());
    a.sections[1].data = b"serves: 8\n".to_vec();
    let saw_temp = Rc::new(RefCell::new(String::new()));
    let saw = saw_temp.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *saw.borrow_mut() = tmp.to_owned();
        Err(jenny::Error::new("disk full"))
    })));
    let err = write(&name, &a);
    hooks::AFTER_TEMP.set(None);
    let saw_temp = saw_temp.borrow().clone();
    assert!(
        err.is_err() && !saw_temp.is_empty(),
        "write = {err:?}, and the hook saw {saw_temp:?}"
    );
    assert!(
        is_temp(&saw_temp) && !saw_temp.ends_with(".txtar"),
        "the temp file {saw_temp} isn't named as a temp file"
    );
    let got = std::fs::read(&name).expect("read the archive");
    assert!(
        got == WELL_FORMED.as_bytes(),
        "a failed write changed the file:\n{}",
        String::from_utf8_lossy(&got)
    );
    let left = entries(dir.path());
    assert_eq!(left.len(), 1, "a failed write left its temp file: {left:?}");
    write(&name, &a).expect("the next write");
    let got = std::fs::read(&name).expect("read the archive");
    assert!(
        got.windows(10).any(|w| w == b"serves: 8\n"),
        "the next write didn't land:\n{}",
        String::from_utf8_lossy(&got)
    );
}

/// A write replaces a file's bytes and keeps its mode, and a new file is
/// 0644. Go: TestWriteFileKeepsMode.
#[test]
fn test_write_file_keeps_mode() {
    let dir = TempDir::new();
    let mode_of = |name: &str| {
        std::fs::metadata(name)
            .expect("stat the file")
            .permissions()
            .mode()
            & 0o7777
    };
    for mode in [0o600, 0o664, 0o755] {
        let name = dir.join(&format!("{mode:o}.txtar"));
        std::fs::write(&name, WELL_FORMED).expect("write the archive");
        std::fs::set_permissions(&name, std::fs::Permissions::from_mode(mode))
            .expect("chmod the archive");
        write_file(&name, b"An input.\n").expect("write the file");
        assert_eq!(
            mode_of(&name),
            mode,
            "a write over a file of mode {mode:o} left it {:o}",
            mode_of(&name)
        );
    }
    let name = dir.join("new.txtar");
    write_file(&name, b"An input.\n").expect("write the file");
    assert_eq!(mode_of(&name), 0o644, "a new file's mode");
}

/// Go: TestView.
#[test]
fn test_view() {
    let a = parse(
        b"A sheet.
-- in/sheet/A1 --
=B1*2
-- in/sheet/B1 --
3
-- in/recipe/pancakes.txt --
serves: 2
-- in/deep/a/b/c --
c
-- out/evaluate/go/values.txt --
A1 6
",
    );
    let v = a.view();
    test_fs(
        &v,
        &["sheet/A1", "sheet/B1", "recipe/pancakes.txt", "deep/a/b/c"],
    )
    .unwrap_or_else(|err| panic!("{err}"));
    let ps = paths(&v).expect("the view's paths");
    assert_eq!(
        ps.join(" "),
        "deep/a/b/c recipe/pancakes.txt sheet/A1 sheet/B1",
        "paths"
    );
    match v.stat("out") {
        Err(err) if err.is_not_exist() => {}
        got => panic!("the view holds out/: {got:?}"),
    }
    // A reader that changes what it read changes nothing for the next.
    let mut data = v.read_file("sheet/B1").expect("read sheet/B1");
    data[0] = b'9';
    let again = v.read_file("sheet/B1").expect("read sheet/B1");
    assert_eq!(again, b"3\n", "the view changed under its reader");
}

/// Go: TestEmptyView.
#[test]
fn test_empty_view() {
    test_fs(&parse(b"Nothing.\n").view(), &[]).unwrap_or_else(|err| panic!("{err}"));
}

/// Go: TestPlace.
#[test]
fn test_place() {
    let a = parse(
        b"Out of place.
-- out/b/go/x --
b
-- in/t/1 --
1
-- out/a/go/y --
a
-- in/t/2 --
2
",
    );
    let want = "Out of place.
-- in/t/1 --
1
-- in/t/2 --
2
-- out/a/go/y --
a
-- out/b/go/x --
b
";
    assert_eq!(String::from_utf8_lossy(&a.place().format()), want, "place");
    assert!(
        !placed(&a.format()),
        "an archive out of place reads as placed"
    );
}

/// An input's via/ sections sit between its inputs and its outputs, sorted
/// by name: in the base and in a hand-written variant after the
/// hand-written sections, and in a perturbation's variant after its in/,
/// delete and declined. Go: TestPlaceVia.
#[test]
fn test_place_via() {
    let a = parse(
        b"Products out of place.
-- via/import/go/sheet/B1 --
b
-- in/csv/x.csv --
1
-- out/import/go/outcome --
accepted
-- via/import/go/sheet/A1 --
a
-- variant/v/about --
A variant.
-- variant/v/out/import/go/outcome --
accepted
-- variant/v/via/import/go/sheet/A1 --
va
-- variant/v/in/csv/x.csv --
2
-- perturbation/t/go/via/import/go/sheet/A1 --
ta
-- perturbation/t/go/out/import/go/outcome --
accepted
-- perturbation/t/go/declined --
it doesn't apply
-- perturbation/t/go/delete --
csv/y.csv
-- perturbation/t/go/in/csv/x.csv --
3
",
    );
    let want = "Products out of place.
-- in/csv/x.csv --
1
-- via/import/go/sheet/A1 --
a
-- via/import/go/sheet/B1 --
b
-- out/import/go/outcome --
accepted
-- variant/v/about --
A variant.
-- variant/v/in/csv/x.csv --
2
-- variant/v/via/import/go/sheet/A1 --
va
-- variant/v/out/import/go/outcome --
accepted
-- perturbation/t/go/in/csv/x.csv --
3
-- perturbation/t/go/delete --
csv/y.csv
-- perturbation/t/go/declined --
it doesn't apply
-- perturbation/t/go/via/import/go/sheet/A1 --
ta
-- perturbation/t/go/out/import/go/outcome --
accepted
";
    assert_eq!(String::from_utf8_lossy(&a.place().format()), want, "place");
    assert!(
        !placed(&a.format()),
        "an archive out of place reads as placed"
    );
    assert!(
        placed(want.as_bytes()),
        "the placed archive doesn't read as placed"
    );
}

// Go: TestNoTesting, that archive and decl don't import testing, is
// tests/deps_test.rs's source check.

/// A properties section states P with a property's name, and anti-P with
/// anti, one space and the name, each property once. Go:
/// TestParseProperties.
#[test]
fn test_parse_properties() {
    let p = |property: &str| Statement {
        property: property.to_owned(),
        anti: false,
    };
    let anti = |property: &str| Statement {
        property: property.to_owned(),
        anti: true,
    };
    let cases: Vec<(&str, Vec<Statement>, &[&str])> = vec![
        ("circular\n", vec![p("circular")], &[]),
        (
            "anti circular\nfirst-row-empty\n",
            vec![anti("circular"), p("first-row-empty")],
            &[],
        ),
        // anti alone is a property's name, and anti anti states anti-P of it.
        ("anti\n", vec![p("anti")], &[]),
        ("anti anti\n", vec![anti("anti")], &[]),
        (
            "",
            vec![],
            &[
                "properties: the section is empty; an input that states no property has no properties section",
            ],
        ),
        (
            "circular\n\n",
            vec![p("circular")],
            &["properties, line 2: the line is blank"],
        ),
        (
            "anti  circular\n",
            vec![],
            &[r#"properties, line 1: "anti  circular" is neither"#],
        ),
        (
            "Circular\n",
            vec![],
            &[
                r#"properties, line 1: "Circular" is neither a property's name, which states P, nor anti, one space and a property's name, which states anti-P; a name is lowercase"#,
            ],
        ),
        (
            "circular\nanti circular\n",
            vec![p("circular")],
            &[
                "properties, line 2: circular is stated on lines 1 and 2, where a section states a property once",
            ],
        ),
    ];
    for (data, want, errs) in cases {
        let (got, ps) = parse_properties(data.as_bytes());
        assert_eq!(got, want, "parse_properties({data:?})");
        assert_eq!(
            ps.len(),
            errs.len(),
            "parse_properties({data:?}) has problems {ps:?}"
        );
        for (i, w) in errs.iter().enumerate() {
            assert!(
                ps[i].to_string().starts_with(w),
                "parse_properties({data:?}) problem {i} is {:?}, want it to start {w:?}",
                ps[i].to_string()
            );
        }
    }
    for st in [p("circular"), anti("circular")] {
        let (got, _) = parse_properties(format!("{st}\n").as_bytes());
        assert_eq!(got, [st.clone()], "{st} reads back from its line");
    }
}

/// A differences section says, a line each, that two languages' cases of
/// one test differ by design: the two tests, the document that says why,
/// then why, each space one space, and each pair of cases once, in either
/// order. Go: TestParseDifferences.
#[test]
fn test_parse_differences() {
    let (go_echo, rust_echo) = (TestId::new("echo", "go"), TestId::new("echo", "rust"));
    let line = |n: usize, raw: &str, doc: &str, text: &str, x: &TestId, y: &TestId| Difference {
        tests: [x.clone(), y.clone()],
        doc: doc.as_bytes().to_vec(),
        text: text.as_bytes().to_vec(),
        line: n,
        raw: raw.as_bytes().to_vec(),
    };
    const BY_DESIGN: &str = "echo/go echo/rust docs/echo.md Rust's echo spells its values out.";
    let by_design = line(
        1,
        BY_DESIGN,
        "docs/echo.md",
        "Rust's echo spells its values out.",
        &go_echo,
        &rust_echo,
    );
    let url =
        "echo/rust echo/go https://example.com/echo#spelling Rust's echo spells its values out.";
    let cases: Vec<(String, Vec<Difference>, &[&str])> = vec![
        (format!("{BY_DESIGN}\n"), vec![by_design.clone()], &[]),
        (
            format!("{url}\n"),
            vec![line(
                1,
                url,
                "https://example.com/echo#spelling",
                "Rust's echo spells its values out.",
                &rust_echo,
                &go_echo,
            )],
            &[],
        ),
        (
            String::new(),
            vec![],
            &[
                "differences: the section is empty; an input whose languages' cases differ by design in no test has no differences section",
            ],
        ),
        (
            format!("{BY_DESIGN}\n\n"),
            vec![by_design.clone()],
            &["differences, line 2: the line is blank"],
        ),
        (
            "echo/go\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line names one case, and a line names two cases: <name>/<lang> <name>/<lang>, one test's name in two languages, then the document that says why their cases differ, then why",
            ],
        ),
        (
            "echo/go \n".to_owned(),
            vec![],
            &["differences, line 1: the line names one case"],
        ),
        (
            " echo/go echo/rust docs/echo.md Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line starts with a space, or has two in a row before its text: one space separates each two of its words",
            ],
        ),
        (
            "echo/go  echo/rust docs/echo.md Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line starts with a space, or has two in a row before its text",
            ],
        ),
        (
            "echo echo/rust docs/echo.md Why.\n".to_owned(),
            vec![],
            &[
                r#"differences, line 1: the line's word 1 is "echo", which is not a test: one is written <name>/<lang>, a test's name and the language of the hypercase that runs it, as evaluate/rust"#,
            ],
        ),
        (
            "echo/go shout/rust docs/echo.md Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line names echo/go and shout/rust, cases of two tests: a line says that one test's cases differ in two languages, so both are of one name",
            ],
        ),
        (
            "echo/go echo/go docs/echo.md Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line names echo/go twice: a line says that one test's cases differ in two languages",
            ],
        ),
        (
            "echo/go echo/rust\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line names echo/go and echo/rust and cites no document: after the two cases, cite the document that says why they differ, a URL or a slash path from the top of the repository, then say why",
            ],
        ),
        (
            "echo/go echo/rust  Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line starts with a space, or has two in a row before its text",
            ],
        ),
        (
            "echo/go echo/rust \n".to_owned(),
            vec![],
            &["differences, line 1: the line names echo/go and echo/rust and cites no document"],
        ),
        (
            "echo/go echo/rust ../echo.md Why.\n".to_owned(),
            vec![],
            &[
                r#"differences, line 1: the line cites "../echo.md", which is neither a URL nor a slash path from the top of the repository"#,
            ],
        ),
        (
            "echo/go echo/rust docs/echo.md\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line cites docs/echo.md and says nothing of why echo/go and echo/rust differ: say why after the document",
            ],
        ),
        (
            "echo/go echo/rust docs/echo.md  Why.\n".to_owned(),
            vec![],
            &[
                "differences, line 1: the line starts with a space, or has two in a row before its text",
            ],
        ),
        (
            "echo/go echo/rust docs/echo.md Why.  Twice spaced.\n".to_owned(),
            vec![line(
                1,
                "echo/go echo/rust docs/echo.md Why.  Twice spaced.",
                "docs/echo.md",
                "Why.  Twice spaced.",
                &go_echo,
                &rust_echo,
            )],
            &[],
        ),
        // Nothing checks that a document exists, nor that the word after
        // the two cases is meant as one: a line that cites none, whose
        // text's first word is a slash path, parses with that word as its
        // document; and any word holding :// is a URL. Today's behavior,
        // which sdboyer/hypercase#306 tracks.
        (
            "echo/go echo/rust Rust's echo spells its values out.\n".to_owned(),
            vec![line(
                1,
                "echo/go echo/rust Rust's echo spells its values out.",
                "Rust's",
                "echo spells its values out.",
                &go_echo,
                &rust_echo,
            )],
            &[],
        ),
        (
            "echo/go echo/rust ../a://b Why.\n".to_owned(),
            vec![line(
                1,
                "echo/go echo/rust ../a://b Why.",
                "../a://b",
                "Why.",
                &go_echo,
                &rust_echo,
            )],
            &[],
        ),
        (
            format!("{BY_DESIGN}\necho/rust echo/go docs/echo.md Why again.\n"),
            vec![by_design.clone()],
            &["differences, line 2: lines 1 and 2 both say echo/rust and echo/go differ"],
        ),
    ];
    for (data, want, errs) in cases {
        let (got, ps) = parse_differences(data.as_bytes());
        assert_eq!(got, want, "parse_differences({data:?})");
        assert_eq!(
            ps.len(),
            errs.len(),
            "parse_differences({data:?}) has problems {ps:?}"
        );
        for (i, w) in errs.iter().enumerate() {
            assert!(
                ps[i].to_string().starts_with(w),
                "parse_differences({data:?}) problem {i} is {:?}, want it to start {w:?}",
                ps[i].to_string()
            );
        }
    }
    let (got, ps) = parse_differences_in("variant/doubled/differences", b"echo/go\n");
    assert!(got.is_empty(), "a refused line parsed as {got:?}");
    assert!(
        ps.len() == 1
            && ps[0]
                .to_string()
                .starts_with("variant/doubled/differences, line 1: "),
        "a hand-written variant's problem is {ps:?}, want one that names its section"
    );
}

/// The temp file [`write_file`] makes for a file is that file's, and no
/// other file's in the directory: not that of a file whose name starts
/// with the first's, nor one whose name is the first's and more. Go:
/// TestIsTempOf.
#[test]
fn test_is_temp_of() {
    let dir = TempDir::new();
    let saw = Rc::new(RefCell::new(String::new()));
    let seen = saw.clone();
    hooks::AFTER_TEMP.set(Some(Rc::new(move |tmp: &str| {
        *seen.borrow_mut() = tmp.to_owned();
        Err(jenny::Error::new("stop"))
    })));
    let err = write_file(&dir.join("a.json"), b"{}\n");
    hooks::AFTER_TEMP.set(None);
    let temp = saw.borrow().clone();
    assert!(
        err.is_err() && !temp.is_empty(),
        "write_file = {err:?}, and the hook saw {temp:?}"
    );
    let base = jenny::fs::base(&temp);
    let cases: [(&str, &str, bool); 8] = [
        (&temp, "a.json", true),
        (&base, "a.json", true),
        (&temp, "b.json", false),
        (&temp, "a.jso", false),
        (".hypercase-tmp-a.json-b.json-123", "a.json", false),
        (".hypercase-tmp-a.json-b.json-123", "a.json-b.json", true),
        (".hypercase-tmp-a.json-", "a.json", false),
        ("a.json", "a.json", false),
    ];
    for (name, file, want) in cases {
        assert_eq!(
            is_temp_of(name, file),
            want,
            "is_temp_of({name:?}, {file:?})"
        );
    }
}

/// Whether the archive's bytes are its sections in their places, as
/// [`place`](super::Archive::place) places them, in txtar's canonical form.
/// Go: placed.
fn placed(data: &[u8]) -> bool {
    parse(data).place().format() == data
}
