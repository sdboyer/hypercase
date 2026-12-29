// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Registration's refusals, each with Go's text, and what a registration
//! holds. Go has no test file of register.go's own: its fixtures register
//! in child processes, whose transcripts H8a ports. Each refusal Go has
//! that a registration can still make is here; the rest don't compile,
//! as the doctests of the types and of `shapes` show.

use std::any::type_name;
use std::marker::PhantomData;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Arc;

use jenny::{Files, Jenny, r#for};

use crate::archive::{Name, View};
use crate::decl::{
    CorpusType, CorpusView, Flaw, Inputs, Output, Perturbation, Project, Type, UpdateVar,
};
use crate::{
    Check, Converter, FileConverter, Item, Registration, Suite, own, root, root_package, r#use,
};

pub(crate) struct Sheet(CorpusView);

impl CorpusType for Sheet {
    fn from_view(view: CorpusView) -> Sheet {
        Sheet(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

pub(crate) struct Grid(CorpusView);

impl CorpusType for Grid {
    fn from_view(view: CorpusView) -> Grid {
        Grid(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

fn project() -> Project {
    Project {
        update_var: UpdateVar::new("FIXTURE_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}

fn flaw(name: &'static str) -> Flaw {
    Flaw {
        name: Name::new(name),
        description: "A fact.".to_owned(),
    }
}

fn output(pattern: &str, inputs: Option<Inputs>) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: "Files.".to_owned(),
        inputs,
    }
}

fn suite<T: 'static>(name: &'static str) -> Suite<T> {
    Suite {
        name: Name::new(name),
        description: "A suite.".to_owned(),
        probe: None,
        outputs: Vec::new(),
        run: Arc::new(|_, _| {}),
        classifier: None,
    }
}

fn sheet_type() -> Type<Sheet> {
    Type {
        dir: Name::new("sheet"),
        description: "A sheet.".to_owned(),
        perturbations: Vec::new(),
    }
}

fn perturbation(name: &'static str) -> Perturbation<Sheet> {
    Perturbation {
        name: Name::new(name),
        description: "Changes it.".to_owned(),
        gives: Vec::new(),
        keeps: Vec::new(),
        probe: None,
        jenny: r#for::<Sheet>([]).new(name, |_: &Sheet| -> Result<Files, jenny::Error> {
            Ok(Files::default())
        }),
    }
}

fn stage(name: &'static str) -> Converter<Sheet, String> {
    Converter {
        name: Name::new(name),
        description: "Reads it.".to_owned(),
        outputs: Vec::new(),
        run: Arc::new(|_, _| Ok(String::new())),
    }
}

fn file_converter(name: &'static str) -> FileConverter<Sheet, Grid> {
    FileConverter {
        name: Name::new(name),
        description: "Lays it out.".to_owned(),
        outputs: Vec::new(),
        product: vec![output("grid/*", Some(Inputs::All))],
        run: Arc::new(|_, _| Ok(Files::default())),
        product_type: PhantomData,
    }
}

fn check(name: &'static str) -> Check {
    Check {
        name: Name::new(name),
        description: "Asserts.".to_owned(),
        run: Arc::new(|_| Ok(Vec::new())),
    }
}

/// The text a registration of `items` panics with.
fn refusal(items: impl FnOnce() -> Vec<Item>) -> String {
    let got = panic::catch_unwind(AssertUnwindSafe(|| {
        Registration::new().register(items());
    }));
    let payload = match got {
        Ok(()) => panic!("the registration is not refused"),
        Err(payload) => payload,
    };
    if let Some(s) = payload.downcast_ref::<String>() {
        return s.clone();
    }
    if let Some(s) = payload.downcast_ref::<&str>() {
        return s.to_string();
    }
    panic!("the registration panics with no text")
}

fn refused(want: &str, items: impl FnOnce() -> Vec<Item>) {
    assert_eq!(refusal(items), format!("hypercase: {want}"));
}

const SHEET: &str = "hypercase::register::register_test::Sheet";
const GRID: &str = "hypercase::register::register_test::Grid";

#[test]
fn type_names_are_the_types_paths() {
    assert_eq!(type_name::<Sheet>(), SHEET);
    assert_eq!(type_name::<Grid>(), GRID);
}

#[test]
fn a_registration_holds_what_it_registers_in_order() {
    let mut reg = Registration::new();
    reg.register([
        project().into(),
        flaw("circular").into(),
        sheet_type().into(),
        suite::<Sheet>("b").into(),
        own([stage("parse").into(), suite::<String>("a").into()]).into(),
        r#use([file_converter("layout").into()]).into(),
        own([check("tidy").into()]).into(),
        root("walkthrough/step05").into(),
        root_package().into(),
    ]);
    let r = reg.into_registrations();
    assert!(r.project.is_some());
    assert_eq!(r.flaws.len(), 1);
    assert_eq!(r.types.len(), 1);
    let tests: Vec<&str> = r.tests.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(tests, ["b", "parse", "a"]);
    let converters: Vec<(&str, bool)> = r
        .converters
        .iter()
        .map(|l| (l.name.as_str(), l.owned))
        .collect();
    assert_eq!(converters, [("parse", true), ("layout", false)]);
    assert_eq!(r.checks.len(), 1);
    assert_eq!(
        (r.root.as_str(), r.root_set, r.root_package),
        ("walkthrough/step05", true, true)
    );
}

#[test]
fn the_corpus_root_is_the_workspace_root_by_default() {
    let r = Registration::new().into_registrations();
    assert_eq!((r.root.as_str(), r.root_set), (".", false));
}

#[test]
fn project_and_flaws() {
    refused(
        "Register was given a decl.Project a second time. Register the project once per package.",
        || vec![project().into(), project().into()],
    );
    refused(
        "two flaws are named circular. Register each flaw once.",
        || vec![flaw("circular").into(), flaw("circular").into()],
    );
}

#[test]
fn suites() {
    refused(
        "the suite raw consumes fs.FS and names no Corpus. Name the directory of the archives it runs over, testdata/<corpus>/ under the corpus root, or consume a corpus type.",
        || vec![suite::<View>("raw").into()],
    );
    refused(
        "the suite raw names the corpus checks, a name reserved for corpus checks' findings. Name another directory.",
        || vec![suite::<View>("raw").raw(Name::new("checks")).into()],
    );
    refused(
        "the suite raw names the corpus hypercase, a name reserved for the repository's registries. Name another directory.",
        || vec![suite::<View>("raw").raw(Name::new("hypercase")).into()],
    );
    let corpus_of_type = format!(
        "the suite raw names the Corpus sheet, and the corpus type {SHEET} declares that directory. An archive's directory gives its type: make the suite consume {SHEET}, or a stage it reaches, and remove Corpus."
    );
    refused(&corpus_of_type, || {
        vec![
            sheet_type().into(),
            suite::<View>("raw").raw(Name::new("sheet")).into(),
        ]
    });
    refused(&corpus_of_type, || {
        vec![
            suite::<View>("raw").raw(Name::new("sheet")).into(),
            sheet_type().into(),
        ]
    });
    for bad in ["[", "/abs", ".", "a//b"] {
        refused(
            &format!(
                "the suite s declares an output with the pattern {bad:?}, which is not a pattern of slash paths under out/s/ in the syntax of path.Match. Fix the pattern."
            ),
            || {
                let mut s = suite::<Sheet>("s");
                s.outputs = vec![output(bad, Some(Inputs::All))];
                vec![s.into()]
            },
        );
    }
    refused(
        "the suite s declares an output with the pattern \"via/s/x\", under via/, where an inputs file names a file converter's product. Declare the output outside via/.",
        || {
            let mut s = suite::<Sheet>("s");
            s.outputs = vec![output("via/s/x", Some(Inputs::All))];
            vec![s.into()]
        },
    );
    refused(
        "the converter layout declares an output with the pattern \"via/layout/grid/*\", under via/, where an inputs file names a file converter's product. Declare the output outside via/.",
        || {
            let mut l = file_converter("layout");
            l.outputs = vec![output("via/layout/grid/*", Some(Inputs::All))];
            vec![own([l.into()]).into()]
        },
    );
    for under in ["[v]ia/s/*", "\\via/s/*"] {
        refused(
            &format!(
                "the suite s declares an output with the pattern {}, under via/, where an inputs file names a file converter's product. Declare the output outside via/.",
                super::quote(under)
            ),
            move || {
                let mut s = suite::<Sheet>("s");
                s.outputs = vec![output(under, Some(Inputs::All))];
                vec![s.into()]
            },
        );
    }
}

/// matches_only reports a pattern of one path segment that matches a name
/// and nothing else, as path.Match has it: a pattern of the name's
/// characters, each as itself, escaped, or in a class that admits it
/// alone. A pattern of a wildcard, a negated class, or a class of more than
/// one character matches other names too, and so does one of other
/// characters. Each answer agrees with path.Match over the name and the
/// names one edit away from it. Go: TestMatchesOnly.
#[test]
fn matches_only() {
    const NAME: &str = "via";
    let mut near: Vec<String> = vec![String::new(), "Via".into(), "via/x".into()];
    const LETTERS: &str = "abhijkuvwx";
    for i in 0..=NAME.len() {
        if i < NAME.len() {
            near.push(format!("{}{}", &NAME[..i], &NAME[i + 1..]));
        }
        for c in LETTERS.chars() {
            near.push(format!("{}{c}{}", &NAME[..i], &NAME[i..]));
            if i < NAME.len() && c != NAME.as_bytes()[i] as char {
                near.push(format!("{}{c}{}", &NAME[..i], &NAME[i + 1..]));
            }
        }
    }
    for (pattern, want) in [
        ("via", true),
        ("\\via", true),
        ("v\\i\\a", true),
        ("[v]ia", true),
        ("v[i]a", true),
        ("[v][i][a]", true),
        ("[vv]ia", true),
        ("[v-v]ia", true),
        ("[\\v]ia", true),
        ("[\\v-v]i[a-\\a]", true),
        ("*", false),
        ("*/parse", false),
        ("via*", false),
        ("*via", false),
        ("v?a", false),
        ("[^x]ia", false),
        ("[u-v]ia", false),
        ("[v-w]ia", false),
        ("[uv]ia", false),
        ("vi", false),
        ("vias", false),
        ("xvia", false),
        ("Via", false),
        ("[V]ia", false),
        ("ia", false),
        ("", false),
    ] {
        assert_eq!(
            super::matches_only(pattern, NAME),
            want,
            "matches_only({pattern:?}, {NAME:?})"
        );
        let ok = jenny::fs::r#match(pattern, NAME)
            .unwrap_or_else(|err| panic!("path.Match({pattern:?}, {NAME:?}): {err}"));
        let others: Vec<&String> = near
            .iter()
            .filter(|n| jenny::fs::r#match(pattern, n).unwrap_or(false))
            .collect();
        assert_eq!(
            ok && others.is_empty(),
            want,
            "{pattern:?} matches {NAME} alone, as path.Match has it over {NAME:?} and the names one edit away (it matches {others:?})"
        );
    }
}

#[test]
fn inputs() {
    refused(
        "the suite s declares the output \"*.txt\" with Inputs: decl.FromPositions, which only a declaration whose pattern is error.txt states: Positions finds where an error points, and only error.txt holds one. Give it a decl.InputsFunc or decl.AllInputs.",
        || {
            let mut s = suite::<Sheet>("s");
            s.outputs = vec![output("*.txt", Some(Inputs::FromPositions))];
            vec![s.into()]
        },
    );
    let func = || Some(Inputs::Func(Arc::new(|_: &View, _: &str| Ok(Vec::new()))));
    refused(
        "the suite s declares the output error.txt with a decl.InputsFunc. Its ranges come from where the error points, through the project's Positions, or from the whole input view: state decl.FromPositions or decl.AllInputs.",
        || {
            let mut s = suite::<Sheet>("s");
            s.outputs = vec![output("error.txt", func())];
            vec![s.into()]
        },
    );
    refused(
        "the suite s declares the output \"*.txt\" with a decl.InputsFunc, and the pattern matches error.txt, whose ranges come from the project's Positions or the whole input view, never from a function. State decl.AllInputs, or change the pattern so it doesn't match error.txt and declare error.txt on its own, with decl.FromPositions or decl.AllInputs.",
        || {
            let mut s = suite::<Sheet>("s");
            s.outputs = vec![output("*.txt", func())];
            vec![s.into()]
        },
    );
    refused(
        "the converter layout declares the product file \"grid/*\" with Inputs: decl.FromPositions, and Positions finds where an error points, which a product file never holds. Give it a decl.InputsFunc or decl.AllInputs.",
        || {
            let mut l = file_converter("layout");
            l.product = vec![output("grid/*", Some(Inputs::FromPositions))];
            vec![own([l.into()]).into()]
        },
    );
}

#[test]
fn test_names() {
    for reserved in ["variant", "perturbation"] {
        refused(
            &format!(
                "the suite name {reserved} is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the suite."
            ),
            || {
                vec![
                    Suite::<Sheet> {
                        name: Name::parse(reserved).unwrap(),
                        ..suite("x")
                    }
                    .into(),
                ]
            },
        );
    }
    refused(
        "the converter name variant is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the converter.",
        || {
            vec![
                own([Converter {
                    name: Name::new("variant"),
                    ..stage("x")
                }
                .into()])
                .into(),
            ]
        },
    );
    refused(
        &format!(
            "two tests are named s: the suite s, over {SHEET}, and the suite s, over alloc::string::String. Test names are unique; rename one."
        ),
        || vec![suite::<Sheet>("s").into(), suite::<String>("s").into()],
    );
    refused(
        &format!(
            "two tests are named parse: the converter parse, from {SHEET} to alloc::string::String, and the suite parse, over the raw input views of testdata/raw/. Test names are unique; rename one."
        ),
        || {
            vec![
                r#use([stage("parse").into()]).into(),
                suite::<View>("parse").raw(Name::new("raw")).into(),
            ]
        },
    );
    refused(
        &format!(
            "two tests are named parse: the converter parse, from {SHEET} to alloc::string::String, and the file converter parse, from {SHEET} to {GRID}. Test names are unique; rename one."
        ),
        || {
            vec![
                own([stage("parse").into()]).into(),
                own([file_converter("parse").into()]).into(),
            ]
        },
    );
}

#[test]
fn converters() {
    refused(
        "the file converter layout declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs.",
        || {
            vec![
                own([FileConverter {
                    product: Vec::new(),
                    ..file_converter("layout")
                }
                .into()])
                .into(),
            ]
        },
    );
    for (pattern, why) in [
        (
            "[",
            "which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.",
        ),
        (
            "g",
            "which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.",
        ),
        (
            "params/*",
            "in the tree params, which every input view reserves. Fix the pattern.",
        ),
    ] {
        refused(
            &format!(
                "the converter layout declares a product file with the pattern {pattern:?}, {why}"
            ),
            || {
                let mut l = file_converter("layout");
                l.product = vec![output(pattern, Some(Inputs::All))];
                vec![own([l.into()]).into()]
            },
        );
    }
    refused(
        "the converter parse declares the output stdout.txt, which a converter never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration.",
        || {
            let mut l = stage("parse");
            l.outputs = vec![output("stdout.txt", Some(Inputs::All))];
            vec![own([l.into()]).into()]
        },
    );
    refused(
        "the converter layout declares the output stdout.txt, which a converter never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration.",
        || {
            let mut l = file_converter("layout");
            l.outputs = vec![output("stdout.txt", Some(Inputs::All))];
            vec![own([l.into()]).into()]
        },
    );
    refused(
        "the converter parse is given to hypercase.Own twice. Own it once.",
        || vec![own([stage("parse").into(), stage("parse").into()]).into()],
    );
    refused(
        "the converter parse is given to hypercase.Use twice. Use it once.",
        || vec![r#use([stage("parse").into(), stage("parse").into()]).into()],
    );
    refused(
        "the converter parse is given to both hypercase.Own and hypercase.Use. A package owns a converter, or only uses it: pass it to one.",
        || {
            vec![
                r#use([stage("parse").into()]).into(),
                own([stage("parse").into()]).into(),
            ]
        },
    );
}

/// A value converter whose product is a registered corpus type is refused
/// with Go's message for a hypercase.Converter whose product is shaped as a
/// corpus type, whichever is registered first: Rust can't tell a type's
/// shape, so a type the package registers as a corpus type is the one it
/// refuses.
#[test]
fn a_value_converter_to_a_corpus_type() {
    let to_sheet = || Converter::<String, Sheet> {
        name: Name::new("parse"),
        description: "Reads it.".to_owned(),
        outputs: Vec::new(),
        run: Arc::new(|_, _| panic!("never run")),
    };
    let want = format!(
        "the converter parse is a hypercase.Converter, and its product, {SHEET}, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileConverter, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper."
    );
    refused(&want, || {
        vec![sheet_type().into(), own([to_sheet().into()]).into()]
    });
    refused(&want, || {
        vec![r#use([to_sheet().into()]).into(), sheet_type().into()]
    });
}

#[test]
fn corpus_types() {
    refused(
        &format!(
            "the corpus type {SHEET} declares the directory checks, a name reserved for corpus checks' findings. Name another directory."
        ),
        || {
            vec![
                Type::<Sheet> {
                    dir: Name::new("checks"),
                    ..sheet_type()
                }
                .into(),
            ]
        },
    );
    refused(
        &format!(
            "the corpus type {SHEET} declares the directory hypercase, a name reserved for the repository's registries. Name another directory."
        ),
        || {
            vec![
                Type::<Sheet> {
                    dir: Name::new("hypercase"),
                    ..sheet_type()
                }
                .into(),
            ]
        },
    );
    refused(
        &format!("the corpus type {SHEET} is registered twice. Register it once."),
        || vec![sheet_type().into(), sheet_type().into()],
    );
    refused(
        &format!(
            "two corpus types declare the directory sheet: {SHEET} and {GRID}. An archive's directory gives its type; declare another directory for one of them."
        ),
        || {
            vec![
                sheet_type().into(),
                Type::<Grid> {
                    dir: Name::new("sheet"),
                    description: "A grid.".to_owned(),
                    perturbations: Vec::new(),
                }
                .into(),
            ]
        },
    );
    refused(
        &format!(
            "the corpus type {SHEET} is declared twice, with the directories sheet and other. A corpus type has one directory; register one declaration."
        ),
        || {
            vec![
                sheet_type().into(),
                Type::<Sheet> {
                    dir: Name::new("other"),
                    ..sheet_type()
                }
                .into(),
            ]
        },
    );
}

#[test]
fn perturbations() {
    let with = |trs: Vec<Perturbation<Sheet>>| -> Vec<Item> {
        vec![
            Type {
                perturbations: trs,
                ..sheet_type()
            }
            .into(),
        ]
    };
    refused(
        &format!(
            "the corpus type {SHEET} lists two perturbations named t. Perturbation names are unique per corpus type; rename one."
        ),
        || with(vec![perturbation("t"), perturbation("t")]),
    );
    refused(
        &format!(
            "the perturbation t, of the corpus type {SHEET}, has no Jenny. Give it the jenny that makes its variant's input view from the base's."
        ),
        || {
            with(vec![Perturbation {
                jenny: Jenny::default(),
                ..perturbation("t")
            }])
        },
    );
    refused(
        "the perturbation t gives circular twice. List each flaw once.",
        || {
            with(vec![Perturbation {
                gives: vec![flaw("circular"), flaw("circular")],
                ..perturbation("t")
            }])
        },
    );
    refused(
        "the perturbation t keeps circular twice. List each flaw once.",
        || {
            with(vec![Perturbation {
                keeps: vec![flaw("circular"), flaw("circular")],
                ..perturbation("t")
            }])
        },
    );
    refused(
        "the perturbation t both gives and keeps circular. Every variant has a flaw the perturbation gives: list it in Gives alone.",
        || {
            with(vec![Perturbation {
                gives: vec![flaw("circular")],
                keeps: vec![flaw("circular")],
                ..perturbation("t")
            }])
        },
    );
    refused(
        "the perturbation t is given to hypercase.Own twice. Own it once.",
        || vec![own([perturbation("t").into(), perturbation("t").into()]).into()],
    );
}

#[test]
fn options_and_checks() {
    refused(
        "Register was given hypercase.Root a second time, with \"b\". A package has one corpus root; pass it once.",
        || vec![root("a").into(), root("b").into()],
    );
    // Go checks for a second corpus root before the path's form.
    refused(
        "Register was given hypercase.Root a second time, with \"/b\". A package has one corpus root; pass it once.",
        || vec![root("a").into(), root("/b").into()],
    );
    for bad in ["/abs", "a/", "", "./a", "a/../b"] {
        refused(
            &format!(
                "hypercase.Root was given {bad:?}, which is not a clean slash path relative to the workspace root, such as walkthrough/step05, or .. for the directory above it. Pass the corpus root's path."
            ),
            || vec![root(bad).into()],
        );
    }
    refused(
        "Register was given hypercase.RootPackage a second time. Register the root-package check once.",
        || vec![root_package().into(), root_package().into()],
    );
    refused(
        "two corpus checks are named tidy. Check names are unique per package; rename one.",
        || vec![check("tidy").into(), own([check("tidy").into()]).into()],
    );
}
