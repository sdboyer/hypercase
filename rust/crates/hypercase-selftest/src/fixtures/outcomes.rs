// Ported from github.com/sdboyer/hypercase/fixtures_outcomes_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 8's declarations: outcomes, Codes, classifiers and corpus checks.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hypercase::archive::{Name, Outcome};
use hypercase::decl::{CorpusType, Project};
use hypercase::{Cell, Check, Classifier, ColumnKind, Item, Registration, Suite, root_package};
use jenny::fs::Fs;

use super::lifts::{calc, evaluate, format, grid_parse, grid_type, ladder, parse, resolve};
use super::perturbations::{
    echo_judged, looped, perturbation_type, perturbations, sheets_props, upper,
};
use super::{
    Registered, Script, circular, dangling, echo, malformed, project, script_type, steered_err,
    steered_positions, with_judge, with_name, with_probe,
};
use crate::{own, register};

/// A project's Codes that its cases steer: an error that reads
/// `codes <a>,<b>` has the codes a and b, as written; one that reads
/// codes-panic panics; any other has none. Go: steeredCodes.
pub fn steered_codes(err: &(dyn std::error::Error + 'static)) -> Vec<String> {
    let msg = err.to_string();
    if msg == "codes-panic" {
        panic!("codes boom");
    }
    match msg.strip_prefix("codes ") {
        Some(rest) => rest.split(',').map(str::to_owned).collect(),
        None => Vec::new(),
    }
}

/// The fixtures' project, supplying Codes. Go: projectCodes.
pub fn project_codes() -> Project {
    Project {
        codes: Some(Rc::new(steered_codes)),
        positions: Some(Rc::new(steered_positions)),
        ..project()
    }
}

/// A classifier its cases steer, through the input view's cl/ tree:
///
/// ```text
/// cl/detail  its bytes, less a final newline, are the detail
/// cl/file    names a cell's file, whose bytes, trimmed, are the detail
/// cl/err     the detail says whether the run returned an error
/// cl/failed  the detail says whether the test failed
/// cl/error   the classifier fails with what it holds
/// cl/panic   the classifier panics with what it holds
/// ```
///
/// Go: steeredClassifier, whose "" is no detail, as `Some("")` is here.
pub fn steered_classifier() -> Classifier<Script> {
    Classifier {
        name: Name::new("steered"),
        description: "Gives the detail the case's cl/ tree says.".to_owned(),
        classify: Rc::new(|input: &Script, got| {
            let read = |p: &str| {
                input.view().read_file(&format!("cl/{p}")).ok().map(|data| {
                    String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(&data)).into_owned()
                })
            };
            if let Some(s) = read("panic") {
                panic!("{s}");
            }
            if let Some(s) = read("error") {
                return Err(s.into());
            }
            if let Some(s) = read("detail") {
                return Ok(Some(s));
            }
            if let Some(s) = read("file") {
                let data = got.file(&s).unwrap_or_default();
                return Ok(Some(String::from_utf8_lossy(data).trim().to_owned()));
            }
            if read("err").is_some() {
                let saw = if got.err().is_some() {
                    "saw-error"
                } else {
                    "saw-none"
                };
                return Ok(Some(saw.to_owned()));
            }
            if read("failed").is_some() {
                let saw = if got.failed() {
                    "saw-failure"
                } else {
                    "saw-pass"
                };
                return Ok(Some(saw.to_owned()));
            }
            Ok(Some(String::new()))
        }),
    }
}

/// The suite, with the classifier. Go: withClassifier.
pub fn with_classifier(mut s: Suite<Script>, c: Classifier<Script>) -> Suite<Script> {
    s.classifier = Some(c);
    s
}

/// echo with a probe and the steered classifier, judging its error by
/// circular. Go: classified.
pub fn classified() -> Suite<Script> {
    with_classifier(
        with_judge(with_probe(echo()), vec![circular()]),
        steered_classifier(),
    )
}

