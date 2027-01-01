// Ported from github.com/sdboyer/hypercase/export_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What hypercase's self-tests read of a run, which the `testkit` feature
//! exports to them: the environment variables that set a child's run up,
//! the records an observed child writes, and the names of the kinds of
//! note and fate those records hold. Go: export_test.go, which exports
//! them to the package's external tests. It also exports [`run`], a run
//! that returns its status where [`main`](crate::main) exits with it.
//!
//! Go's NoteKinds and FateVerbs read the names from the package's source
//! with the type checker; here [`NOTE_KINDS`] and [`FATE_VERBS`] are the
//! tables the package itself words notes and fates with.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, Mutex};

use jenny::fs::Fs;
use serde::{Deserialize, Serialize};

use crate::archive::View;
use crate::closing::{self, OBSERVE, fate_words};
use crate::internal::{json, osfs, utf8};
use crate::run::REVERSE_HYPERCASES;

/// What a closing claims the update does, as an [`Observed`] records it.
pub use crate::closing::Claims;

/// The self-tests run a child with REVERSE_ENV set to 1 to run each input's
/// hypercases in reverse test-name order.
pub const REVERSE_ENV: &str = "HYPERCASE_SELFTEST_REVERSE";

/// The self-tests run a child with OBSERVE_ENV set to a file's path to have
/// it append, one JSON object to a line, each hypercase's result and fate, and
/// each note's closing: the records the closings' self-test reads.
pub const OBSERVE_ENV: &str = "HYPERCASE_SELFTEST_OBSERVE";

/// Each kind of note, by its value, which an [`Observed`]'s `kind` holds:
/// its name, less "about", with a lower-case first letter, as Go's
/// NoteKinds names it.
pub const NOTE_KINDS: [&str; 11] = closing::NOTE_KINDS;

/// The first words of each kind of fate, as an [`Observed`]'s `fate` and
/// `this` word it. Go: FateVerbs.
pub const FATE_VERBS: [&str; 6] = closing::FATE_VERBS;

/// Runs a registration as [`main`](crate::main) does, with `args` in place
/// of the process's arguments, the first naming the program, and returns
/// the status `main` exits the process with, so a test that runs one goes
/// on once it has run. As `main` does, it takes the package's directory
/// from the working directory, and the project's update variable,
/// [`records::ENV`](crate::records::ENV), REVERSE_ENV and OBSERVE_ENV from
/// the environment, all of which a process shares, so a test runs it in a
/// process of its own. Go has none: hypercase.Test returns to the test
/// that calls it.
pub fn run(registration: impl FnOnce() -> crate::Registration, args: &[&str]) -> i32 {
    crate::run::run_args(registration, args)
}

/// Sets a child's run up from REVERSE_ENV and OBSERVE_ENV, as
/// [`main`](crate::main) starts. Go: export_test.go's init.
pub(crate) fn init() {
    REVERSE_HYPERCASES.store(
        osfs::getenv(REVERSE_ENV) == "1",
        std::sync::atomic::Ordering::Relaxed,
    );
    let p = osfs::getenv(OBSERVE_ENV);
    if !p.is_empty() {
        observe_to(p);
    }
}

/// One record of a child's run: a hypercase's result and fate, a note's closing,
/// or a run of a morphism's function. Its JSON is Go's: the names of Go's
/// fields' tags, each its field's name in camelCase, in their order, each
/// but the first six left out where it is empty. A map that is empty is as
/// Go's that is nil. Go: Observed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Observed {
    /// "hypercase", "note" or "morphism".
    pub record: String,
    pub update: bool,
    /// The package's directory, from the workspace root.
    pub pkg: String,
    pub input: String,
    /// What the input's sections' names start with.
    pub prefix: String,
    /// "" for a note of a variant about no one hypercase.
    pub test: String,

    // A hypercase's.
    /// The hypercase's fate, as the package words it.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub fate: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub ran: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub writable: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub files: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub via: bool,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub product: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub marked_with_files: bool,
    /// The hypercase ran on a value.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub on_value: bool,
    /// The files of the input view the value comes from.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub view: BTreeMap<String, String>,
    /// The files of the input's view.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub root: BTreeMap<String, String>,
    /// The file morphisms on the hypercase's path, the last first.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub path: Vec<String>,
    /// The hypercase's test failed.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub failed: bool,

    // A note's.
    /// A kind of note, which [`NOTE_KINDS`] names.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub kind: isize,
    /// The section a note about one file is about.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub file: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub body: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub closing: String,
    #[serde(skip_serializing_if = "json::is_empty")]
    pub default: String,
    /// "default" where the closing is the note's default, "staged" where it
    /// says what the update does, and "cantTell".
    #[serde(skip_serializing_if = "json::is_empty")]
    pub form: String,
    /// The hypercase's fate in this run.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub this: String,
    /// What the closing claims: a note's record always holds them, and no
    /// other record does.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub claims: Option<Claims>,
    /// The note is of a variant its perturbation declines.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub declined: bool,

    // A morphism's run.
    /// The morphism whose function ran on the input.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub morphism: String,
    /// The morphism ran in a normal run's staging of the input as its
    /// update stages it, not in the run itself.
    #[serde(skip_serializing_if = "json::is_empty")]
    pub as_update: bool,
}

