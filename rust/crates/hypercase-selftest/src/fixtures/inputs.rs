// Ported from github.com/sdboyer/hypercase/fixtures_inputs_test.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 11's declaration sets, and the recording of the views a project's
//! positions receive, which a child run with
//! [`HOOKS_ENV`](crate::sandbox::HOOKS_ENV) set to a file's path gives the
//! fixtures' project.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::sync::{Arc, OnceLock};

use hypercase::archive::{self, View};
use hypercase::decl::{Inputs, InputsFn, Output, Project, Range, UpdateVar};
use hypercase::internal::json;
use hypercase::{FileMorphism, Morphism, Suite, root_package, r#use};
use jenny::fs::Fs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::chain::{
    Export, chain, chain_b_using, export_format, import_morphism, plain_export_format, unterminated,
};
use super::morphisms::{
    Parsed, calc, evaluate, ladder, morphism_outputs, outline, parse, print, resolve,
};
use super::{
    FIXTURE_UPDATE, Registered, Script, echo, project, script_format, steered, with_outputs,
};
use crate::{own, register};

/// An inputs map that maps each file to no range. Go: mapsNothing.
pub fn maps_nothing() -> InputsFn {
    Arc::new(|_, _| Ok(Vec::new()))
}

/// The declarations with each one's Inputs set to `inputs`. Go: stating.
pub fn stating(inputs: Option<Inputs>, outputs: Vec<Output>) -> Vec<Output> {
    outputs
        .into_iter()
        .map(|o| Output {
            inputs: inputs.clone(),
            ..o
        })
        .collect()
}

/// parse's copy whose error.txt and stderr.txt state nothing. Go:
/// parseNone.
pub fn parse_none() -> Morphism<Script, Parsed> {
    let l = parse();
    Morphism {
        outputs: stating(None, l.outputs.clone()),
        ..l
    }
}

/// import's copy whose product files state nothing. Go: importNone.
pub fn import_none() -> FileMorphism<Export, Script> {
    let l = import_morphism();
    FileMorphism {
        product: stating(None, l.product.clone()),
        ..l
    }
}

/// The fixtures' project with no positions. Go: projectNoPositions.
pub fn project_no_positions() -> Project {
    Project {
        update_var: UpdateVar::new(FIXTURE_UPDATE),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}

/// What [`recording_views`] records of one call of a project's positions:
/// the error's text, what the project renders it as, which is a hypercase's
/// error.txt, and a digest of the view the positions received. Go:
/// viewRecord.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewRecord {
    pub error: String,
    pub rendered: String,
    pub positions: String,
}

impl ViewRecord {
    /// The record as a line of the file recording_views writes, less its
    /// newline: Go's json.Marshal of it.
    pub fn marshal(&self) -> Result<Vec<u8>, jenny::Error> {
        json::marshal(self).map_err(|e| jenny::Error::new(e.to_string()))
    }

    /// The record a line of that file holds: Go's json.Unmarshal into a
    /// viewRecord, as serde_json decodes it.
    pub fn parse(line: &[u8]) -> Result<ViewRecord, jenny::Error> {
        serde_json::from_slice(line).map_err(|e| jenny::Error::new(e.to_string()))
    }
}

/// `p`, which supplies positions, with positions that record the view
/// they receive: a child run with HOOKS_ENV set to a file's path gives it
/// to the fixtures' project ([`record_views_to`]). They append a
/// [`ViewRecord`] to the file at `path`, rendering the error as `p`'s
/// render_error does, or, where `p` has none, as the framework does, and
/// find what `p`'s find. Go: recordingViews, whose mutex guards the file
/// from goroutines; a run calls positions on its one thread here.
pub fn recording_views(mut p: Project, path: &str) -> Project {
    let Some(positions) = p.positions.clone() else {
        panic!("selftest: recordingViews takes a project that supplies Positions");
    };
    let render = p.render_error.clone();
    let path = path.to_owned();
    p.positions = Some(Arc::new(move |input: &View, err| {
        let rendered = match &render {
            Some(render) => render(input, err),
            None => format!("{err}\n").into_bytes(),
        };
        let rec = ViewRecord {
            error: err.to_string(),
            rendered: String::from_utf8_lossy(&rendered).into_owned(),
            positions: digest_of(input),
        };
        if let Err(e) = rec.marshal().and_then(|data| append_line(&path, &data)) {
            panic!("{e}");
        }
        positions(input, err)
    }));
    p
}

/// The file the fixtures' project records the views its positions receive
/// to, when the child is run with HOOKS_ENV set.
static HOOKS: OnceLock<String> = OnceLock::new();

/// Has the fixtures' project, [`project`], record the views its positions
/// receive to the file at `path`, as [`recording_views`] does. The child
/// calls it before it registers anything, where HOOKS_ENV is set. Go:
/// harness_test.go's init, which replaces the package's project with
/// recordingViews of it; the other projects are their own, as Go's are
/// variables of their own.
pub fn record_views_to(path: String) {
    HOOKS
        .set(path)
        .expect("the child records the views to one file");
}

/// The file [`record_views_to`] named, if the child was given one.
pub(super) fn hooks() -> Option<&'static str> {
    HOOKS.get().map(String::as_str)
}

