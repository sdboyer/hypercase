// Ported from github.com/sdboyer/hypercase/cmd/hypercase/ranks_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{
    INPUTS_ALL, INPUTS_FUNC, Morphism, Output, Path, Registry, Suite,
};
use hypercase::toolchain::MANIFEST;

use crate::fixture_test::strings;
use crate::main_test::{
    WORKSPACE_MANIFEST, cases, consuming, m_sheet, m_update, mapped, module, module_registry, ok,
    reg_in, reg_path, revisions, type_name, with_tests, write,
};
use crate::page_test::{holds, lacks, perturbation, registry_format, section};

const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
const NO_HYPERCASE: &str = "testdata/sheet/x.txtar, out/calc/: the archive commits files and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here.";

/// Go: TestRanks. Changed outcomes come first, then hypercases that disappeared,
/// then hypercases whose other files changed under the same outcome, then hypercases
/// whose inputs file alone changed, then hypercases that appeared. A hypercase exists
/// where its outcome file does, a hypercase is listed once, at its first rank,
/// and only the hypercases' files and inputs files are changes.
#[test]
fn test_ranks() {
    cases(rank_cases().into_iter().map(|tt| {
        let name = tt.name.to_owned();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let a: Vec<(&str, &str)> = tt.a.iter().map(|(n, d)| (*n, d.as_str())).collect();
            let b: Vec<(&str, &str)> = tt.b.iter().map(|(n, d)| (*n, d.as_str())).collect();
            let g = Repo::new();
            let c = revisions(&g, &[rank_module(&a), rank_module(&b)]);
            let want = problems_text(&c, &tt.text) + &tt.want;
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(got == want, "got:\n{got}\nwant:\n{want}");
        });
        (name, f)
    }));
}

/// A workspace as [`module`] makes one, whose registry gives
/// testdata/sheet/ a format, with the perturbations doubled and t
/// that the rank cases' variants are of, owned, so the package's update
/// writes their variants' inputs. Go: rankModule.
pub(crate) fn rank_module(archives: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut files = module(archives);
    let mut reg = module_registry();
    reg.formats = vec![registry_format(
        "sheet",
        "A sheet.",
        m_sheet(),
        vec![
            perturbation("doubled", "Doubles A1.", &[], &[]),
            perturbation("t", "Changes A1.", &[], &[]),
        ],
    )];
    files.insert(reg_path("."), reg_in(".", &consuming(reg, &m_sheet())));
    files
}

