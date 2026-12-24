// Ported from github.com/sdboyer/hypercase/cmd/hypercase/statements_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;

use hypercase::archive::{InputId, TestId};
use hypercase::internal::gittest::Repo;
use hypercase::internal::registry::{
    Converter, INPUTS_ALL, INPUTS_FUNC, INPUTS_NONE, INPUTS_POSITIONS, Output, Path, Registry,
    Suite, TypeName,
};
use hypercase::internal::revmap::File;
use hypercase::toolchain::{LANG, MANIFEST};

use crate::fixture_test::strings;
use crate::inputs_test::{case_of, file_map, lines};
use crate::main_test::{
    WORKSPACE_MANIFEST, consuming, module, module_registry, must_root, ok, reg_at, revisions, tn,
    with_tests,
};
use crate::page_test::{change, corpus_type, holds, lacks, section};
use crate::ranks_test::product_registry;

/// What the page says of an output declaration's statement, as a reader is
/// meant to read it: where its ranges come from, and, for one that takes
/// them from Positions, whether the project supplies it. Go:
/// statementSentence.
fn statement_sentence(inputs: &str, positions: bool) -> &'static str {
    match inputs {
        INPUTS_FUNC => "Its ranges come from a function.",
        INPUTS_POSITIONS if positions => {
            "Its ranges come from Positions, which the project supplies."
        }
        INPUTS_POSITIONS => "Its ranges come from Positions, which the project doesn't supply.",
        INPUTS_ALL => "It depends on all inputs.",
        INPUTS_NONE => "It states no source of ranges.",
        _ => "",
    }
}

/// An output declaration, by pattern, description and inputs statement.
fn output(pattern: &str, description: &str, inputs: &str) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: inputs.to_owned(),
    }
}

/// A suite over the corpus sheet that consumes sheets.
fn sheet_suite(name: &str, description: &str, consumes: &TypeName, outputs: Vec<Output>) -> Suite {
    Suite {
        name: name.to_owned(),
        description: description.to_owned(),
        consumes: consumes.clone(),
        corpora: strings(&["sheet"]),
        paths: vec![Path {
            corpus: "sheet".to_owned(),
            ..Path::default()
        }],
        probe: Some(false),
        outputs,
        ..Suite::default()
    }
}

