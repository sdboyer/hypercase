// Ported from github.com/sdboyer/hypercase/closing.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// A hypercase's failure is a list of notes, each one problem of the hypercase: its
// body says what is wrong, and its last line, its closing, what to do. One
// function, close, gives every closing, from what the package's update does
// with the hypercase, as the staging tells: the note's own default where the
// update does with the hypercase what this run does, what the update does where
// it does otherwise, and that the package can't tell where it doesn't own
// every file morphism on the hypercase's path. A note's default is all a
// message site gives of its closing, and report, which takes the notes and
// the staging, is the one way a hypercase's notes fail its test. The notes of a
// perturbation's variant that are about no one hypercase close on their
// defaults, and fail the variant's test through report too.

use std::sync::{Arc, RwLock};

use jenny::quote::quote;
use serde::{Deserialize, Serialize};

use crate::archive::{Name, Outcome};
use crate::internal::json;
use crate::run::{
    AnInput, ERROR_FILE, HypercaseResult, INPUTS_FILE, OUTCOME_FILE, Runner, and_list,
};
use crate::stages::UpdateFate;
use crate::suite::{RegisteredMorphism, Test};
use crate::toolchain::ROOT_POSSESSIVE;

pub use choke::HypercaseFailure;
pub(crate) use choke::report;

/// What a note is about, which decides what its closing says when the
/// update does otherwise with the hypercase than this run. Go: noteKind, ten
/// iota constants, whose values the discriminants keep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NoteKind {
    /// What the hypercase's run, its code, its test, its probe or the project's
    /// hooks did wrong on the input, a failure of its test among them. Go:
    /// aboutFault.
    Fault = 0,
    /// A file the hypercase made, or a file morphism's product file, that
    /// differs from its golden or has none. Go: aboutFile.
    File = 1,
    /// The hypercase's outcome, which differs from its golden or has none. Go:
    /// aboutOutcome.
    Outcome = 2,
    /// A file the hypercase commits under out/<test>/<lang>/ that this run doesn't
    /// produce. Go: aboutOrphan.
    Orphan = 3,
    /// A file of a file morphism's committed product that this run of the
    /// morphism doesn't make. Go: aboutProductOrphan.
    ProductOrphan = 4,
    /// A gap that marks a hypercase that ran nothing. Go: aboutGap.
    Gap = 5,
    /// A gap that marks a hypercase whose test passes. Go: aboutClosed.
    Closed = 6,
    /// A probe's fault in a hypercase that ran nothing: it said the input isn't
    /// for it with no reason, or with one an outcome can't hold, so the
    /// hypercase has no outcome. Go: aboutProbeFault.
    ProbeFault = 7,
    /// A hypercase a gap marks, other than a closed gap, whose run
    /// differs from its committed files, or that lacks an outcome. Go:
    /// aboutKnownGap.
    KnownGap = 8,
    /// The committed inputs of a perturbation's variant, which differ from
    /// what the perturbation makes, are invalid or missing, or are written
    /// where the perturbation declines the base; or its declined section,
    /// which is missing or differs where the perturbation declines the base,
    /// or is written where it makes the variant. Such a note is about no
    /// one hypercase. Go: aboutInputs.
    Inputs = 9,
    /// A `variant/*` line of the base's gaps that marks no hypercase of a
    /// hand-written variant. Such a note is about no one hypercase. Go:
    /// aboutVariantsGap.
    VariantsGap = 10,
}

/// A note's kind's name, as Go's NoteKinds names each: its constant's
/// name less "about", first letter lowered, by the kind's value.
#[cfg_attr(not(feature = "testkit"), allow(dead_code))]
pub(crate) const NOTE_KINDS: [&str; 11] = [
    "fault",
    "file",
    "outcome",
    "orphan",
    "productOrphan",
    "gap",
    "closed",
    "probeFault",
    "knownGap",
    "inputs",
    "variantsGap",
];

/// One problem of a hypercase: `body` says what is wrong, and `def` what to do
/// when the update does with the hypercase what this run does. `file` is the
/// section a note about one file is about, which a closing may say the
/// update leaves, removes or may still write.
#[derive(Clone)]
pub(crate) struct Note {
    pub(crate) kind: NoteKind,
    pub(crate) file: String,
    pub(crate) body: String,
    pub(crate) def: Closing,
}

/// A hypercase's notes, in the order its message gives them.
#[derive(Clone, Default)]
pub(crate) struct Notes(pub(crate) Vec<Note>);