/// A cell's case: its corpus, its archive, and the variant, if any. Go:
/// cellCase.
pub fn cell_case(c: &Cell) -> String {
    let mut name = format!("{}/{}", c.r#type, c.archive);
    if !c.case.is_empty() {
        name.push('/');
        name.push_str(&c.case);
    }
    name
}

/// A check that lists every cell, with what a check reads of it. Go:
/// cellsCheck.
pub fn cells_check() -> Check {
    Check {
        name: Name::new("cells"),
        description: "Lists every cell, with its outcome, its column's entry, its case's properties and its files.".to_owned(),
        run: Rc::new(|cells| {
            let mut out = Vec::new();
            for c in cells {
                let outcome = match &c.outcome {
                    None => "no outcome".to_owned(),
                    Some(o) => String::from_utf8_lossy(&o.line()).into_owned(),
                };
                let kind = match c.entry.kind {
                    ColumnKind::Suite => "suite",
                    ColumnKind::Lift => "lift",
                };
                let files: Vec<&str> = c.files.keys().map(String::as_str).collect();
                out.push(format!(
                    "{} {}: {outcome}; the {kind} {} of {}; states [{}]; files [{}]",
                    cell_case(c),
                    c.column,
                    c.entry.name,
                    c.entry.package,
                    c.properties.join(" "),
                    files.join(" "),
                ));
            }
            Ok(out)
        }),
    }
}

/// A check whose run returns what it is given: an error with the text
/// `err`, when there is one, and the findings otherwise. Go: steeredCheck,
/// whose Run returns both, and is given the error itself.
pub fn steered_check(
    name: &'static str,
    findings: Vec<String>,
    err: Option<&'static str>,
) -> Check {
    Check {
        name: Name::new(name),
        description: "Gives the findings it was declared with.".to_owned(),
        run: Rc::new(move |_| match err {
            Some(err) => Err(err.into()),
            None => Ok(findings.clone()),
        }),
    }
}

/// Gives its findings out of order, and one twice. Go: unsortedCheck.
pub fn unsorted_check() -> Check {
    steered_check(
        "unsorted",
        vec!["b".to_owned(), "a".to_owned(), "b".to_owned()],
        None,
    )
}

/// Changes the cells it reads, which no other check sees. Its name sorts
/// first, so it runs before the others. Go: mutatingCheck, which changes
/// the copy of the cells it is given; a check here reads the cells by
/// reference, so it changes a copy of its own.
pub fn mutating_check() -> Check {
    Check {
        name: Name::new("alters"),
        description: "Changes the cells it reads, and finds nothing.".to_owned(),
        run: Rc::new(|cells| {
            let mut cells = cells.to_vec();
            for c in &mut cells {
                c.column = "changed".to_owned();
                for data in c.files.values_mut() {
                    data.clear();
                }
            }
            Ok(Vec::new())
        }),
    }
}

/// Whether Go's cellLead, `^[A-Z]+[0-9]+: `, matches `data`: a cell's name,
/// then a colon and a space, at its start.
fn cell_lead(data: &[u8]) -> bool {
    let letters = data.iter().take_while(|b| b.is_ascii_uppercase()).count();
    let digits = data[letters..]
        .iter()
        .take_while(|b| b.is_ascii_digit())
        .count();
    letters > 0 && digits > 0 && data[letters + digits..].starts_with(b": ")
}

/// Requires every error.txt to start with the cell it is about, as "A1: ". A cell a gaps line marks is excused. Each such cell
/// is a finding, with its gap, whatever its outcome, so the findings
/// record every cell's Gap. Go: locatedCheck.
pub fn located_check() -> Check {
    Check {
        name: Name::new("located"),
        description:
            "Every cell's error starts with the cell it is about, but a known gap's.".to_owned(),
        run: Rc::new(|cells| {
            let (mut findings, mut unlocated) = (Vec::new(), Vec::new());
            for c in cells {
                let name = format!("{} {}", cell_case(c), c.column);
                if !c.gap.is_empty() {
                    findings.push(format!("{name} is a known gap: {}", c.gap));
                } else if let Some(err) = c.files.get("error.txt")
                    && !cell_lead(err)
                {
                    unlocated.push(name);
                }
            }
            if !unlocated.is_empty() {
                return Err(format!(
                    "the error.txt of {} starts with no cell",
                    unlocated.join(", ")
                )
                .into());
            }
            Ok(findings)
        }),
    }
}

/// echo_judged, which also fails a case whose error starts with no cell,
/// which is what located requires of the cells it checks. Go: locatedEcho.
pub fn located_echo() -> Suite<Script> {
    let mut s = echo_judged();
    let run = s.run;
    s.run = Rc::new(move |t, input: &Script| {
        run(t, input);
        if let Some(err) = steered_err()
            && !cell_lead(err.as_bytes())
        {
            t.error(format!("the error starts with no cell: {err}"));
        }
    });
    s
}

/// Lists the path of each column from each corpus, as each of its cells
/// gives it, so a cell whose path differs from its column's others' adds a
/// finding. So does each lift on a cell's path that has no cell of the
/// case, and a nearest lift whose cell of the case is built through other
/// lifts than the rest of the cell's path, so it isn't the cell the cell
/// is built through. Go: pathsCheck.
pub fn paths_check() -> Check {
    Check {
        name: Name::new("paths"),
        description: "Lists the lifts each column's cells are built through, from each corpus, each lift on a cell's path with no cell of the case, and each nearest lift whose cell is built otherwise.".to_owned(),
        run: Rc::new(|cells| {
            // "<case> <column>" → its cell's path.
            let mut paths: HashMap<String, &[String]> = HashMap::new();
            for c in cells {
                paths.insert(format!("{} {}", cell_case(c), c.column), &c.path);
            }
            let show = |path: &[String]| {
                if path.is_empty() {
                    "no lift".to_owned()
                } else {
                    path.join(", ")
                }
            };
            let mut findings = Vec::new();
            for c in cells {
                findings.push(format!(
                    "{} {}: through {}",
                    c.r#type,
                    c.column,
                    show(&c.path)
                ));
                for (i, l) in c.path.iter().enumerate() {
                    match paths.get(&format!("{} {l}", cell_case(c))) {
                        None => findings.push(format!(
                            "{} {}: {l} has no cell of {}",
                            c.r#type,
                            c.column,
                            cell_case(c)
                        )),
                        Some(p) if i == 0 && *p != &c.path[1..] => findings.push(format!(
                            "{} {}: {l}'s cell of {} is built through {}, and the cell through {} past it",
                            c.r#type,
                            c.column,
                            cell_case(c),
                            show(p),
                            show(&c.path[1..])
                        )),
                        Some(_) => {}
                    }
                }
            }
            Ok(findings)
        }),
    }
}

/// Changes the paths of the cells it reads, which no other check sees. Its
/// name sorts before paths_check's, so it runs first. Go:
/// pathMutatingCheck, which changes the copy of the cells it is given; a
/// check here reads the cells by reference, so it changes a copy of its
/// own.
pub fn path_mutating_check() -> Check {
    Check {
        name: Name::new("alters-paths"),
        description: "Changes the paths of the cells it reads, and finds nothing.".to_owned(),
        run: Rc::new(|cells| {
            let mut cells = cells.to_vec();
            for c in &mut cells {
                for l in &mut c.path {
                    *l = "changed".to_owned();
                }
            }
            Ok(Vec::new())
        }),
    }
}

/// Lists what a page made of evaluate's cases that ran shows. It leaves out
/// each case a gaps line marks, and each case built through a lift's case
/// a gaps line marks: the line freezes the lift's case, and the lift's
/// product still reaches the cases past it, which may be built on what the
/// gap says is wrong. Go: pageCheck.
pub fn page_check() -> Check {
    Check {
        name: Name::new("page"),
        description: "Lists what a page of evaluate's cases that ran shows, leaving out each known gap and each case built through one.".to_owned(),
        run: Rc::new(|cells| {
            // A cell, by its case and its column.
            let mut gapped = HashSet::new();
            for c in cells {
                if !c.gap.is_empty() {
                    gapped.insert(format!("{} {}", cell_case(c), c.column));
                }
            }
            let mut findings = Vec::new();
            for c in cells {
                let ran = matches!(
                    c.outcome,
                    Some(Outcome::Passed { .. } | Outcome::Failed { .. })
                );
                if c.column != "evaluate" || !ran {
                    continue;
                }
                let through: Vec<&str> = c
                    .path
                    .iter()
                    .filter(|l| gapped.contains(&format!("{} {l}", cell_case(c))))
                    .map(String::as_str)
                    .collect();
                if !c.gap.is_empty() {
                    findings.push(format!("{}: left out, a known gap", cell_case(c)));
                } else if !through.is_empty() {
                    findings.push(format!(
                        "{}: left out, built through the known gaps of {}",
                        cell_case(c),
                        through.join(", ")
                    ));
                } else {
                    findings.push(format!("{}: shown", cell_case(c)));
                }
            }
            Ok(findings)
        }),
    }
}

/// Registers the project, the root-package check and Script, then the
/// items. Go: checks.
fn checks(items: impl IntoIterator<Item = Item>) -> Registration {
    let mut r = register![project(), root_package(), script_type()];
    r.register(items);
    r
}

/// Step 8's declaration sets, by name. Go: outcomeRegistrations.
///
/// Go's cl-no-classify gives a classifier no Classify, and its
/// check-no-run a check no Run: neither compiles here, as hypercase's
/// doctests show, and the transcripts' runs of them are rules of the
/// rewrite table that drop them.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("outcomes", || {
        register![
            project_codes(),
            root_package(),
            circular(),
            script_type(),
            own![classified()]
        ]
    }),
    // judged, in a project that supplies Codes.
    ("judged-codes", || {
        register![
            project_codes(),
            root_package(),
            circular(),
            dangling(),
            malformed(),
            script_type(),
            own![with_judge(echo(), vec![circular(), dangling()])],
        ]
    }),
    // Classifiers that break a rule.
    ("cl-bad-name", || {
        let c = Classifier {
            name: Name::new("Steered"),
            ..steered_classifier()
        };
        register![
            project_codes(),
            root_package(),
            circular(),
            script_type(),
            own![with_classifier(echo(), c)]
        ]
    }),
    ("cl-no-description", || {
        let c = Classifier {
            description: " ".to_owned(),
            ..steered_classifier()
        };
        register![
            project_codes(),
            root_package(),
            circular(),
            script_type(),
            own![with_classifier(classified(), c)]
        ]
    }),
    // Corpus checks.
    ("tr-checks", || {
        perturbations([
            perturbation_type().into(),
            own![echo_judged(), looped(), upper()].into(),
            cells_check().into(),
            unsorted_check().into(),
            mutating_check().into(),
        ])
    }),
    ("check-gaps", || {
        perturbations([
            perturbation_type().into(),
            own![located_echo(), looped(), upper()].into(),
            located_check().into(),
        ])
    }),
    ("two-types-paths", || {
        register![
            project(),
            root_package(),
            malformed(),
            script_type(),
            grid_type(),
            own![
                parse(),
                grid_parse(),
                format(),
                path_mutating_check(),
                paths_check()
            ],
        ]
    }),
    ("ladder-page", || {
        ladder(
            project(),
            own![
                parse(),
                resolve(),
                evaluate(),
                format(),
                calc(),
                page_check()
            ],
        )
    }),
    ("tr-b-checks", || {
        let mut r = register![
            project(),
            perturbation_type(),
            own![with_name(echo_judged(), "copy"), cells_check()],
        ];
        r.register(sheets_props());
        r
    }),
    ("check-error", || {
        checks([
            own![echo()].into(),
            steered_check("fails", Vec::new(), Some("no case failed")).into(),
        ])
    }),
    ("check-panic", || {
        checks([own![
            echo(),
            Check {
                name: Name::new("boom"),
                description: "Panics.".to_owned(),
                run: Rc::new(|_| panic!("check boom")),
            }
        ]
        .into()])
    }),
    ("check-newline", || {
        checks([
            own![echo()].into(),
            steered_check("lines", vec!["one\ntwo".to_owned()], None).into(),
        ])
    }),
    ("check-empty", || {
        checks([
            own![echo()].into(),
            steered_check("empty", vec!["a".to_owned(), String::new()], None).into(),
        ])
    }),
    ("check-none", || {
        checks([
            own![echo()].into(),
            steered_check("none", Vec::new(), None).into(),
        ])
    }),
    ("check-bad-name", || {
        checks([
            own![echo()].into(),
            steered_check("Cells", Vec::new(), None).into(),
        ])
    }),
    ("check-twice", || {
        checks([
            own![echo()].into(),
            steered_check("none", Vec::new(), None).into(),
            steered_check("none", Vec::new(), None).into(),
        ])
    }),
    ("check-no-description", || {
        let mut c = steered_check("none", Vec::new(), None);
        c.description = "\n".to_owned();
        checks([own![echo()].into(), c.into()])
    }),
];
