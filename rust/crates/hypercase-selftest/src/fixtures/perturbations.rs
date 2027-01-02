// Ported from github.com/sdboyer/hypercase/fixtures_perturbations_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 7's declarations: perturbations over Script.

use std::collections::BTreeMap;
use std::sync::Arc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{Flaw, Format, FormatType, Perturbation};
use hypercase::{Item, Morphism, Registration, Suite, root_package};
use jenny::Files;
use jenny::fs::Fs;

use super::morphisms::{evaluate, parse, resolve};
use super::{
    Other, Registered, Script, circular, dangling, do_output, echo, loop_, malformed, other_format,
    project, script_format, shout, steered, steered_outputs, steered_probe, upper_str, with_judge,
    with_name, with_outputs, with_probe,
};
use crate::{own, register};

/// The files of a base's input view, by path, as a perturbation's change
/// edits them.
pub type ViewFiles = BTreeMap<String, Vec<u8>>;

/// A perturbation's further reason to say no to a base, by its input view.
pub type Decline = fn(&View) -> Result<(), String>;

/// A perturbation over Script that copies the base's input view and applies
/// `change` to it. Its probe says no with `decline`'s reason, and the
/// base's tr/ tree steers how it goes wrong:
///
/// ```text
/// tr/probe        the probe says no with the reason it holds, and an
///                 empty one with no reason
/// tr/probe-panic  the probe panics with what it holds
/// tr/error        the jenny fails with what it holds
/// tr/panic        the jenny panics with what it holds
/// tr/same         the jenny makes the base's view, unchanged
/// tr/flat         the jenny adds a file outside any tree
/// tr/question     the jenny adds do/out/?.txt, whose name has a question
///                 mark
/// tr/temp         the jenny adds tr/.hypercase-tmp-p, whose name starts
///                 with the prefix of hypercase's temp files
/// tr/newline      the jenny adds do/out/a<newline>b.txt, whose name has
///                 a newline
/// tr/marker       the jenny adds do/out/m.txt, with a line shaped like a
///                 section marker
/// tr/nest         the jenny adds tr/nest/x, below the file tr/nest
/// ```
///
/// Go: steeredPerturbation.
pub fn steered_perturbation(
    name: &'static str,
    description: &str,
    change: fn(&mut ViewFiles),
    decline: Option<Decline>,
) -> Perturbation<Script> {
    Perturbation {
        name: Name::new(name),
        description: description.to_owned(),
        gives: Vec::new(),
        keeps: Vec::new(),
        probe: Some(Arc::new(move |base: &Script| {
            steered_probe(base.view(), "tr")?;
            match decline {
                Some(decline) => decline(base.view()),
                None => Ok(()),
            }
        })),
        jenny: jenny::r#for::<Script>([]).new(
            name,
            move |base: &Script| -> Result<Files, jenny::Error> {
                let paths = archive::paths(base.view())?;
                let mut files = ViewFiles::new();
                for p in paths {
                    let data = base.view().read_file(&p)?;
                    files.insert(p, data);
                }
                let trimmed = |data: &[u8]| {
                    String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(data)).into_owned()
                };
                if let Some(data) = files.get("tr/error") {
                    return Err(jenny::Error::new(trimmed(data)));
                }
                if let Some(data) = files.get("tr/panic") {
                    panic!("{}", trimmed(data));
                }
                if !files.contains_key("tr/same") {
                    change(&mut files);
                }
                if files.contains_key("tr/flat") {
                    files.insert("flat".to_owned(), b"x\n".to_vec());
                }
                if files.contains_key("tr/question") {
                    files.insert("do/out/?.txt".to_owned(), b"x\n".to_vec());
                }
                if files.contains_key("tr/temp") {
                    files.insert("tr/.hypercase-tmp-p".to_owned(), b"x\n".to_vec());
                }
                if files.contains_key("tr/newline") {
                    files.insert("do/out/a\nb.txt".to_owned(), b"x\n".to_vec());
                }
                if files.contains_key("tr/marker") {
                    files.insert("do/out/m.txt".to_owned(), b"a\n-- x --\n".to_vec());
                }
                if files.contains_key("tr/nest") {
                    files.insert("tr/nest/x".to_owned(), b"x\n".to_vec());
                }
                Ok(files
                    .into_iter()
                    .map(|(p, data)| jenny::new_file(p, data, &[]).into())
                    .collect())
            },
        ),
    }
}