impl Notes {
    /// Adds a note of the given kind, with its body and its default
    /// closing.
    pub(crate) fn add(&mut self, kind: NoteKind, body: impl Into<String>, def: Closing) {
        self.0.push(Note {
            kind,
            file: String::new(),
            body: body.into(),
            def,
        });
    }

    /// Adds a note about one section, `file`.
    pub(crate) fn add_file(
        &mut self,
        kind: NoteKind,
        file: impl Into<String>,
        body: impl Into<String>,
        def: Closing,
    ) {
        self.0.push(Note {
            kind,
            file: file.into(),
            body: body.into(),
            def,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// Adds `other`'s notes after these.
    pub(crate) fn append(&mut self, other: &Notes) {
        self.0.extend(other.0.iter().cloned());
    }
}

/// What to do, its advice, which says nothing of what an update does, and
/// what it claims the update does, writes and leaves. Every sentence of a
/// closing that says what an update does comes from its claims, which
/// render their own words.
#[derive(Clone, Debug, Default)]
pub(crate) struct Closing {
    pub(crate) advice: String,
    pub(crate) claims: Claims,
}

impl Closing {
    /// A closing with advice and claims. Go: closing{advice, claims}.
    pub(crate) fn new(advice: impl Into<String>, claims: Claims) -> Closing {
        Closing {
            advice: advice.into(),
            claims,
        }
    }

    /// A closing with advice alone. Go: closing{advice: advice}.
    pub(crate) fn advice(advice: impl Into<String>) -> Closing {
        Closing::new(advice, Claims::default())
    }

    /// A closing with claims alone. Go: closing{claims: claims}.
    pub(crate) fn claims(claims: Claims) -> Closing {
        Closing::new(String::new(), claims)
    }
}

/// What a closing says the update does with a hypercase, and writes or leaves.
/// The self-tests check each field against what the update did. A file is
/// named as a message names it, by its member's name in the archive's
/// packed file in the Rust harness directory. Its JSON is Go's, which the
/// record of [`testkit`](crate::testkit) keeps: each field under its name
/// in camelCase, left out where it is empty. Go: claims.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Claims {
    /// What the update does with the hypercase, as its fate there is worded,
    /// where it does otherwise than this run. It is "" in the note's
    /// default, which the update does where it does what this run does,
    /// and where the package can't tell.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub does: String,
    /// The update runs the hypercase on another value than this run, which ran
    /// it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub another: bool,
    /// The perturbation on whose output the update stages the input, a variant
    /// of it, where this run reads its committed inputs.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub variant: String,
    /// The file morphism the update reruns, whose committed outcome and
    /// product this run reads: the last on the hypercase's path that the update
    /// reaches.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub reruns: String,
    /// The last file morphism on the hypercase's path, whose committed outcome
    /// and product this run reads, where, in the update,
    /// the input stops at a morphism before every file morphism there,
    /// so it reaches none of them, and stages no variant.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub reads: String,
    /// The file morphism on the hypercase's path whose hypercase the update writes
    /// nothing for, as a problem of the hypercase keeps it from being written,
    /// so the update writes nothing for the hypercase either.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub unwritten: String,
    /// The file morphism on the hypercase's path that the package doesn't own,
    /// so it can't tell what the update does with the hypercase: a normal run of
    /// the package reads the morphism's committed outcome and product, and
    /// only the package that owns it runs it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub cant_tell: String,
    /// Of a file morphism's hypercase that is a known gap: the update writes
    /// the hypercases past the morphism from what it makes now, and leaves the
    /// hypercase's committed outcome and product in place.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub past_fresh: bool,
    /// What the update writes for the hypercase, if anything, is its run's.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub run_writes: bool,
    /// A section the update's run of the hypercase, on another value, may still
    /// write.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub may_write: String,
    /// The outcome the update writes for the hypercase, as its file holds it,
    /// less its newline.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub outcome: String,
    /// This run's outcome differs from what the update writes.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub differs: bool,
    /// The update writes the probe's panic in error.txt.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub panic: bool,
    /// The update writes nothing for the hypercase.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub nothing: bool,
    /// A gap marks the hypercase.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub marked_with_files: bool,
    /// A section the update writes.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub writes: String,
    /// The sections of a known gap's framework files that the update
    /// adds, changing nothing else of the hypercase.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub only_adds: Vec<String>,
    /// A section the update leaves in place.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub leaves: String,
    /// A section the update removes.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub removes: String,
    /// The perturbation whose variant's inputs the update removes.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub removes_inputs: String,
    /// The perturbation whose variant's inputs, which the archive lacks, the
    /// update writes.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub writes_inputs: String,
    /// A perturbation this package owns, whose variant's inputs its update
    /// rewrites.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub rewrites_inputs: String,
    /// A perturbation this package doesn't own, whose variant's inputs the
    /// update of the package that owns it rewrites, if a package does.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub owner_rewrites_inputs: String,
}

/// What a normal run tells of what the package's update does with one hypercase,
/// which the hypercase's closings say. The update may stage the input otherwise
/// than this run: on what a perturbation makes, where this run reads a
/// variant's committed inputs, and rerunning each file morphism on the
/// hypercase's path, where this run reads what the archive commits for it. It is
/// told once, when a closing first needs it, since telling may run
/// morphisms again. Go: staging.
pub(crate) struct Staging<'a> {
    pub(crate) r: &'a Runner,
    pub(crate) c: &'a AnInput,
    /// The hypercase's test; none for a variant's staging.
    pub(crate) test: Option<&'a Test>,
    /// The hypercase's fate in this run.
    pub(crate) this: UpdateFate,
    /// This run ran the hypercase on a value, so that the update does what this
    /// run does only when it runs the hypercase on that value too.
    pub(crate) ran: bool,
    /// A gap marks the hypercase, which no update writes.
    pub(crate) marked_with_files: bool,
    /// The hypercase's outcome in this run, as its file holds it, or none.
    pub(crate) outcome: Option<Vec<u8>>,
    /// The staging of a variant its perturbation declines, which the update
    /// declines too.
    #[cfg_attr(not(feature = "testkit"), allow(dead_code))]
    pub(crate) declined: bool,

    told: bool,
    /// The last file morphism on the hypercase's path, and the last there that
    /// the package doesn't own, which keeps it from telling: only the
    /// package that owns a file morphism runs it in a normal run.
    last: Option<Arc<RegisteredMorphism>>,
    unowned: Option<Arc<RegisteredMorphism>>,
    /// The hypercase's fate in the update, and whether the update does otherwise
    /// with the hypercase than this run. reran is the last file morphism on the
    /// hypercase's path that the update runs.
    f: UpdateFate,
    otherwise: bool,
    reran: Option<Arc<RegisteredMorphism>>,
}

impl<'a> Staging<'a> {
    fn new(r: &'a Runner, c: &'a AnInput, test: Option<&'a Test>) -> Staging<'a> {
        Staging {
            r,
            c,
            test,
            this: UpdateFate::default(),
            ran: false,
            marked_with_files: false,
            outcome: None,
            declined: false,
            told: false,
            last: None,
            unowned: None,
            f: UpdateFate::default(),
            otherwise: false,
            reran: None,
        }
    }

    /// The test's name, which a hypercase's staging has.
    fn test_name(&self) -> &str {
        &self.test.expect("a hypercase's staging").name
    }
}

impl Runner {
    /// A hypercase's staging, untold: `this` is the hypercase's fate in this run,
    /// `ran` whether this run ran it on a value, `marked_with_files` whether
    /// a gap marks it and it has committed files, and `outcome` its
    /// outcome in this run, if it has one.
    pub(crate) fn staging<'a>(
        &'a self,
        c: &'a AnInput,
        test: &'a Test,
        this: UpdateFate,
        ran: bool,
        marked_with_files: bool,
        outcome: Option<Vec<u8>>,
    ) -> Staging<'a> {
        Staging {
            this,
            ran,
            marked_with_files,
            outcome,
            ..Staging::new(self, c, Some(test))
        }
    }

