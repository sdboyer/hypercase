// Ported from github.com/sdboyer/hypercase/crosschecks.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use jenny::quote::quote;

use crate::archive::{HypercaseId, NAME_RULE, Name, TestId, valid_name};
use crate::checks::{CheckOf, Hypercase, RegisteredCheck};
use crate::internal::crosscheck::{self, STAR, Standing, is_pattern};
use crate::internal::diff;
use crate::perturbations::trim_newline;
use crate::register::{Registrations, refuse};
use crate::run::and_list;
use crate::suite::test_id;

/// A claim that two or more tests give the same result for every input.
/// The hypercases of the cross-check's tests that share an input have addresses
/// that differ only in the test, and the cross-check says that those hypercases
/// commit the same files. A test of one name in two languages needs none:
/// it is one test, whose hypercases the root-package check compares across the
/// languages (see [`root_package`](crate::root_package)).
///
/// It gives its tests by name, or by pattern, where it pairs many tests at
/// once. A pattern is a test's name in which one word is `*`, which stands
/// for one or more words. The first pattern picks the tests: each test its
/// pattern matches is paired with the test each other pattern names when
/// its `*` stands for the same words. So `*-iterative` and `*` pair
/// evaluate-iterative with evaluate, and every other test whose name ends
/// in -iterative with its twin.
///
/// The package that registers it, in its
/// [`Registration`](crate::Registration) or with [`own`](crate::own), owns
/// it, and [`main`](crate::main) checks it as the test `checks/<name>`,
/// once the package's hypercases have run, as it runs a corpus check. The
/// cross-check reads the hypercases' committed files and runs no test, so its
/// tests may be of any package under the corpus root.
///
/// For each group of tests it pairs, the cross-check covers each input
/// that at least one of the group's tests has a hypercase of, which is a hypercase
/// with committed files. It fails where the hypercases of such an input differ,
/// and where some of the group's tests have a hypercase of the input and others
/// have none, and where one of its tests has no hypercase at all. A failing
/// cross-check fails every run, updates included, but for a failure in the
/// workspace's update that rests on a test another package registers: the
/// update runs packages one after another, so a later package's update may
/// yet write the files the cross-check compares, and the cross-check is
/// skipped, with no findings written, until they settle.
///
/// Its findings are a golden, `checks/<name>.txt` in the package's harness
/// directory, as a corpus check's are: for each group, the address of the
/// first test's hypercase of each input the group agrees on, one per line.
///
/// A cross-check's name is a [`Name`], which [`Name::new`] refuses when it
/// breaks the naming rule, where Go's Register refuses the cross-check.
#[derive(Clone, Debug)]
pub struct CrossCheck {
    /// The cross-check's name, and that of its findings' file, under the
    /// naming rule. It is unique among the package's corpus checks,
    /// hypotheses and cross-checks, whose findings share `checks/` in the
    /// package's harness directory.
    pub name: Name,
    /// What the tests have in common. It is required.
    pub description: String,
    /// The tests the cross-check relates, two or more, each once: all by
    /// name, or all by pattern.
    pub tests: Vec<String>,
    /// The files the cross-check compares, by their paths under
    /// `out/<test>/<lang>/`, such as values.txt, each once. When it is
    /// empty, the cross-check compares every file the hypercases commit, the
    /// outcome among them.
    pub files: Vec<String>,
}

/// A registered [`CrossCheck`]: its tests in the order declared, by name
/// or by pattern, and the files it compares, sorted. Go: crossCheck.
pub(crate) struct RegisteredCrossCheck {
    pub(crate) tests: Vec<String>,
    pub(crate) files: Vec<String>,
}