/// Two revisions of the archives of [`module`], by name, and what the
/// report ranks from the first to the second. Go: rankCase.
pub(crate) struct RankCase {
    pub(crate) name: &'static str,
    pub(crate) a: Vec<(&'static str, String)>,
    pub(crate) b: Vec<(&'static str, String)>,
    pub(crate) want: String,
    /// The problem the text format writes at a and at b, if any.
    pub(crate) text: [String; 2],
}

/// The cases of [`test_ranks`]. Go: rankCases.
pub(crate) fn rank_cases() -> Vec<RankCase> {
    let h = |rest: &str| format!("{HEAD}{rest}");
    let none = || [String::new(), String::new()];
    vec![
        RankCase {
            name: "unchanged",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"))],
            b: vec![("x", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"))],
            want: String::new(),
            text: none(),
        },
        RankCase {
            name: "the outcome alone",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n"))],
            b: vec![("x", h("-- out/calc/go/outcome --\nfailed\n"))],
            want: "outcome changed\n  sheet/x calc/go: passed -> failed\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "the outcome's detail",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\ncodes S101\n"))],
            b: vec![("x", h("-- out/calc/go/outcome --\npassed\ncodes S101 S102\n"))],
            want: "outcome changed\n  sheet/x calc/go: passed; codes S101 -> passed; codes S101 S102\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "the outcome and files, ranked once",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"))],
            b: vec![("x", h("-- out/calc/go/error.txt --\nno\n-- out/calc/go/outcome --\nfailed\n"))],
            want: "outcome changed\n  sheet/x calc/go: passed -> failed\n    error.txt added\n    stdout.txt removed\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "files alone",
            a: vec![(
                "x",
                h(concat!(
                    "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stderr.txt --\nwarn\n",
                    "-- out/calc/go/stdout.txt --\n1\n-- out/calc/go/tables/a.csv --\n1\n"
                )),
            )],
            b: vec![(
                "x",
                h(concat!(
                    "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n",
                    "-- out/calc/go/tables/a.csv --\n2\n-- out/calc/go/values.txt --\nA1 1\n"
                )),
            )],
            want: "bytes changed\n  sheet/x calc/go: passed\n    stderr.txt removed\n    tables/a.csv changed\n    values.txt added\n".to_owned(),
            text: none(),
        },
        // A hypercase exists where its outcome file does, so one that gains its
        // outcome appears, with every file it has.
        RankCase {
            name: "an outcome file added",
            a: vec![("x", h("-- out/calc/go/stdout.txt --\n1\n"))],
            b: vec![("x", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"))],
            want: "appeared\n  sheet/x calc/go: passed\n    stdout.txt added\n".to_owned(),
            text: [NO_HYPERCASE.to_owned(), String::new()],
        },
        RankCase {
            name: "an outcome file removed",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"))],
            b: vec![("x", h("-- out/calc/go/stdout.txt --\n2\n"))],
            want: "disappeared\n  sheet/x calc/go: passed\n    stdout.txt removed\n".to_owned(),
            text: [String::new(), NO_HYPERCASE.to_owned()],
        },
        RankCase {
            name: "files with no outcome file are no hypercase's",
            a: vec![("x", h("-- out/calc/go/stdout.txt --\n1\n"))],
            b: vec![("x", h("-- out/calc/go/stdout.txt --\n2\n"))],
            want: String::new(),
            text: [NO_HYPERCASE.to_owned(), NO_HYPERCASE.to_owned()],
        },
        RankCase {
            name: "a perturbation's inputs are no hypercase's files",
            a: vec![(
                "x",
                h("-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"),
            )],
            b: vec![(
                "x",
                h("-- perturbation/doubled/go/delete --\nsheet/B1\n-- perturbation/doubled/go/in/sheet/A1 --\n3\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"),
            )],
            want: String::new(),
            text: none(),
        },
        RankCase {
            name: "a test's hypercase appears in an input",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n"))],
            b: vec![(
                "x",
                h("-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n-- out/evaluate/go/values.txt --\nA1 1\n"),
            )],
            want: "appeared\n  sheet/x evaluate/go: passed\n    values.txt added\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "a variant's hypercase disappears",
            a: vec![(
                "x",
                h(concat!(
                    "-- out/calc/go/outcome --\npassed\n",
                    "-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n",
                    "-- variant/two/out/calc/go/outcome --\npassed\n-- variant/two/out/calc/go/stdout.txt --\n2\n"
                )),
            )],
            b: vec![("x", h("-- out/calc/go/outcome --\npassed\n"))],
            want: "disappeared\n  sheet/x/variant/two calc/go: passed\n    stdout.txt removed\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "a perturbation's hypercase changes",
            a: vec![(
                "x",
                h("-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\npassed\n"),
            )],
            b: vec![(
                "x",
                h("-- perturbation/doubled/go/in/sheet/A1 --\n2\n-- perturbation/doubled/go/out/calc/go/outcome --\nskipped no formulas\n"),
            )],
            want: "outcome changed\n  sheet/x/perturbation/doubled/go calc/go: passed -> skipped no formulas\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "by rank, then input, then test",
            a: vec![
                ("a", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n")),
                (
                    "b",
                    h("-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"),
                ),
                ("m", h("-- out/calc/go/outcome --\npassed\n-- out/evaluate/go/outcome --\npassed\n")),
            ],
            b: vec![
                ("a", h("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n2\n")),
                (
                    "b",
                    h("-- out/calc/go/inputs --\nstdout.txt\n  in/sheet/A1:1-1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n1\n"),
                ),
                ("m", h("-- out/evaluate/go/outcome --\nfailed\n")),
                ("z", h("-- out/evaluate/go/outcome --\npassed\n-- out/calc/go/outcome --\npassed\n")),
            ],
            want: concat!(
                "outcome changed\n  sheet/m evaluate/go: passed -> failed\n",
                "disappeared\n  sheet/m calc/go: passed\n",
                "bytes changed\n  sheet/a calc/go: passed\n    stdout.txt changed\n",
                "ranges changed\n  sheet/b calc/go: passed\n    stdout.txt ranges changed\n      - in/sheet/A1\n      + in/sheet/A1:1-1\n",
                "appeared\n  sheet/z calc/go: passed\n  sheet/z evaluate/go: passed\n"
            )
            .to_owned(),
            text: none(),
        },
        RankCase {
            name: "an archive's inputs sit together",
            a: vec![],
            b: vec![
                (
                    "x",
                    h("-- out/calc/go/outcome --\npassed\n-- perturbation/t/go/in/sheet/A1 --\n2\n-- perturbation/t/go/out/calc/go/outcome --\npassed\n-- variant/v/in/sheet/A1 --\n3\n-- variant/v/out/calc/go/outcome --\npassed\n"),
                ),
                ("x-and", h("-- out/calc/go/outcome --\npassed\n")),
            ],
            want: "appeared\n  sheet/x calc/go: passed\n  sheet/x/variant/v calc/go: passed\n  sheet/x/perturbation/t/go calc/go: passed\n  sheet/x-and calc/go: passed\n".to_owned(),
            text: none(),
        },
        RankCase {
            name: "an input's description, inputs, flaws and gaps are no hypercase's files",
            a: vec![("x", h("-- out/calc/go/outcome --\npassed\n"))],
            b: vec![(
                "x",
                concat!(
                    "Another description.\n-- in/sheet/A1 --\n2\n-- flaws --\ncircular\n",
                    "-- gaps --\ncalc/go Waits on sheets#1.\n-- out/calc/go/outcome --\npassed\n"
                )
                .to_owned(),
            )],
            want: String::new(),
            text: none(),
        },
    ]
}

/// A workspace whose corpus root is its root, with the registry
/// [`product_registry`], in a package with tests, by [`with_tests`], and
/// the archives of the corpus csv given by name, each with the inputs files
/// of [`mapped`]. Go: productModule.
pub(crate) fn product_module(archives: &[(&str, &str)]) -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([
        (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
        (reg_path("."), reg_in(".", &product_registry())),
    ]);
    with_tests(&mut files, ".");
    for (name, data) in archives {
        files.insert(format!("testdata/csv/{name}.txtar"), mapped(data));
    }
    files
}

/// Declares the file morphism import, which makes a sheet of a CSV, and
/// the suite calc, which runs on sheets, the CSVs' among them. Go:
/// productRegistry.
pub(crate) fn product_registry() -> Registry {
    let csv = registry_format(
        "csv",
        "A CSV export.",
        type_name("m.CSV", "example.com/m.CSV"),
        Vec::new(),
    );
    let sheet = registry_format("sheet", "A sheet.", m_sheet(), Vec::new());
    let output = |pattern: &str, description: &str, inputs: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    };
    let path = |corpus: &str, morphisms: &[&str]| Path {
        corpus: corpus.to_owned(),
        morphisms: strings(morphisms),
    };
    Registry {
        update: m_update(),
        root_package: true,
        codes: true,
        morphisms: vec![Morphism {
            name: "import".to_owned(),
            description: "Imports the CSV as a sheet.".to_owned(),
            input: csv.r#type.clone(),
            product: sheet.r#type.clone(),
            owned: true,
            file: true,
            corpora: strings(&["csv"]),
            paths: vec![path("csv", &[])],
            outputs: vec![output(
                "error.txt",
                "Why the importer rejects the CSV.",
                INPUTS_ALL,
            )],
            product_files: vec![output(
                "sheet/*",
                "One file per cell, as a sheet's in/sheet/ holds them.",
                INPUTS_FUNC,
            )],
        }],
        suites: vec![Suite {
            name: "calc".to_owned(),
            description: "Runs calc.".to_owned(),
            consumes: sheet.r#type.clone(),
            corpora: strings(&["csv", "sheet"]),
            paths: vec![path("csv", &["import"]), path("sheet", &[])],
            probe: Some(false),
            ..Suite::default()
        }],
        formats: vec![csv, sheet],
        ..Registry::default()
    }
}

/// The problems section the text format writes, where `text[i]` is the
/// problem at `c[i]`, if any. The report lists b's problems before a's. Go:
/// problemsText.
pub(crate) fn problems_text(c: &[String], text: &[String; 2]) -> String {
    let mut s = String::new();
    for i in [1, 0] {
        if !text[i].is_empty() {
            s += &format!("  at {}\n    {}\n", c[i], text[i]);
        }
    }
    if s.is_empty() {
        return s;
    }
    format!("problems\n{s}")
}

/// Go: TestProducts. A file morphism's product is files of the
/// morphism's hypercase, each shown as via/<morphism>/<path>, after the hypercase's
/// own files. A change to the product alone ranks the morphism's hypercase
/// bytes changed, and each hypercase past the morphism ranks on its own files.
/// An inputs file names a product's file without the language, and the
/// report shows each such name, of a file or of a range's section, as the
/// inputs file names it, in a change and in a problem alike.
#[test]
fn test_products() {
    const HEAD: &str = "A CSV.\n-- in/csv/x.csv --\n4\n";
    const NO_HYPERCASE_PRODUCT: &str = "testdata/csv/x.txtar, via/import/: the archive commits a product and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here.";
    const NO_HYPERCASE_FILES_PRODUCT: &str = "testdata/csv/x.txtar, out/import/ and via/import/: the archive commits files and a product, and no outcome file. A hypercase exists where its outcome file does, so the report shows no hypercase here.";
    let passed = |product: &str| {
        format!(
            "{HEAD}-- via/import/go/sheet/A1 --\n{product}\n-- out/import/go/outcome --\npassed\n"
        )
    };
    struct Case {
        name: &'static str,
        a: String,
        b: String,
        want: &'static str,
        // What the page lists as b's problem, if anything.
        problem: &'static str,
        // The problem the text format writes at a and at b, if any.
        text: [String; 2],
    }
    let none = || [String::new(), String::new()];
    let calc4 = "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n";
    let table = vec![
        Case {
            name: "the product alone",
            a: passed("4") + calc4,
            b: passed("=2*2") + calc4,
            want: "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "the product and a hypercase past the morphism, each its own hypercase's",
            a: passed("4") + calc4,
            b: passed("5") + "-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n5\n",
            want: "bytes changed\n  csv/x calc/go: passed\n    stdout.txt changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "a product's files added and removed",
            a: passed("4"),
            b: format!("{HEAD}-- via/import/go/sheet/B1 --\n4\n-- out/import/go/outcome --\npassed\n"),
            want: "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 removed\n    via/import/sheet/B1 added\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "the outcome and the product, ranked once",
            a: passed("4") + calc4,
            b: format!(
                "{HEAD}-- out/calc/go/outcome --\nstopped import\n-- out/import/go/error.txt --\nline 1: no\n-- out/import/go/outcome --\npassed\ncodes C101\n"
            ),
            want: concat!(
                "outcome changed\n  csv/x calc/go: passed -> stopped import\n    stdout.txt removed\n",
                "  csv/x import/go: passed -> passed; codes C101\n    error.txt added\n    via/import/sheet/A1 removed\n"
            ),
            problem: "",
            text: none(),
        },
        Case {
            name: "the hypercase's own files, then its product's",
            a: passed("4"),
            b: passed("5") + "-- out/import/go/zz.txt --\nz\n",
            want: "bytes changed\n  csv/x import/go: passed\n    zz.txt added\n    via/import/sheet/A1 changed\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "a variant's product and a perturbation's",
            a: passed("4")
                + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/go/sheet/A1 --\n5\n-- variant/v/out/import/go/outcome --\npassed\n"
                + "-- perturbation/t/go/in/csv/x.csv --\n6\n-- perturbation/t/go/via/import/go/sheet/A1 --\n6\n-- perturbation/t/go/out/import/go/outcome --\npassed\n",
            b: passed("4")
                + "-- variant/v/in/csv/x.csv --\n5\n-- variant/v/via/import/go/sheet/A1 --\n=2+3\n-- variant/v/out/import/go/outcome --\npassed\n"
                + "-- perturbation/t/go/in/csv/x.csv --\n6\n-- perturbation/t/go/via/import/go/sheet/A1 --\n=3+3\n-- perturbation/t/go/out/import/go/outcome --\npassed\n",
            want: "bytes changed\n  csv/x/variant/v import/go: passed\n    via/import/sheet/A1 changed\n  csv/x/perturbation/t/go import/go: passed\n    via/import/sheet/A1 changed\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "a morphism's hypercase appears with its product",
            a: HEAD.to_owned(),
            b: passed("4"),
            want: "appeared\n  csv/x import/go: passed\n    via/import/sheet/A1 added\n",
            problem: "",
            text: none(),
        },
        // A product's file is mapped as via/<morphism>/<path>.
        Case {
            name: "a product file's ranges alone",
            a: passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv\n",
            b: passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n  in/csv/x.csv:1-1\n",
            want: "ranges changed\n  csv/x import/go: passed\n    via/import/sheet/A1 ranges changed\n      - in/csv/x.csv\n      + in/csv/x.csv:1-1\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "a product file the map doesn't name",
            a: passed("4") + "-- out/import/go/inputs --\nvia/import/sheet/A1\n",
            b: passed("4") + "-- out/import/go/inputs --\n",
            want: "ranges changed\n  csv/x import/go: passed\n",
            problem: "",
            text: [
                String::new(),
                "testdata/csv/x.txtar, out/import/inputs: the inputs file doesn't map via/import/sheet/A1, a file of the hypercase, so the report shows no ranges for it.".to_owned(),
            ],
        },
        // A range into a product is shown as the inputs file names
        // its section, with no language.
        Case {
            name: "a range into a product",
            a: passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
            b: passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1:1-1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
            want: "ranges changed\n  csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/sheet/A1\n      + via/import/sheet/A1:1-1\n",
            problem: "",
            text: none(),
        },
        Case {
            name: "a range into a product's file the archive doesn't hold",
            a: passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/A1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
            b: passed("4") + "-- out/calc/go/inputs --\nstdout.txt\n  via/import/sheet/B1\n-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n4\n",
            want: "ranges changed\n  csv/x calc/go: passed\n    stdout.txt ranges changed\n      - via/import/sheet/A1\n      + via/import/sheet/B1\n",
            problem: "",
            text: [
                String::new(),
                "testdata/csv/x.txtar, out/calc/inputs: the inputs file maps stdout.txt to via/import/sheet/B1, and the archive holds no section via/import/sheet/B1, so the report shows no lines of the range.".to_owned(),
            ],
        },
        // A hypercase exists where its outcome file does, its product's files
        // included.
        Case {
            name: "a product with no outcome file is no hypercase's",
            a: format!("{HEAD}-- via/import/go/sheet/A1 --\n4\n"),
            b: format!("{HEAD}-- via/import/go/sheet/A1 --\n5\n"),
            want: "",
            problem: "<code>testdata/csv/x.txtar, via/import/</code>: the archive commits a product and no outcome file.",
            text: [NO_HYPERCASE_PRODUCT.to_owned(), NO_HYPERCASE_PRODUCT.to_owned()],
        },
        Case {
            name: "nor are files and a product",
            a: format!("{HEAD}-- out/import/go/error.txt --\nno\n-- via/import/go/sheet/A1 --\n4\n"),
            b: format!("{HEAD}-- out/import/go/error.txt --\nno\n-- via/import/go/sheet/A1 --\n5\n"),
            want: "",
            problem: "<code>testdata/csv/x.txtar, out/import/ and via/import/</code>: the archive commits files and a product, and no outcome file.",
            text: [
                NO_HYPERCASE_FILES_PRODUCT.to_owned(),
                NO_HYPERCASE_FILES_PRODUCT.to_owned(),
            ],
        },
    ];
    cases(table.into_iter().map(|tt| {
        let name = tt.name.to_owned();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let g = Repo::new();
            // csv's format lists the perturbation t, owned, which a
            // hypercase's variant is of.
            let mut reg = product_registry();
            reg.formats[0].perturbations = vec![perturbation("t", "Changes the CSV.", &[], &[])];
            let revs = [&tt.a, &tt.b].map(|x| {
                let mut files = product_module(&[("x", x)]);
                files.insert(reg_path("."), reg_in(".", &reg));
                files
            });
            let c = revisions(&g, &revs);
            let want = problems_text(&c, &tt.text) + tt.want;
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(got == want, "got:\n{got}\nwant:\n{want}");
            if !tt.problem.is_empty() {
                let page = ok(&g, "", &["report", &c[0], &c[1]]);
                let ps = section(&page, r#"<section id="problems">"#, "</section>");
                holds(
                    "the problems",
                    ps,
                    &[
                        &format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[1]),
                        tt.problem,
                    ],
                );
            }
        });
        (name, f)
    }));
}

/// Go: TestProductsOwnerMoved. A file under via/<morphism>/ in the
/// harness directory of a package that owned a file morphism before
/// another took it, which no update writes, takes nothing from the
/// morphism's hypercase, where a registry declares the file morphism over the
/// corpus: the report compares the product its owner's harness directory
/// has, and says it leaves the other file out, with no word of the product.
#[test]
fn test_products_owner_moved() {
    const X: &str = "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/go/sheet/A1 --\nV\n-- out/import/go/outcome --\npassed\n";
    // b registers csv's format and owns no morphism: it owned import
    // before the root package took it.
    let mut other = product_registry();
    other.root_package = false;
    other.morphisms = Vec::new();
    other.suites = Vec::new();
    const LEFT: &str = "testdata/hypercase/go/b/csv/x.hypercase/via/import/sheet/A1";
    let g = Repo::new();
    let mut c = Vec::new();
    for (i, v) in ["4", "5"].into_iter().enumerate() {
        let mut files = product_module(&[("x", &X.replace('V', v))]);
        with_tests(&mut files, "b");
        files.insert(reg_path("b"), reg_in(".", &other));
        // write removes the archive's packed file in each harness
        // directory before it moves the archive's files, so b's member goes
        // in after.
        write(&g, &files);
        write(&g, &BTreeMap::from([(LEFT.to_owned(), "9\n".to_owned())]));
        c.push(g.commit(&format!("revision {i}")));
    }
    let problem = format!("{LEFT}: no update writes the member, by what the registries say, so the report leaves it out. Delete it, or run hypercase strip, which removes it.");
    let want = problems_text(&c, &[problem.clone(), problem])
        + "bytes changed\n  csv/x import/go: passed\n    via/import/sheet/A1 changed\n";
    let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
    assert!(got == want, "got:\n{got}\nwant:\n{want}");
}

/// Go: TestProductsLeftOut. At a revision whose registries declare a
/// morphism as no file morphism, no update writes the morphism's
/// product, so the report leaves out each file of it in a harness
/// directory, and compares no product of its hypercase with the other
/// revision's, either way round, nor the maps of its inputs file under
/// via/<morphism>/: a product only one revision places is no change of its
/// hypercase. The report says so, as a problem at that revision, on the page and
/// in the plain text.
#[test]
fn test_products_left_out() {
    const X: &str = "A CSV.\n-- in/csv/x.csv --\n4\n-- via/import/go/sheet/A1 --\nV\n-- out/import/go/outcome --\npassed\n";
    let mut plain = product_registry();
    plain.morphisms[0].file = false;
    plain.morphisms[0].product_files = Vec::new();
    // The revision that leaves the product out.
    let table: &[(&str, usize)] = &[("at a", 0), ("at b", 1)];
    cases(table.iter().map(|&(name, at)| {
        let plain = plain.clone();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let mut mods = [
                product_module(&[("x", &X.replace('V', "4"))]),
                product_module(&[("x", &X.replace('V', "5"))]),
            ];
            mods[at].insert(reg_path("."), reg_in(".", &plain));
            let g = Repo::new();
            let c = revisions(&g, &mods);
            let want = format!(
                "problems\n  at {}\n    testdata/hypercase/go/_top/csv/x.hypercase/via/import/sheet/A1: no update writes the member, by what the registries say, so the report leaves it out, and doesn't compare its hypercase's product. Delete it, or run hypercase strip, which removes it.\n",
                c[at]
            );
            let got = ok(&g, "", &["report", "--format", "text", &c[0], &c[1]]);
            assert!(
                got == want,
                "got:\n{got}\nwant the problem, and no change:\n{want}"
            );
            let page = ok(&g, "", &["report", &c[0], &c[1]]);
            let ps = section(&page, r#"<section id="problems">"#, "</section>");
            holds(
                "the problems",
                ps,
                &[
                    &format!(r#"<h3>At <span class="rev">{}</span></h3>"#, c[at]),
                    "<code>testdata/hypercase/go/_top/csv/x.hypercase/via/import/sheet/A1</code>: no update writes the member, by what the registries say, so the report leaves it out, and doesn&#39;t compare its hypercase&#39;s product. Delete it, or run hypercase strip, which removes it.</li>",
                ],
            );
            lacks(
                "the problems",
                ps,
                &[&format!(
                    r#"<h3>At <span class="rev">{}</span></h3>"#,
                    c[1 - at]
                )],
            );
        });
        (name.to_owned(), f)
    }));
}