    /// The staging of the notes of a perturbation's variant that are about no
    /// one hypercase, which close on their defaults.
    pub(crate) fn variant_staging<'a>(&'a self, c: &'a AnInput) -> Staging<'a> {
        Staging {
            told: true,
            ..Staging::new(self, c, None)
        }
    }

    /// The staging of the notes of a perturbation's variant that the
    /// perturbation declines: the update stages the variant from the same
    /// base, and declines it too.
    pub(crate) fn declined_staging<'a>(&'a self, c: &'a AnInput) -> Staging<'a> {
        Staging {
            told: true,
            declined: true,
            ..Staging::new(self, c, None)
        }
    }
}

impl Staging<'_> {
    /// Tells, once, what the update does with the hypercase. An update, and a
    /// normal run that stages the input as its update does, tell nothing.
    fn tell(&mut self) {
        if self.told {
            return;
        }
        self.told = true;
        if self.r.update {
            return;
        }
        let s = self.c.state();
        let test = self.test.expect("a hypercase's staging");
        let (last, unowned) = s.plan.file_morphisms_on_path(test.consumes);
        self.last = last.clone();
        if last.is_none() && s.made.is_none() {
            return;
        }
        if unowned.is_some() {
            self.unowned = unowned;
            return;
        }
        self.f = s.update_fate(self.r, self.c, test);
        if self.f.same(&self.this) && !(self.ran && self.this.runs() && s.restages(self.c, test)) {
            return;
        }
        self.otherwise = true;
        self.reran = s.plan.reran(test.consumes, &self.f);
    }

    /// Whether the update does otherwise with the hypercase than this run, or
    /// the package can't tell.
    pub(crate) fn differs(&mut self) -> bool {
        self.tell();
        self.otherwise || self.unowned.is_some()
    }

    /// A note's closing, and its claims.
    fn close(&mut self, n: &Note) -> (String, Claims) {
        self.tell();
        let mut c;
        if let Some(u) = &self.unowned {
            c = Closing::new(
                "Run it, fix what it reports, and read the diff before committing.",
                Claims {
                    cant_tell: u.name.clone(),
                    ..Claims::default()
                },
            );
            if n.kind == NoteKind::Orphan || n.kind == NoteKind::ProductOrphan {
                c.advice = "Delete nothing by hand before it has run.".to_owned();
            }
        } else if self.otherwise {
            c = self.tail(n);
            c.claims.does = fate_words(&self.f);
            c.claims.another = self.f.runs() && self.ran;
            if let Some(b) = self.f.stop()
                && b.broken
            {
                c.claims.unwritten = b.morphism.name.clone();
            }
            if let Some(l) = &self.reran {
                c.claims.reruns = l.name.clone();
            } else if self.c.state().made.is_none() {
                c.claims.reads = self.last.as_ref().expect("a file morphism").name.clone();
            }
        } else {
            return (self.text(n, &n.def), n.def.claims.clone());
        }
        if self.c.state().made.is_some() {
            c.claims.variant = self
                .c
                .tr
                .as_ref()
                .expect("a variant's perturbation")
                .name
                .clone();
        }
        (self.text(n, &c), c.claims)
    }

    /// What to do where the update does otherwise with the hypercase than this
    /// run, less what close adds of every such closing.
    fn tail(&self, n: &Note) -> Closing {
        let u = self.r.update_cmd();
        let f = &self.f;
        if let Some(b) = f.stop()
            && b.broken
        {
            if n.kind == NoteKind::Orphan || n.kind == NoteKind::ProductOrphan {
                return Closing::advice(format!(
                    "Fix what {}'s hypercase reports, and delete nothing by hand before {u} has run.",
                    b.morphism.name
                ));
            }
            return Closing::advice(format!("Fix what {}'s hypercase reports.", b.morphism.name));
        }
        match n.kind {
            NoteKind::Outcome => {
                if f.runs() {
                    return Closing::claims(Claims {
                        run_writes: true,
                        ..Claims::default()
                    });
                }
                if !f.fault().is_empty() {
                    return Closing::new("Fix the probe.", self.fault_writes());
                }
                return Closing::claims(self.writes_outcome());
            }
            NoteKind::ProbeFault => {
                if f.runs() {
                    return Closing::claims(Claims {
                        run_writes: true,
                        ..Claims::default()
                    });
                }
                if self.marked_with_files {
                    return Closing::claims(Claims {
                        nothing: true,
                        marked_with_files: true,
                        ..Claims::default()
                    });
                }
                if !f.fault().is_empty() {
                    return Closing::claims(self.fault_writes());
                }
                return Closing::claims(self.writes_outcome());
            }
            NoteKind::Orphan => {
                if f.runs() && self.ran {
                    return Closing::claims(Claims {
                        may_write: n.file.clone(),
                        ..Claims::default()
                    });
                }
                if f.runs() {
                    return Closing::advice("Delete nothing by hand before it has run.");
                }
                if !f.fault().is_empty() {
                    return Closing::advice("Fix the probe.");
                }
                if !f.skip().is_empty() {
                    return Closing::new(
                        "If the suite should run on the input, fix the probe. If not, delete the file by hand;",
                        Claims {
                            leaves: n.file.clone(),
                            ..Claims::default()
                        },
                    );
                }
                return Closing::new(
                    format!(
                        "If the hypercase should run, fix the morphism or {}. If not, delete the file by hand;",
                        self.c.inputs_at()
                    ),
                    Claims {
                        leaves: n.file.clone(),
                        ..Claims::default()
                    },
                );
            }
            NoteKind::ProductOrphan => {
                if f.runs() && self.ran {
                    return Closing::claims(Claims {
                        may_write: n.file.clone(),
                        ..Claims::default()
                    });
                }
                if f.runs() {
                    return Closing::advice("Delete nothing by hand before it has run.");
                }
                return Closing::claims(Claims {
                    removes: n.file.clone(),
                    ..Claims::default()
                });
            }
            NoteKind::Gap => {
                if !f.skip().is_empty() {
                    return Closing::advice("Remove the line, or fix the probe.");
                }
                if f.stop().is_some() {
                    return Closing::advice(format!(
                        "Remove the line, or fix the morphism or {}.",
                        self.c.inputs_at()
                    ));
                }
            }
            NoteKind::Fault
            | NoteKind::File
            | NoteKind::Closed
            | NoteKind::KnownGap
            | NoteKind::Inputs
            | NoteKind::VariantsGap => {}
        }
        Closing::advice("Run it, fix what it reports, and read the diff before committing.")
    }

    /// What the update writes for a hypercase whose probe has a fault there: for
    /// a panic on a hypercase a gap marks, the outcome panicked, and the
    /// panic in error.txt; for a panic on any other hypercase, and for any other
    /// fault, nothing.
    fn fault_writes(&self) -> Claims {
        let marked = self
            .test
            .is_some_and(|test| self.c.gap(&test.name).is_some());
        if !self.f.panicked() || !marked {
            return Claims {
                nothing: true,
                ..Claims::default()
            };
        }
        let mut cl = self.writes(&Outcome::Panicked {
            reads: Default::default(),
        });
        cl.panic = true;
        cl
    }

    /// The outcome the update writes for a hypercase it skips or stops before.
    fn writes_outcome(&self) -> Claims {
        if !self.f.skip().is_empty() {
            return self.writes(&skipped(self.f.skip()));
        }
        let b = self.f.stop().expect("a stopped fate");
        self.writes(&stopped(&b.failed))
    }

    /// The claims that the update writes the outcome `o`.
    fn writes(&self, o: &Outcome) -> Claims {
        Claims {
            outcome: outcome_line(o),
            differs: self
                .outcome
                .as_ref()
                .is_some_and(|this| *this != o.format()),
            ..Claims::default()
        }
    }

    /// A closing's text: what its claims say the update does, then its
    /// advice, then the rest of what its claims say.
    pub(crate) fn text(&self, n: &Note, c: &Closing) -> String {
        let u = self.r.update_cmd();
        let cl = &c.claims;
        let mut lead = Vec::new();
        let mut sep = " ";
        if !cl.cant_tell.is_empty() {
            let mut how = format!(
                "a normal run reads {}'s committed outcome and product",
                cl.cant_tell
            );
            let s = staged(cl);
            if !s.is_empty() {
                how = format!("{s}, and {how}");
            }
            lead.push(format!(
                "Only the package that owns {} runs it in a normal run, so this one can't tell what {u} does with {}: {how}.",
                cl.cant_tell,
                self.test_name()
            ));
        } else if !cl.does.is_empty() {
            lead.push(self.does(cl));
            if cl.does.starts_with(&format!("{FATE_SKIPPED} ")) {
                sep = "\n";
            }
        }
        if cl.past_fresh {
            let test = self.test_name();
            lead.push(format!(
                "The hypercases past {test} fail in normal runs until the known gap is resolved: an update writes them from what {test} makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads."
            ));
            sep = "\n";
        }
        let staged = !cl.does.is_empty() || !cl.cant_tell.is_empty();
        let mut says = Vec::new();
        if cl.run_writes {
            says.push(Said::new(
                "What it writes for the hypercase, if anything, is its run's.",
                "what it writes for the hypercase, if anything, is its run's.",
            ));
        }
        if !cl.may_write.is_empty() {
            let made = if n.kind == NoteKind::ProductOrphan {
                "make"
            } else {
                "write"
            };
            says.push(Said::new(
                format!(
                    "Its run may still {made} the file: delete nothing by hand before it has run."
                ),
                format!(
                    "its run may still {made} the file: delete nothing by hand before it has run."
                ),
            ));
        }
        if !cl.outcome.is_empty() {
            let mut s = Said::new(
                format!("It writes the outcome {}", quote(&cl.outcome)),
                format!("it writes the outcome {}", quote(&cl.outcome)),
            );
            if cl.differs {
                s = s.then(", not this one");
            }
            if cl.panic {
                s = s.then(&format!(", and the panic in {ERROR_FILE}"));
            }
            says.push(s.then("."));
        }
        if !cl.unwritten.is_empty() && !staged {
            let (l, test) = (&cl.unwritten, self.test_name());
            says.push(Said::new(
                format!(
                    "An update writes nothing for the hypercase of the morphism {l}, on {test}'s path, nor for this hypercase."
                ),
                format!(
                    "an update writes nothing for the hypercase of the morphism {l}, on {test}'s path, nor for this hypercase."
                ),
            ));
        }
        if cl.nothing {
            let mut s = Said::new(
                "An update writes nothing for this hypercase",
                "an update writes nothing for this hypercase",
            );
            if staged {
                s = Said::new(
                    "It writes nothing for the hypercase",
                    "it writes nothing for the hypercase",
                );
            }
            if cl.marked_with_files {
                s = s.then(", as a gap marks it while it has committed files");
            }
            says.push(s.then("."));
        }
        if !cl.writes.is_empty() {
            says.push(Said::new(
                format!("Run {u} to write it, and read it before committing."),
                format!("run {u} to write it, and read it before committing."),
            ));
        }
        if !cl.only_adds.is_empty() {
            let them = if cl.only_adds.len() > 1 { "them" } else { "it" };
            let adds = format!(
                "to add {them}. The update adds {} and changes nothing else.",
                framework_words(&cl.only_adds)
            );
            says.push(Said::new(
                format!("Run {u} {adds}"),
                format!("run {u} {adds}"),
            ));
        }
        if !cl.leaves.is_empty() {
            let s = format!("{u} leaves it in place.");
            says.push(Said::new(s.clone(), s));
        }
        if !cl.removes.is_empty() && staged {
            says.push(Said::new(
                "It removes the file: read the diff before committing.",
                "it removes the file: read the diff before committing.",
            ));
        } else if !cl.removes.is_empty() {
            says.push(Said::new(
                format!("Run {u}, which removes it, and read the diff before committing."),
                format!("run {u}, which removes it, and read the diff before committing."),
            ));
        }
        if !cl.removes_inputs.is_empty() {
            says.push(Said::new(
                format!("Run {u} to remove them."),
                format!("run {u} to remove them."),
            ));
        }
        if !cl.writes_inputs.is_empty() {
            says.push(Said::new(
                format!("Run {u} to write them, and read them before committing."),
                format!("run {u} to write them, and read them before committing."),
            ));
        }
        let possessive = ROOT_POSSESSIVE.rust;
        if !cl.rewrites_inputs.is_empty() {
            let tr = &cl.rewrites_inputs;
            says.push(Said::new(
                format!(
                    "The {possessive} update, {u}, rewrites them, in the package that owns {tr}."
                ),
                format!(
                    "the {possessive} update, {u}, rewrites them, in the package that owns {tr}."
                ),
            ));
        }
        if !cl.owner_rewrites_inputs.is_empty() {
            let tr = &cl.owner_rewrites_inputs;
            says.push(Said::new(
                format!(
                    "The {possessive} update, {u}, rewrites them, in the package that owns {tr}. If no package owns {tr}, no update rewrites the inputs."
                ),
                format!(
                    "the {possessive} update, {u}, rewrites them, in the package that owns {tr}. If no package owns {tr}, no update rewrites the inputs."
                ),
            ));
        }
        let mut rest = Vec::new();
        if !c.advice.is_empty() {
            rest.push(c.advice.clone());
        }
        for (i, s) in says.into_iter().enumerate() {
            if i == 0 && c.advice.ends_with(',') {
                rest.push(s.joined);
                continue;
            }
            rest.push(s.own);
        }
        let all = lead.join("\n");
        if all.is_empty() {
            return rest.join(" ");
        }
        if rest.is_empty() {
            return all;
        }
        format!("{all}{sep}{}", rest.join(" "))
    }

    /// What the update does with the hypercase, as its claims' Does words it. It
    /// panics on claims whose morphisms disagree, which are the package's
    /// bug.
    pub(crate) fn does(&self, cl: &Claims) -> String {
        let u = self.r.update_cmd();
        let test = self.test_name();
        let how = staged(cl);
        let (verb, detail) = cl.does.split_once(' ').unwrap_or((cl.does.as_str(), ""));
        match verb {
            FATE_RUNS => {
                if cl.another {
                    return format!("{u} runs {test} on another value than this run: {how}.");
                }
                return format!("{u} runs {test}: {how}.");
            }
            FATE_FAULT | FATE_PANICKED => {
                return format!("{u} fails {test}: {how}, and {detail}.");
            }
            FATE_SKIPPED => {
                return format!(
                    "{u} skips {test}: {how}, and {test}'s probe says the input isn't for it: {detail}"
                );
            }
            FATE_BROKEN => {
                if cl.reruns != detail || cl.unwritten != detail {
                    panic!(
                        "hypercase: an update that writes nothing for a hypercase past the morphism {detail}, whose claims say it reruns {}, and writes nothing for the hypercase of {}",
                        quote(&cl.reruns),
                        quote(&cl.unwritten)
                    );
                }
                return format!(
                    "{u} writes nothing for {test}: {how}, and it writes nothing for the hypercase of the morphism {detail}, on {test}'s path."
                );
            }
            FATE_STOPPED => {
                if !cl.reads.is_empty() {
                    return format!(
                        "{u} doesn't run {test}: the input stopped at {detail}, on {test}'s path, where the morphism has no product for the input, before {}, whose committed outcome and product a normal run reads.",
                        cl.reads
                    );
                }
                return format!(
                    "{u} doesn't run {test}: {how}, and the input stopped at {detail}, on {test}'s path, where the morphism has no product for it."
                );
            }
            _ => {}
        }
        panic!(
            "hypercase: no words for what an update does with a hypercase, {}",
            quote(&cl.does)
        )
    }
}