/// Appends `data` and a newline to the file at `path`, in one write. Go:
/// appendLine.
fn append_line(path: &str, data: &[u8]) -> Result<(), jenny::Error> {
    let mut f = OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o644)
        .open(path)
        .map_err(|e| jenny::Error::new(format!("open {path}: {e}")))?;
    let mut line = data.to_vec();
    line.push(b'\n');
    f.write_all(&line)
        .map_err(|e| jenny::Error::new(format!("write {path}: {e}")))
}

/// A view's files, by path, each as Go's string of its bytes. Go:
/// closings_test.go's viewFiles.
pub fn view_files(view: &View) -> Result<BTreeMap<String, String>, jenny::Error> {
    let mut out = BTreeMap::new();
    for p in archive::paths(view)? {
        let data = view.read_file(&p)?;
        out.insert(p, String::from_utf8_lossy(&data).into_owned());
    }
    Ok(out)
}

/// The [`view_digest`] of a view's files. Go: digestOf.
pub fn digest_of(view: &View) -> String {
    match view_files(view) {
        Ok(files) => view_digest(&files),
        Err(e) => panic!("{e}"),
    }
}

/// A digest of a view's files, by path, as an Observed records them. Go:
/// viewDigest, whose lengths are of each string's bytes.
pub fn view_digest(files: &BTreeMap<String, String>) -> String {
    let mut h = Sha256::new();
    for (p, data) in files {
        h.update(format!("{} {p} {}\n{data}", p.len(), data.len()).as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// One declaration of stderr.txt, which the morphism parse_shared and the
/// suite chatty each declare: the file comes from parse/stderr, whole, in
/// the view each one's hypercase runs on. Go: sharedStderr.
pub fn shared_stderr() -> Output {
    Output {
        pattern: "stderr.txt".to_owned(),
        description: "What parse/stderr says to write to stderr.".to_owned(),
        inputs: Some(Inputs::Func(Arc::new(|_, _| {
            Ok(vec![Range {
                path: "parse/stderr".to_owned(),
                start: 0,
                end: 0,
            }])
        }))),
    }
}

/// parse, declaring [`shared_stderr`]. Go: parseShared.
pub fn parse_shared() -> Morphism<Script, Parsed> {
    Morphism {
        outputs: vec![morphism_outputs().remove(0), shared_stderr()],
        ..parse()
    }
}

/// Follows the hypercase's parse/ tree, as parse does, and declares
/// [`shared_stderr`] alone. Go: chatty.
pub fn chatty() -> Suite<Script> {
    with_outputs(steered::<Script>("chatty", "parse"), vec![shared_stderr()])
}

/// An output declaration of the pattern and description, stating
/// `inputs`.
fn output(pattern: &str, description: &str, inputs: Option<Inputs>) -> Output {
    Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs,
    }
}

/// Step 11's declaration sets, by name. Go: inputsRegistrations.
///
/// Go's inputs-other and inputs-product-other give an output declaration
/// an Inputs that is none of the three, by arithmetic on the constants:
/// Inputs is an enum of the three here, so neither compiles, as
/// hypercase's shapes doctest shows, and the transcript's runs of them are
/// rules of the rewrite table that drop them.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    // Declarations that state nothing, or FromPositions in a project with
    // no positions. echo states nothing, and declares e*, which matches
    // error.txt.
    ("inputs-none-suite", || {
        let mut outputs = stating(None, echo().outputs);
        outputs.push(output("e*", "A file whose name starts with e.", None));
        register![
            project(),
            root_package(),
            script_format(),
            own![with_outputs(echo(), outputs)]
        ]
    }),
    // . owns parse_none, and ./b uses it.
    ("inputs-none-morphism-a", || {
        ladder(project(), own![parse_none(), resolve(), evaluate()])
    }),
    ("inputs-none-morphism-b", || {
        register![
            project(),
            script_format(),
            r#use([parse_none().into()]),
            own![outline()]
        ]
    }),
    // . owns import_none, and ./b uses it.
    ("inputs-none-product-a", || {
        chain(
            project(),
            [
                export_format().into(),
                own![import_none(), parse(), resolve()].into(),
            ],
        )
    }),
    ("inputs-none-product-b", || {
        chain_b_using(project(), import_none())
    }),
    ("inputs-no-positions", || {
        ladder(
            project_no_positions(),
            own![parse(), resolve(), evaluate(), print(), calc()],
        )
    }),
    // One declaration, shared_stderr, of a morphism and of a suite.
    ("inputs-shared", || {
        ladder(project(), own![parse_shared(), chatty()])
    }),
    // Refusals at registration: what an output declaration's Inputs states
    // that no declaration may.
    ("inputs-positions-values", || {
        let o = output("values.txt", "The values.", Some(Inputs::FromPositions));
        register![
            project(),
            script_format(),
            own![with_outputs(echo(), vec![o])]
        ]
    }),
    ("inputs-func-error", || {
        let o = output(
            "error.txt",
            "The error.",
            Some(Inputs::Func(maps_nothing())),
        );
        register![
            project(),
            script_format(),
            own![with_outputs(echo(), vec![o])]
        ]
    }),
    ("inputs-func-star", || {
        let o = output("*.txt", "Every file.", Some(Inputs::Func(maps_nothing())));
        register![
            project(),
            script_format(),
            own![with_outputs(echo(), vec![o])]
        ]
    }),
    ("inputs-morphism-positions", || {
        let l = Morphism {
            outputs: vec![output(
                "stderr.txt",
                "What it writes.",
                Some(Inputs::FromPositions),
            )],
            ..parse()
        };
        register![project(), script_format(), own![l]]
    }),
    ("inputs-morphism-func", || {
        let l = Morphism {
            outputs: vec![output(
                "*.txt",
                "Its files.",
                Some(Inputs::Func(maps_nothing())),
            )],
            ..parse()
        };
        register![project(), script_format(), own![l]]
    }),
    ("inputs-product-positions", || {
        let l = FileMorphism {
            product: vec![output(
                "parse/*",
                "What parse does.",
                Some(Inputs::FromPositions),
            )],
            ..import_morphism()
        };
        register![
            project(),
            script_format(),
            plain_export_format(),
            unterminated(),
            own![l]
        ]
    }),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// A record reads back as it was written, encoded as Go's json.Marshal
    /// encodes a viewRecord.
    #[test]
    fn view_records_read_back() {
        let rec = ViewRecord {
            error: "boom <&>".to_owned(),
            rendered: "boom\n".to_owned(),
            positions: "ab12".to_owned(),
        };
        let data = rec.marshal().expect("a record encodes");
        assert_eq!(
            String::from_utf8(data.clone()).unwrap(),
            r#"{"error":"boom \u003c\u0026\u003e","rendered":"boom\n","positions":"ab12"}"#
        );
        assert_eq!(ViewRecord::parse(&data).expect("a record decodes"), rec);
    }

    /// The digest is a SHA-256 of each file's path and bytes, with their
    /// lengths, in order of path, hex-encoded.
    #[test]
    fn view_digest_is_of_paths_and_bytes() {
        let files: BTreeMap<String, String> = [("do/a".to_owned(), "a\n".to_owned())].into();
        let mut h = Sha256::new();
        h.update(b"4 do/a 2\na\n");
        let want: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(view_digest(&files), want);
        assert_eq!(
            view_digest(&BTreeMap::new()),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