/// Go's bytes.ToUpper, by Go's strings.ToUpper of the bytes read as UTF-8,
/// which is the same for the UTF-8 the fixtures' files hold.
fn to_upper(data: &[u8]) -> Vec<u8> {
    upper_str(&String::from_utf8_lossy(data)).into_bytes()
}

/// Makes echo and resolve err, as on a cycle, and gives circular. Go:
/// looped.
pub fn looped() -> Perturbation<Script> {
    let mut tr = steered_perturbation(
        "looped",
        "Adds do/error and resolve/error, so echo and resolve err as on a cycle.",
        |files| {
            files.insert("do/error".to_owned(), b"A1 -> A1: cycle\n".to_vec());
            files.insert("resolve/error".to_owned(), b"A1 -> A1: cycle\n".to_vec());
        },
        Some(|input| {
            if input.stat("do/error").is_ok() {
                return Err("the base's do/ tree already errs".to_owned());
            }
            Ok(())
        }),
    );
    tr.gives = vec![circular()];
    tr
}

/// Whether the base's do/out/ holds any entry: Go's
/// `len(fs.Glob(in, "do/out/*")) > 0`, as Glob lists the directory and
/// matches every name in it.
fn has_output(input: &View) -> bool {
    input.read_dir("do/out").is_ok_and(|es| !es.is_empty())
}

/// upper's probe, beside the tr/ tree's: it declines a base whose do/ tree
/// has no output.
fn upper_decline(input: &View) -> Result<(), String> {
    if !has_output(input) {
        return Err("the base's do/ tree has no output".to_owned());
    }
    Ok(())
}

const UPPER_DESCRIPTION: &str = "Uppercases every file under do/out/.";

/// Changes what echo prints, and keeps circular and dangling. Go: upper.
pub fn upper() -> Perturbation<Script> {
    let mut tr = steered_perturbation(
        "upper",
        UPPER_DESCRIPTION,
        |files| {
            for (p, data) in files.iter_mut() {
                if p.starts_with("do/out/") {
                    *data = to_upper(data);
                }
            }
        },
        Some(upper_decline),
    );
    tr.keeps = vec![circular(), dangling()];
    tr
}

/// upper with its jenny's code changed: it uppercases every file under
/// do/out/, and doubles it. Its declaration is upper's. Go: upperTwice.
pub fn upper_twice() -> Perturbation<Script> {
    let mut tr = steered_perturbation(
        "upper",
        UPPER_DESCRIPTION,
        |files| {
            for (p, data) in files.iter_mut() {
                if p.starts_with("do/out/") {
                    *data = to_upper(data).repeat(2);
                }
            }
        },
        None,
    );
    let u = upper();
    tr.probe = u.probe;
    tr.keeps = u.keeps;
    tr
}

/// Adds a file, for the ways a perturbation goes wrong. Go: poke.
pub fn poke() -> Perturbation<Script> {
    steered_perturbation(
        "poke",
        "Adds do/out/p.txt.",
        |files| {
            files.insert("do/out/p.txt".to_owned(), b"poked\n".to_vec());
        },
        None,
    )
}

/// Removes a file, so its variants have a delete section, and adds one, so
/// it makes a variant of any base. Go: trim.
pub fn trim() -> Perturbation<Script> {
    let mut tr = steered_perturbation(
        "trim",
        "Removes do/out/values.txt, and adds do/out/k.txt.",
        |files| {
            files.remove("do/out/values.txt");
            files.insert("do/out/k.txt".to_owned(), b"kept\n".to_vec());
        },
        None,
    );
    tr.keeps = vec![circular()];
    tr
}

/// The script type with upper and looped. Go: perturbationFormat.
pub fn perturbation_format() -> Format<Script> {
    format_with(vec![upper(), looped()])
}

/// The script type with poke. Go: pokeFormat.
pub fn poke_format() -> Format<Script> {
    format_with(vec![poke()])
}

/// The perturbation, renamed. Go: withPerturbationName.
pub fn with_perturbation_name(
    mut tr: Perturbation<Script>,
    name: &'static str,
) -> Perturbation<Script> {
    tr.name = Name::new(name);
    tr
}

/// The script type with the given perturbations. Go: formatWith.
pub fn format_with(trs: Vec<Perturbation<Script>>) -> Format<Script> {
    Format {
        perturbations: trs,
        ..script_format()
    }
}

/// circular, dangling and malformed. Go: sheetsFlaws.
pub fn sheets_flaws() -> [Item; 3] {
    [circular().into(), dangling().into(), malformed().into()]
}

