// Ported from github.com/sdboyer/hypercase/cmd/hypercase/viewdiff_test.go (6451ff87).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeSet;

use hypercase::internal::gittest::{self, Repo};
use hypercase::internal::report::{self, Options, WORKING_TREE};
use hypercase::internal::view::{self, Model, Rev, Unchanged, Unreached};
use hypercase::toolchain::MANIFEST;

use crate::main_test::{
    WORKSPACE_MANIFEST, cases, fails, harness_file, module, read_member, remove_archive,
    revisions, write,
};
use crate::ranges_test::ranges_module;
use crate::ranks_test::{rank_cases, rank_module};
use crate::revisions_test::files;
use crate::strip_test::go_test;
use crate::view_test::{model, toy};

/// Go: TestViewRanks. With --base, each hypercase the report ranks, in each of
/// test_ranks's table entries, is a member of its case whose first
/// kind is the hypercase's rank and whose files are the hypercase's, and no member
/// takes a rank the report gives no hypercase.
#[test]
fn test_view_ranks() {
    let at = view::KINDS
        .iter()
        .position(|k| *k == view::KIND_APPEARED)
        .expect("appeared is a kind");
    let ranks = &view::KINDS[..=at];
    cases(rank_cases().into_iter().map(|tt| {
        let name = tt.name.to_owned();
        let f: Box<dyn FnOnce()> = Box::new(move || {
            let a: Vec<(&str, &str)> = tt.a.iter().map(|(n, d)| (*n, d.as_str())).collect();
            let b: Vec<(&str, &str)> = tt.b.iter().map(|(n, d)| (*n, d.as_str())).collect();
            let g = Repo::new();
            let c = revisions(&g, &[rank_module(&a), rank_module(&b)]);
            let r = report::build(&Options {
                dir: g.dir.clone(),
                env: Some(gittest::env()),
                a: c[0].clone(),
                b: c[1].clone(),
                ..Options::default()
            })
            .unwrap_or_else(|err| panic!("{err}"));
            let want: BTreeSet<String> = r
                .changes
                .iter()
                .map(|ch| {
                    let files: Vec<String> = ch
                        .files
                        .iter()
                        .map(|f| format!("{} {}", f.path, f.how))
                        .collect();
                    format!("{} {} {} [{}]", ch.input, ch.test, ch.rank, files.join(" "))
                })
                .collect();
            let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
            let ch = m
                .changes
                .as_ref()
                .expect("with --base, the model has changes");
            let mut got = BTreeSet::new();
            for h in &ch.cases {
                for mc in &h.members {
                    if !ranks.contains(&mc.kinds[0].as_str()) {
                        continue;
                    }
                    let files: Vec<String> = mc
                        .files
                        .iter()
                        .map(|f| format!("{} {}", f.path, f.how))
                        .collect();
                    got.insert(format!(
                        "{} {} {} [{}]",
                        mc.input,
                        h.test,
                        mc.kinds[0],
                        files.join(" ")
                    ));
                }
            }
            assert!(
                got == want,
                "the members the report ranks\n got {got:?}\nwant {want:?}"
            );
            assert!(ch.unplaced.is_empty(), "unplaced {:?}", ch.unplaced);
        });
        (name, f)
    }));
}

/// Go: TestViewBaseUnregistered. A base from before the project used
/// hypercase, with no registry, is a base with no inputs, whose hypercases each
/// appear; a head with no registry is refused, saying so of the base too
/// where the base has one. With no registry at either, the view finds no
/// corpus root.
#[test]
fn test_view_base_unregistered() {
    let g = Repo::new();
    let bare = files(&[(MANIFEST.rust, WORKSPACE_MANIFEST)]);
    let c = revisions(
        &g,
        &[
            bare.clone(),
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
            )]),
            bare,
        ],
    );
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    let ch = m
        .changes
        .as_ref()
        .expect("with --base, the model has changes");
    assert!(
        ch.new_inputs == ["testdata/sheet/x.txtar"],
        "the inputs only the head has {:?}, want [testdata/sheet/x.txtar]",
        ch.new_inputs
    );
    let mc = member_at(&m, "testdata/sheet/x.txtar", &go_test("calc"), "sheet/x");
    assert!(
        mc.is_some_and(|mc| mc.kinds == [view::KIND_APPEARED]),
        "x × calc: {mc:?}, want appeared"
    );
    fails(
        &g,
        "",
        1,
        &["view", "--base", &c[1], "--rev", &c[2]],
        &[&format!(
            "hypercase view: no registry in testdata/hypercase/ names the corpus root . at {}, though some do at {}, and the view shows the corpus at {}.\nName a corpus root with --root, relative to the current directory, or run the view inside one\n",
            c[2], c[1], c[2]
        )],
    );
    fails(
        &g,
        "",
        1,
        &["view", "--base", &c[0], "--rev", &c[2]],
        &[&format!(
            "hypercase view: no registry in testdata/hypercase/ names a directory from . upward as its corpus root, at {} or at {}.\nName the corpus root with --root, relative to the current directory, or run the view inside one.\n",
            c[0], c[2]
        )],
    );
}