/// The words, in a closing, of the framework's files of a hypercase whose
/// sections are given.
fn framework_words(sections: &[String]) -> String {
    let mut words = Vec::new();
    for s in sections {
        let base = s.rsplit('/').next().unwrap_or(s);
        if base == OUTCOME_FILE {
            words.push("the outcome".to_owned());
        } else if base == INPUTS_FILE {
            words.push("the inputs file".to_owned());
        } else {
            panic!("hypercase: no words for the framework's file {s}");
        }
    }
    and_list(&words)
}

/// A claim's sentence on its own, and as it goes on from advice that ends
/// with a comma, which keeps the update command and every name as written.
struct Said {
    own: String,
    joined: String,
}

impl Said {
    fn new(own: impl Into<String>, joined: impl Into<String>) -> Said {
        Said {
            own: own.into(),
            joined: joined.into(),
        }
    }

    fn then(self, more: &str) -> Said {
        Said {
            own: self.own + more,
            joined: self.joined + more,
        }
    }
}

/// How the update stages the input otherwise than this run.
fn staged(cl: &Claims) -> String {
    let mut how = Vec::new();
    if !cl.variant.is_empty() {
        how.push(format!(
            "it runs the variant on what {} makes now, where a normal run reads the variant's committed inputs",
            cl.variant
        ));
    }
    if !cl.reruns.is_empty() {
        how.push(format!(
            "it reruns {}, whose committed outcome and product a normal run reads",
            cl.reruns
        ));
    }
    how.join(", and ")
}

