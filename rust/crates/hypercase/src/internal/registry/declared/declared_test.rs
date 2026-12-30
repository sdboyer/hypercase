// Ported from github.com/sdboyer/hypercase/internal/registry/declared_test.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::quote::quote;

use super::{
    Declared, DeclaredFailure, Disagreement, RootCheckError, TestEntry, TypeNode, read_declared,
};
use crate::archive::{TestId, View};
use crate::internal::registry::{
    Check, Converter, Flaw, INPUTS_ALL, INPUTS_FUNC, Output, Path, Perturbation, Property,
    RAW_INPUT, Reg, Registry, Suite, Type, TypeName, Update, path_of, updates,
};
use crate::internal::root::{harness_of, parse_repo_dir, top_dir};
use crate::toolchain::LANG;

/// A language other than Go, whose registries sit beside Go's in one corpus
/// root: this port's. Go: rust.
const RUST: &str = LANG.rust;

/// A corpus root with five registries, of harnesses whose order, as
/// root::compare_harness orders them, is ., a, a-b, r and z, where a sort
/// of their files' names would put a-b before a: four in Go and one, r's,
/// in Rust. Each harness has a `tests/x.rs` file. Go: declaredTree.
///
///   - . owns the suite calc and the converter parse over the sheet corpus,
///     and the perturbation upper in Go, and lists the flaw circular and the
///     property loops.
///   - a uses parse, as . declares it, and the file converter import, from
///     sheet, and lists circular too, and sheet's type, whose perturbation
///     it doesn't own.
///   - a-b uses import from the csv corpus, whose type it declares.
///   - r, in Rust, owns a suite named calc over the corpus grid, whose type
///     it declares, named as Rust names a type, m::Grid, and owns grid's
///     perturbation upper.
///   - z declares the corpus loose, of a suite over the raw input view.
///
/// Each Go registry records [`go_update`], and r's records
/// [`rust_update`]. `dot_rust`, where a test gives one, is a Rust registry
/// of ., beside Go's. Go: dotRust.
struct DeclaredTree {
    dot: Registry,
    a: Registry,
    ab: Registry,
    r: Registry,
    z: Registry,
    dot_rust: Option<Registry>,
}

/// The update the tree's Go registries record, run at the repository's
/// top, where the module root is. Go: goUpdate.
fn go_update() -> Update {
    Update {
        dir: top_dir(),
        command: "M_UPDATE_GOLDEN=1 go test ./...".to_owned(),
    }
}

/// The update the tree's Rust registries record, run at the repository's
/// top, where the workspace root is. Go: rustUpdate.
fn rust_update() -> Update {
    Update {
        dir: top_dir(),
        command: "M_UPDATE_GOLDEN=1 cargo test --workspace".to_owned(),
    }
}

/// Strings of `s`.
fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|&x| x.to_owned()).collect()
}

/// A type as a registry records it, by its spelling and its path.
fn type_name(spelling: &str, path: &str) -> TypeName {
    TypeName {
        spelling: spelling.to_owned(),
        path: path.to_owned(),
    }
}

/// The raw input view as a suite's input records it in Go. Go: rawGo.
fn raw_go() -> TypeName {
    type_name(RAW_INPUT, "io/fs.FS")
}

/// The raw input view as a suite's input records it in Rust. Go: rawRust.
fn raw_rust() -> TypeName {
    type_name(RAW_INPUT, "hypercase::archive::fs::View")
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
        r#type: type_name("m.Sheet", "example.com/m.Sheet"),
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
        r#type: type_name("m.CSV", "example.com/m.CSV"),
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
        input: type_name("m.Sheet", "example.com/m.Sheet"),
        product: type_name("m.Graph", "example.com/m.Graph"),
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        outputs: stdout.clone(),
        ..Converter::default()
    };
    let owned_parse = Converter {
        owned: true,
        ..parse.clone()
    };
    let importer = Converter {
        name: "import".to_owned(),
        description: "Imports a CSV.".to_owned(),
        input: type_name("m.CSV", "example.com/m.CSV"),
        product: type_name("m.Sheet", "example.com/m.Sheet"),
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
        consumes: type_name("m.Sheet", "example.com/m.Sheet"),
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        probe: Some(false),
        outputs: stdout.clone(),
        classifier: None,
    };
    let base = || Registry {
        corpus_root: top_dir(),
        test_files: vec!["tests/x.rs".to_owned()],
        update: go_update(),
        checks: Some(Vec::<Check>::new()),
        ..Registry::default()
    };
    let mut tr = DeclaredTree {
        dot: base(),
        a: base(),
        ab: base(),
        r: base(),
        z: base(),
        dot_rust: None,
    };
    tr.r.update = rust_update();
    tr.dot.root_package = true;
    tr.dot.flaws = vec![flaw("circular", "A loop.")];
    tr.dot.properties = vec![Property {
        name: "loops".to_owned(),
        description: "It loops.".to_owned(),
    }];
    tr.dot.types = vec![owned(&sheet)];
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
        r#type: type_name("m::Grid", "m::Grid"),
        perturbations: vec![Perturbation {
            name: "upper".to_owned(),
            description: "Uppercases.".to_owned(),
            gives: Vec::new(),
            keeps: Vec::new(),
            probe: true,
            owned: false,
        }],
    };
    tr.r.types = vec![owned(&grid)];
    tr.r.suites = vec![Suite {
        consumes: type_name("m::Grid", "m::Grid"),
        corpora: strs(&["grid"]),
        paths: from("grid"),
        ..calc
    }];
    tr.z.suites = vec![Suite {
        name: "tally".to_owned(),
        description: "Tallies.".to_owned(),
        consumes: raw_go(),
        corpora: strs(&["loose"]),
        paths: from("loose"),
        probe: Some(false),
        outputs: stdout,
        classifier: None,
    }];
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
    /// The tree, whose root is the repository's top, and the corpus root,
    /// the registries' packages in ., a, a-b, r and z: each package's
    /// registry, and its `tests/x.rs` file, where Go's has a `_test.go`
    /// file. Go: fsys.
    fn fsys(&self) -> View {
        let mut files = BTreeMap::new();
        for (lang, dir, r) in [
            (LANG.go, ".", &self.dot),
            (LANG.go, "a", &self.a),
            (LANG.go, "a-b", &self.ab),
            (RUST, "r", &self.r),
            (LANG.go, "z", &self.z),
        ] {
            files.insert(jenny::fs::join(&[dir, "tests/x.rs"]), Vec::new());
            let pkg = parse_repo_dir(dir).unwrap_or_else(|err| panic!("{err}"));
            files.insert(path_of(lang, &pkg), r.marshal());
        }
        if let Some(r) = &self.dot_rust {
            files.insert(path_of(RUST, &top_dir()), r.marshal());
        }
        View::new(files)
    }

    /// The tree's registries, merged, or what refuses them.
    fn declared(&self) -> Result<Declared, DeclaredFailure> {
        read_declared(&self.fsys(), &top_dir(), false)
    }
}

