// Ported from github.com/sdboyer/hypercase/closing_text_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::cell::RefCell;
use std::sync::Arc;

use super::{Claims, Closing, FATE_BROKEN, FATE_RUNS, FATE_VERBS, Note, NoteKind, Staging};
use crate::archive::{self, Archive, HypercaseId, InputId, TestId};
use crate::perturbations::Perturbation;
use crate::run::{AnInput, RAN_FILES, Runner, call};
use crate::suite::{Test, Ty};
use crate::toolchain::LANG;

/// TestJoinedClaims: a claim's sentence that goes on from advice ending
/// with a comma reads in its joined form, which keeps the update command,
/// and every name, as written: only a word that opens it, which is
/// neither, is lower-cased. Each field of the claims, set alone, is
/// rendered on its own and after such advice, under an update variable in
/// capitals and one in lower case, so that a sentence that opens with the
/// command is among them.
#[test]
fn test_joined_claims() {
    const ADVICE: &str = "If not,";
    for v in ["FIXTURE_UPDATE_GOLDEN", "fixture_update"] {
        let ts = TextStaging::new(v);
        let st = ts.staging();
        let u = st.r.update_cmd();
        for one in claims_alone() {
            let own = st.text(&no_note(), &Closing::claims(one.cl.clone()));
            let joined = st.text(&no_note(), &Closing::new(ADVICE, one.cl.clone()));
            assert_eq!(
                joined.matches(&u).count(),
                own.matches(&u).count(),
                "{}, under {v}: the closing names the update command a number of times on its own, and another after {ADVICE:?}:\n{own}\n{joined}",
                one.field
            );
            let Some(rest) = joined.strip_prefix(&format!("{ADVICE} ")) else {
                // The claim says nothing after the advice.
                continue;
            };
            let mut want = own.clone();
            if !own.starts_with(&u) {
                let mut chars = own.chars();
                if let Some(r) = chars.next() {
                    want = r.to_lowercase().collect::<String>() + chars.as_str();
                }
            }
            assert_eq!(
                rest, want,
                "{}, under {v}: after {ADVICE:?}, the closing goes on",
                one.field
            );
        }
    }
}

/// What a staging that renders a closing's claims as a hypercase's note reads:
/// a package with the update variable v, and the test echo, in a variant
/// of the perturbation tr, which the package doesn't own.
/// Go: textStaging, whose staging holds them.
struct TextStaging {
    r: Runner,
    c: AnInput,
    test: Test,
}

impl TextStaging {
    fn new(v: &str) -> TextStaging {
        TextStaging {
            r: Runner {
                update_var: v.to_owned(),
                ..Runner::default()
            },
            c: AnInput {
                name: HypercaseId::new(
                    "corpus",
                    "twice",
                    &InputId::perturbation("tr", LANG.rust),
                    &TestId::ZERO,
                )
                .to_string(),
                archive: String::new(),
                path: String::new(),
                id: InputId::perturbation("tr", LANG.rust),
                about: Vec::new(),
                gaps_at: String::new(),
                a: Arc::new(no_archive()),
                flaws: Vec::new(),
                gaps: Vec::new(),
                shared: Default::default(),
                base: None,
                seen: Default::default(),
                state: RefCell::new(None),
                morphism_cleanups: RefCell::new(Vec::new()),
                tr: Some(Arc::new(Perturbation {
                    name: "tr".to_owned(),
                    description: String::new(),
                    gives: Vec::new(),
                    keeps: Vec::new(),
                    go_type: Ty::of::<()>(),
                    probe: None,
                    generate: None,
                })),
            },
            test: Test {
                name: "echo".to_owned(),
                description: String::new(),
                corpus: String::new(),
                outputs: Vec::new(),
                consumes: Ty::of::<()>(),
                probe: None,
                run: None,
                classifier: None,
                morphism: None,
            },
        }
    }

    fn staging(&self) -> Staging<'_> {
        Staging::new(&self.r, &self.c, Some(&self.test))
    }
}

/// An archive of no sections, which the staging never reads. Go's anInput
/// holds none.
fn no_archive() -> archive::CheckedArchive {
    Archive::default()
        .check()
        .unwrap_or_else(|ps| panic!("an empty archive has problems: {ps:?}"))
}

/// Go's note{}: a fault's, of no file, body or closing.
fn no_note() -> Note {
    Note {
        kind: NoteKind::Fault,
        file: String::new(),
        body: String::new(),
        def: Closing::default(),
    }
}

/// A closing's claims with one field set. Go: claimAlone.
struct ClaimAlone {
    field: String,
    cl: Claims,
}