/// The words of each kind of fate, the first of fateWords'.
pub(crate) const FATE_RUNS: &str = "runs";
pub(crate) const FATE_STOPPED: &str = "stopped";
pub(crate) const FATE_BROKEN: &str = "broken";
pub(crate) const FATE_SKIPPED: &str = "skipped";
pub(crate) const FATE_PANICKED: &str = "panicked";
pub(crate) const FATE_FAULT: &str = "fault";

/// The verbs of each kind of fate, in the order fate_words first uses
/// them. Go: FateVerbs, which reads them from fateWords' source.
#[cfg_attr(not(feature = "testkit"), allow(dead_code))]
pub(crate) const FATE_VERBS: [&str; 6] = [
    FATE_BROKEN,
    FATE_STOPPED,
    FATE_SKIPPED,
    FATE_PANICKED,
    FATE_FAULT,
    FATE_RUNS,
];

/// Words a fate: its kind's verb, then what it stopped at, its reason or
/// its fault. Go: fateWords, which panics on a fate whose fields no one
/// kind gives, which UpdateFate has no value for.
pub(crate) fn fate_words(f: &UpdateFate) -> String {
    match f {
        UpdateFate::Stopped(b) if b.broken => format!("{FATE_BROKEN} {}", b.morphism.name),
        UpdateFate::Stopped(b) => format!("{FATE_STOPPED} {}", b.failed),
        UpdateFate::Skipped(why) => format!("{FATE_SKIPPED} {why}"),
        UpdateFate::Fault {
            fault,
            panicked: true,
        } => format!("{FATE_PANICKED} {fault}"),
        UpdateFate::Fault {
            fault,
            panicked: false,
        } => format!("{FATE_FAULT} {fault}"),
        UpdateFate::Runs => FATE_RUNS.to_owned(),
    }
}

