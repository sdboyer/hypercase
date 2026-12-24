// Ported from github.com/sdboyer/hypercase/internal/registry/declared_test.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use jenny::quote::quote;

use super::{
    Declared, DeclaredFailure, Disagreement, NameKind, TestEntry, name_kind_of, read_declared,
};
use crate::archive::{TestId, View};
use crate::internal::registry::{
    Check, Converter, Flaw, INPUTS_ALL, INPUTS_FUNC, NAME, Output, Path, Perturbation, Property,
    RAW_INPUT, Registry, Suite, Type, TypeName,
};
use crate::internal::root::{CorpusRoot, Pkg, parse_corpus_root, parse_pkg};
use crate::toolchain::LANG;

/// A language other than Go, whose registries sit beside Go's in one corpus
/// root: this port's. Go: rust.
const RUST: &str = LANG.rust;

/// A workspace whose corpus root, the workspace root, has five registries,
/// in packages whose order as root::packages walks them is ., a, a-b, r and
/// z, where a path sort would put a-b before a: four in Go and one, r's, in
/// Rust. A sixth records another corpus root. Each is in a package with
/// tests. Go: declaredTree.
///
///   - . owns the suite calc and the converter parse over the sheet corpus,
///     and the perturbation upper in Go, and lists the flaw circular and the
///     property loops.
///   - a uses parse, as . declares it, and the file converter import, from
///     sheet, and lists circular too, and sheet's type, whose perturbation
///     it doesn't own.
///   - a-b uses import from the csv corpus, whose type it declares.
///   - r, in Rust, owns a suite named calc and a converter named parse over
///     the corpus sheet, whose type it declares, by its Rust path, m::Sheet,
///     and owns its perturbation upper in Rust. parse makes the type named
///     Graph, which Go's parse makes by pointer, *example.com/m.Graph, and
///     Rust's by value, m::Graph. r declares the corpus grid too, of the
///     type m::Grid, whose perturbation upper it owns.
///   - z declares the corpus loose, of a suite over the raw input view.
struct DeclaredTree {
    dot: Registry,
    a: Registry,
    ab: Registry,
    r: Registry,
    z: Registry,
    other: Registry,
}

/// Strings of `s`.
fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|&x| x.to_owned()).collect()
}

/// A type of a name and a path.
fn tn(name: &str, path: &str) -> TypeName {
    TypeName {
        name: name.to_owned(),
        path: path.to_owned(),
    }
}

/// The path from `corpus` with no converters.
fn from(corpus: &str) -> Vec<Path> {
    vec![Path {
        corpus: corpus.to_owned(),
        converters: Vec::new(),
    }]
}