impl Registrations {
    /// Registers a cross-check the package owns, as a check of the
    /// framework's. Go: addCrossCheck, whose refusal of a name that breaks
    /// the naming rule is [`Name::new`]'s.
    pub(crate) fn add_cross_check(&mut self, c: CrossCheck) {
        if c.tests.len() < 2 {
            refuse(&format!(
                "the cross-check {} names fewer than two tests, so it has nothing to compare. Give it the name of each test whose hypercases commit the same files.",
                c.name
            ));
        }
        for (i, t) in c.tests.iter().enumerate() {
            if !valid_name(t) && !is_pattern(t) {
                refuse(&format!(
                    "the cross-check {} gives the test {}, which is neither a test's name, which is {NAME_RULE}, nor a pattern, which is a test's name in which one word is *. Give the test's name, or a pattern.",
                    c.name,
                    quote(t)
                ));
            } else if c.tests[..i].contains(t) {
                refuse(&format!(
                    "the cross-check {} gives the test {t} twice. Give each test once.",
                    c.name
                ));
            } else if is_pattern(t) != is_pattern(&c.tests[0]) {
                refuse(&format!(
                    "the cross-check {} gives {} and {t}, one a test's name and the other a pattern. Give every test by name, or every test by pattern.",
                    c.name, c.tests[0]
                ));
            }
        }
        if c.tests[0] == STAR {
            refuse(&format!(
                "the cross-check {} gives * first. The first pattern picks the tests the cross-check pairs, and * picks every test, the tests the other patterns name among them, which have no partner. Give a pattern first that picks fewer tests.",
                c.name
            ));
        }
        for (i, f) in c.files.iter().enumerate() {
            if f.is_empty() {
                refuse(&format!(
                    "the cross-check {} lists a file with no name. Give each file it compares by its path under out/<test>/<lang>/.",
                    c.name
                ));
            } else if c.files[..i].contains(f) {
                refuse(&format!(
                    "the cross-check {} lists the file {f} twice. List each file it compares once.",
                    c.name
                ));
            }
        }
        self.check_check_name(&c.name, "cross-check");
        let mut files = c.files;
        files.sort();
        self.checks.push(RegisteredCheck {
            name: c.name,
            description: c.description,
            of: CheckOf::CrossCheck(Arc::new(RegisteredCrossCheck {
                tests: c.tests,
                files,
            })),
        });
    }
}

/// Why a cross-check fails: its failure's message, and whether another
/// package's update may yet settle it. Go: the error evaluateCrossCheck
/// gives, an `*unsettledError` where another package's update may yet
/// settle it.
pub(crate) enum CrossCheckError {
    /// A failure no other package's update can settle.
    Fails(String),
    /// A failure each of whose faults rests on a test the package doesn't
    /// register, whose registry and committed files another package's
    /// update may yet write.
    Unsettled(String),
}

impl fmt::Display for CrossCheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CrossCheckError::Fails(msg) | CrossCheckError::Unsettled(msg) => f.write_str(msg),
        }
    }
}

/// A cross-check's failure, `msg`: [`CrossCheckError::Unsettled`] where
/// another package's update may yet settle it. Go: crossCheckError.
fn cross_check_error(msg: String, unsettled: bool) -> CrossCheckError {
    if unsettled {
        CrossCheckError::Unsettled(msg)
    } else {
        CrossCheckError::Fails(msg)
    }
}