/// The outcome a probe's reason gives a hypercase it skips. The reason is one
/// probe_fault passed.
pub(crate) fn skipped(why: &str) -> Outcome {
    Outcome::Skipped {
        reason: crate::archive::Detail::parse(why).expect("a reason probe_fault passed"),
    }
}

/// The outcome of a hypercase before which the input stopped at the morphism
/// `failed`.
pub(crate) fn stopped(failed: &str) -> Outcome {
    Outcome::Stopped {
        morphism: Name::parse(failed).expect("a morphism's name"),
    }
}

/// The one way a hypercase's notes fail it: [`report`] is the only function that
/// makes a [`HypercaseFailure`], and a hypercase fails only by returning one.
mod choke {
    use super::{Notes, Staging, observe_note};

    /// A hypercase's failure, as `report` words it: the header, then each
    /// note's body and closing. A hypercase's trial fails with its text. Its
    /// field is private to this module, so no code outside it makes one.
    pub struct HypercaseFailure {
        text: String,
    }

    impl HypercaseFailure {
        pub(crate) fn text(&self) -> &str {
            &self.text
        }

        /// A failure with the text `text`, for the harness's tests, which
        /// fail a hypercase with no notes to word.
        #[cfg(test)]
        pub(crate) fn of_text(text: &str) -> HypercaseFailure {
            HypercaseFailure {
                text: text.to_string(),
            }
        }
    }