/// For each field of a closing's claims, the claims with that field alone
/// set: a string to "x", a bool to true, and does to each kind of fate, as
/// fate_words words them, with the fields a fate's claims always hold
/// beside it: a broken fate's reruns and unwritten name its morphism. Go
/// walks the fields by reflection; here each is named, and the
/// destructuring below names every field, so a field added to Claims stops
/// this from compiling until it is set here too. Go: claimsAlone.
fn claims_alone() -> Vec<ClaimAlone> {
    let Claims {
        does: _,
        another: _,
        variant: _,
        reruns: _,
        reads: _,
        unwritten: _,
        cant_tell: _,
        past_fresh: _,
        run_writes: _,
        may_write: _,
        outcome: _,
        differs: _,
        panic: _,
        nothing: _,
        marked_with_files: _,
        writes: _,
        only_adds: _,
        leaves: _,
        removes: _,
        removes_inputs: _,
        writes_inputs: _,
        rewrites_inputs: _,
        owner_rewrites_inputs: _,
    } = Claims::default();
    let mut out = Vec::new();
    let mut add = |field: &str, cl: Claims| {
        out.push(ClaimAlone {
            field: field.to_owned(),
            cl,
        })
    };
    for verb in FATE_VERBS {
        let mut w = verb.to_owned();
        if verb != FATE_RUNS {
            w += " x";
        }
        let mut cl = Claims {
            does: w.clone(),
            ..Claims::default()
        };
        if let Some((verb, morphism)) = w.split_once(' ')
            && verb == FATE_BROKEN
        {
            cl.reruns = morphism.to_owned();
            cl.unwritten = morphism.to_owned();
        }
        add(&format!("Does {w}"), cl);
    }
    let x = || "x".to_owned();
    add(
        "Another",
        Claims {
            another: true,
            ..Claims::default()
        },
    );
    add(
        "Variant",
        Claims {
            variant: x(),
            ..Claims::default()
        },
    );
    add(
        "Reruns",
        Claims {
            reruns: x(),
            ..Claims::default()
        },
    );
    add(
        "Reads",
        Claims {
            reads: x(),
            ..Claims::default()
        },
    );
    add(
        "Unwritten",
        Claims {
            unwritten: x(),
            ..Claims::default()
        },
    );
    add(
        "CantTell",
        Claims {
            cant_tell: x(),
            ..Claims::default()
        },
    );
    add(
        "PastFresh",
        Claims {
            past_fresh: true,
            ..Claims::default()
        },
    );
    add(
        "RunWrites",
        Claims {
            run_writes: true,
            ..Claims::default()
        },
    );
    add(
        "MayWrite",
        Claims {
            may_write: x(),
            ..Claims::default()
        },
    );
    add(
        "Outcome",
        Claims {
            outcome: x(),
            ..Claims::default()
        },
    );
    add(
        "Differs",
        Claims {
            differs: true,
            ..Claims::default()
        },
    );
    add(
        "Panic",
        Claims {
            panic: true,
            ..Claims::default()
        },
    );
    add(
        "Nothing",
        Claims {
            nothing: true,
            ..Claims::default()
        },
    );
    add(
        "KnownGap",
        Claims {
            marked_with_files: true,
            ..Claims::default()
        },
    );
    add(
        "Writes",
        Claims {
            writes: x(),
            ..Claims::default()
        },
    );
    // The sections of the framework's files the upgrade adds: each alone,
    // and all of them.
    let mut all = Vec::new();
    for p in RAN_FILES {
        add(
            "OnlyAdds",
            Claims {
                only_adds: vec![format!("x/{p}")],
                ..Claims::default()
            },
        );
        all.push(format!("x/{p}"));
    }
    if all.len() > 1 {
        add(
            "OnlyAdds",
            Claims {
                only_adds: all,
                ..Claims::default()
            },
        );
    }
    add(
        "Leaves",
        Claims {
            leaves: x(),
            ..Claims::default()
        },
    );
    add(
        "Removes",
        Claims {
            removes: x(),
            ..Claims::default()
        },
    );
    add(
        "RemovesInputs",
        Claims {
            removes_inputs: x(),
            ..Claims::default()
        },
    );
    add(
        "WritesInputs",
        Claims {
            writes_inputs: x(),
            ..Claims::default()
        },
    );
    add(
        "RewritesInputs",
        Claims {
            rewrites_inputs: x(),
            ..Claims::default()
        },
    );
    add(
        "OwnerRewritesInputs",
        Claims {
            owner_rewrites_inputs: x(),
            ..Claims::default()
        },
    );
    out
}

/// TestBrokenClaims: a broken fate's sentence names the morphism does
/// names, which its reruns and unwritten name too, as the claims of every
/// broken fate the package tells do, and says once whose outcome and
/// product a normal run reads. Claims that name another morphism in either
/// are the package's bug, which does refuses to word.
#[test]
fn test_broken_claims() {
    let ts = TextStaging::new("FIXTURE_UPDATE_GOLDEN");
    let st = ts.staging();
    let got = st.does(&Claims {
        does: format!("{FATE_BROKEN} l2"),
        reruns: "l2".to_owned(),
        unwritten: "l2".to_owned(),
        ..Claims::default()
    });
    let want = "FIXTURE_UPDATE_GOLDEN=1 cargo test --workspace writes nothing for echo: it reruns l2, whose committed outcome and product a normal run reads, and it writes nothing for the hypercase of the morphism l2, on echo's path.";
    assert_eq!(got, want, "a broken fate's sentence");
    for cl in [
        Claims {
            does: format!("{FATE_BROKEN} l2"),
            reruns: "l1".to_owned(),
            unwritten: "l2".to_owned(),
            ..Claims::default()
        },
        Claims {
            does: format!("{FATE_BROKEN} l2"),
            reruns: "l2".to_owned(),
            unwritten: "l1".to_owned(),
            ..Claims::default()
        },
        Claims {
            does: format!("{FATE_BROKEN} l2"),
            ..Claims::default()
        },
    ] {
        let out = call(|_| {
            st.does(&cl);
        });
        assert!(
            out.panicked,
            "does words the claims {cl:?}, whose morphisms disagree"
        );
    }
}