/// The packages of registries, each by its language and its harness's
/// directory, as "go a". Go: pkgsOf.
fn pkgs_of(regs: &[Reg]) -> Vec<String> {
    regs.iter()
        .map(|g| format!("{} {}", g.lang, g.package.dir()))
        .collect()
}

/// TestDeclare: the registries of a corpus root merge into one Declared, in
/// one order: the registries, and the packages of each entry, by harness,
/// as root::compare_harness orders them, and by language for one harness,
/// and every other list sorted by its key. Each entry gives its packages,
/// and a perturbation its owner, by language and harness. A test is keyed
/// by its name and the language of its registry, so a Go suite and a Rust
/// suite of one name are two tests, and a perturbation's variant is keyed by
/// language too, as perturbation/upper/rust. The Rust registry declares a
/// corpus directory of its own, grid, whose type its calc consumes, so the
/// name calc relates grid's type to sheet's, which Go's calc consumes: the
/// two are one type node, and the raw input view of loose is another. A
/// converter that packages only use takes its entry from its first user, and
/// runs over every user's corpora, by every user's paths.
#[test]
fn test_declare() {
    let d = new_declared_tree()
        .declared()
        .unwrap_or_else(|f| panic!("{f:?}"));
    let regs: Vec<String> = d
        .regs
        .iter()
        .map(|g| format!("{} {}", g.lang, g.package.dir()))
        .collect();
    assert_eq!(
        regs,
        ["go .", "go a", "go a-b", "rust r", "go z"],
        "the registries"
    );
    assert_eq!(
        updates(&d.regs),
        [go_update(), rust_update()],
        "the updates the registries record"
    );

    let flaws: Vec<String> = d
        .flaws
        .iter()
        .map(|f| {
            format!(
                "{} {} {:?}",
                f.entry.name,
                quote(&f.entry.description),
                pkgs_of(&f.packages)
            )
        })
        .collect();
    assert_eq!(
        flaws,
        [r#"circular "A loop." ["go .", "go a"]"#],
        "the flaws"
    );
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
            && pkgs_of(&d.properties[0].packages) == ["go ."],
        "the properties are {:?}",
        d.properties
    );

    let mut corpora = Vec::new();
    for (i, c) in d.corpora.iter().enumerate() {
        let mut s = format!("{} {:?}", c.dir, pkgs_of(&c.packages));
        for lt in &c.types {
            s += &format!(" {} {}", lt.lang, lt.r#type);
        }
        if !c.description.is_empty() {
            s += &format!(" {}", quote(&c.description));
        }
        for p in &c.perturbations {
            s += &format!(
                "; {}, {}, owned by {}",
                p.id,
                quote(&p.entry.description),
                pkgs_of(std::slice::from_ref(&p.owner))[0]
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
        r#"csv ["go a-b"] go m.CSV (example.com/m.CSV) "A CSV.""#,
        r#"grid ["rust r"] rust m::Grid (m::Grid) "A grid."; perturbation/upper/rust, "Uppercases.", owned by rust r"#,
        r#"loose ["go z"]"#,
        r#"sheet ["go .", "go a"] go m.Sheet (example.com/m.Sheet) "A sheet."; perturbation/upper/go, "Uppercases.", owned by go ."#,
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
        r#"calc/rust suite, owned by r, used by [], Runs calc., over ["grid"] by ["grid:"]"#,
        r#"import/go converter, no owner, used by ["a", "a-b"], Imports a CSV. over ["sheet"], over ["csv", "sheet"] by ["csv:", "sheet:"]"#,
        r#"parse/go converter, owned by ., used by ["a"], Parses. over ["sheet"], over ["sheet"] by ["sheet:"]"#,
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
    assert!(
        owned == ["calc/go", "parse/go"] && d.owned("csv").is_empty(),
        "the tests owned over sheet are {owned:?}, want [calc/go, parse/go], and over csv {:?}, want none",
        d.owned("csv")
    );
    let grid: Vec<&TestId> = d.owned("grid").iter().map(|c| &c.id).collect();
    assert!(
        grid == [&TestId::new("calc", RUST)],
        "the tests owned over grid are {grid:?}, want calc/rust alone"
    );
    let go = |name: &str| TestId::new(name, LANG.go);
    for (dir, want) in [
        (
            "sheet",
            BTreeMap::from([
                (go("calc"), false),
                (go("import"), true),
                (go("parse"), false),
            ]),
        ),
        ("grid", BTreeMap::from([(TestId::new("calc", RUST), false)])),
        ("csv", BTreeMap::from([(go("import"), true)])),
        ("loose", BTreeMap::from([(go("tally"), false)])),
        ("gone", BTreeMap::new()),
    ] {
        assert_eq!(d.file_converters(dir), want, "file_converters({dir})");
    }

    let types: Vec<String> = d.types.iter().map(node_of).collect();
    let want = [
        "go:example.com/m.CSV, go m.CSV (example.com/m.CSV)",
        "go:example.com/m.Graph, go m.Graph (example.com/m.Graph)",
        "go:example.com/m.Sheet, go m.Sheet (example.com/m.Sheet), rust m::Grid (m::Grid)",
        r#"raw:loose, raw of "loose", go raw (io/fs.FS)"#,
    ];
    assert!(
        types == want,
        "the type nodes are\n{}\nwant\n{}",
        types.join("\n"),
        want.join("\n")
    );
    let test = |name: &str, lang: &str| {
        d.test(&TestId::new(name, lang))
            .unwrap_or_else(|| panic!("the test {name}/{lang}"))
    };
    let corpus = |dir: &str| d.corpus(dir).unwrap_or_else(|| panic!("the corpus {dir}"));
    let product = |name: &str| {
        d.product_type(test(name, LANG.go))
            .unwrap_or_else(|| panic!("{name}/go's product"))
    };
    let corpus_type = |dir: &str| {
        d.corpus_type(corpus(dir))
            .unwrap_or_else(|| panic!("{dir}'s type"))
    };
    for (what, got, want) in [
        (
            "calc/go's input",
            d.input_type(test("calc", LANG.go)),
            "go:example.com/m.Sheet",
        ),
        (
            "calc/rust's input",
            d.input_type(test("calc", RUST)),
            "go:example.com/m.Sheet",
        ),
        (
            "import/go's input",
            d.input_type(test("import", LANG.go)),
            "go:example.com/m.CSV",
        ),
        (
            "import/go's product",
            product("import"),
            "go:example.com/m.Sheet",
        ),
        (
            "parse/go's product",
            product("parse"),
            "go:example.com/m.Graph",
        ),
        (
            "tally/go's input",
            d.input_type(test("tally", LANG.go)),
            "raw:loose",
        ),
        ("grid's type", corpus_type("grid"), "go:example.com/m.Sheet"),
        ("csv's type", corpus_type("csv"), "go:example.com/m.CSV"),
    ] {
        assert_eq!(got.id, want, "{what} is the node");
    }
    assert!(
        d.corpus_type(corpus("loose")).is_none(),
        "loose, the corpus of a suite over the raw input view, has a type node"
    );
}

/// A type node as a test compares it: its ID, the directory of a raw input
/// view, and its type in each language. Go: nodeOf.
fn node_of(n: &TypeNode) -> String {
    let mut s = n.id.clone();
    if n.raw {
        s += &format!(", raw of {}", quote(&n.corpus));
    }
    for lt in &n.types {
        s += &format!(", {} {}", lt.lang, lt.r#type);
    }
    s
}

/// A converter of a name, from one type to another, that a package owns.
fn converter(name: &str, input: TypeName, product: TypeName) -> Converter {
    Converter {
        name: own(name),
        description: own("Converts."),
        input,
        product,
        owned: true,
        ..Converter::default()
    }
}

/// A case of test_declare_relates: an edit of the tree, a test in both
/// languages whose product, or else input, is the node `want`.
struct RelateCase {
    name: &'static str,
    edit: fn(&mut DeclaredTree),
    test: &'static str,
    want: &'static str,
}

/// TestDeclareRelates: names the project gives relate types of different
/// languages as one type node, however each language spells its type, and
/// nothing relates types by their names: types of two Go packages, spelled
/// alike, are two nodes, each with its spelling. Each node gives its type in
/// each language, as the language spells it, and its full path, and its ID
/// is the full path of its type in the first of its languages.
#[test]
fn test_declare_relates() {
    let go_sheet = || type_name("m.Sheet", "example.com/m.Sheet");
    let rust_grid = || type_name("m::Grid", "m::Grid");
    let cases = [
        RelateCase {
            name: "a generic type in each language, through a converter's name",
            edit: |tr| {
                tr.dot.converters.push(converter(
                    "pair",
                    type_name("m.Sheet", "example.com/m.Sheet"),
                    type_name("m.Pair[int,string]", "example.com/m.Pair[int,string]"),
                ));
                tr.r.converters.push(converter(
                    "pair",
                    type_name("m::Grid", "m::Grid"),
                    type_name(
                        "m::Pair<i64, String>",
                        "m::Pair<i64, alloc::string::String>",
                    ),
                ));
            },
            test: "pair",
            want: "go:example.com/m.Pair[int,string], go m.Pair[int,string] (example.com/m.Pair[int,string]), rust m::Pair<i64, String> (m::Pair<i64, alloc::string::String>)",
        },
        RelateCase {
            name: "Go's *Parsed and Rust's Box<Parsed>, through a converter's name",
            edit: |tr| {
                tr.dot.converters.push(converter(
                    "resolve",
                    type_name("m.Sheet", "example.com/m.Sheet"),
                    type_name("*m.Parsed", "*example.com/m.Parsed"),
                ));
                tr.r.converters.push(converter(
                    "resolve",
                    type_name("m::Grid", "m::Grid"),
                    type_name("Box<m::Parsed>", "alloc::boxed::Box<m::Parsed>"),
                ));
            },
            test: "resolve",
            want: "go:*example.com/m.Parsed, go *m.Parsed (*example.com/m.Parsed), rust Box<m::Parsed> (alloc::boxed::Box<m::Parsed>)",
        },
        RelateCase {
            name: "Go's string and Rust's String, through a suite's input",
            edit: |tr| {
                let echo = Suite {
                    name: own("echo"),
                    description: own("Echoes."),
                    consumes: type_name("string", "string"),
                    probe: Some(false),
                    ..Suite::default()
                };
                tr.dot.suites.push(echo.clone());
                tr.r.suites.push(Suite {
                    consumes: type_name("String", "alloc::string::String"),
                    ..echo
                });
            },
            test: "echo",
            want: "go:string, go string (string), rust String (alloc::string::String)",
        },
    ];
    for tt in cases {
        let mut tr = new_declared_tree();
        (tt.edit)(&mut tr);
        let d = tr
            .declared()
            .unwrap_or_else(|f| panic!("{}: {f:?}", tt.name));
        let type_of = |lang: &str| {
            let c = d
                .test(&TestId::new(tt.test, lang))
                .unwrap_or_else(|| panic!("{}: the test {}/{lang}", tt.name, tt.test));
            d.product_type(c).unwrap_or_else(|| d.input_type(c))
        };
        let (g, r) = (type_of(LANG.go), type_of(RUST));
        assert!(
            std::ptr::eq(g, r) && node_of(g) == tt.want,
            "{}: {}/go's type is the node {}, and {}/rust's {}, want both {}",
            tt.name,
            tt.test,
            node_of(g),
            tt.test,
            node_of(r),
            tt.want
        );
    }

    // Two Go packages' types of one name, one of which the name parse
    // relates to Rust's m::Parsed.
    let mut tr = new_declared_tree();
    let a = type_name("sheet.Parsed", "example.com/a/sheet.Parsed");
    let b = type_name("sheet.Parsed", "example.com/b/sheet.Parsed");
    tr.dot.converters[0].product = a.clone();
    tr.a.converters[0].product = a;
    tr.dot.converters.push(converter("reparse", go_sheet(), b));
    let mut parse = converter("parse", rust_grid(), type_name("m::Parsed", "m::Parsed"));
    parse.description = own("Parses.");
    parse.outputs = tr.dot.converters[0].outputs.clone();
    tr.r.converters.push(parse);
    let d = tr.declared().unwrap_or_else(|f| panic!("{f:?}"));
    for (test, want) in [
        (
            "parse",
            "go:example.com/a/sheet.Parsed, go sheet.Parsed (example.com/a/sheet.Parsed), rust m::Parsed (m::Parsed)",
        ),
        (
            "reparse",
            "go:example.com/b/sheet.Parsed, go sheet.Parsed (example.com/b/sheet.Parsed)",
        ),
    ] {
        let c = d
            .test(&TestId::new(test, LANG.go))
            .unwrap_or_else(|| panic!("the test {test}/go"));
        let got = node_of(
            d.product_type(c)
                .unwrap_or_else(|| panic!("{test}/go's product")),
        );
        assert_eq!(got, want, "{test}/go's product is the node");
    }
}

/// TestDeclareRawInputs: the raw input view of a corpus directory is one
/// type in every language, and so are the raw input views of other than one
/// corpus, the node RAW_INPUT, whatever the names of the suites that run over
/// them: each suite over raw input views consumes the node of the views it
/// runs over. Go's tally runs over loose, and so does Rust's tally, which is
/// the same test, while Rust's count runs over other corpora.
#[test]
fn test_declare_raw_inputs() {
    const GO_LOOSE: &str = r#"raw:loose, raw of "loose", go raw (io/fs.FS)"#;
    let both_loose = format!("{GO_LOOSE}, rust raw (hypercase::archive::fs::View)");
    for (name, corpora, want, go_want) in [
        (
            "tally",
            &["loose"][..],
            both_loose.as_str(),
            both_loose.as_str(),
        ),
        (
            "count",
            &["loose", "more"],
            r#"raw, raw of "", rust raw (hypercase::archive::fs::View)"#,
            GO_LOOSE,
        ),
        (
            "count",
            &["heap"],
            r#"raw:heap, raw of "heap", rust raw (hypercase::archive::fs::View)"#,
            GO_LOOSE,
        ),
    ] {
        let mut tr = new_declared_tree();
        let s = raw_suite(&tr, name, corpora);
        tr.r.suites.push(s);
        let d = tr
            .declared()
            .unwrap_or_else(|f| panic!("{name} over {corpora:?}: {f:?}"));
        let test = |name: &str, lang: &str| {
            d.test(&TestId::new(name, lang))
                .unwrap_or_else(|| panic!("the test {name}/{lang}"))
        };
        assert_eq!(
            node_of(d.input_type(test("tally", LANG.go))),
            go_want,
            "with {name}/rust over {corpora:?}, tally/go consumes the node"
        );
        assert_eq!(
            node_of(d.input_type(test(name, RUST))),
            want,
            "over {corpora:?}, {name}/rust consumes the node"
        );
    }
}

/// A Rust suite of a name over the raw input views of `corpora`, declared as
/// z's tally, Go's, is. Go: rawSuite.
fn raw_suite(tr: &DeclaredTree, name: &str, corpora: &[&str]) -> Suite {
    Suite {
        name: own(name),
        description: tr.z.suites[0].description.clone(),
        consumes: raw_rust(),
        corpora: strs(corpora),
        paths: corpora.iter().flat_map(|c| from(c)).collect(),
        probe: Some(false),
        outputs: tr.z.suites[0].outputs.clone(),
        classifier: None,
    }
}

/// TestDeclareOneHarness: a Go and a Rust package of one harness, ., are
/// two packages. Where both list a flaw, a property or a corpus alike, here
/// loose, of suites over the raw input view, the entry gives both, each by
/// its language, in the registries' order. The raw input view of loose is
/// one type node, with its type in each language.
#[test]
fn test_declare_one_harness() {
    let mut tr = new_declared_tree();
    let tally = Suite {
        name: own("tally"),
        description: own("Tallies."),
        consumes: raw_rust(),
        corpora: strs(&["loose"]),
        paths: from("loose"),
        probe: Some(false),
        outputs: tr.z.suites[0].outputs.clone(),
        classifier: None,
    };
    tr.dot.suites.push(Suite {
        name: own("count"),
        description: own("Counts."),
        consumes: raw_go(),
        ..tally.clone()
    });
    tr.dot_rust = Some(Registry {
        corpus_root: top_dir(),
        test_files: vec![own("tests/x.rs")],
        update: rust_update(),
        checks: Some(Vec::new()),
        root_package: true,
        flaws: tr.dot.flaws.clone(),
        properties: tr.dot.properties.clone(),
        suites: vec![tally],
        ..Registry::default()
    });
    let d = tr.declared().unwrap_or_else(|f| panic!("{f:?}"));
    let loose = d.corpus("loose").expect("the corpus loose");
    for (what, got, want) in [
        (
            "the flaw circular",
            &d.flaws[0].packages,
            &["go .", "rust .", "go a"][..],
        ),
        (
            "the property loops",
            &d.properties[0].packages,
            &["go .", "rust ."],
        ),
        (
            "the corpus loose",
            &loose.packages,
            &["go .", "rust .", "go z"],
        ),
    ] {
        assert_eq!(pkgs_of(got), want, "{what} is listed by");
    }
    let test = |name: &str, lang: &str| {
        d.test(&TestId::new(name, lang))
            .unwrap_or_else(|| panic!("the test {name}/{lang}"))
    };
    let n = d.input_type(test("tally", RUST));
    let want =
        r#"raw:loose, raw of "loose", go raw (io/fs.FS), rust raw (hypercase::archive::fs::View)"#;
    assert!(
        node_of(n) == want && std::ptr::eq(d.input_type(test("count", LANG.go)), n),
        "tally/rust consumes the node {}, want {want}, which count/go consumes too",
        node_of(n)
    );
}

/// The start of the fix of two entries that differ in the tree, before the
/// updates it names. Go: stale, in TestDeclareDisagreements.
const STALE: &str = "If they register one declaration already, a registry is stale. Each registry's update rewrites it: ";

/// The update of the tree's Go registries, as a fix names it. Go: goRun.
const GO_RUN: &str = "run M_UPDATE_GOLDEN=1 go test ./... at the repository's top.";

/// The updates of the tree's Go and Rust registries, as a fix names them.
/// Go: bothRun.
const BOTH_RUN: &str = "run M_UPDATE_GOLDEN=1 go test ./... at the repository's top and M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top.";

/// The end of the disagreement of a test that two languages declare
/// otherwise, before the updates it names. Go: declaredAlike, in
/// TestDeclareDisagreements.
const DECLARED_ALIKE: &str = "A test of one name is one test, which each language runs, so every language declares it alike: its description, and each of its outputs.\nDeclare the test alike in every language. If the code declares it alike already, a registry is stale. Each registry's update rewrites it: ";

/// The end of the disagreement of a suite that Rust's ./r runs over the raw
/// input views of other corpora than Go's ./z does. Go: rawAlike, in
/// TestDeclareDisagreements.
const RAW_ALIKE: &str = "A test of one name is one test, which each language runs, so it has one input. The input of a suite over raw input views is the corpora it reads, as a typed suite's is its type, so it runs over the same corpora in every language.\nMake the suites run over the same corpora in every language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: run M_UPDATE_GOLDEN=1 cargo test --workspace at the repository's top and M_UPDATE_GOLDEN=1 go test ./... at the repository's top.";

/// TestUnchecked: a language whose registries over the corpus root record
/// no root-package check is unchecked, whatever other languages' record,
/// and one of its registries that records it is enough. Each unchecked
/// language is given once, in the languages' order, and its refusal says,
/// in no language's own terms, how to end it.
#[test]
fn test_unchecked() {
    let reg = |lang: &str, root_package: bool| Reg {
        lang: lang.to_owned(),
        dir: top_dir(),
        package: harness_of(&top_dir(), &top_dir()),
        registry: Rc::new(Registry {
            root_package,
            ..Registry::default()
        }),
    };
    let cases: Vec<(Vec<Reg>, Vec<&str>)> = vec![
        (vec![], vec![]),
        (
            vec![reg("go", true), reg("go", false), reg("rust", true)],
            vec![],
        ),
        (
            vec![
                reg("go", false),
                reg("go", true),
                reg("rust", false),
                reg("py", true),
                reg("rust", false),
            ],
            vec!["rust"],
        ),
        (
            vec![reg("rust", false), reg("go", false)],
            vec!["go", "rust"],
        ),
    ];
    for (regs, want) in cases {
        let langs: Vec<String> = regs.iter().map(|g| g.lang.clone()).collect();
        let d = Declared {
            regs,
            ..Declared::default()
        };
        let got: Vec<String> = d.unchecked().into_iter().map(|e| e.lang).collect();
        assert_eq!(
            got, want,
            "the unchecked languages of the registries of {langs:?}"
        );
    }
    let e = RootCheckError {
        lang: "rust".to_owned(),
    };
    let want = "no rust registry records a root-package check, so no run of that language reports what no test there owns. A corpus root has a root package in each language whose tests run over it\n\
                Register the root-package check in one rust package over the corpus root, then run that package's update, which records the check in its registry.";
    assert_eq!(format!("{e}\n{}", e.fix()), want, "the refusal of rust");
}

/// A case of test_declare_disagreements: an edit of the tree, and the start
/// of each disagreement it makes, in turn.
struct DisagreementCase {
    name: &'static str,
    edit: fn(&mut DeclaredTree),
    want: Vec<String>,
}

/// TestDeclareDisagreements: declare refuses registries that disagree, with
/// each disagreement, in the order it checks them, and what ends it: the
/// registries of one language whose updates run in one directory but record
/// two commands, which are then its only disagreements; a test,
/// by its name and language, that more than one package registers; a corpus
/// directory with two types in one language, the raw input view in one
/// language and a type in another, or a type with two descriptions; a
/// perturbation, in one language, that no package of that language owns, or
/// that two do; a flaw's, or a property's, two entries; a converter's entries
/// that differ; a type of one language spelled two ways; a test that is a
/// suite in one language and a converter in another; a suite of one name over
/// the raw input views of different corpora in different languages; and names
/// the project gives that relate two types of one language. Registries of two
/// languages disagree on none of their tests, which are keyed by language. Each
/// line of a flaw's, a property's or a corpus directory's entries names its
/// packages' languages, and where the entries are of more than one language, as
/// a Go and a Rust package of one harness give them, the fix declares the entry
/// alike in each language. Each fix that says to run an update names the update
/// of each registry the disagreement names, once: Go's and Rust's, of a
/// disagreement between the two languages, and each of two Go modules'.
/// Registries whose updates run in different directories, or are of different
/// languages, disagree on nothing for it.
#[test]
fn test_declare_disagreements() {
    let cases = vec![
        // a and z record updates of other modules, which differ from each
        // other's and from the rest, and the flaw's fix names each once.
        DisagreementCase {
            name: "updates of other modules",
            edit: |tr| {
                tr.a.update = Update {
                    dir: parse_repo_dir("a").expect("a is a directory of a repository"),
                    command: own("A_UPDATE=1 go test ./..."),
                };
                tr.z.update = Update {
                    dir: parse_repo_dir("z/y").expect("z/y is a directory of a repository"),
                    command: own("M_UPDATE_GOLDEN=1 go test ./..."),
                };
                tr.z.flaws = vec![flaw("circular", "Another loop.")];
            },
            want: vec![format!(
                "the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  ./z in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. {STALE}run M_UPDATE_GOLDEN=1 go test ./... at the repository's top, A_UPDATE=1 go test ./... in a and M_UPDATE_GOLDEN=1 go test ./... in z/y."
            )],
        },
        // a's update runs where .'s does, and a-b's where z's does, each
        // pair with two commands, and those are the only disagreements:
        // z's flaw goes unreported. r's Rust update runs where .'s Go one
        // does, with another command, as an update of each language does.
        DisagreementCase {
            name: "two commands of one directory",
            edit: |tr| {
                tr.a.update = Update {
                    dir: top_dir(),
                    command: own("A_UPDATE=1 go test ./..."),
                };
                tr.ab.update = Update {
                    dir: parse_repo_dir("a").expect("a is a directory of a repository"),
                    command: own("B_UPDATE=1 go test ./..."),
                };
                tr.z.update = Update {
                    dir: parse_repo_dir("a").expect("a is a directory of a repository"),
                    command: own("Z_UPDATE=1 go test ./..."),
                };
                tr.z.flaws = vec![flaw("circular", "Another loop.")];
            },
            want: vec![
                own(
                    "the go registries whose updates run at the repository's top record different commands: A_UPDATE=1 go test ./..., in testdata/hypercase/go/a/registry.json; M_UPDATE_GOLDEN=1 go test ./..., in testdata/hypercase/go/_top/registry.json.\nPackages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
                ),
                own(
                    "the go registries whose updates run in a record different commands: B_UPDATE=1 go test ./..., in testdata/hypercase/go/a-b/registry.json; Z_UPDATE=1 go test ./..., in testdata/hypercase/go/z/registry.json.\nPackages whose updates run in one directory have one update, which rewrites each of their registries: give them one decl.Project, and run its update.",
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
                "the corpus directory sheet has two different corpus types:\n  . and ./a in go: m.Sheet (example.com/m.Sheet): \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b in go: m.CSV (example.com/m.CSV): \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. {STALE}{GO_RUN}"
            )],
        },
        DisagreementCase {
            name: "a corpus type and the raw input view",
            edit: |tr| {
                tr.z.suites[0].corpora = vec![own("csv")];
                tr.z.suites[0].paths = from("csv");
            },
            want: vec![format!(
                "the corpus directory csv has two different corpus types:\n  ./a-b in go: m.CSV (example.com/m.CSV): \"A CSV.\"\n  ./z in go: the raw input view, raw, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale. Each registry's update rewrites it: {GO_RUN}",
            )],
        },
        // The directory sheet relates its Rust type to Go's m.Sheet, which
        // the name calc relates to Rust's m::Grid.
        DisagreementCase {
            name: "a directory and a suite that relate two Rust types",
            edit: |tr| {
                let mut sheet = tr.dot.types[0].clone();
                sheet.r#type = type_name("m::Sheet", "m::Sheet");
                tr.r.types.push(sheet);
            },
            want: vec![format!(
                "names the project gives relate more than one type of one language: in rust, m::Grid (m::Grid) and m::Sheet (m::Sheet).\n  the corpus directory sheet: m.Sheet (example.com/m.Sheet) in go, m::Sheet (m::Sheet) in rust\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\nA corpus directory relates its type in each language, a test's name its input in each language unless all of them are raw input views, and a converter's name its product too, and the types related to one type are one type, so they relate at most one type of each language.\nGive these directories and tests one type in each language, or rename one of them. If the code does one of these already, a registry is stale. Each registry's update rewrites it: {BOTH_RUN}",
            )],
        },
        // The directory grid relates Go's m.Grid to Rust's m::Grid, which
        // the name calc relates to Go's m.Sheet.
        DisagreementCase {
            name: "a directory and a suite that relate two Go types",
            edit: |tr| {
                tr.ab.types.push(Type {
                    dir: own("grid"),
                    description: own("A grid."),
                    r#type: type_name("m.Grid", "example.com/m.Grid"),
                    perturbations: Vec::new(),
                });
            },
            want: vec![own(
                "names the project gives relate more than one type of one language: in go, m.Grid (example.com/m.Grid) and m.Sheet (example.com/m.Sheet).\n  the corpus directory grid: m.Grid (example.com/m.Grid) in go, m::Grid (m::Grid) in rust\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n",
            )],
        },
        // Relations chain: parse's product relates Go's m.Graph to Rust's
        // m::Grid, which calc relates to Go's m.Sheet, which parse's input
        // relates to Rust's m::Text.
        DisagreementCase {
            name: "a chain through a converter's product",
            edit: |tr| {
                let mut parse = converter(
                    "parse",
                    type_name("m::Text", "m::Text"),
                    type_name("m::Grid", "m::Grid"),
                );
                parse.description = own("Parses.");
                parse.outputs = tr.dot.converters[0].outputs.clone();
                tr.r.converters = vec![parse];
            },
            want: vec![own(
                "names the project gives relate more than one type of one language: in go, m.Graph (example.com/m.Graph) and m.Sheet (example.com/m.Sheet); in rust, m::Grid (m::Grid) and m::Text (m::Text).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the converter parse's input: m.Sheet (example.com/m.Sheet) in go, m::Text (m::Text) in rust\n  the converter parse's product: m.Graph (example.com/m.Graph) in go, m::Grid (m::Grid) in rust\n",
            )],
        },
        // The raw input view of a directory is a type of every language:
        // the name tally relates the raw input view of loose, which Go's
        // tally consumes, to Rust's m::Grid.
        DisagreementCase {
            name: "a suite over the raw input view in one language and a type in another",
            edit: |tr| {
                let mut tally = tr.r.suites[0].clone();
                tally.name = own("tally");
                tally.description = own("Tallies.");
                tr.r.suites.push(tally);
            },
            want: vec![own(
                "names the project gives relate more than one type of one language: in go, the raw input view of testdata/loose/ and m.Sheet (example.com/m.Sheet); in rust, the raw input view of testdata/loose/ and m::Grid (m::Grid).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the suite tally's input: the raw input view of testdata/loose/ in go, m::Grid (m::Grid) in rust\n",
            )],
        },
        // Go's tally runs over the raw input view of two corpora, which the
        // name tally relates to Rust's m::Grid.
        DisagreementCase {
            name: "a suite over the raw input view of two corpora in one language and a type in another",
            edit: |tr| {
                tr.z.suites[0].corpora = strs(&["loose", "more"]);
                tr.z.suites[0].paths.extend(from("more"));
                let mut tally = tr.r.suites[0].clone();
                tally.name = own("tally");
                tally.description = own("Tallies.");
                tr.r.suites.push(tally);
            },
            want: vec![own(
                "names the project gives relate more than one type of one language: in go, the raw input view of other than one corpus and m.Sheet (example.com/m.Sheet); in rust, the raw input view of other than one corpus and m::Grid (m::Grid).\n  the suite calc's input: m.Sheet (example.com/m.Sheet) in go, m::Grid (m::Grid) in rust\n  the suite tally's input: the raw input view of other than one corpus in go, m::Grid (m::Grid) in rust\n",
            )],
        },
        DisagreementCase {
            name: "a directory of the raw input view in one language and a type in another",
            edit: |tr| {
                tr.r.types.push(Type {
                    dir: own("loose"),
                    description: own("Loose."),
                    r#type: type_name("m::Loose", "m::Loose"),
                    perturbations: Vec::new(),
                });
            },
            want: vec![own(
                "the corpus directory loose has two different corpus types:\n  ./r in rust: m::Loose (m::Loose): \"Loose.\"\n  ./z in go: the raw input view, raw, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type.",
            )],
        },
        DisagreementCase {
            name: "a corpus type's descriptions in two languages",
            edit: |tr| {
                tr.r.types.push(Type {
                    dir: own("csv"),
                    description: own("A Rust CSV."),
                    r#type: type_name("m::CSV", "m::CSV"),
                    perturbations: Vec::new(),
                });
            },
            want: vec![format!(
                "the corpus type of testdata/csv/ has different descriptions in different languages:\n  ./a-b in go, as m.CSV (example.com/m.CSV): \"A CSV.\"\n  ./r in rust, as m::CSV (m::CSV): \"A Rust CSV.\"\nEvery language reads the same archives, so the type has one description.\nDescribe the type alike in every language. If the code describes it alike already, a registry is stale. Each registry's update rewrites it: {BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a type spelled two ways",
            edit: |tr| {
                let mut sum = tr.z.suites[0].clone();
                sum.name = own("sum");
                sum.consumes = type_name("n.Sheet", "example.com/m.Sheet");
                tr.z.suites.push(sum);
            },
            want: vec![format!(
                "the go type example.com/m.Sheet has different spellings:\n  ., ./a and ./a-b in go: m.Sheet\n  ./z in go: n.Sheet\nA language spells each of its types one way.\nA registry is stale. Each registry's update rewrites it: {GO_RUN}",
            )],
        },
        DisagreementCase {
            name: "a suite in Go and a converter in Rust",
            edit: |tr| {
                tr.r.suites = Vec::new();
                tr.r.converters = vec![Converter {
                    name: own("calc"),
                    description: own("Calculates."),
                    input: type_name("m::Grid", "m::Grid"),
                    product: type_name("m::Sum", "m::Sum"),
                    owned: true,
                    corpora: strs(&["grid"]),
                    paths: from("grid"),
                    ..Converter::default()
                }];
            },
            want: vec![format!(
                "the test calc is a suite in some languages and a converter in others:\n  . in go: a suite\n  ./r in rust: a converter\nA test of one name is one test, which each language runs, so it is a suite in every language or a converter in every one.\nMake the test a suite in every language, or a converter in every one, or rename it in some. If the code does one of these already, a registry is stale. Each registry's update rewrites it: {BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a suite's descriptions in two languages",
            edit: |tr| tr.r.suites[0].description = own("Runs Rust's calc."),
            want: vec![format!(
                "the test calc is declared otherwise in different languages, in description:\n  description:\n    . in go: \"Runs calc.\"\n    ./r in rust: \"Runs Rust's calc.\"\n{DECLARED_ALIKE}{BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a suite's outputs in two languages",
            edit: |tr| {
                tr.r.suites[0].outputs = vec![Output {
                    pattern: own("stdout.txt"),
                    description: own("What Rust's calc prints."),
                    inputs: own(INPUTS_ALL),
                }]
            },
            want: vec![format!(
                "the test calc is declared otherwise in different languages, in outputs:\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: stdout.txt \"What Rust's calc prints.\" (inputs: all)\n{DECLARED_ALIKE}{BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a suite's description and outputs in two languages",
            edit: |tr| {
                tr.r.suites[0].description = own("Runs Rust's calc.");
                tr.r.suites[0].outputs = Vec::new();
            },
            want: vec![format!(
                "the test calc is declared otherwise in different languages, in description and outputs:\n  description:\n    . in go: \"Runs calc.\"\n    ./r in rust: \"Runs Rust's calc.\"\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: none\n{DECLARED_ALIKE}{BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a converter's description and outputs in two languages",
            edit: |tr| {
                let mut parse = converter(
                    "parse",
                    type_name("m::Grid", "m::Grid"),
                    type_name("m::Graph", "m::Graph"),
                );
                parse.description = own("Parses in Rust.");
                tr.r.converters = vec![parse];
            },
            want: vec![format!(
                "the test parse is declared otherwise in different languages, in description and outputs:\n  description:\n    . in go: \"Parses.\"\n    ./r in rust: \"Parses in Rust.\"\n  outputs:\n    . in go: stdout.txt \"What it prints.\" (inputs: all)\n    ./r in rust: none\n{DECLARED_ALIKE}{BOTH_RUN}",
            )],
        },
        DisagreementCase {
            name: "a file converter's product files in two languages",
            edit: |tr| {
                let mut import = converter(
                    "import",
                    type_name("m::CSV", "m::CSV"),
                    type_name("m::Grid", "m::Grid"),
                );
                import.description = own("Imports a CSV.");
                import.file = true;
                import.outputs = tr.ab.converters[0].outputs.clone();
                tr.r.converters = vec![import];
            },
            want: vec![format!(
                "the test import is declared otherwise in different languages, in productFiles:\n  productFiles:\n    ./a and ./a-b in go: sheet/* \"A cell.\" (inputs: func)\n    ./r in rust: none\n{DECLARED_ALIKE}{BOTH_RUN}",
            )],
        },
        // Go's tally runs over the raw input view of loose, and Rust's over
        // those of loose and more, or of heap: a name relates no raw input
        // views, so each would be a test of its own.
        DisagreementCase {
            name: "a suite over the raw input views of more corpora in another language",
            edit: |tr| {
                let s = raw_suite(tr, "tally", &["loose", "more"]);
                tr.r.suites.push(s);
            },
            want: vec![format!(
                "the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/loose/ and testdata/more/\n  ./z in go: testdata/loose/\n{RAW_ALIKE}",
            )],
        },
        DisagreementCase {
            name: "a suite over the raw input views of other corpora in another language",
            edit: |tr| {
                let s = raw_suite(tr, "tally", &["heap"]);
                tr.r.suites.push(s);
            },
            want: vec![format!(
                "the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/heap/\n  ./z in go: testdata/loose/\n{RAW_ALIKE}",
            )],
        },
        // Go's tally runs over the raw input views of loose and more, and
        // Rust's over those of heap and loose. The type graph keys both by one
        // node, RAW_INPUT, but the corpora a suite over raw input views reads
        // are its input, so these are two inputs.
        DisagreementCase {
            name: "a suite over the raw input views of as many other corpora in another language",
            edit: |tr| {
                tr.z.suites[0].corpora = strs(&["loose", "more"]);
                tr.z.suites[0].paths.extend(from("more"));
                let s = raw_suite(tr, "tally", &["heap", "loose"]);
                tr.r.suites.push(s);
            },
            want: vec![format!(
                "the suite tally runs over the raw input views of different corpora in different languages:\n  ./r in rust: testdata/heap/ and testdata/loose/\n  ./z in go: testdata/loose/ and testdata/more/\n{RAW_ALIKE}",
            )],
        },
        DisagreementCase {
            name: "a perturbation's gives in two languages",
            edit: |tr| {
                tr.r.types.push(Type {
                    dir: own("sheet"),
                    description: own("A sheet."),
                    r#type: type_name("m::Grid", "m::Grid"),
                    perturbations: vec![Perturbation {
                        name: own("upper"),
                        description: own("Uppercases."),
                        gives: strs(&["circular"]),
                        keeps: strs(&["circular"]),
                        probe: true,
                        owned: true,
                    }],
                })
            },
            want: vec![own(
                "the perturbation upper, of testdata/sheet/, is declared otherwise in different languages, in gives:\n  gives:\n    . in go: none\n    ./r in rust: circular\nA perturbation of one name is one perturbation",
            )],
        },
        DisagreementCase {
            name: "a perturbation's description and flaws in two languages",
            edit: |tr| {
                tr.r.types.push(Type {
                    dir: own("sheet"),
                    description: own("A sheet."),
                    r#type: type_name("m::Grid", "m::Grid"),
                    perturbations: vec![Perturbation {
                        name: own("upper"),
                        description: own("Uppercases in Rust."),
                        gives: Vec::new(),
                        keeps: Vec::new(),
                        probe: true,
                        owned: true,
                    }],
                })
            },
            want: vec![format!(
                "the perturbation upper, of testdata/sheet/, is declared otherwise in different languages, in description and keeps:\n  description:\n    . in go: \"Uppercases.\"\n    ./r in rust: \"Uppercases in Rust.\"\n  keeps:\n    . in go: circular\n    ./r in rust: none\nA perturbation of one name is one perturbation, which each language runs, so every language declares it alike: its description, and the flaws it gives and keeps.\nDeclare the perturbation alike in every language. If the code declares it alike already, a registry is stale. Each registry's update rewrites it: {BOTH_RUN}",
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
                "the flaw circular has two different entries:\n  . and ./z in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. {STALE}{GO_RUN}"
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
                "the property loops has two different entries:\n  . in go: \"It loops.\"\n  ./r in rust: \"It cycles.\"\nDeclare the property alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. {STALE}{BOTH_RUN}"
            )],
        },
        DisagreementCase {
            name: "a flaw of a Go and a Rust package of one harness",
            edit: |tr| {
                tr.dot_rust = Some(Registry {
                    corpus_root: top_dir(),
                    test_files: vec![own("tests/x.rs")],
                    update: rust_update(),
                    checks: Some(Vec::new()),
                    root_package: true,
                    flaws: vec![flaw("circular", "Rust's loop.")],
                    ..Registry::default()
                });
            },
            want: vec![format!(
                "the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  . in rust: \"Rust's loop.\"\nDeclare the flaw alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. {STALE}{BOTH_RUN}"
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
                    "the registries that own or use the converter import/go differ in file and productFiles:\n  file:\n    ./a: true\n    ./a-b: false\n  productFiles:\n    ./a: sheet/* \"A cell.\" (inputs: func)\n    ./a-b: none\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it. Declare the converter once, in a package the others import, and register that declaration. {STALE}{GO_RUN}"
                ),
                format!(
                    "the registries that own or use the converter parse/go differ in description:\n  description:\n    .: \"Parses.\"\n    ./a: \"Parses, as a says.\"\nEvery package that owns or uses a converter registers one declaration of it: a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does. Declare the converter once, in a package the others import, and register that declaration. {STALE}{GO_RUN}"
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
                    r#type: type_name("m.Loose", "example.com/m.Loose"),
                    perturbations: Vec::new(),
                });
                tr.r.types[0].perturbations[0].owned = false;
                tr.z.flaws = vec![flaw("circular", "Loops.")];
                tr.z.properties = vec![Property {
                    name: own("loops"),
                    description: own("Loops."),
                }];
                tr.r.converters = vec![Converter {
                    name: own("parse"),
                    description: own("Parses."),
                    input: type_name("m::Grid", "m::Grid"),
                    product: type_name("m::Graph", "m::Graph"),
                    owned: true,
                    ..Converter::default()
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