/// Go: TestPageStatements. The descriptions show what each output
/// declaration states its ranges come from, and for one that takes them
/// from Positions, whether its test's registry records that the project
/// supplies it. A file converter's product declarations show theirs too.
///
/// The declarations are generated: each statement a registry records for an
/// output, each one it records for a product file, and each in a registry
/// that records Positions supplied and one that doesn't. An output only A
/// declares shows its statement at A, with whether A's registry records
/// Positions supplied.
#[test]
fn test_page_statements() {
    let csv = corpus_type(
        "csv",
        "A CSV export.",
        tn("CSV", "example.com/m.CSV"),
        Vec::new(),
    );
    let sheet = corpus_type(
        "sheet",
        "A sheet.",
        tn("Sheet", "example.com/m.Sheet"),
        Vec::new(),
    );
    struct Want {
        corpus: &'static str,
        test: String,
        pattern: String,
        sentence: &'static str,
    }
    let mut wants = Vec::new();
    let mut files = BTreeMap::from([(MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned())]);
    for dir in [".", "unsupplied", "moved"] {
        with_tests(&mut files, dir);
    }
    for supplied in [true, false] {
        let suffix = if supplied { "supplied" } else { "unsupplied" };
        let mut suite = sheet_suite(
            &format!("calc-{suffix}"),
            "Runs calc.",
            &sheet.r#type,
            Vec::new(),
        );
        let mut converter = Converter {
            name: format!("import-{suffix}"),
            description: "Imports the CSV as a sheet.".to_owned(),
            input: csv.r#type.clone(),
            product: sheet.r#type.clone(),
            owned: true,
            file: true,
            corpora: strings(&["csv"]),
            paths: vec![Path {
                corpus: "csv".to_owned(),
                ..Path::default()
            }],
            ..Converter::default()
        };
        for s in [INPUTS_FUNC, INPUTS_POSITIONS, INPUTS_ALL, INPUTS_NONE] {
            let mut pattern = format!("{s}.txt");
            if s == INPUTS_POSITIONS {
                pattern = "error.txt".to_owned();
            }
            suite.outputs.push(output(&pattern, "An output.", s));
            wants.push(Want {
                corpus: "sheet",
                test: suite.name.clone(),
                pattern,
                sentence: statement_sentence(s, supplied),
            });
            if s == INPUTS_POSITIONS {
                continue; // a product file never takes its ranges from Positions
            }
            let product = format!("sheet/{s}-*");
            converter
                .product_files
                .push(output(&product, "A product file.", s));
            wants.push(Want {
                corpus: "csv",
                test: converter.name.clone(),
                pattern: InputId::BASE
                    .via(&TestId::new(&converter.name, LANG.go), &product)
                    .to_string(),
                sentence: statement_sentence(s, supplied),
            });
        }
        let reg = Registry {
            lang: LANG.go.to_owned(),
            update_var: "M_UPDATE_GOLDEN".to_owned(),
            corpus_root: must_root("."),
            root_package: supplied,
            positions: supplied,
            types: vec![csv.clone(), sheet.clone()],
            converters: vec![converter],
            suites: vec![suite],
            ..Registry::default()
        };
        let (dir, at) = if supplied {
            ("", ".")
        } else {
            ("unsupplied/", "unsupplied")
        };
        files.insert(format!("{dir}testdata/hypercase.json"), reg_at(at, &reg));
    }
    // A test whose error.txt only A declares, where only A's registry
    // records Positions supplied.
    let moved = |positions: bool, outputs: Vec<Output>| {
        reg_at(
            "moved",
            &Registry {
                lang: LANG.go.to_owned(),
                update_var: "M_UPDATE_GOLDEN".to_owned(),
                corpus_root: must_root("."),
                positions,
                types: vec![sheet.clone()],
                suites: vec![sheet_suite(
                    "moved",
                    "Runs a moved suite.",
                    &sheet.r#type,
                    outputs,
                )],
                ..Registry::default()
            },
        )
    };
    let stay = output("stay.txt", "An output.", INPUTS_FUNC);
    let mut at_a = module(&[]);
    at_a.insert(
        "testdata/hypercase.json".to_owned(),
        reg_at(".", &consuming(module_registry(), &sheet.r#type)),
    );
    with_tests(&mut at_a, "moved");
    at_a.insert(
        "moved/testdata/hypercase.json".to_owned(),
        moved(
            true,
            vec![
                output("error.txt", "An output.", INPUTS_POSITIONS),
                stay.clone(),
            ],
        ),
    );
    files.insert(
        "moved/testdata/hypercase.json".to_owned(),
        moved(false, vec![stay]),
    );
    wants.push(Want {
        corpus: "sheet",
        test: "moved".to_owned(),
        pattern: "error.txt".to_owned(),
        sentence: statement_sentence(INPUTS_POSITIONS, true),
    });
    wants.push(Want {
        corpus: "sheet",
        test: "moved".to_owned(),
        pattern: "stay.txt".to_owned(),
        sentence: statement_sentence(INPUTS_FUNC, false),
    });

    let g = Repo::new();
    let c = revisions(&g, &[at_a, files]);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    for w in &wants {
        let desc = section(
            &page,
            &format!(r#"<section class="corpus" id="describe-{}">"#, w.corpus),
            "</section>",
        );
        let item = section(
            section(
                desc,
                &format!("<dt>{}</dt>", TestId::new(&w.test, LANG.go)),
                "</dd>",
            ),
            &format!("<li><code>{}</code>", w.pattern),
            "</li>",
        );
        holds(
            &format!("{}'s description", w.pattern),
            item,
            &[&format!(
                r#"<span class="statement">{}</span>"#,
                w.sentence.replace('\'', "&#39;")
            )],
        );
    }
}

/// Go: TestInputLinesKept. A case's map at a revision carries a note where
/// its test's declarations there say no update writes the case's inputs
/// file, so its ranges may not be what the case read: the case has a file
/// of a declaration that states no source of ranges, or one that takes its
/// ranges from Positions where the project doesn't supply it. The note is
/// shown with the map's statement, all inputs or no ranges among them, and
/// where the map's ranges show no lines. A file converter's product file is
/// a file of its case. A case with neither, an error.txt whose project
/// supplies Positions, and a file two declarations match, carry none.
#[test]
fn test_input_lines_kept() {
    let out = |pattern: &str, inputs: &str| output(pattern, "An output.", inputs);
    let mut supplied = module_registry();
    supplied.positions = true;
    supplied.suites.truncate(1); // calc
    supplied.suites[0].outputs = vec![
        out("kept.txt", INPUTS_NONE),
        out("error.txt", INPUTS_POSITIONS),
        out("stdout.txt", INPUTS_FUNC),
        out("dup*", INPUTS_NONE),
        out("dup.txt", INPUTS_NONE),
    ];
    let mut unsupplied = module_registry();
    unsupplied.root_package = false;
    unsupplied.suites.remove(0); // evaluate
    unsupplied.suites[0].outputs = vec![
        out("error.txt", INPUTS_POSITIONS),
        out("stdout.txt", INPUTS_FUNC),
    ];
    // A file converter whose product files state no source of ranges.
    let mut converter = product_registry();
    converter.root_package = false;
    converter.codes = false;
    converter.suites = Vec::new();
    converter.converters[0].product_files[0].inputs = INPUTS_NONE.to_owned();

    const A1: &str = "-- in/sheet/A1 --\n1\n";
    let whole = || lines("in/sheet/A1", 0, 0);
    let std = |rs: Vec<_>| file_map("stdout.txt", rs);
    let archives = |v: &str| -> Vec<(&'static str, String)> {
        vec![
            (
                "kept",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "calc",
                        "passed",
                        &[("kept.txt", "k\n"), ("stdout.txt", v)],
                        &[file_map("kept.txt", vec![]), std(vec![whole()])]
                    )
                ),
            ),
            (
                "unsupplied",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "evaluate",
                        "failed",
                        &[("error.txt", v)],
                        &[file_map("error.txt", vec![lines("in/sheet/A1", 1, 1)])]
                    )
                ),
            ),
            (
                "all-kept",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "evaluate",
                        "failed",
                        &[("error.txt", v)],
                        &[File {
                            path: b"error.txt".to_vec(),
                            all: true,
                            ..File::default()
                        }]
                    )
                ),
            ),
            (
                "supplied",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "calc",
                        "failed",
                        &[("error.txt", v)],
                        &[file_map("error.txt", vec![lines("in/sheet/A1", 1, 1)])]
                    )
                ),
            ),
            (
                "plain",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "evaluate",
                        "passed",
                        &[("stdout.txt", v)],
                        &[std(vec![whole()])]
                    )
                ),
            ),
            (
                "dup",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "calc",
                        "passed",
                        &[("dup.txt", v)],
                        &[file_map("dup.txt", vec![whole()])]
                    )
                ),
            ),
            // kept.txt's one range is into a section the archive lacks.
            (
                "kept-bad",
                format!(
                    "An input.\n{A1}{}",
                    case_of(
                        "",
                        "calc",
                        "passed",
                        &[("kept.txt", v)],
                        &[file_map("kept.txt", vec![lines("in/sheet/Z9", 0, 0)])]
                    )
                ),
            ),
        ]
    };
    let mut revs: [BTreeMap<String, String>; 2] = Default::default();
    for (rev, v) in revs.iter_mut().zip(["1\n", "2\n"]) {
        rev.extend([
            (MANIFEST.rust.to_owned(), WORKSPACE_MANIFEST.to_owned()),
            (
                "testdata/hypercase.json".to_owned(),
                reg_at(
                    ".",
                    &consuming(supplied.clone(), &tn("Sheet", "example.com/m.Sheet")),
                ),
            ),
            (
                "p/testdata/hypercase.json".to_owned(),
                reg_at(
                    "p",
                    &consuming(unsupplied.clone(), &tn("Sheet", "example.com/m.Sheet")),
                ),
            ),
            (
                "q/testdata/hypercase.json".to_owned(),
                reg_at("q", &converter),
            ),
            (
                "testdata/csv/product.txtar".to_owned(),
                format!(
                    "A CSV.\n-- in/csv/data --\na\n{}-- via/import/go/sheet/A1 --\n{v}",
                    case_of(
                        "",
                        "import",
                        "passed",
                        &[],
                        &[file_map("via/import/go/sheet/A1", vec![])]
                    )
                ),
            ),
        ]);
        for dir in [".", "p", "q"] {
            with_tests(rev, dir);
        }
        for (name, data) in archives(v) {
            rev.insert(format!("testdata/sheet/{name}.txtar"), data);
        }
    }
    let g = Repo::new();
    let c = revisions(&g, &revs);
    let page = ok(&g, "", &["report", &c[0], &c[1]]);
    let at = format!(r#"<p class="note">At <span class="rev">{}</span>: "#, c[1]);
    const TAIL: &str = ", so no update writes the case&#39;s inputs file, and its ranges may not be what the case read.</p>";

    holds(
        "kept calc's change",
        change(&page, "sheet/kept", "calc"),
        &[&format!(
            "<details class=\"inputs\"><summary>input lines</summary>\n{at}kept.txt&#39;s declaration states no source of ranges{TAIL}\n<div class=\"excerpt\"><code>in/sheet/A1</code>"
        )],
    );
    holds(
        "unsupplied evaluate's change",
        change(&page, "sheet/unsupplied", "evaluate"),
        &[&format!(
            "{at}error.txt takes its ranges from Positions, which the project doesn&#39;t supply{TAIL}"
        )],
    );
    holds(
        "all-kept evaluate's change",
        change(&page, "sheet/all-kept", "evaluate"),
        &[&format!(
            "<p class=\"map\">At <span class=\"rev\">{}</span>: all inputs.</p>\n{at}error.txt takes its ranges from Positions",
            c[1]
        )],
    );
    holds(
        "product import's change",
        change(&page, "csv/product", "import"),
        &[&format!(
            "<p class=\"map\">At <span class=\"rev\">{}</span>: no ranges.</p>\n{at}via/import/go/sheet/A1&#39;s declaration states no source of ranges{TAIL}",
            c[1]
        )],
    );
    holds(
        "kept-bad calc's change",
        change(&page, "sheet/kept-bad", "calc"),
        &[&format!(
            "<details class=\"inputs\"><summary>input lines</summary>\n{at}kept.txt&#39;s declaration states no source of ranges{TAIL}\n</details>"
        )],
    );
    for (name, test) in [
        ("sheet/supplied", "calc"),
        ("sheet/plain", "evaluate"),
        ("sheet/dup", "calc"),
    ] {
        let entry = change(&page, name, test);
        holds(
            &format!("{name} {test}'s change"),
            entry,
            &[r#"<div class="excerpt"><code>in/sheet/A1</code>"#],
        );
        lacks(
            &format!("{name} {test}'s change"),
            entry,
            &[r#"<p class="note">"#],
        );
    }
}