/// A model's change of a variant in a case, or `None`. Go: memberAt.
fn member_at<'m>(
    m: &'m Model,
    archive: &str,
    test: &str,
    variant: &str,
) -> Option<&'m view::MemberChange> {
    m.changes
        .as_ref()?
        .cases
        .iter()
        .filter(|h| h.archive == archive && h.test == test)
        .flat_map(|h| &h.members)
        .find(|mc| mc.input == variant)
}

/// Go: TestViewInputsChange. With --base, a change records how its hypercase's
/// inputs file changed, which is none of its files: changed beside a hypercase
/// that didn't run, whose change it alone can be, or with a file, or where
/// it maps a file the hypercase lacks; added and removed with its hypercase; and not
/// at all where it is the same.
#[test]
fn test_view_inputs_change() {
    const HEAD: &str = "An input.\n-- in/sheet/A1 --\n1\n";
    let inputs = |data: &str| format!("-- out/calc/go/inputs --\n{data}");
    let passed = |stdout: &str| {
        format!("-- out/calc/go/outcome --\npassed\n-- out/calc/go/stdout.txt --\n{stdout}\n")
    };
    let skipped = |stdout: &str| {
        format!(
            "-- out/calc/go/outcome --\nskipped no formulas\n-- out/calc/go/stdout.txt --\n{stdout}\n"
        )
    };
    // Each case's name, its archive at a and at b, and the member's kinds,
    // files and inputs, or "" for none.
    let table = [
        (
            "alone, beside a hypercase that didn't run",
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1\n"),
                skipped("1")
            ),
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1:1-1\n"),
                skipped("1")
            ),
            "[ranges changed] [] changed",
        ),
        (
            "with a file, beside a hypercase that didn't run",
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1\n"),
                skipped("1")
            ),
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1:1-1\n"),
                skipped("2")
            ),
            "[bytes changed] [stdout.txt changed] changed",
        ),
        (
            "mapping a file the hypercase lacks",
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1\n"),
                passed("1")
            ),
            format!(
                "{HEAD}{}{}",
                inputs("stdout.txt\n  in/sheet/A1\nvalues.txt\n"),
                passed("1")
            ),
            "[ranges changed] [] changed",
        ),
        (
            "the same, with a file",
            format!("{HEAD}{}{}", inputs("stdout.txt\n"), passed("1")),
            format!("{HEAD}{}{}", inputs("stdout.txt\n"), passed("2")),
            "[bytes changed] [stdout.txt changed] ",
        ),
        (
            "added with its hypercase",
            HEAD.to_owned(),
            format!("{HEAD}{}{}", inputs("stdout.txt\n"), passed("1")),
            "[appeared] [stdout.txt added] added",
        ),
        (
            "removed with its hypercase",
            format!("{HEAD}{}{}", inputs("stdout.txt\n"), passed("1")),
            HEAD.to_owned(),
            "[disappeared] [stdout.txt removed] removed",
        ),
    ];
    cases(table.into_iter().map(|(name, a, b, want)| {
        let f: Box<dyn FnOnce()> =
            Box::new(move || {
                let g = Repo::new();
                let c = revisions(
                    &g,
                    &[ranges_module(&[("x", &a)]), ranges_module(&[("x", &b)])],
                );
                let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
                let got = member_at(&m, "testdata/sheet/x.txtar", &go_test("calc"), "sheet/x")
                    .map_or(String::new(), |mc| {
                        let files: Vec<String> = mc
                            .files
                            .iter()
                            .map(|f| format!("{} {}", f.path, f.how))
                            .collect();
                        format!(
                            "[{}] [{}] {}",
                            mc.kinds.join(" "),
                            files.join(", "),
                            mc.inputs
                        )
                    });
                assert!(got == want, "x × calc: {got:?}, want {want:?}");
            });
        (name.to_owned(), f)
    }));
}