impl Observed {
    /// The record as a line of the file OBSERVE_ENV names, less its
    /// newline: Go's json.Marshal of it.
    pub fn marshal(&self) -> Vec<u8> {
        json::marshal(self).expect("an Observed encodes")
    }

    /// The record a line of the file OBSERVE_ENV names holds: Go's
    /// json.Unmarshal into an Observed, as serde_json decodes it. A member
    /// names a field by its name exactly, where Go's matches it ignoring
    /// case too, and an error is serde_json's text.
    pub fn parse(line: &[u8]) -> Result<Observed, jenny::Error> {
        serde_json::from_slice(line).map_err(|e| jenny::Error::new(e.to_string()))
    }
}

/// Bytes as Go's json encodes a string that holds them: each byte that is
/// no part of a UTF-8 encoding is U+FFFD. Go writes it as the escape
/// \ufffd, and this as the rune itself, which decodes alike.
fn text(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len());
    let mut rest = data;
    while !rest.is_empty() {
        let (r, n) = utf8::first_char(rest);
        out.push(r);
        rest = &rest[n..];
    }
    out
}

fn strs(m: &BTreeMap<String, Vec<u8>>) -> BTreeMap<String, String> {
    m.iter().map(|(k, v)| (k.clone(), text(v))).collect()
}

fn files(view: Option<&View>) -> BTreeMap<String, String> {
    let Some(view) = view else {
        return BTreeMap::new();
    };
    let paths = view.paths();
    paths
        .into_iter()
        .map(|p| {
            let data = view
                .read_file(&p)
                .unwrap_or_else(|err| panic!("{}", err.to_string()));
            (p, text(&data))
        })
        .collect()
}

/// Sets the run's hooks to append a record of each hypercase's result, each
/// note's closing and each morphism's run to the file at `path`. The file
/// is opened once, and each record written whole with one write, so a child
/// that exits leaves every record it made. Go: observeTo.
fn observe_to(path: String) {
    let f: Mutex<Option<File>> = Mutex::new(None);
    let write = Arc::new(move |o: Observed| {
        let mut data = o.marshal();
        let mut f = f.lock().expect("the records' file");
        if f.is_none() {
            *f = Some(
                OpenOptions::new()
                    .append(true)
                    .create(true)
                    .mode(0o644)
                    .open(&path)
                    .unwrap_or_else(|e| panic!("open {path}: {e}")),
            );
        }
        data.push(b'\n');
        f.as_mut()
            .expect("the file is open")
            .write_all(&data)
            .unwrap_or_else(|e| panic!("write {path}: {e}"));
    });
    let (hypercase, note, morphism) = (write.clone(), write.clone(), write);
    {
        let mut ob = OBSERVE.write().expect("the self-tests' hooks");
        ob.hypercase = Some(Arc::new(move |r, c, test, res, failed| {
            let marked = c.gap(&test.name).is_some();
            let state = c.state();
            let mut path = Vec::new();
            let mut typ = test.consumes;
            while typ != state.plan.root.go_type {
                let l = &state.plan.producer[&typ];
                if l.file {
                    path.push(l.name.clone());
                }
                typ = l.input;
            }
            hypercase(Observed {
                record: "hypercase".to_owned(),
                update: r.update,
                pkg: r.rel(&r.pkg_dir),
                input: c.name.clone(),
                prefix: c.id.prefix(),
                test: test.name.clone(),
                fate: fate_words(&res.fate),
                ran: res.ran,
                writable: res.writable,
                files: strs(&res.files),
                via: res.via,
                product: strs(&res.product),
                marked_with_files: c.committed(test).marked_with_files(marked),
                on_value: res.on_value,
                view: files(res.origin.as_ref().map(|o| &o.view)),
                root: files(Some(&state.origin.view)),
                path,
                failed,
                ..Observed::default()
            });
        }));
        ob.note = Some(Arc::new(move |st, n, closing, cl| {
            let mut o = Observed {
                record: "note".to_owned(),
                update: st.r.update,
                pkg: st.r.rel(&st.r.pkg_dir),
                input: st.c.name.clone(),
                prefix: st.c.id.prefix(),
                kind: n.kind as isize,
                file: n.file.clone(),
                body: n.body.clone(),
                closing: closing.to_owned(),
                default: st.text(n, &n.def),
                marked_with_files: st.marked_with_files,
                claims: Some(cl.clone()),
                declined: st.declined,
                ..Observed::default()
            };
            if let Some(test) = st.test {
                o.test = test.name.clone();
                o.this = fate_words(&st.this);
                o.ran = st.ran;
            }
            o.form = if !cl.cant_tell.is_empty() {
                "cantTell"
            } else if !cl.does.is_empty() {
                "staged"
            } else {
                "default"
            }
            .to_owned();
            note(o);
        }));
        ob.morphism = Some(Arc::new(move |r, c, update, l| {
            morphism(Observed {
                record: "morphism".to_owned(),
                update: r.update,
                pkg: r.rel(&r.pkg_dir),
                input: c.name.clone(),
                prefix: c.id.prefix(),
                morphism: l.name.clone(),
                as_update: update && !r.update,
                ..Observed::default()
            });
        }));
    }
}

#[cfg(test)]
mod export_test;
