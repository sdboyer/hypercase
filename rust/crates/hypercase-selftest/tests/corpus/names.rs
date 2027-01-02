// Ported from github.com/sdboyer/hypercase/names_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The names of hypercase's own corpus: lists of the names an archive's
//! parts have, and the suite that takes each apart with its one parser. Go:
//! names_test.go.

use std::fmt::Write as _;
use std::sync::Arc;

use hypercase::archive::{
    InputId, InputKind, Name, NameError, TestId, View, parse_hypercase_id, parse_input,
    parse_member, parse_test_id,
};
use hypercase::decl::{Format, FormatType, FormatView, Inputs, Output};
use hypercase::{Suite, T};
use jenny::fs::Fs as _;
use jenny::quote::{quote, quote_bytes, unquote};

/// Lists of names, under the input view's one tree, names/: sections, the
/// names of an archive's sections; inputs, the names of an archive's
/// inputs; tests, the tests a hypercase names; and addresses, the addresses of
/// hypercases. Each line of a list is one name, as a Go string literal. Go:
/// NameLists.
pub struct NameLists(FormatView);

impl FormatType for NameLists {
    fn from_view(view: FormatView) -> NameLists {
        NameLists(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// The format of names. Go: nameListsFormat.
pub fn name_lists_format() -> Format<NameLists> {
    Format {
        dir: Name::new("names"),
        description: "Lists of the names an archive's parts have, under in/names/, one name a line, each a Go string literal: sections, the names of sections; inputs, the names of inputs within an archive; tests, the tests a hypercase names, each a test's name and a language; and addresses, the addresses of hypercases.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// What a list records of a name its parser takes, and the name it writes
/// back, or why the parser refuses the name.
type Parser = fn(&str) -> Result<(Vec<String>, String), NameError>;

/// A list of a NameLists, by its file's name, and the parser of its names.
/// Go: nameList.
struct NameList {
    file: &'static str,
    parse: Parser,
}

/// The lists, in the order the suite takes them. Go: nameLists.
const NAME_LISTS: [NameList; 4] = [
    NameList {
        file: "sections",
        parse: section_lines,
    },
    NameList {
        file: "inputs",
        parse: input_lines,
    },
    NameList {
        file: "tests",
        parse: test_lines,
    },
    NameList {
        file: "addresses",
        parse: address_lines,
    },
];

/// What the sections list records of a name the grammar takes, and the
/// name it writes back. Go: the sections entry of nameLists.
fn section_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let m = parse_member(name)?;
    let mut lines = vec![
        format!("input: {}", input_words(m.input())),
        format!("top: {}", m.top()),
    ];
    test_of(&mut lines, m.test());
    if !m.path().is_empty() {
        lines.push(format!("path: {}", m.path()));
    }
    lines.push(
        if m.hand_written() {
            "hand-written"
        } else {
            "update-written"
        }
        .to_owned(),
    );
    Ok((lines, m.to_string()))
}

/// What the inputs list records of a name, and the name it writes back. Go:
/// the inputs entry of nameLists.
fn input_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let id = parse_input(name)?;
    let lines = vec![
        format!("input: {}", input_words(&id)),
        format!("prefix: {}", quote(&id.prefix())),
    ];
    Ok((lines, id.to_string()))
}

/// What the tests list records of a test, and the test it writes back. Go:
/// the tests entry of nameLists.
fn test_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let t = parse_test_id(name)?;
    let lines = vec![format!("name: {}", t.name()), format!("lang: {}", t.lang())];
    Ok((lines, t.to_string()))
}

/// What the addresses list records of an address, and the address it
/// writes back. Go: the addresses entry of nameLists.
fn address_lines(name: &str) -> Result<(Vec<String>, String), NameError> {
    let c = parse_hypercase_id(name)?;
    let mut lines = vec![
        format!("corpus: {}", c.corpus()),
        format!("archive: {}", c.archive()),
        format!("input: {}", input_words(c.input())),
    ];
    test_of(&mut lines, c.test());
    Ok((lines, c.to_string()))
}

/// Adds the lines a list records of a test, where there is one.
fn test_of(lines: &mut Vec<String>, test: &TestId) {
    if !test.is_zero() {
        lines.push(format!("test: {}", test.name()));
        lines.push(format!("lang: {}", test.lang()));
    }
}

/// Which input `id` names. Go: inputWords.
fn input_words(id: &InputId) -> String {
    match id.kind() {
        None => "the base".to_owned(),
        Some(InputKind::Perturbation) => format!(
            "the {} {}, made by the {} hypercase",
            InputKind::Perturbation.as_str(),
            id.name(),
            id.lang()
        ),
        Some(k) => format!("the {} {}", k.as_str(), id.name()),
    }
}

/// The suite that takes each name of each list apart. Go: namesSuite.
pub fn names() -> Suite<NameLists> {
    Suite {
        name: Name::new("names"),
        description: "Takes each name of each list apart with the one parser of its kind, archive.ParseMember for a section's, archive.ParseInput for an input's, archive.ParseTestID for a test's and archive.ParseHypercaseID for a hypercase's address, and records the parts, or the parser's refusal. It fails where a name the parser takes writes back as anything but itself.".to_owned(),
        probe: None,
        outputs: vec![
            Output {
                pattern: "sections.txt".to_owned(),
                description: "Each name of the sections list, with its input, its top-level name, its test or morphism and that test's language, and its path, where it has them, and whether it is hand-written; or why the grammar refuses it.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "inputs.txt".to_owned(),
                description: "Each name of the inputs list, with the input it names and the prefix of that input's sections; or why it names none.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "tests.txt".to_owned(),
                description: "Each test of the tests list, with its name and its language; or why it names no test.".to_owned(),
                inputs: Some(Inputs::All),
            },
            Output {
                pattern: "addresses.txt".to_owned(),
                description: "Each address of the addresses list, with its corpus, its archive, its input, and its test and that test's language, where it has one; or why it is no address.".to_owned(),
                inputs: Some(Inputs::All),
            },
        ],
        run: Arc::new(|t: &T, input: &NameLists| {
            for l in &NAME_LISTS {
                let Ok(data) = input.view().read_file(&format!("names/{}", l.file)) else {
                    continue; // the input has no such list
                };
                let mut b = String::new();
                let text = data.strip_suffix(b"\n").unwrap_or(&data);
                for (i, line) in text.split(|&c| c == b'\n').enumerate() {
                    let Ok(name) = unquote(line) else {
                        t.fatal(format!(
                            "names/{}, line {}, is no Go string literal: invalid syntax",
                            l.file,
                            i + 1
                        ));
                    };
                    // A Go string may be any bytes, and Go's parsers take
                    // them; Rust's take a str, so a name that is no UTF-8
                    // is no name this suite can take apart.
                    let name = match String::from_utf8(name) {
                        Ok(name) => name,
                        Err(err) => t.fatal(format!(
                            "names/{}, line {}, is no UTF-8 string: {}",
                            l.file,
                            i + 1,
                            quote_bytes(err.as_bytes())
                        )),
                    };
                    writeln!(b, "{}", quote(&name)).expect("a String takes every write");
                    match (l.parse)(&name) {
                        Err(err) => writeln!(b, "  refused: {err}").expect("a String takes every write"),
                        Ok((lines, back)) => {
                            for s in lines {
                                writeln!(b, "  {s}").expect("a String takes every write");
                            }
                            if back != name {
                                t.error(format!(
                                    "names/{}, line {}: {} writes back as {}",
                                    l.file,
                                    i + 1,
                                    quote(&name),
                                    quote(&back)
                                ));
                            }
                        }
                    }
                }
                t.write_file(&format!("{}.txt", l.file), b);
            }
        }),
        classifier: None,
    }
}