/// Registers the project, the root-package check, circular, dangling and
/// malformed, then the items. Go: perturbations.
pub fn perturbations(items: impl IntoIterator<Item = Item>) -> Registration {
    let mut r = register![project(), root_package()];
    r.register(sheets_flaws());
    r.register(items);
    r
}

/// Registers the project, then the items, then circular, dangling and
/// malformed: the registrations of a package below the root that runs
/// the perturbations' types.
fn below(items: impl IntoIterator<Item = Item>) -> Registration {
    let mut r = register![project()];
    r.register(items);
    r.register(sheets_flaws());
    r
}

/// echo, judging its error by circular and dangling. Go: echoJudged.
pub fn echo_judged() -> Suite<Script> {
    with_judge(echo(), vec![circular(), dangling()])
}

/// A morphism named as Go's morphism-variant and morphism-perturbation
/// rename parse.
fn parse_named(name: &'static str) -> Morphism<Script, super::morphisms::Parsed> {
    Morphism {
        name: Name::new(name),
        ..parse()
    }
}

/// looped, with other gives and keeps.
fn looped_with(gives: Vec<Flaw>, keeps: Vec<Flaw>) -> Perturbation<Script> {
    let mut tr = looped();
    tr.gives = gives;
    tr.keeps = keeps;
    tr
}

/// upper, with other gives and keeps.
fn upper_with(gives: Vec<Flaw>, keeps: Vec<Flaw>) -> Perturbation<Script> {
    let mut tr = upper();
    tr.gives = gives;
    tr.keeps = keeps;
    tr
}