/// Go: newDeclaredTree.
fn new_declared_tree() -> DeclaredTree {
    let sheet = Type {
        dir: "sheet".to_owned(),
        description: "A sheet.".to_owned(),
        r#type: tn("Sheet", "example.com/m.Sheet"),
        perturbations: vec![Perturbation {
            name: "upper".to_owned(),
            description: "Uppercases.".to_owned(),
            gives: Vec::new(),
            keeps: strs(&["circular"]),
            probe: true,
            owned: false,
        }],
    };
    let owned = |t: &Type| {
        let mut t = t.clone();
        t.perturbations[0].owned = true;
        t
    };
    let csv = Type {
        dir: "csv".to_owned(),
        description: "A CSV.".to_owned(),
        r#type: tn("CSV", "example.com/m.CSV"),
        perturbations: Vec::new(),
    };
    let stdout = vec![Output {
        pattern: "stdout.txt".to_owned(),
        description: "What it prints.".to_owned(),
        inputs: INPUTS_ALL.to_owned(),
    }];
    let parse = Converter {
        name: "parse".to_owned(),
        description: "Parses.".to_owned(),
        input: tn("Sheet", "example.com/m.Sheet"),
        product: tn("Graph", "*example.com/m.Graph"),
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        outputs: stdout.clone(),
        ..Converter::default()
    };
    let owned_parse = Converter {
        owned: true,
        ..parse.clone()
    };
    let mut rust_parse = owned_parse.clone();
    rust_parse.input.path = "m::Sheet".to_owned();
    rust_parse.product.path = "m::Graph".to_owned();
    let importer = Converter {
        name: "import".to_owned(),
        description: "Imports a CSV.".to_owned(),
        input: tn("CSV", "example.com/m.CSV"),
        product: tn("Sheet", "example.com/m.Sheet"),
        file: true,
        outputs: stdout.clone(),
        product_files: vec![Output {
            pattern: "sheet/*".to_owned(),
            description: "A cell.".to_owned(),
            inputs: INPUTS_FUNC.to_owned(),
        }],
        ..Converter::default()
    };
    let from_sheet = Converter {
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        ..importer.clone()
    };
    let from_csv = Converter {
        corpora: strs(&["csv"]),
        paths: from("csv"),
        ..importer
    };
    let calc = Suite {
        name: "calc".to_owned(),
        description: "Runs calc.".to_owned(),
        consumes: tn("Sheet", "example.com/m.Sheet"),
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        probe: Some(false),
        outputs: stdout.clone(),
        classifier: None,
    };
    let base = |l: &str, dir: &str| Registry {
        lang: l.to_owned(),
        harness: parse_pkg(dir).unwrap_or_else(|err| panic!("{err}")),
        test_files: vec!["tests/x.rs".to_owned()],
        update_var: "M_UPDATE_GOLDEN".to_owned(),
        corpus_root: CorpusRoot::workspace_root(),
        checks: Some(Vec::<Check>::new()),
        ..Registry::default()
    };
    let mut tr = DeclaredTree {
        dot: base(LANG.go, "."),
        a: base(LANG.go, "a"),
        ab: base(LANG.go, "a-b"),
        r: base(RUST, "r"),
        z: base(LANG.go, "z"),
        other: base(LANG.go, "other"),
    };
    tr.dot.root_package = true;
    tr.dot.flaws = vec![flaw("circular", "A loop.")];
    tr.dot.properties = vec![Property {
        name: "loops".to_owned(),
        description: "It loops.".to_owned(),
    }];
    tr.dot.types = vec![owned(&sheet)];
    let mut rust_sheet = owned(&sheet);
    rust_sheet.r#type.path = "m::Sheet".to_owned();
    tr.dot.suites = vec![calc.clone()];
    tr.dot.converters = vec![owned_parse];
    tr.a.flaws = vec![flaw("circular", "A loop.")];
    tr.a.types = vec![sheet];
    tr.a.converters = vec![parse, from_sheet];
    tr.ab.types = vec![csv];
    tr.ab.converters = vec![from_csv];
    let grid = Type {
        dir: "grid".to_owned(),
        description: "A grid.".to_owned(),
        r#type: tn("Grid", "m::Grid"),
        perturbations: vec![Perturbation {
            name: "upper".to_owned(),
            description: "Uppercases.".to_owned(),
            gives: Vec::new(),
            keeps: Vec::new(),
            probe: true,
            owned: false,
        }],
    };
    tr.r.types = vec![owned(&grid), rust_sheet];
    let mut rust_calc = calc;
    rust_calc.consumes.path = "m::Sheet".to_owned();
    tr.r.suites = vec![rust_calc];
    tr.r.converters = vec![rust_parse];
    tr.z.suites = vec![Suite {
        name: "tally".to_owned(),
        description: "Tallies.".to_owned(),
        consumes: tn(RAW_INPUT, "io/fs.FS"),
        corpora: strs(&["loose"]),
        paths: from("loose"),
        probe: Some(false),
        outputs: stdout,
        classifier: None,
    }];
    tr.other.corpus_root = parse_corpus_root("other").expect("other is a corpus root");
    tr
}