    /// Fails a hypercase with notes, under the header: each note's body, then
    /// its closing. Go: report, through the hypercase's t.Errorf.
    pub(crate) fn report(header: &str, ns: Notes, st: &mut Staging<'_>) -> HypercaseFailure {
        let mut parts = Vec::with_capacity(ns.len());
        for n in &ns.0 {
            let (closing, cl) = st.close(n);
            observe_note(st, n, &closing, &cl);
            parts.push(format!("{}\n{closing}", n.body));
        }
        HypercaseFailure {
            text: format!("{header}\n{}", parts.join("\n")),
        }
    }
}

/// A hook on a hypercase's result, once its input's hypercases have run: the runner,
/// the input, the test, the result, and whether the hypercase failed.
pub(crate) type HypercaseHook =
    Arc<dyn Fn(&Runner, &AnInput, &Test, &HypercaseResult, bool) + Send + Sync>;

/// A hook on a note as report closes it: the staging, the note, its
/// closing and its claims.
pub(crate) type NoteHook = Arc<dyn Fn(&Staging<'_>, &Note, &str, &Claims) + Send + Sync>;

/// A hook on a morphism's run: the runner, the input, whether the hypercase's
/// staging is an update's, and the morphism.
pub(crate) type MorphismHook =
    Arc<dyn Fn(&Runner, &AnInput, bool, &RegisteredMorphism) + Send + Sync>;

/// The self-tests' hooks into a run, which [`testkit`](crate::testkit)
/// sets. A run calls them on the threads its hypercases run on. Go: observe.
pub(crate) struct Observe {
    pub(crate) hypercase: Option<HypercaseHook>,
    pub(crate) note: Option<NoteHook>,
    pub(crate) morphism: Option<MorphismHook>,
}

pub(crate) static OBSERVE: RwLock<Observe> = RwLock::new(Observe {
    hypercase: None,
    note: None,
    morphism: None,
});

/// The hooks in [`OBSERVE`], for a read.
pub(crate) fn observing() -> std::sync::RwLockReadGuard<'static, Observe> {
    OBSERVE.read().expect("the self-tests' hooks")
}

fn observe_note(st: &Staging<'_>, n: &Note, closing: &str, cl: &Claims) {
    let hook = observing().note.clone();
    if let Some(hook) = hook {
        hook(st, n, closing, cl);
    }
}

/// An outcome as its file holds it, less its newline.
pub(crate) fn outcome_line(o: &Outcome) -> String {
    let data = o.format();
    let data = data.strip_suffix(b"\n").unwrap_or(&data);
    String::from_utf8_lossy(data).into_owned()
}

#[cfg(test)]
mod closing_text_test;
#[cfg(test)]
mod fate_test;