/// Step 7's declaration sets, by name. Go: perturbationRegistrations.
///
/// Go's tr-bare gives a perturbation to Register, and its tr-use one to Use:
/// neither compiles here, as hypercase's doctests show, and the
/// transcripts' runs of them are rules of the rewrite table that drop
/// them.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("variants", || {
        perturbations([script_format().into(), own![echo_judged()].into()])
    }),
    ("variants-b", || {
        below([script_format().into(), own![shout()].into()])
    }),
    ("perturbations", || {
        perturbations([
            perturbation_format().into(),
            own![echo_judged(), looped(), upper()].into(),
        ])
    }),
    // tr-nested is perturbations, with echo's outputs one directory down.
    ("tr-nested", || {
        let mut outputs = steered_outputs("do");
        outputs.push(do_output("*/*", "A file one directory down."));
        perturbations([
            perturbation_format().into(),
            own![with_outputs(echo_judged(), outputs), looped(), upper()].into(),
        ])
    }),
    ("tr-ladder", || {
        perturbations([
            perturbation_format().into(),
            own![parse(), resolve(), looped(), upper()].into(),
        ])
    }),
    // The input stops before evaluate's hypercase of looped's variant: resolve
    // errs on it.
    ("tr-ladder-eval", || {
        perturbations([
            perturbation_format().into(),
            own![parse(), resolve(), evaluate(), looped(), upper()].into(),
        ])
    }),
    ("tr-unowned", || {
        perturbations([perturbation_format().into(), own![echo_judged()].into()])
    }),
    // tr-owns-looped leaves upper to another package.
    ("tr-owns-looped", || {
        perturbations([
            perturbation_format().into(),
            own![echo_judged(), looped()].into(),
        ])
    }),
    // tr-unowned-noroot is tr-unowned without the root-package check.
    ("tr-unowned-noroot", || {
        below([perturbation_format().into(), own![echo_judged()].into()])
    }),
    ("tr-b", || {
        below([
            perturbation_format().into(),
            own![with_name(echo_judged(), "copy")].into(),
        ])
    }),
    ("tr-b-probe", || {
        below([
            perturbation_format().into(),
            own![with_name(with_probe(echo_judged()), "copy")].into(),
        ])
    }),
    ("tr-b-keep", || {
        below([
            perturbation_format().into(),
            own![
                with_name(with_probe(echo_judged()), "copy"),
                with_name(echo_judged(), "keep")
            ]
            .into(),
        ])
    }),
    ("tr-b-owns", || {
        below([
            perturbation_format().into(),
            own![with_name(echo_judged(), "copy"), upper()].into(),
        ])
    }),
    ("tr-b-differs", || {
        below([
            format_with(vec![looped()]).into(),
            own![with_name(echo_judged(), "copy")].into(),
        ])
    }),
    // looped gives nothing, so its variant's error is unexpected, and
    // upper gives circular, which echo rejects and still passes.
    ("tr-flaws", || {
        let lp = || looped_with(Vec::new(), Vec::new());
        let up = || upper_with(vec![circular()], vec![dangling()]);
        perturbations([
            format_with(vec![up(), lp()]).into(),
            own![echo_judged(), lp(), up()].into(),
        ])
    }),
    ("tr-jenny", || {
        perturbations([
            format_with(vec![upper_twice(), looped()]).into(),
            own![echo_judged(), looped(), upper_twice()].into(),
        ])
    }),
    ("tr-b-jenny", || {
        below([
            format_with(vec![upper_twice(), looped()]).into(),
            own![with_name(echo_judged(), "copy")].into(),
        ])
    }),
    ("poke", || {
        perturbations([poke_format().into(), own![echo_judged(), poke()].into()])
    }),
    ("trim", || {
        perturbations([
            format_with(vec![trim()]).into(),
            own![echo_judged(), trim()].into(),
        ])
    }),
    ("poke-b", || {
        below([
            poke_format().into(),
            own![with_name(echo_judged(), "copy")].into(),
        ])
    }),
    // Refusals at registration.
    ("tr-own-twice", || {
        perturbations([perturbation_format().into(), own![looped(), looped()].into()])
    }),
    ("tr-bad-name", || {
        perturbations([format_with(vec![with_perturbation_name(looped(), "Looped")]).into()])
    }),
    ("tr-two-names", || {
        perturbations([format_with(vec![looped(), with_perturbation_name(upper(), "looped")]).into()])
    }),
    ("tr-no-jenny", || {
        let mut tr = looped();
        tr.jenny = jenny::Jenny::default();
        perturbations([format_with(vec![tr]).into()])
    }),
    ("tr-gives-keeps", || {
        perturbations([format_with(vec![looped_with(vec![circular()], vec![circular()])]).into()])
    }),
    ("tr-gives-twice", || {
        perturbations([
            format_with(vec![looped_with(vec![circular(), circular()], Vec::new())]).into(),
        ])
    }),
    ("tr-keeps-twice", || {
        perturbations([
            format_with(vec![upper_with(Vec::new(), vec![dangling(), dangling()])]).into(),
        ])
    }),
    ("suite-variant", || {
        perturbations([
            script_format().into(),
            own![with_name(echo(), "variant")].into(),
        ])
    }),
    ("suite-perturbation", || {
        perturbations([
            script_format().into(),
            own![with_name(echo(), "perturbation")].into(),
        ])
    }),
    ("morphism-variant", || {
        perturbations([script_format().into(), own![parse_named("variant")].into()])
    }),
    ("morphism-perturbation", || {
        perturbations([
            script_format().into(),
            own![parse_named("perturbation")].into(),
        ])
    }),
    // Refusals once initialization is over.
    ("tr-own-unlisted", || {
        perturbations([
            format_with(vec![looped()]).into(),
            own![echo_judged(), looped(), upper()].into(),
        ])
    }),
    ("tr-own-no-type", || {
        perturbations([
            other_format().into(),
            own![steered::<Other>("echo", "do"), looped()].into(),
        ])
    }),
    ("tr-own-differs", || {
        let mut tr = looped();
        tr.description = "Another description.".to_owned();
        perturbations([
            perturbation_format().into(),
            own![echo_judged(), tr, upper()].into(),
        ])
    }),
    ("tr-unregistered-gives", || {
        register![
            project(),
            root_package(),
            dangling(),
            format_with(vec![looped()]),
            own![with_judge(echo(), vec![dangling()]), looped()],
        ]
    }),
    ("tr-unregistered-keeps", || {
        register![
            project(),
            root_package(),
            dangling(),
            format_with(vec![upper()]),
            own![with_judge(echo(), vec![dangling()]), upper()],
        ]
    }),
    ("tr-other-description", || {
        register![
            project(),
            root_package(),
            loop_(),
            dangling(),
            format_with(vec![upper()]),
            own![with_judge(echo(), vec![loop_()]), upper()],
        ]
    }),
    ("tr-other-gives", || {
        register![
            project(),
            root_package(),
            loop_(),
            dangling(),
            format_with(vec![looped()]),
            own![with_judge(echo(), vec![loop_()]), looped()],
        ]
    }),
    ("tr-no-description", || {
        let tr = || {
            let mut tr = looped();
            tr.description = " ".to_owned();
            tr
        };
        perturbations([
            format_with(vec![tr()]).into(),
            own![echo_judged(), tr()].into(),
        ])
    }),
];