/// A cross-check's findings, for each group of tests it pairs, the address
/// of the first test's hypercase of each input the group agrees on, or an error
/// that lists each input a group doesn't: one whose hypercases differ, with each
/// file that differs, and one that only some of the group's tests have a
/// hypercase of. A test the cross-check pairs that has no hypercase of any input is
/// an error of its own, and so is a first pattern that matches no test.
///
/// `own` names the tests the package registers. The error is
/// [`CrossCheckError::Unsettled`] where another package's update may yet
/// settle every fault it names: each rests on a test the package doesn't
/// register, whose registry and committed files that update may yet write.
/// A fault that rests on the package's own tests alone is final, since the
/// package wrote its hypercases before its checks run. Go: evaluateCrossCheck.
pub(crate) fn evaluate_cross_check(
    cl: &RegisteredCrossCheck,
    hypercases: &[Hypercase],
    own: &[String],
) -> Result<Vec<String>, CrossCheckError> {
    // input → test → the hypercase's files
    let mut files: BTreeMap<HypercaseId, BTreeMap<&str, &BTreeMap<String, Vec<u8>>>> =
        BTreeMap::new();
    // the inputs, in the hypercases' order
    let mut inputs: Vec<HypercaseId> = Vec::new();
    // the tests that have a hypercase
    let mut known: BTreeSet<String> = BTreeSet::new();
    for c in hypercases {
        if c.files.is_empty() {
            continue;
        }
        let input = HypercaseId::new(&c.r#type, &c.archive, &c.input, &TestId::ZERO);
        if !files.contains_key(&input) {
            inputs.push(input.clone());
        }
        files
            .entry(input)
            .or_default()
            .insert(c.test.name(), &c.files);
        known.insert(c.test.name().to_owned());
    }
    let foreign = |t: &String| !own.contains(t);
    let known_tests: Vec<String> = known.iter().cloned().collect();
    let groups = crosscheck::pairs(&cl.tests, &known_tests);
    if groups.is_empty() {
        let msg = format!(
            "no test whose name {} matches has a hypercase of an input under the corpus root.\nGive a pattern that matches a test a package under the corpus root registers.",
            cl.tests[0]
        );
        return Err(cross_check_error(
            msg,
            crosscheck::pairs(&cl.tests, own).is_empty(),
        ));
    }
    let (mut findings, mut missing, mut blocks) = (Vec::new(), Vec::new(), Vec::new());
    // whether every fault rests on a test of another package
    let mut unsettled = true;
    for g in &groups {
        // the group's tests that have no hypercase
        let none: Vec<String> = g.iter().filter(|t| !known.contains(*t)).cloned().collect();
        if !none.is_empty() {
            unsettled = unsettled && none.iter().all(foreign);
            if is_pattern(&cl.tests[0]) {
                missing.push(format!(
                    "it pairs {} with {}, and no test of {} has a hypercase of an input under the corpus root.\nGive patterns that name tests a package under the corpus root registers.",
                    g[0],
                    and_list(&none),
                    that_those(&none)
                ));
            } else if none.len() == 1 {
                missing.push(format!(
                    "it names the test {}, and no test of that name has a hypercase of an input under the corpus root.\nName a test that a package under the corpus root registers.",
                    none[0]
                ));
            } else {
                missing.push(format!(
                    "it names the tests {}, and no test of those names has a hypercase of an input under the corpus root.\nName tests that a package under the corpus root registers.",
                    and_list(&none)
                ));
            }
            continue;
        }
        // the inputs that some test of the group has a hypercase of
        let ins: Vec<&HypercaseId> = inputs
            .iter()
            .filter(|input| g.iter().any(|t| files[*input].contains_key(t.as_str())))
            .collect();
        let mut problems = Vec::new();
        let mut agree = 0;
        for input in &ins {
            let by_test = &files[*input];
            let (standing, detail) = crosscheck::compare(g, by_test, &cl.files);
            match standing {
                Standing::Agrees => {
                    agree += 1;
                    findings.push(
                        HypercaseId::new(
                            input.corpus(),
                            input.archive(),
                            input.input(),
                            &test_id(&g[0]),
                        )
                        .to_string(),
                    );
                }
                Standing::Unpaired => {
                    let have: Vec<String> =
                        g.iter().filter(|t| !detail.contains(*t)).cloned().collect();
                    problems.push(format!(
                        "{input}: {} {} a hypercase, and {} {} none.",
                        and_list(&have),
                        has_have(&have),
                        and_list(&detail),
                        has_have(&detail)
                    ));
                }
                Standing::Differs => {
                    let first = &g[0];
                    for f in &detail {
                        let a = by_test[first.as_str()].get(f);
                        for t in &g[1..] {
                            match (a, by_test[t.as_str()].get(f)) {
                                (Some(_), None) => problems
                                    .push(format!("{input}: {first} has {f}, and {t} has none.")),
                                (None, Some(_)) => problems
                                    .push(format!("{input}: {t} has {f}, and {first} has none.")),
                                (Some(a), Some(b)) if a != b => problems.push(format!(
                                    "{input}: {f} differs (-{first} +{t}):\n{}",
                                    trim_newline(&diff::lines(a, b))
                                )),
                                _ => {}
                            }
                        }
                    }
                }
                Standing::Exempt => unreachable!("crosscheck::compare gives no exempt standing"),
            }
        }
        if !problems.is_empty() {
            unsettled = unsettled && g.iter().any(foreign);
            blocks.push(format!(
                "{} don't give the same files for {} of the {} inputs they have hypercases of.\n{}",
                and_list(g),
                ins.len() - agree,
                ins.len(),
                problems.join("\n")
            ));
        }
    }
    if !blocks.is_empty() {
        missing.push(format!(
            "{}\nFix the code so that the tests agree, or change the cross-check.",
            blocks.join("\n")
        ));
    }
    if !missing.is_empty() {
        return Err(cross_check_error(missing.join("\n"), unsettled));
    }
    Ok(findings)
}

/// How a message refers to the names of the tests named: that name for
/// one, those names for more. Go: thatThose.
fn that_those(names: &[String]) -> &'static str {
    if names.len() == 1 {
        "that name"
    } else {
        "those names"
    }
}

/// The verb for the tests named: has for one, have for more. Go: hasHave.
fn has_have(names: &[String]) -> &'static str {
    if names.len() == 1 { "has" } else { "have" }
}