/// Go: TestViewUnreached. With --base, the inputs and the tests with no
/// change that the change doesn't reach count apart, as unreached, from
/// those it does, unchanged. An input added to the toy's sheet corpus
/// reaches every test but import, which runs over csv alone, and no csv
/// input is out of its tests' reach. A change to csv/prices under import
/// alone reaches prices' other tests, and none of the sheet corpus's
/// inputs.
#[test]
fn test_view_unreached() {
    let g = toy();
    g.commit("the toy");
    let m = model(&g, "step11", &[]);
    // The inputs of each corpus, by name.
    let inputs = |corpus: &str| -> usize {
        m.corpora
            .iter()
            .filter(|c| c.name == corpus)
            .map(|c| {
                c.rows
                    .iter()
                    .map(|r| &r.archive)
                    .collect::<BTreeSet<_>>()
                    .len()
            })
            .last()
            .unwrap_or(0)
    };
    let tests = m
        .matrix
        .as_ref()
        .expect("the model has a matrix")
        .tests
        .len();

    write(
        &g,
        &files(&[(
            "step11/testdata/sheet/fresh.txtar",
            "A sheet the base doesn't have.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
        )]),
    );
    let ch = model(&g, "step11", &["--base", "HEAD"])
        .changes
        .expect("with --base, the model has changes");
    let want = Unchanged {
        inputs: inputs("csv") + inputs("sheet"),
        ..Unchanged::default()
    };
    assert!(
        ch.unchanged == want,
        "fresh added: unchanged {:?}, want {want:?}",
        ch.unchanged
    );
    let want = Unreached {
        tests: 1,
        ..Unreached::default()
    };
    assert!(
        ch.unreached == want,
        "fresh added: unreached {:?}, want {want:?}, import",
        ch.unreached
    );
    remove_archive(&g, "step11/testdata/sheet/fresh.txtar");

    const PRICES: &str = "step11/testdata/csv/prices.txtar";
    let mapping = harness_file(&g, PRICES, "out/import/go/inputs");
    let data = read_member(&g, &mapping).unwrap_or_else(|err| panic!("{mapping}: {err}"));
    let data = String::from_utf8(data).unwrap_or_else(|err| panic!("{mapping}: {err}"));
    const A1: &str = "via/import/sheet/A1\n  in/csv/prices.csv:1-1\n";
    assert!(
        data.contains(A1),
        "{PRICES} maps no A1 of import's to its first line"
    );
    write(
        &g,
        &files(&[(
            &mapping,
            &data.replacen(A1, "via/import/sheet/A1\n  in/csv/prices.csv\n", 1),
        )]),
    );
    let ch = model(&g, "step11", &["--base", "HEAD"])
        .changes
        .expect("with --base, the model has changes");
    assert!(
        ch.cases.len() == 1
            && ch.cases[0].archive == PRICES
            && ch.cases[0].test == go_test("import"),
        "prices' import inputs changed: hypercases {:?}, want prices × import alone",
        ch.cases
    );
    let want = Unchanged {
        inputs: inputs("csv") - 1,
        tests: tests - 1,
    };
    assert!(
        ch.unchanged == want,
        "prices × import changed: unchanged {:?}, want {want:?}",
        ch.unchanged
    );
    let want = Unreached {
        inputs: inputs("sheet"),
        ..Unreached::default()
    };
    assert!(
        ch.unreached == want,
        "prices × import changed: unreached {:?}, want {want:?}, the sheet corpus's inputs",
        ch.unreached
    );
}

/// Go: TestViewSubjects. Each revision a view shows carries its commit's
/// subject, which a page names it by, and the working tree has none.
#[test]
fn test_view_subjects() {
    let g = Repo::new();
    let c = revisions(
        &g,
        &[
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n1\n-- out/calc/go/outcome --\npassed\n",
            )]),
            module(&[(
                "x",
                "An input.\n-- in/sheet/A1 --\n2\n-- out/calc/go/outcome --\npassed\n",
            )]),
        ],
    );
    let m = model(&g, "", &["--base", &c[0], "--rev", &c[1]]);
    let rev = |i: usize| Rev {
        name: c[i].clone(),
        commit: c[i].clone(),
        subject: format!("revision {i}"),
    };
    let got = [
        m.changes.as_ref().expect("changes").base.clone(),
        m.rev.clone(),
    ];
    assert!(
        got == [rev(0), rev(1)],
        "the base and the head {got:?}, want their subjects"
    );
    let w = model(&g, "", &["--base", &c[0]]);
    let working = Rev {
        name: WORKING_TREE.to_owned(),
        ..Rev::default()
    };
    let base = w.changes.as_ref().map(|ch| &ch.base);
    assert!(
        w.rev == working && base.is_some_and(|b| b.subject == "revision 0"),
        "the working tree {:?} over {base:?}, want no subject over revision 0's",
        w.rev
    );
}
