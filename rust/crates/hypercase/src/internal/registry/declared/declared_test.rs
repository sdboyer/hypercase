// Ported from github.com/sdboyer/hypercase/internal/registry/declared_test.go (25081a70).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::rc::Rc;

use jenny::quote::quote;

use super::{Declared, DeclaredFailure, Disagreement, RootCheckError, TestEntry, read_declared};
use crate::archive::{TestId, View};
use crate::internal::registry::{
    Check, Converter, Flaw, INPUTS_ALL, INPUTS_FUNC, Output, Path, Perturbation, Property,
    RAW_INPUT, Reg, Registry, Suite, Type, path_of,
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
/// `dot_rust`, where a test gives one, is a Rust registry of ., beside
/// Go's. Go: dotRust.
struct DeclaredTree {
    dot: Registry,
    a: Registry,
    ab: Registry,
    r: Registry,
    z: Registry,
    dot_rust: Option<Registry>,
}

/// Strings of `s`.
fn strs(s: &[&str]) -> Vec<String> {
    s.iter().map(|&x| x.to_owned()).collect()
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
        go_type: "example.com/m.Sheet".to_owned(),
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
        go_type: "example.com/m.CSV".to_owned(),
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
        input: "example.com/m.Sheet".to_owned(),
        product: "example.com/m.Graph".to_owned(),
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
        input: "example.com/m.CSV".to_owned(),
        product: "example.com/m.Sheet".to_owned(),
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
        consumes: "example.com/m.Sheet".to_owned(),
        corpora: strs(&["sheet"]),
        paths: from("sheet"),
        probe: Some(false),
        outputs: stdout.clone(),
        classifier: None,
    };
    let base = || Registry {
        corpus_root: top_dir(),
        test_files: vec!["tests/x.rs".to_owned()],
        update_var: "M_UPDATE_GOLDEN".to_owned(),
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
        go_type: "m::Grid".to_owned(),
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
        consumes: "m::Grid".to_owned(),
        corpora: strs(&["grid"]),
        paths: from("grid"),
        ..calc
    }];
    tr.z.suites = vec![Suite {
        name: "tally".to_owned(),
        description: "Tallies.".to_owned(),
        consumes: RAW_INPUT.to_owned(),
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
/// and a perturbation its owner, by language and harness. A test is keyed by its name and the language of
/// its registry, so a Go suite and a Rust suite of one name are two tests,
/// and a perturbation's variant is keyed by language too, as
/// perturbation/upper/rust. The Rust registry declares a corpus directory
/// of its own: a Go and a Rust registry that declare one directory disagree
/// on its type (test_declare_disagreements). A converter that packages only
/// use takes its entry from its first user, and runs over every user's
/// corpora, by every user's paths.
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
    assert_eq!(d.update_var, "M_UPDATE_GOLDEN", "the update variable");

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
        if let Some(t) = &c.r#type {
            s += &format!(" {}", t.go_type);
            if !t.perturbations.is_empty() {
                s += " with perturbations";
            }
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
        r#"csv ["go a-b"] example.com/m.CSV"#,
        r#"grid ["rust r"] m::Grid; perturbation/upper/rust, "Uppercases.", owned by rust r"#,
        r#"loose ["go z"]"#,
        r#"sheet ["go .", "go a"] example.com/m.Sheet; perturbation/upper/go, "Uppercases.", owned by go ."#,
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
}

/// TestDeclareOneHarness: a Go and a Rust package of one harness, ., are
/// two packages. Where both list a flaw, a property or a corpus alike, here
/// loose, of suites over the raw input view, the entry gives both, each by
/// its language, in the registries' order.
#[test]
fn test_declare_one_harness() {
    let mut tr = new_declared_tree();
    let tally = Suite {
        name: own("tally"),
        description: own("Tallies."),
        consumes: RAW_INPUT.to_owned(),
        corpora: strs(&["loose"]),
        paths: from("loose"),
        probe: Some(false),
        outputs: Vec::new(),
        classifier: None,
    };
    tr.dot.suites.push(Suite {
        name: own("count"),
        description: own("Counts."),
        ..tally.clone()
    });
    tr.dot_rust = Some(Registry {
        corpus_root: top_dir(),
        test_files: vec![own("tests/x.rs")],
        update_var: own("M_UPDATE_GOLDEN"),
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
}

/// The fix of two entries that differ in the tree, whose registries record
/// the update variable M_UPDATE_GOLDEN.
const STALE: &str = "If they register one declaration already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.";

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
/// each disagreement, in the order it checks them, and what ends it: two
/// update variables, alone; a test, by its name and language, that more
/// than one package claims; a corpus directory with two types; a
/// perturbation, in one language, that no package of that language owns, or
/// that two do; a flaw's, or a property's, two entries; and a converter's
/// entries that differ. Registries of two languages disagree on none of
/// their tests, which are keyed by language, but do on a corpus directory
/// both declare, since each names its type as its language does. Each line
/// of a flaw's, a property's or a corpus directory's entries names its
/// packages' languages, and where the entries are of more than one
/// language, as a Go and a Rust package of one harness give them, the fix
/// declares the entry alike in each language.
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
                "they record different update variables: A_UPDATE, in testdata/hypercase/go/a.json and testdata/hypercase/go/z.json; M_UPDATE_GOLDEN, in testdata/hypercase/go/..json, testdata/hypercase/go/a-b.json and testdata/hypercase/rust/r.json.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, and run its update.",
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
                    "the corpus directory csv has two different corpus types:\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\n  ./z in go: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run the project's update over the whole workspace, which rewrites the registry of every package with tests.",
                ),
                own(
                    "the flaw circular has two different entries:\n  . in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. If they register one declaration already, a registry is stale: run the project's update over the whole workspace, which rewrites the registry of every package with tests.",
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
                "the corpus directory sheet has two different corpus types:\n  . and ./a in go: example.com/m.Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. {STALE}"
            )],
        },
        DisagreementCase {
            name: "a corpus type and the raw input view",
            edit: |tr| {
                tr.z.suites[0].corpora = vec![own("csv")];
                tr.z.suites[0].paths = from("csv");
            },
            want: vec![own(
                "the corpus directory csv has two different corpus types:\n  ./a-b in go: example.com/m.CSV: \"A CSV.\"\n  ./z in go: the raw input view, fs.FS, which a suite's Corpus names\nAn archive's directory gives its type.\nA suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run M_UPDATE_GOLDEN=1 cargo test --workspace, which rewrites the registry of every package with tests.",
            )],
        },
        // A Go registry and a Rust registry that declare one corpus
        // directory name its type as each language does, so they disagree
        // on it. hypercase#212 decides how a directory's type is keyed
        // across languages; this is the refusal until then.
        DisagreementCase {
            name: "a corpus directory of a Go and a Rust registry",
            edit: |tr| {
                let mut sheet = tr.dot.types[0].clone();
                sheet.go_type = own("m::Sheet");
                tr.r.types.push(sheet);
            },
            want: vec![format!(
                "the corpus directory sheet has two different corpus types:\n  . and ./a in go: example.com/m.Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\n  ./r in rust: m::Sheet: \"A sheet.\"; the perturbation upper: \"Uppercases.\", gives [], keeps [circular], with a probe\nAn archive's directory gives its type.\nDeclare the type once, in a package the others import, and register that declaration. {STALE}"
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
                "the flaw circular has two different entries:\n  . and ./z in go: \"A loop.\"\n  ./a in go: \"Another loop.\"\nDeclare the flaw once, in a package the others import, and register that declaration. {STALE}"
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
                "the property loops has two different entries:\n  . in go: \"It loops.\"\n  ./r in rust: \"It cycles.\"\nDeclare the property alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. {STALE}"
            )],
        },
        DisagreementCase {
            name: "a flaw of a Go and a Rust package of one harness",
            edit: |tr| {
                tr.dot_rust = Some(Registry {
                    corpus_root: top_dir(),
                    test_files: vec![own("tests/x.rs")],
                    update_var: own("M_UPDATE_GOLDEN"),
                    checks: Some(Vec::new()),
                    root_package: true,
                    flaws: vec![flaw("circular", "Rust's loop.")],
                    ..Registry::default()
                });
            },
            want: vec![format!(
                "the flaw circular has two different entries:\n  . and ./a in go: \"A loop.\"\n  . in rust: \"Rust's loop.\"\nDeclare the flaw alike in each language: once in each language, in a package its other packages import, with the same description in every language, and register each declaration. {STALE}"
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
                    go_type: own("example.com/m.Loose"),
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
                    input: own("x"),
                    product: own("y"),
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