/// A flaw of a name and a description.
fn flaw(name: &str, description: &str) -> Flaw {
    Flaw {
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

impl DeclaredTree {
    /// The tree's workspace: each registry in a package with tests, a
    /// manifest and a `tests/*.rs` file, where Go's has a `_test.go` file.
    /// Go: fsys.
    fn fsys(&self) -> View {
        let mut files = BTreeMap::new();
        files.insert("Cargo.toml".to_owned(), b"[workspace]\n".to_vec());
        for (dir, r) in [
            (".", &self.dot),
            ("a", &self.a),
            ("a-b", &self.ab),
            ("r", &self.r),
            ("z", &self.z),
            ("other", &self.other),
        ] {
            let pre = if dir == "." {
                String::new()
            } else {
                files.insert(format!("{dir}/Cargo.toml"), b"[package]\n".to_vec());
                format!("{dir}/")
            };
            files.insert(format!("{pre}tests/x.rs"), Vec::new());
            files.insert(format!("{pre}testdata/{NAME}"), r.marshal());
        }
        View::new(files)
    }

    /// The tree's registries, merged, or what refuses them.
    fn declared(&self) -> Result<Declared, DeclaredFailure> {
        read_declared(&self.fsys(), &CorpusRoot::workspace_root())
    }
}

/// The directories of packages.
fn dirs_of(ps: &[Pkg]) -> Vec<&str> {
    ps.iter().map(Pkg::dir).collect()
}

/// TestDeclare: the registries of a corpus root merge into one Declared, in
/// one order: the registries, and the packages of each entry, in their
/// packages' order, as root::packages walks them, and every other list
/// sorted by its key. A test is keyed by its name and the language of its
/// registry, so a Go suite and a Rust suite of one name are two tests, and
/// a perturbation's variant is keyed by language too, as
/// perturbation/upper/rust. A Go and a Rust registry that declare one
/// corpus directory, by types of one name, declare one corpus, whose type
/// is the first registry's. A converter that packages only use takes its
/// entry from its first user, and runs over every user's corpora, by every
/// user's paths. Each type the registries name is listed once, by its name,
/// with its path in each language that names it: Go's parse makes Graph by
/// pointer and Rust's by value, and both make Graph.
#[test]
fn test_declare() {
    let d = new_declared_tree()
        .declared()
        .unwrap_or_else(|f| panic!("{f:?}"));
    let regs: Vec<&str> = d.regs.iter().map(|g| g.package.dir()).collect();
    assert_eq!(regs, [".", "a", "a-b", "r", "z"], "the registries");
    let others: Vec<&str> = d.others.iter().map(CorpusRoot::as_str).collect();
    assert!(
        d.update_var == "M_UPDATE_GOLDEN"
            && d.root == CorpusRoot::workspace_root()
            && others == ["other"],
        "the update variable is {:?}, the root {} and the others {others:?}",
        d.update_var,
        d.root
    );

    let flaws: Vec<String> = d
        .flaws
        .iter()
        .map(|f| {
            format!(
                "{} {} {:?}",
                f.entry.name,
                quote(&f.entry.description),
                dirs_of(&f.packages)
            )
        })
        .collect();
    assert_eq!(flaws, [r#"circular "A loop." [".", "a"]"#], "the flaws");
    assert!(
        d.flaw("circular")
            .is_some_and(|f| f.description == "A loop."),
        "flaw(circular) = {:?}",
        d.flaw("circular")
    );
    assert!(
        d.flaw("dangling").is_none(),
        "flaw(dangling) finds a flaw no registry lists"
    );
    assert!(
        d.property("loops")
            .is_some_and(|p| p.description == "It loops.")
            && d.properties.len() == 1
            && dirs_of(&d.properties[0].packages) == ["."],
        "the properties are {:?}",
        d.properties
    );

    let mut corpora = Vec::new();
    for (i, c) in d.corpora.iter().enumerate() {
        let mut s = format!("{} {:?}", c.dir, dirs_of(&c.packages));
        if let Some(t) = &c.r#type {
            s += &format!(" {}", t.r#type.path);
            if !t.perturbations.is_empty() {
                s += " with perturbations";
            }
        }
        for p in &c.perturbations {
            s += &format!(
                "; {}, {}, owned by {}",
                p.id,
                quote(&p.entry.description),
                p.owner.dir()
            );
        }
        corpora.push(s);
        assert!(
            d.corpus(&c.dir)
                .is_some_and(|x| std::ptr::eq(x, &d.corpora[i])),
            "corpus({}) isn't the corpus listed",
            c.dir
        );
    }
    let want = [
        r#"csv ["a-b"] example.com/m.CSV"#,
        r#"grid ["r"] m::Grid; perturbation/upper/rust, "Uppercases.", owned by r"#,
        r#"loose ["z"]"#,
        r#"sheet [".", "a", "r"] example.com/m.Sheet; perturbation/upper/go, "Uppercases.", owned by .; perturbation/upper/rust, "Uppercases.", owned by r"#,
    ];
    assert!(
        corpora == want,
        "the corpora are\n{}\nwant\n{}",
        corpora.join("\n"),
        want.join("\n")
    );
    assert!(
        d.corpus("gone").is_none(),
        "corpus(gone) finds a corpus no registry declares"
    );

    let mut tests = Vec::new();
    for (i, c) in d.tests.iter().enumerate() {
        let owner = match &c.owner {
            Some(g) => format!("owned by {}", g.package.dir()),
            None => "no owner".to_owned(),
        };
        let uses: Vec<&str> = c.uses.iter().map(|u| u.reg.package.dir()).collect();
        let paths: Vec<String> = c
            .paths()
            .iter()
            .map(|p| format!("{}:{}", p.corpus, p.converters.join(",")))
            .collect();
        let (kind, desc) = match &c.entry {
            TestEntry::Suite(s) => ("suite", s.description.clone()),
            TestEntry::Converter(l) => (
                "converter",
                format!("{} over {:?}", l.description, l.corpora),
            ),
        };
        tests.push(format!(
            "{} {kind}, {owner}, used by {uses:?}, {desc}, over {:?} by {paths:?}",
            c.id,
            c.corpora()
        ));
        assert!(
            d.test(&c.id).is_some_and(|x| std::ptr::eq(x, &d.tests[i])),
            "test({}) isn't the test listed",
            c.id
        );
    }
    let want = [
        r#"calc/go suite, owned by ., used by [], Runs calc., over ["sheet"] by ["sheet:"]"#,
        r#"calc/rust suite, owned by r, used by [], Runs calc., over ["sheet"] by ["sheet:"]"#,
        r#"import/go converter, no owner, used by ["a", "a-b"], Imports a CSV. over ["sheet"], over ["csv", "sheet"] by ["csv:", "sheet:"]"#,
        r#"parse/go converter, owned by ., used by ["a"], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]"#,
        r#"parse/rust converter, owned by r, used by [], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]"#,
        r#"tally/go suite, owned by z, used by [], Tallies., over ["loose"] by ["loose:"]"#,
    ];
    assert!(
        tests == want,
        "the tests are\n{}\nwant\n{}",
        tests.join("\n"),
        want.join("\n")
    );
    assert!(
        d.test(&TestId::new("calc", "c")).is_none(),
        "test(calc/c) finds a test no registry lists"
    );

    let owned: Vec<String> = d.owned("sheet").iter().map(|c| c.id.to_string()).collect();
    let want = ["calc/go", "calc/rust", "parse/go", "parse/rust"];
    assert!(
        owned == want && d.owned("csv").is_empty() && d.owned("grid").is_empty(),
        "the tests owned over sheet are {owned:?}, want {want:?}, and over csv {:?} and grid {:?}, want none",
        d.owned("csv"),
        d.owned("grid")
    );
    let go = |name: &str| TestId::new(name, LANG.go);
    for (dir, want) in [
        (
            "sheet",
            BTreeMap::from([
                (go("calc"), false),
                (TestId::new("calc", RUST), false),
                (go("import"), true),
                (go("parse"), false),
                (TestId::new("parse", RUST), false),
            ]),
        ),
        ("grid", BTreeMap::new()),
        ("csv", BTreeMap::from([(go("import"), true)])),
        ("loose", BTreeMap::from([(go("tally"), false)])),
        ("gone", BTreeMap::new()),
    ] {
        assert_eq!(d.file_converters(dir), want, "file_converters({dir})");
    }

    let mut types = Vec::new();
    for n in &d.types {
        let mut s = n.name.clone();
        for p in &n.paths {
            s += &format!("; {}: {}", p.lang, p.path);
        }
        types.push(s);
        assert_eq!(d.paths(&n.name), n.paths, "paths({})", n.name);
    }
    let want = [
        "CSV; go: example.com/m.CSV",
        "Graph; go: *example.com/m.Graph; rust: m::Graph",
        "Grid; rust: m::Grid",
        "Sheet; go: example.com/m.Sheet; rust: m::Sheet",
        "fs.FS; go: io/fs.FS",
    ];
    assert!(
        types == want,
        "the types are\n{}\nwant\n{}",
        types.join("\n"),
        want.join("\n")
    );
    assert!(
        d.paths("Sheets").is_empty(),
        "paths(Sheets) finds a type no registry names"
    );
}

/// The fix of two entries that differ in the tree, whose registries record
/// the update variable M_UPDATE_GOLDEN.
const STALE: &str = "If they register one declaration already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.";

/// A case of test_declare_disagreements: an edit of the tree, and the start
/// of each disagreement it makes, in turn.
struct DisagreementCase {
    name: &'static str,
    edit: fn(&mut DeclaredTree),
    want: Vec<String>,
}

/// TestDeclareDisagreements: declare refuses registries that disagree, with
/// each disagreement, in the order it checks them, and what ends it: two
/// update variables, alone; a name that registries of one language give two
/// types, alone; a test, by its name and language, that more than one
/// package claims; a corpus directory with two types; a perturbation, in
/// one language, that no package of that language owns, or that two do; a
/// flaw's, or a property's, two entries; a converter's entries that differ;
/// and a test of one name whose languages name its types otherwise.
/// Registries of two languages disagree on none of their tests' other
/// fields, which are keyed by language, and on a corpus directory both
/// declare only by its type's name, its description, or the raw input view
/// in one of them alone. Each disagreement across languages names each
/// language's full path.
#[test]
fn test_declare_disagreements() {
    let cases = vec![
        DisagreementCase {
            name: "update variables",
            edit: |tr| {
                tr.a.update_var = own("A_UPDATE");
                tr.z.update_var = own("A_UPDATE");
                tr.dot.flaws[0].description = own("Another loop.");
            },
            want: vec![own(
                "they record different update variables: A_UPDATE, in a/testdata/hypercase.json and z/testdata/hypercase.json; M_UPDATE_GOLDEN, in testdata/hypercase.json, a-b/testdata/hypercase.json and r/testdata/hypercase.json.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.",
            )],
        },
        // Where no registry records an update variable, the fix names the
        // project's update, with no command, as strip does.
        DisagreementCase {
            name: "no update variable",
            edit: |tr| {
                for r in [&mut tr.dot, &mut tr.a, &mut tr.ab, &mut tr.r, &mut tr.z] {
                    r.update_var = String::new();
                }
                tr.z.suites[0].corpora = vec![own("csv")];
                tr.z.suites[0].paths = from("csv");
                tr.a.flaws[0].description = own("Another loop.");
            },
            want: vec![
                own(
                    "the corpus directory csv has two different corpus types:\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\n  ./z: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run the project's update over the whole workspace, which rewrites the registry of every package with tests.",
                ),
                own(
                    "the flaw circular has two different entries:\n  .: \"A loop.\"\n  ./a: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale: run the project's update over the whole workspace, which rewrites the registry of every package with tests.",
                ),
            ],
        },
        DisagreementCase {
            name: "a suite two packages own",
            edit: |tr| {
                let mut calc = tr.dot.suites[0].clone();
                calc.corpora = vec![own("loose")];
                calc.paths = from("loose");
                tr.z.suites.push(calc);
            },
            want: vec![own(
                "the test calc/go is owned by . and ./z, each as a suite. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the suites, or remove one.",
            )],
        },
        DisagreementCase {
            name: "a converter two packages own",
            edit: |tr| tr.a.converters[0].owned = true,
            want: vec![own(
                "the test parse/go is owned by . and ./a, each as a converter. Test names are unique per language per corpus root, and one package owns each test.\nRename one of the converters, or remove one. Of . and ./a, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.",
            )],
        },
        DisagreementCase {
            name: "a suite and the converter its users use",
            edit: |tr| {
                let mut tally = tr.z.suites[0].clone();
                tally.name = own("import");
                tr.z.suites.push(tally);
            },
            want: vec![own(
                "the test import/go is owned by ./z as a suite, and used by ./a and ./a-b, each as a converter. Converters share the suites' test names, which are unique per language per corpus root. No package owns the converter, and owning it would add a test of the name.\nRename the suite or the converter, or remove one. To remove the converter, drop it from hypercase.Use in every package that uses it.",
            )],
        },
        DisagreementCase {
            name: "two corpus types",
            edit: |tr| {
                tr.ab.types[0].dir = own("sheet");
                tr.ab.converters[0].corpora = vec![own("sheet")];
                tr.ab.converters[0].paths = from("sheet");
            },
            want: vec![format!(
                "the corpus directory sheet has two different corpus types:\n  . and ./a: Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. {STALE}"
            )],
        },
        DisagreementCase {
            name: "a corpus type and the raw input view",
            edit: |tr| {
                tr.z.suites[0].corpora = vec![own("csv")];
                tr.z.suites[0].paths = from("csv");
            },
            want: vec![own(
                "the corpus directory csv has two different corpus types:\n  ./a-b: CSV (example.com/m.CSV): \"A CSV.\"\n  ./z: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        // Across languages, a corpus directory's type has one name and one
        // description, and is the raw input view in every language or in
        // none.
        DisagreementCase {
            name: "a corpus type's names across languages",
            edit: |tr| tr.r.types[1].r#type = tn("Sheets", "m::Sheets"),
            want: vec![own(
                "the corpus directory sheet has corpus types of different names in different languages:\n  . and ./a, in go registries: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Sheets (m::Sheets)\nAn archive's directory gives its type, which every language names alike.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a corpus type's descriptions across languages",
            edit: |tr| tr.r.types[1].description = own("A sheet of formulas."),
            want: vec![own(
                "the corpus type Sheet, of testdata/sheet/, has different descriptions in different languages:\n  . and ./a, in go registries, as example.com/m.Sheet: \"A sheet.\"\n  ./r, in a rust registry, as m::Sheet: \"A sheet of formulas.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a corpus type and the raw input view across languages",
            edit: |tr| {
                tr.r.types.truncate(1);
                tr.r.suites.push(Suite {
                    name: own("count"),
                    description: own("Counts."),
                    consumes: tn(RAW_INPUT, "hypercase::archive::fs::View"),
                    corpora: strs(&["sheet"]),
                    paths: from("sheet"),
                    probe: Some(false),
                    outputs: Vec::new(),
                    classifier: None,
                });
            },
            want: vec![own(
                "the corpus directory sheet has two different corpus types:\n  . and ./a, in go registries: Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./r, in a rust registry: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        // A suite, or a converter, of one name in two languages names the
        // types it goes between alike in each. A type with no name of its
        // own is named by its language's spelling.
        DisagreementCase {
            name: "a suite's input across languages",
            edit: |tr| tr.r.suites[0].consumes = tn("Grid", "m::Grid"),
            want: vec![own(
                "the suite calc's input has different names in different languages:\n  ., in a go registry: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Grid (m::Grid)\nA test of one name is one test, which each language runs, so its input has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a converter's input and product across languages",
            edit: |tr| {
                tr.r.converters[0].input = tn("Grid", "m::Grid");
                for l in [&mut tr.dot.converters[0], &mut tr.a.converters[0]] {
                    l.product = tn("[]*Row", "[]*example.com/m.Row");
                }
                tr.r.converters[0].product = tn("Vec<Row>", "alloc::vec::Vec<m::Row>");
            },
            want: vec![
                own(
                    "the converter parse's input has different names in different languages:\n  ., in a go registry: Sheet (example.com/m.Sheet)\n  ./r, in a rust registry: Grid (m::Grid)\nA test of one name is one test, which each language runs, so its input has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
                ),
                own(
                    "the converter parse's product has different names in different languages:\n  ., in a go registry: []*Row ([]*example.com/m.Row)\n  ./r, in a rust registry: Vec<Row> (alloc::vec::Vec<m::Row>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
                ),
            ],
        },
        // Today's refusal of a type that the languages spell their own ways,
        // though each names it: Go's string and Rust's String, and Go's
        // interface Reader and Rust's trait object of it, dyn Reader. Names
        // are compared exactly, until hypercase#238 says otherwise.
        DisagreementCase {
            name: "a converter's product as Go's string and Rust's String",
            edit: |tr| {
                for l in [&mut tr.dot.converters[0], &mut tr.a.converters[0]] {
                    l.product = tn("string", "string");
                }
                tr.r.converters[0].product = tn("String", "alloc::string::String");
            },
            want: vec![own(
                "the converter parse's product has different names in different languages:\n  ., in a go registry: string (string)\n  ./r, in a rust registry: String (alloc::string::String)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a converter's product as Go's interface and Rust's trait object",
            edit: |tr| {
                for l in [&mut tr.dot.converters[0], &mut tr.a.converters[0]] {
                    l.product = tn("Reader", "io.Reader");
                }
                tr.r.converters[0].product = tn("dyn Reader", "dyn m::Reader");
            },
            want: vec![own(
                "the converter parse's product has different names in different languages:\n  ., in a go registry: Reader (io.Reader)\n  ./r, in a rust registry: dyn Reader (dyn m::Reader)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A type with no name of its own, such as a slice, is named by its language's spelling of it: declare a named type in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a converter's product as a generic type",
            edit: |tr| {
                for l in [&mut tr.dot.converters[0], &mut tr.a.converters[0]] {
                    l.product = tn("Pair[int,string]", "example.com/m.Pair[int,string]");
                }
                tr.r.converters[0].product =
                    tn("Pair<i64, String>", "m::Pair<i64, alloc::string::String>");
            },
            want: vec![own(
                "the converter parse's product has different names in different languages:\n  ., in a go registry: Pair[int,string] (example.com/m.Pair[int,string])\n  ./r, in a rust registry: Pair<i64, String> (m::Pair<i64, alloc::string::String>)\nA test of one name is one test, which each language runs, so its product has one name.\nName the type alike in every language: a registry names a type by its own name, without its package's path and through any pointer. A generic type is named with its type arguments, which each language spells its own way: declare a type that isn't generic in each language. If the code names it alike already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        // A test of one name is a suite in every language or a converter in
        // every one.
        DisagreementCase {
            name: "a suite in one language and a converter in another",
            edit: |tr| {
                let mut c = tr.r.converters[0].clone();
                c.name = own("calc");
                tr.r.suites = vec![];
                tr.r.converters.push(c);
            },
            want: vec![own(
                "the test calc is a suite in some languages and a converter in others:\n  ., in a go registry: a suite\n  ./r, in a rust registry: a converter\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.\nMake the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        // Registries of one language name one type by each name, and where
        // they name more, that is what declare gives.
        DisagreementCase {
            name: "a name of two types in one language",
            edit: |tr| {
                tr.z.types = vec![Type {
                    dir: own("book"),
                    description: own("A book."),
                    r#type: tn("Sheet", "example.com/n.Sheet"),
                    perturbations: Vec::new(),
                }];
                tr.a.flaws[0].description = own("Another loop.");
            },
            want: vec![own(
                "the name Sheet names different types in go registries:\n  ., ./a and ./a-b: example.com/m.Sheet\n  ./z: example.com/n.Sheet\nA registry names each type by its own name, without its package's path and through any pointer, as every language does, so a language has one type of each name.\nRename one of the types, or make them one type. If the code has one type of the name already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        DisagreementCase {
            name: "a perturbation no package owns",
            edit: |tr| tr.r.types[0].perturbations[0].owned = false,
            want: vec![own(
                "the perturbation upper/rust, of testdata/grid/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.\nGive it to hypercase.Own in one package that registers its corpus type.",
            )],
        },
        DisagreementCase {
            name: "a perturbation two packages of its language own",
            edit: |tr| tr.a.types[0].perturbations[0].owned = true,
            want: vec![own(
                "the perturbation upper/go, of testdata/sheet/, is owned by . and ./a. One package owns each perturbation.\nOwn it in one of them.",
            )],
        },
        DisagreementCase {
            name: "a flaw's entries",
            edit: |tr| {
                tr.a.flaws[0].description = own("Another loop.");
                tr.z.flaws = vec![flaw("circular", "A loop.")];
            },
            want: vec![format!(
                "the flaw circular has two different entries:\n  . and ./z: \"A loop.\"\n  ./a: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. {STALE}"
            )],
        },
        DisagreementCase {
            name: "a property's entries",
            edit: |tr| {
                tr.r.properties = vec![Property {
                    name: own("loops"),
                    description: own("It cycles."),
                }];
            },
            want: vec![format!(
                "the property loops has two different entries:\n  .: \"It loops.\"\n  ./r: \"It cycles.\"\nDeclare the property once, in a package the others import, and register that declaration. {STALE}"
            )],
        },
        DisagreementCase {
            name: "a converter's entries",
            edit: |tr| {
                tr.a.converters[0].description = own("Parses, as a says.");
                tr.ab.converters[0].file = false;
                tr.ab.converters[0].product_files = Vec::new();
            },
            want: vec![
                format!(
                    "the registries that own or use the converter import/go differ in file and productFiles:\n  file:\n    ./a: true\n    ./a-b: false\n  productFiles:\n    ./a: sheet/* \"A cell.\" (inputs: func)\n    ./a-b: none\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it. Declare the converter once, in a package the others import, and register that declaration. {STALE}"
                ),
                format!(
                    "the registries that own or use the converter parse/go differ in description:\n  description:\n    .: \"Parses.\"\n    ./a: \"Parses, as a says.\"\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does. Declare the converter once, in a package the others import, and register that declaration. {STALE}"
                ),
            ],
        },
        DisagreementCase {
            name: "each in turn",
            edit: |tr| {
                tr.a.converters[0].owned = true;
                tr.ab.types.push(Type {
                    dir: own("loose"),
                    description: own("Loose."),
                    r#type: tn("Loose", "example.com/m.Loose"),
                    perturbations: Vec::new(),
                });
                tr.r.types[0].perturbations[0].owned = false;
                tr.z.flaws = vec![flaw("circular", "Loops.")];
                tr.z.properties = vec![Property {
                    name: own("loops"),
                    description: own("Loops."),
                }];
            },
            want: vec![
                own("the test parse/go is owned by . and ./a, each as a converter."),
                own("the corpus directory loose has two different corpus types:"),
                own("the perturbation upper/rust, of testdata/grid/, is owned by no package"),
                own("the flaw circular has two different entries:"),
                own("the property loops has two different entries:"),
            ],
        },
    ];
    for tt in cases {
        let mut tr = new_declared_tree();
        (tt.edit)(&mut tr);
        let es = match tr.declared() {
            Err(DeclaredFailure::Disagree(es)) => es,
            got => panic!(
                "{}: read_declared gave {got:?}, want the disagreements alone",
                tt.name
            ),
        };
        let got: Vec<String> = es.0.iter().map(Disagreement::to_string).collect();
        assert!(
            got.len() == tt.want.len(),
            "{}: the disagreements are\n{}\nwant {}:\n{}",
            tt.name,
            got.join("\n\n"),
            tt.want.len(),
            tt.want.join("\n\n")
        );
        for (i, w) in tt.want.iter().enumerate() {
            assert!(
                got[i].starts_with(w.as_str()),
                "{}: disagreement {i} is\n{}\nwant one that starts\n{w}",
                tt.name,
                got[i]
            );
            let e = &es.0[i];
            assert!(
                got[i] == format!("{}\n{}", e.fact, e.fix)
                    && !e.fact.is_empty()
                    && !e.fix.is_empty(),
                "{}: disagreement {i}'s fact {:?} and fix {:?} aren't what it says, {:?}",
                tt.name,
                e.fact,
                e.fix,
                got[i]
            );
        }
        assert_eq!(
            es.to_string(),
            got.join("\n"),
            "{}: the disagreements say each in turn",
            tt.name
        );
    }
}

/// An owned string.
fn own(x: &str) -> String {
    x.to_owned()
}

/// A type's own name, in any language, is an identifier, a generic type's
/// name with its type arguments, or the spelling of a type with no name of
/// its own. An identifier's characters are ASCII letters, digits and
/// underscores, and any that isn't ASCII, as a letter or a mark of another
/// script. Go's `map[` starts a map, not a generic type's arguments. Go:
/// TestNameKindOf.
#[test]
fn test_name_kind_of() {
    for (name, want) in [
        ("Sheet", NameKind::Ident),
        ("string", NameKind::Ident),
        ("String", NameKind::Ident),
        ("क्षRow", NameKind::Ident),
        ("a‿b", NameKind::Ident),
        ("Pair[int,string]", NameKind::Generic),
        ("Pair<i64, String>", NameKind::Generic),
        ("Vec<Row>", NameKind::Generic),
        ("map<Row>", NameKind::Generic),
        ("[]*Row", NameKind::Unnamed),
        ("[3]Row", NameKind::Unnamed),
        ("map[string]*Template", NameKind::Unnamed),
        ("func(int) string", NameKind::Unnamed),
        ("<-chan Row", NameKind::Unnamed),
        ("(Row, Col)", NameKind::Unnamed),
        ("dyn Reader", NameKind::Unnamed),
        ("fn(u8) -> u8", NameKind::Unnamed),
    ] {
        let got = name_kind_of(name);
        assert!(
            got == want,
            "name_kind_of({name:?}) = {got:?}, want {want:?}"
        );
    }
}
