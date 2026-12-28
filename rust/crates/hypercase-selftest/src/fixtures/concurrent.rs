// Ported from github.com/sdboyer/hypercase/fixtures_concurrent_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declaration sets of the packages that run their inputs at once.

use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use hypercase::archive::{Name, View};
use hypercase::decl::{CorpusType, CorpusView, Type};
use hypercase::{T, concurrent_inputs, root_package};
use jenny::fs::Fs;
use jenny::quote::quote;

use super::outcomes::cases_check;
use super::perturbations::{echo_judged, looped, perturbation_type, perturbations, upper};
use super::{Registered, echo, project, script_type, shout, steered};
use crate::{own, register};

/// A meeting is where the cases a meet instruction names wait for one
/// another: how many meet there, and how many have come. Go: meeting.
struct Meeting {
    count: usize,
    came: usize,
}

/// The meetings of the child's run, by name. Go: meetings.
static MEETINGS: Mutex<BTreeMap<String, Meeting>> = Mutex::new(BTreeMap::new());

/// What wakes the cases that wait at a meeting, once another case comes to
/// one. Go: each meeting's full, which is closed once count cases have
/// come.
static CAME: Condvar = Condvar::new();

/// How long a case waits at a meeting before it fails. The cases of inputs
/// that run at once come far sooner, so a case waits this long only where
/// its inputs run one at a time, and the case that came first would wait
/// for the others forever: the bound ends the run instead. Go: meetBound.
pub const MEET_BOUND: Duration = Duration::from_secs(60);

/// Waits at the meeting the instruction names, `<name> <count>`, until
/// count cases have come, which only cases that run at once can do. Past
/// [`MEET_BOUND`], it fails the case, and the run goes on. Go: meet.
pub fn meet(t: &T, instruction: &str) {
    let (name, count) = instruction.split_once(' ').unwrap_or((instruction, ""));
    let n = match count.parse::<usize>() {
        Ok(n) if !name.is_empty() && n >= 1 => n,
        _ => t.fatal(format!(
            "meet: {} names no meeting: give its name, then how many cases meet there",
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
            "the {n} cases that meet at {name} didn't all come within {}s: their inputs didn't run at once",
            MEET_BOUND.as_secs()
        ));
    }
}

/// The archives of testdata/script/, as a corpus type whose from_view
/// panics on an input whose view has the file view/panics, with the file's
/// text. Go has none: hypercase makes a Go corpus type's value itself, and
/// nothing of the package's runs as it does.
pub struct ViewPanics(CorpusView);

impl CorpusType for ViewPanics {
    fn from_view(view: CorpusView) -> ViewPanics {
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
fn view_panics_type() -> Type<ViewPanics> {
    Type {
        dir: Name::new("script"),
        description: "Trees of instructions, under in/<tree>/, whose view panics where in/view/panics says so.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// The declaration sets of the packages that run their inputs at once,
/// and of their twins that don't, by name: concurrent-meet's archives
/// meet, so its cases pass only where its inputs run at once; concurrent
/// and one-at-a-time are one declaration set, which runs its inputs at
/// once, and one at a time. Go: concurrentRegistrations, which has no
/// view-panics and view-panics-at-once: echo over [`ViewPanics`], one
/// input at a time and at once.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("concurrent-meet", || {
        register![
            project(),
            root_package(),
            script_type(),
            concurrent_inputs(),
            own![echo()]
        ]
    }),
    ("concurrent", || {
        perturbations([
            concurrent_inputs().into(),
            perturbation_type().into(),
            own![echo_judged(), shout(), looped(), upper()].into(),
            cases_check().into(),
        ])
    }),
    ("one-at-a-time", || {
        perturbations([
            perturbation_type().into(),
            own![echo_judged(), shout(), looped(), upper()].into(),
            cases_check().into(),
        ])
    }),
    ("concurrent-twice", || {
        register![project(), concurrent_inputs(), concurrent_inputs()]
    }),
    ("view-panics", || {
        register![
            project(),
            view_panics_type(),
            own![steered::<ViewPanics>("echo", "do")]
        ]
    }),
    ("view-panics-at-once", || {
        register![
            project(),
            view_panics_type(),
            concurrent_inputs(),
            own![steered::<ViewPanics>("echo", "do")]
        ]
    }),
];
