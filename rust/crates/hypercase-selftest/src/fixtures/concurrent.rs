// Ported from github.com/sdboyer/hypercase/fixtures_concurrent_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declaration sets of the packages that run their inputs at once.

use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{Format, FormatType, FormatView, Inputs, Output, Perturbation};
use hypercase::{FileMorphism, T, concurrent_inputs, root_package};
use jenny::fs::Fs;
use jenny::quote::quote;
use jenny::{Files, r#for, new_file};

use super::chain::{Export, import_outputs, imported_from, plain_export_format};
use super::outcomes::hypercases_check;
use super::perturbations::{echo_judged, looped, perturbation_format, perturbations, upper};
use super::{Registered, echo, project, script_format, shout, steered};
use crate::{own, register};

/// A meeting is where the hypercases a meet instruction names wait for one
/// another: how many meet there, and how many have come. Go: meeting.
struct Meeting {
    count: usize,
    came: usize,
}

/// The meetings of the child's run, by name. Go: meetings.
static MEETINGS: Mutex<BTreeMap<String, Meeting>> = Mutex::new(BTreeMap::new());

/// What wakes the hypercases that wait at a meeting, once another hypercase comes to
/// one. Go: each meeting's full, which is closed once count hypercases have
/// come.
static CAME: Condvar = Condvar::new();

/// How long a hypercase waits at a meeting before it fails. The hypercases of inputs
/// that run at once come far sooner, so a hypercase waits this long only where
/// its inputs run one at a time, and the hypercase that came first would wait
/// for the others forever: the bound ends the run instead. Go: meetBound.
pub const MEET_BOUND: Duration = Duration::from_secs(60);

/// Waits at the meeting the instruction names, `<name> <count>`, until
/// count hypercases have come, which only hypercases that run at once can do. Past
/// [`MEET_BOUND`], it fails the hypercase, and the run goes on. Go: meet.
pub fn meet(t: &T, instruction: &str) {
    let (name, count) = instruction.split_once(' ').unwrap_or((instruction, ""));
    let n = match count.parse::<usize>() {
        Ok(n) if !name.is_empty() && n >= 1 => n,
        _ => t.fatal(format!(
            "meet: {} names no meeting: give its name, then how many hypercases meet there",
            quote(instruction)
        )),
    };
    let met = {
        let mut meetings = MEETINGS.lock().expect("the meetings");
        let m = meetings
            .entry(name.to_owned())
            .or_insert(Meeting { count: n, came: 0 });
        m.came += 1;
        CAME.notify_all();
        let (_meetings, waited) = CAME
            .wait_timeout_while(meetings, MEET_BOUND, |ms| {
                let m = &ms[name];
                m.came < m.count
            })
            .expect("the meetings");
        !waited.timed_out()
    };
    if !met {
        t.fatal(format!(
            "the {n} hypercases that meet at {name} didn't all come within {}s: their inputs didn't run at once",
            MEET_BOUND.as_secs()
        ));
    }
}

/// The archives of testdata/script/, as a format whose from_view
/// panics on an input whose view has the file view/panics, with the file's
/// text. Go has none: hypercase makes the value of a Go format's type itself, and
/// nothing of the package's runs as it does.
pub struct ViewPanics(FormatView);

impl FormatType for ViewPanics {
    fn from_view(view: FormatView) -> ViewPanics {
        if let Ok(text) = view.view().read_file("view/panics") {
            panic!("{}", String::from_utf8_lossy(&text).trim_end());
        }
        ViewPanics(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// [`ViewPanics`]'s declaration, of testdata/script/.
fn view_panics_format() -> Format<ViewPanics> {
    Format {
        dir: Name::new("script"),
        description: "Trees of instructions, under in/<tree>/, whose view panics where in/view/panics says so.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// A file morphism from [`Export`] to [`ViewPanics`], which makes each
/// file import/out/<path> of the export as the product's <path>, as the
/// chain's import does: so the product's from_view panics where the export
/// has import/out/view/panics. Go has none: hypercase makes a Go product's
/// value itself.
fn import_view_panics() -> FileMorphism<Export, ViewPanics> {
    let j = r#for::<Export>([]).new("import", |input: &Export| -> Result<Files, jenny::Error> {
        let mut made = Vec::new();
        for p in archive::paths(input.view())? {
            if let Some(rest) = p.strip_prefix("import/out/") {
                made.push(new_file(rest.to_owned(), input.view().read_file(&p)?, &[]).into());
            }
        }
        Ok(Files(made))
    });
    let product = |pattern: &str, description: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: Some(Inputs::Func(imported_from("import"))),
    };
    FileMorphism {
        name: Name::new("import"),
        description: "Imports the export as trees whose view panics where view/panics says so."
            .to_owned(),
        outputs: import_outputs(),
        product: vec![
            product(
                "do/out/*",
                "An output echo prints, as the product's do/ tree says.",
            ),
            product(
                "view/*",
                "What the product's view does, as its view/ tree says.",
            ),
        ],
        run: Arc::new(move |t, input: &Export| {
            Ok(j.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
        }),
        product_type: PhantomData,
    }
}

/// A perturbation over [`ViewPanics`] that adds tr/made to the base's input
/// view, and, where the base has tr/panics, view/panics with its text: so
/// the variant's from_view panics where its base has tr/panics. Go has
/// none: hypercase makes the value of a Go format's type itself.
fn panicky() -> Perturbation<ViewPanics> {
    Perturbation {
        name: Name::new("panicky"),
        description:
            "Adds tr/made, and view/panics with the text of the base's tr/panics, where it has one."
                .to_owned(),
        gives: Vec::new(),
        keeps: Vec::new(),
        probe: None,
        jenny: r#for::<ViewPanics>([]).new(
            "panicky",
            |base: &ViewPanics| -> Result<Files, jenny::Error> {
                let mut files = BTreeMap::new();
                for p in archive::paths(base.view())? {
                    let data = base.view().read_file(&p)?;
                    files.insert(p, data);
                }
                files.insert("tr/made".to_owned(), b"made\n".to_vec());
                if let Some(text) = files.get("tr/panics").cloned() {
                    files.insert("view/panics".to_owned(), text);
                }
                Ok(Files(
                    files
                        .into_iter()
                        .map(|(p, data)| new_file(p, data, &[]).into())
                        .collect(),
                ))
            },
        ),
    }
}

/// [`view_panics_format`], with the perturbation [`panicky`].
fn panicky_format() -> Format<ViewPanics> {
    Format {
        perturbations: vec![panicky()],
        ..view_panics_format()
    }
}

/// The declaration sets of the packages that run their inputs at once,
/// and of their twins that don't, by name: concurrent-meet's archives
/// meet, so its hypercases pass only where its inputs run at once; concurrent
/// and one-at-a-time are one declaration set, which runs its inputs at
/// once, and one at a time. Go: concurrentRegistrations, which has no
/// view-panics and view-panics-at-once: echo over [`ViewPanics`], one
/// input at a time and at once; and no product-panics and
/// product-panics-at-once: echo over ViewPanics, which
/// [`import_view_panics`] makes of each export, and plain over the export,
/// one input at a time and at once; and no panicky and panicky-at-once:
/// echo and [`panicky`] over ViewPanics, one input at a time and at
/// once.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("concurrent-meet", || {
        register![
            project(),
            root_package(),
            script_format(),
            concurrent_inputs(),
            own![echo()]
        ]
    }),
    ("concurrent", || {
        perturbations([
            concurrent_inputs().into(),
            perturbation_format().into(),
            own![echo_judged(), shout(), looped(), upper()].into(),
            hypercases_check().into(),
        ])
    }),
    ("one-at-a-time", || {
        perturbations([
            perturbation_format().into(),
            own![echo_judged(), shout(), looped(), upper()].into(),
            hypercases_check().into(),
        ])
    }),
    ("concurrent-twice", || {
        register![project(), concurrent_inputs(), concurrent_inputs()]
    }),
    ("view-panics", || {
        register![
            project(),
            view_panics_format(),
            own![steered::<ViewPanics>("echo", "do")]
        ]
    }),
    ("view-panics-at-once", || {
        register![
            project(),
            view_panics_format(),
            concurrent_inputs(),
            own![steered::<ViewPanics>("echo", "do")]
        ]
    }),
    ("product-panics", || {
        register![
            project(),
            view_panics_format(),
            plain_export_format(),
            own![
                import_view_panics(),
                steered::<ViewPanics>("echo", "do"),
                steered::<Export>("plain", "do")
            ]
        ]
    }),
    ("product-panics-at-once", || {
        register![
            project(),
            view_panics_format(),
            plain_export_format(),
            concurrent_inputs(),
            own![
                import_view_panics(),
                steered::<ViewPanics>("echo", "do"),
                steered::<Export>("plain", "do")
            ]
        ]
    }),
    ("panicky", || {
        register![
            project(),
            panicky_format(),
            own![steered::<ViewPanics>("echo", "do"), panicky()]
        ]
    }),
    ("panicky-at-once", || {
        register![
            project(),
            panicky_format(),
            concurrent_inputs(),
            own![steered::<ViewPanics>("echo", "do"), panicky()]
        ]
    }),
];
