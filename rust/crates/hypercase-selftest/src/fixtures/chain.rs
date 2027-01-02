// Ported from github.com/sdboyer/hypercase/fixtures_chain_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! What of step 10's declarations the strip self-tests register: file
//! morphisms, whose product is a format's input view, committed under
//! `via/<morphism>/<lang>/`. [`Export`] is the type of the format of
//! testdata/export/, and the file morphism import makes a [`Script`] of
//! each export, which step 6's ladder runs on:
//!
//! ```text
//! Export → import → Script → parse → Parsed → resolve → Graph
//! ```
//!
//! The suites list, over Script, and evaluate, over Graph, run on the
//! exports through import. import follows the export's import/ tree:
//!
//! ```text
//! import/out/<path>     made as the product's <path>
//! import/nonl/<path>    made as <path>, less its final newline
//! import/marker/<path>  made as <path>, with a line shaped like a
//!                       section marker
//! import/nest/<path>    made as <path>, and as <path>/below, a file
//!                       below it
//! import/space/<path>   made as <path>, with a space after its name
//! import/newline/<path> made as <path>, with a newline and x after its
//!                       name
//! import/dup/<path>     made as <path>, twice
//! import/case/<path>    made as <path>, and as <path> in upper case
//! import/render/<path>  made as <path>, a tree that fails to render
//! import/error          returned as the error, less its final newline
//! import/fail           returned as the error, less its final newline
//! import/coded          a CodedError, with the code it holds, less its
//!                       final newline
//! import/input-fault    returned as a decl::InputFault of its text, less
//!                       its final newline
//! import/panic          panicked with, less its final newline
//! import/ranges/<path>  read by imported_from, as steered_ranges reads
//!                       it, in place of its own map of the product's
//!                       <path>
//! import/fail-on        read by import's run, which fails its hypercase where
//!                       a file of the product contains its text, less
//!                       its final newline
//! import/write/<path>   written by import's run, with t.write_file, as
//!                       <path> under out/import/
//! import/errorf         failed the hypercase with, by import's run, less its
//!                       final newline
//! ```
//!
//! An import/ tree with more than one of error, fail, coded and
//! input-fault returns their errors joined, in that order. An export whose
//! import/ tree has none of these is imported as an empty product. list
//! reads list/fail-on in its view as import's run reads import/fail-on, and
//! fails where another file of the view contains its text.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::marker::PhantomData;
use std::sync::Arc;

use hypercase::archive::{self, Name, View};
use hypercase::decl::{
    Flaw, Format, FormatType, FormatView, InputFault, Inputs, InputsFn, Output, Perturbation,
    Project, Range,
};
use hypercase::{
    Check, Error, FileMorphism, Item, Morphism, Registration, Suite, T, Used, root_package, r#use,
};
use jenny::fs::Fs;
use jenny::quote::quote_bytes;
use jenny::{Files, Jenny, r#for, new_file, new_tree};

use super::morphisms::{
    Grid, Parsed, evaluate, grid_format, log_run, morphism_outputs, parse, print, project_render,
    render_output, resolve, steer_morphism, write_steered,
};
use super::outcomes::paths_check;
use super::{
    Registered, Script, circular, dangling, find_bytes, judge_err, judge_result, malformed,
    project, script_format, steered_positions, steered_ranges, upper_char, upper_str,
};
use crate::{own, register};

/// The archives of testdata/export/, whose import/ tree says what the
/// importer makes of them. Go: Export.
pub struct Export(FormatView);

impl FormatType for Export {
    fn from_view(view: FormatView) -> Export {
        Export(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// What [`std::any::type_name`] names [`Export`], as the Rust run's
/// registries' paths name it, where Go's name it
/// `github.com/sdboyer/hypercase_test.Export`. The rewrite table holds it,
/// and a test checks it is type_name's.
pub const EXPORT_TYPE: &str = "hypercase_selftest::fixtures::chain::Export";

/// The stage unpack makes, which repack then turns into a Script: the
/// export's view. Go: Unpacked, held by a pointer.
pub struct Unpacked {
    view: View,
}

/// What [`std::any::type_name`] names [`Unpacked`], as the Rust run's
/// registries' paths name it, where Go's name a pointer to it
/// `*github.com/sdboyer/hypercase_test.Unpacked`. The rewrite table holds
/// it, and a test checks it is type_name's.
pub const UNPACKED_TYPE: &str = "hypercase_selftest::fixtures::chain::Unpacked";

/// How a registry spells [`Export`] and [`Unpacked`]: each type's last
/// module and its name, where Go's spell them `hypercase_test.Export` and
/// `*hypercase_test.Unpacked`. The rewrite table has these, and the
/// self-tests check them, as each run compares the registry it is given
/// with what it registers.
pub const EXPORT_SPELLING: &str = "chain::Export";
pub const UNPACKED_SPELLING: &str = "chain::Unpacked";

/// Go: unterminated.
pub fn unterminated() -> Flaw {
    Flaw {
        name: Name::new("unterminated"),
        description: "The export holds a quoted field it never closes.".to_owned(),
    }
}

/// An error with a code. Go: codedError, which projectCodesAs finds by
/// errors.As, through the jenny's wrapping.
#[derive(Debug)]
pub struct CodedError {
    pub code: String,
}

impl std::fmt::Display for CodedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "an error with the code {}", self.code)
    }
}

impl std::error::Error for CodedError {}

impl From<CodedError> for jenny::Error {
    fn from(e: CodedError) -> jenny::Error {
        jenny::Error::typed(e)
    }
}

/// The fixtures' project, whose Codes finds a [`CodedError`]'s code, as
/// Go's errors.As does, through the jenny's wrapping. Go: projectCodesAs.
///
/// A file morphism's error reaches Codes as jenny's error, a
/// [`jenny::Error`], which holds the errors it wraps and joins, where std's
/// errors have no join: [`jenny::Error::find`] is Go's errors.As over it.
pub fn project_codes_as() -> Project {
    Project {
        codes: Some(Arc::new(|err| {
            if let Some(g) = err.downcast_ref::<jenny::Error>()
                && let Some(c) = g.find::<CodedError>()
            {
                return vec![c.code.clone()];
            }
            Vec::new()
        })),
        positions: Some(Arc::new(steered_positions)),
        ..project()
    }
}

/// A file morphism's generator, which the export's `<name>/` tree steers.
/// Go: steerImport.
pub fn steer_import(name: &str, input: &View) -> Result<Files, jenny::Error> {
    log_run(format!("{name} ran"));
    let trimmed = |data: &[u8]| {
        let text = String::from_utf8_lossy(data).into_owned();
        text.strip_suffix('\n').unwrap_or(&text).to_owned()
    };
    if let Ok(data) = input.read_file(&format!("{name}/panic")) {
        panic!("{}", trimmed(&data));
    }
    let mut errs = Vec::new();
    if let Ok(data) = input.read_file(&format!("{name}/error")) {
        errs.push(jenny::Error::new(trimmed(&data)));
    }
    if let Ok(data) = input.read_file(&format!("{name}/fail")) {
        errs.push(jenny::Error::new(trimmed(&data)));
    }
    if let Ok(data) = input.read_file(&format!("{name}/coded")) {
        errs.push(
            CodedError {
                code: trimmed(&data),
            }
            .into(),
        );
    }
    if let Ok(data) = input.read_file(&format!("{name}/input-fault")) {
        errs.push(jenny::Error::typed(InputFault {
            err: trimmed(&data).into(),
        }));
    }
    match errs.len() {
        0 => {}
        1 => return Err(errs.remove(0)),
        _ => return Err(jenny::Error::join(errs).expect("errors to join")),
    }
    let paths = archive::paths(input)?;
    let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // faulty are files jenny refuses: two at one path, or a tree that
    // fails to render.
    let mut faulty: Vec<jenny::File> = Vec::new();
    let under = |p: &str, kind: &str| {
        p.strip_prefix(&format!("{name}/{kind}/"))
            .map(str::to_owned)
    };
    for p in paths {
        let data = input.read_file(&p)?;
        if let Some(rest) = under(&p, "dup") {
            faulty.push(new_file(rest.clone(), data.clone(), &[]).into());
            faulty.push(new_file(rest, data.clone(), &[]).into());
        }
        if let Some(rest) = under(&p, "case") {
            faulty.push(new_file(rest.clone(), data.clone(), &[]).into());
            faulty.push(new_file(upper_str(&rest), data.clone(), &[]).into());
        }
        if let Some(rest) = under(&p, "render") {
            faulty.push(
                new_tree(
                    rest,
                    data.clone(),
                    |_: &Vec<u8>| Err(jenny::Error::new("the tree won't render")),
                    &[],
                )
                .into(),
            );
        }
        if let Some(rest) = under(&p, "out") {
            files.insert(rest, data.clone());
        }
        if let Some(rest) = under(&p, "nest") {
            files.insert(format!("{rest}/below"), data.clone());
            files.insert(rest, data.clone());
        }
        if let Some(rest) = under(&p, "nonl") {
            files.insert(rest, data.strip_suffix(b"\n").unwrap_or(&data).to_vec());
        }
        if let Some(rest) = under(&p, "marker") {
            let mut d = data.clone();
            d.extend_from_slice(b"-- x --\n");
            files.insert(rest, d);
        }
        if let Some(rest) = under(&p, "space") {
            files.insert(format!("{rest} "), data.clone());
        }
        if let Some(rest) = under(&p, "newline") {
            files.insert(format!("{rest}\nx"), data.clone());
        }
    }
    let mut out: Vec<jenny::File> = files
        .into_iter()
        .map(|(p, data)| new_file(p, data, &[]).into())
        .collect();
    out.extend(faulty);
    Ok(Files(out))
}

/// Fails a hypercase where `input` holds `<name>/fail-on` and one of `files`,
/// by path, contains its text, less its final newline: a hypercase whose test
/// fails on what some inputs make, as a known gap's does. Go: failOn.
pub fn fail_on(t: &T, input: &View, name: &str, files: &BTreeMap<String, Vec<u8>>) {
    let Ok(data) = input.read_file(&format!("{name}/fail-on")) else {
        return;
    };
    let text = String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(&data)).into_owned();
    for (p, data) in files {
        if find_bytes(data, text.as_bytes()) {
            t.error(format!("{p} contains {text}"));
        }
    }
}

/// The bytes of each file that renders, by path. Go: rendered.
pub fn rendered(files: Option<&Files>) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    for f in files.map_or(&[][..], |f| &f.0[..]) {
        if let Ok(data) = f.render() {
            out.insert(f.path().to_owned(), data);
        }
    }
    out
}

/// The product files of the file morphism whose jenny [`steer_import`]
/// steers as `name`: each comes from the instruction that makes it, as
/// [`imported_from`] maps it. Go: importProduct.
pub fn import_product(name: &'static str) -> Vec<Output> {
    let decl = |pattern: &str, description: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: Some(Inputs::Func(imported_from(name))),
    };
    vec![
        decl(
            "parse/*",
            "What parse does, as a script's parse/ tree says.",
        ),
        decl(
            "resolve/*",
            "What resolve does, as a script's resolve/ tree says.",
        ),
        decl(
            "evaluate/*",
            "What evaluate does, as a script's evaluate/ tree says.",
        ),
        decl("evaluate/out/*", "An output evaluate returns."),
        decl("quote/*", "What a renderer of errors quotes."),
        decl("names/*", "Files named as a hypercase's own files are."),
        decl("inputs/*", "A tree named as a hypercase's inputs file is."),
        decl("list/*", "What list does, as a script's list/ tree says."),
    ]
}

/// Maps a product file of the file morphism whose jenny [`steer_import`]
/// steers as `name` to the instruction of its input view that makes it,
/// whole: `<name>/out/<path>`. The other instructions make files no archive
/// holds, so no product of them is mapped. Where the view holds
/// `<name>/ranges/<path>`, it maps `<path>` as [`steered_ranges`] reads
/// that file instead. Go: importedFrom.
pub fn imported_from(name: &'static str) -> InputsFn {
    Arc::new(move |input: &View, p: &str| {
        if let Some(rs) = steered_ranges(input, &format!("{name}/ranges/{p}")) {
            return rs;
        }
        let from = format!("{name}/out/{p}");
        if input.stat(&from).is_err() {
            return Ok(Vec::new());
        }
        Ok(vec![Range {
            path: from,
            start: 0,
            end: 0,
        }])
    })
}

/// Maps a file to every file of the input view, whole: what list lists.
/// Go: wholeView.
pub fn whole_view() -> InputsFn {
    Arc::new(|input: &View, _: &str| {
        Ok(archive::paths(input)?
            .into_iter()
            .map(|p| Range {
                path: p,
                start: 0,
                end: 0,
            })
            .collect())
    })
}

/// The declaration of a file morphism's error.txt. Go: importOutputs.
pub fn import_outputs() -> Vec<Output> {
    vec![Output {
        pattern: "error.txt".to_owned(),
        description: "Why the importer errs on the export.".to_owned(),
        inputs: Some(Inputs::FromPositions),
    }]
}

/// import's pipeline. Go: importJenny.
pub fn import_jenny() -> Jenny<'static, Export> {
    r#for::<Export>([]).new("import", |input: &Export| -> Result<Files, jenny::Error> {
        steer_import("import", input.view())
    })
}

/// The text of a file of the view, less its final newline, if the view
/// holds it.
fn read_trimmed(view: &View, p: &str) -> Option<String> {
    let data = view.read_file(p).ok()?;
    Some(String::from_utf8_lossy(data.strip_suffix(b"\n").unwrap_or(&data)).into_owned())
}

/// Imports the export as a script, as its import/ tree says. Go:
/// importMorphism.
pub fn import_morphism() -> FileMorphism<Export, Script> {
    let j = import_jenny();
    FileMorphism {
        name: Name::new("import"),
        description: "Imports the export as a script, as its import/ tree says.".to_owned(),
        outputs: import_outputs(),
        product: import_product("import"),
        run: Arc::new(move |t, input: &Export| {
            let made = j.generate_with(|c| t.calls(c), std::slice::from_ref(input));
            judge_err(
                t,
                made.as_ref().err().map(|e| e as &dyn std::fmt::Display),
                &[unterminated()],
            );
            fail_on(t, input.view(), "import", &rendered(made.as_ref().ok()));
            if let Some(text) = read_trimmed(input.view(), "import/errorf") {
                t.error(text);
            }
            write_steered(t, "import", input.view());
            Ok(made?)
        }),
        product_type: PhantomData,
    }
}

/// Unpacks the export, as its unpack/ tree says: the first of a ladder of
/// two morphisms to Script, the second a file morphism. Go: unpack.
pub fn unpack() -> Morphism<Export, Unpacked> {
    Morphism {
        name: Name::new("unpack"),
        description: "Unpacks the export, as its unpack/ tree says.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|t, input: &Export| {
            let err = steer_morphism(t, "unpack", input.view());
            judge_result(t, &err, &[unterminated()]);
            err?;
            Ok(Unpacked {
                view: input.view().clone(),
            })
        }),
    }
}

/// Repacks the unpacked export as a script, as its repack/ tree says, as
/// import does its import/. Go: repack.
pub fn repack() -> FileMorphism<Unpacked, Script> {
    let j = r#for::<Unpacked>([]).new(
        "repack",
        |input: &Unpacked| -> Result<Files, jenny::Error> { steer_import("repack", &input.view) },
    );
    FileMorphism {
        name: Name::new("repack"),
        description: "Repacks the unpacked export as a script, as its repack/ tree says."
            .to_owned(),
        outputs: import_outputs(),
        product: import_product("repack"),
        run: Arc::new(move |t, input: &Unpacked| {
            Ok(j.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
        }),
        product_type: PhantomData,
    }
}

/// A second path from Export to Parsed, beside import then parse. Go:
/// importParsed.
pub fn import_parsed() -> Morphism<Export, Parsed> {
    Morphism {
        name: Name::new("import-parse"),
        description: "Parses the export without importing it.".to_owned(),
        outputs: morphism_outputs(),
        run: Arc::new(|_, input: &Export| {
            Ok(Parsed {
                view: input.view().clone(),
                trail: RefCell::new(vec!["import-parse".to_owned()]),
            })
        }),
    }
}

/// A file morphism to Export, which import then turns into a Script, so a
/// grid reaches Script through two file morphisms: export follows the
/// grid's export/ tree as import does its import/. Go: exportGrid.
pub fn export_grid() -> FileMorphism<Grid, Export> {
    let j = r#for::<Grid>([]).new("export", |input: &Grid| -> Result<Files, jenny::Error> {
        steer_import("export", input.view())
    });
    let product = |pattern: &str, description: &str| Output {
        pattern: pattern.to_owned(),
        description: description.to_owned(),
        inputs: Some(Inputs::Func(imported_from("export"))),
    };
    FileMorphism {
        name: Name::new("export"),
        description: "Exports the grid, as its export/ tree says.".to_owned(),
        outputs: vec![Output {
            pattern: "error.txt".to_owned(),
            description: "Why the exporter errs on the grid.".to_owned(),
            inputs: Some(Inputs::FromPositions),
        }],
        product: vec![
            product(
                "import/out/quote/*",
                "What import makes as its product's quote/ tree.",
            ),
            product(
                "import/out/list/*",
                "What import makes as its product's list/ tree.",
            ),
            product("import/fail-on", "What import's Run fails on."),
        ],
        run: Arc::new(move |t, input: &Grid| {
            let made = j.generate_with(|c| t.calls(c), std::slice::from_ref(input));
            judge_err(
                t,
                made.as_ref().err().map(|e| e as &dyn std::fmt::Display),
                &[unterminated()],
            );
            fail_on(t, input.view(), "export", &rendered(made.as_ref().ok()));
            Ok(made?)
        }),
        product_type: PhantomData,
    }
}

/// Lists the files of its input view, which, past import, is import's
/// product. Go: list.
pub fn list() -> Suite<Script> {
    Suite {
        name: Name::new("list"),
        description: "Lists the files of the script's input view, with their bytes.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "files.txt".to_owned(),
            description: "How many files the view holds, then each one's path and bytes, quoted."
                .to_owned(),
            inputs: Some(Inputs::Func(whole_view())),
        }],
        run: Arc::new(|t, input: &Script| list_files(t, input.view())),
        classifier: None,
    }
}

/// list's run: it writes files.txt, then fails where `list/fail-on` says,
/// as [`fail_on`] does over the view's other files. Go: list's Run.
fn list_files(t: &T, view: &View) {
    let paths = archive::paths(view).unwrap_or_else(|err| t.fatal(err.to_string()));
    let mut b = format!("{} files\n", paths.len());
    for p in &paths {
        let data = view
            .read_file(p)
            .unwrap_or_else(|err| t.fatal(err.to_string()));
        b.push_str(&format!("{p} {}\n", quote_bytes(&data)));
    }
    t.write_file("files.txt", b);
    let mut others = BTreeMap::new();
    for p in paths {
        if !p.starts_with("list/") {
            let data = view
                .read_file(&p)
                .unwrap_or_else(|err| t.fatal(err.to_string()));
            others.insert(p, data);
        }
    }
    fail_on(t, view, "list", &others);
}

/// Uppercases what evaluate returns, and keeps unterminated. Go: louder.
pub fn louder() -> Perturbation<Export> {
    Perturbation {
        name: Name::new("louder"),
        description: "Uppercases every file under import/out/evaluate/out/.".to_owned(),
        gives: Vec::new(),
        keeps: vec![unterminated()],
        probe: Some(Arc::new(|input: &Export| {
            if glob(input.view(), "import/out/evaluate/out", "*").is_empty() {
                return Err("the export makes no output of evaluate".to_owned());
            }
            Ok(())
        })),
        jenny: r#for::<Export>([]).new("louder", |input: &Export| -> Result<Files, jenny::Error> {
            let mut out: Vec<jenny::File> = Vec::new();
            for p in archive::paths(input.view())? {
                let mut data = input.view().read_file(&p)?;
                if p.starts_with("import/out/evaluate/out/") {
                    data = bytes_to_upper(&data);
                }
                out.push(new_file(p, data, &[]).into());
            }
            Ok(Files(out))
        }),
    }
}

/// The matches of `pattern` among the names in the directory `dir` of
/// `fsys`, each joined to `dir`, and none when `dir` can't be read. Go:
/// fs.Glob of `<dir>/<pattern>`, for a `dir` that holds no pattern
/// character, which lists the directory and matches each name, ignoring an
/// error reading it.
fn glob(fsys: &dyn Fs, dir: &str, pattern: &str) -> Vec<String> {
    let Ok(entries) = fsys.read_dir(dir) else {
        return Vec::new();
    };
    entries
        .iter()
        .filter(|e| jenny::fs::r#match(pattern, e.name()).unwrap_or(false))
        .map(|e| jenny::fs::join(&[dir, e.name()]))
        .collect()
}

/// `data` with every Unicode letter mapped to its upper case. Go:
/// bytes.ToUpper, which maps each byte of an invalid UTF-8 sequence to
/// U+FFFD's encoding.
fn bytes_to_upper(data: &[u8]) -> Vec<u8> {
    if data.is_ascii() {
        return data.to_ascii_uppercase();
    }
    let mut out = String::with_capacity(data.len());
    for chunk in data.utf8_chunks() {
        out.extend(chunk.valid().chars().map(upper_char));
        out.extend(chunk.invalid().iter().map(|_| char::REPLACEMENT_CHARACTER));
    }
    out.into_bytes()
}

/// The format of testdata/export/, with the perturbation louder. Go:
/// exportFormat.
pub fn export_format() -> Format<Export> {
    Format {
        dir: Name::new("export"),
        description: EXPORT_DESCRIPTION.to_owned(),
        perturbations: vec![louder()],
    }
}

/// [`export_format`] with no perturbation. Go: plainExportFormat.
pub fn plain_export_format() -> Format<Export> {
    Format {
        dir: Name::new("export"),
        description: EXPORT_DESCRIPTION.to_owned(),
        perturbations: Vec::new(),
    }
}

/// Go: exportFormat's Description, which plainExportFormat repeats.
const EXPORT_DESCRIPTION: &str =
    "Exports, whose import/ tree says what the importer makes of them.";

/// The flaws a chain registers. Go: chainFlaws.
pub fn chain_flaws() -> Vec<Flaw> {
    vec![malformed(), circular(), dangling(), unterminated()]
}

/// Finds each committed file of import's product, with its bytes, as a
/// corpus check reads it. Go: exportCheck.
pub fn export_check() -> Check {
    Check {
        name: Name::new("products"),
        description: "Lists each file of import's committed product.".to_owned(),
        run: Arc::new(|hypercases| {
            let mut findings = Vec::new();
            for c in hypercases {
                let Some(product) = &c.product else {
                    continue;
                };
                let mut name = format!("{}/{}", c.corpus, c.archive);
                if !c.input.is_base() {
                    name.push('/');
                    name.push_str(&c.input.to_string());
                }
                for (p, data) in product {
                    findings.push(format!("{name} {} {p} {}", c.test, quote_bytes(data)));
                }
            }
            Ok(findings)
        }),
    }
}

/// Registers the project `p`, the root-package check, the script type, the
/// chain's flaws, then `items`. Go: chain.
pub fn chain(p: Project, items: impl IntoIterator<Item = Item>) -> Registration {
    let mut r = Registration::new();
    r.register(
        [Item::from(p), root_package().into(), script_format().into()]
            .into_iter()
            .chain(chain_flaws().into_iter().map(Item::from))
            .chain(items),
    );
    r
}

/// Registers ./b of the chain-shared fixture, with the project `p`: it
/// uses import, parse and resolve, and owns evaluate, list and louder. Go:
/// chainB.
pub fn chain_b(p: Project) -> Registration {
    chain_b_using(p, import_morphism())
}

/// [`chain_b`], using `import` in place of import. Go: chainB's
/// registration, as chain-b-nooutputs and inputs-none-product-b repeat it
/// with their copy of import.
pub fn chain_b_using(p: Project, import: FileMorphism<Export, Script>) -> Registration {
    let mut r = Registration::new();
    r.register(
        [
            Item::from(p),
            script_format().into(),
            export_format().into(),
            r#use([Used::from(import), parse().into(), resolve().into()]).into(),
            own![evaluate(), list(), louder()].into(),
        ]
        .into_iter()
        .chain(chain_flaws().into_iter().map(Item::from)),
    );
    r
}

/// Registers the items, then the chain's flaws: Go's Register of a
/// list of items appended with chainFlaws, with no root-package check.
fn with_chain_flaws(items: impl IntoIterator<Item = Item>) -> Registration {
    let mut r = Registration::new();
    r.register(
        items
            .into_iter()
            .chain(chain_flaws().into_iter().map(Item::from)),
    );
    r
}

/// import, with another product. Go: importMorphism's copies, given a
/// Product of one declaration.
fn import_with_product(pattern: &str, description: &str) -> FileMorphism<Export, Script> {
    FileMorphism {
        product: vec![Output {
            pattern: pattern.to_owned(),
            description: description.to_owned(),
            inputs: Some(Inputs::Func(imported_from("import"))),
        }],
        ..import_morphism()
    }
}

/// Registers the project, Script, the plain export type, unterminated and
/// the morphism, owned: the registration of each refusal of a file
/// morphism. Go: the refusals' Register calls.
fn refused(l: FileMorphism<Export, Script>) -> Registration {
    register![
        project(),
        script_format(),
        plain_export_format(),
        unterminated(),
        own![l]
    ]
}

/// Step 10's declaration sets, by name. Go: chainRegistrations.
///
/// Go's file-no-run gives a file morphism no Run, which doesn't compile
/// here, as hypercase's doctest of FileMorphism shows, and the
/// transcript's runs of it are rules of the rewrite table that drop them.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("chain", || {
        chain(
            project(),
            [
                export_format().into(),
                own![
                    import_morphism(),
                    parse(),
                    resolve(),
                    evaluate(),
                    list(),
                    louder()
                ]
                .into(),
            ],
        )
    }),
    ("chain-writes", || {
        let mut l = import_morphism();
        l.outputs.push(render_output());
        chain(
            project(),
            [
                export_format().into(),
                own![l, parse(), resolve(), evaluate(), list(), louder()].into(),
            ],
        )
    }),
    // chain-via-writes's import declares an output whose pattern matches
    // paths under via/ and elsewhere, which registration leaves to the run.
    ("chain-via-writes", || {
        let mut l = import_morphism();
        l.outputs.push(Output {
            pattern: "*/import/quote/*".to_owned(),
            description: "A quote, again.".to_owned(),
            inputs: Some(Inputs::All),
        });
        chain(
            project(),
            [
                export_format().into(),
                own![l, parse(), resolve(), evaluate(), list(), louder()].into(),
            ],
        )
    }),
    // chain-uncalled's import returns its pipeline's files and records no
    // call of it.
    ("chain-uncalled", || {
        let j = import_jenny();
        let l = FileMorphism {
            run: Arc::new(move |_, input: &Export| Ok(j.generate(std::slice::from_ref(input))?)),
            ..import_morphism()
        };
        chain(
            project(),
            [
                export_format().into(),
                own![l, parse(), resolve(), evaluate(), list(), louder()].into(),
            ],
        )
    }),
    // chain-uncalled-empty's import returns an empty product, and records
    // no call of its pipeline.
    ("chain-uncalled-empty", || {
        let l = FileMorphism {
            run: Arc::new(|_, _: &Export| Ok(Files::default())),
            ..import_morphism()
        };
        chain(
            project(),
            [
                export_format().into(),
                own![l, parse(), resolve(), evaluate(), list(), louder()].into(),
            ],
        )
    }),
    ("chain-unjudged", || {
        let j = import_jenny();
        let l = FileMorphism {
            run: Arc::new(move |t, input: &Export| {
                Ok(j.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
            }),
            ..import_morphism()
        };
        chain(
            project(),
            [
                export_format().into(),
                own![l, parse(), resolve(), evaluate(), list(), louder()].into(),
            ],
        )
    }),
    ("chain-check", || {
        chain(
            project(),
            [
                export_format().into(),
                own![
                    import_morphism(),
                    parse(),
                    resolve(),
                    evaluate(),
                    list(),
                    louder(),
                    export_check()
                ]
                .into(),
            ],
        )
    }),
    ("chain-paths", || {
        chain(
            project(),
            [
                export_format().into(),
                own![
                    import_morphism(),
                    parse(),
                    resolve(),
                    evaluate(),
                    list(),
                    louder(),
                    paths_check()
                ]
                .into(),
            ],
        )
    }),
    ("chain-twice-paths", || {
        chain(
            project(),
            [
                grid_format().into(),
                plain_export_format().into(),
                own![export_grid(), import_morphism(), list(), paths_check()].into(),
            ],
        )
    }),
    ("chain-codes", || {
        chain(
            project_codes_as(),
            [
                export_format().into(),
                own![
                    import_morphism(),
                    parse(),
                    resolve(),
                    evaluate(),
                    list(),
                    louder()
                ]
                .into(),
            ],
        )
    }),
    ("chain-render", || {
        chain(
            project_render(),
            [
                plain_export_format().into(),
                own![import_morphism(), parse(), resolve(), evaluate()].into(),
            ],
        )
    }),
    ("chain-past", || {
        chain(
            project(),
            [
                plain_export_format().into(),
                own![unpack(), repack(), parse(), resolve(), evaluate(), list()].into(),
            ],
        )
    }),
    ("chain-two-paths", || {
        chain(
            project(),
            [
                plain_export_format().into(),
                own![import_morphism(), parse(), import_parsed(), print()].into(),
            ],
        )
    }),
    ("chain-twice", || {
        chain(
            project(),
            [
                grid_format().into(),
                plain_export_format().into(),
                own![export_grid(), import_morphism(), list()].into(),
            ],
        )
    }),
    // Packages over one export corpus: . owns import, parse and resolve,
    // and ./b uses them, and owns evaluate, list and the perturbation louder.
    // In the -render pairs, one package's project is project_render.
    ("chain-a", || {
        chain(
            project(),
            [
                export_format().into(),
                own![import_morphism(), parse(), resolve()].into(),
            ],
        )
    }),
    ("chain-a-paths", || {
        chain(
            project(),
            [
                export_format().into(),
                own![import_morphism(), parse(), resolve(), paths_check()].into(),
            ],
        )
    }),
    ("chain-b", || chain_b(project())),
    ("chain-a-render", || {
        chain(
            project_render(),
            [
                export_format().into(),
                own![import_morphism(), parse(), resolve()].into(),
            ],
        )
    }),
    // used-fewer-a and -b reach parse and resolve otherwise: . owns them
    // over script alone, and ./b, which uses them, reaches them from export
    // too, through import, which it owns.
    ("used-fewer-a", || {
        chain(project(), [own![parse(), resolve(), paths_check()].into()])
    }),
    // used-fewer-a-fixed reaches parse and resolve from export as ./b does,
    // by using import.
    ("used-fewer-a-fixed", || {
        chain(
            project(),
            [
                plain_export_format().into(),
                own![parse(), resolve(), paths_check()].into(),
                r#use([import_morphism().into()]).into(),
            ],
        )
    }),
    ("used-fewer-b", || {
        with_chain_flaws([
            project().into(),
            script_format().into(),
            plain_export_format().into(),
            own![import_morphism(), evaluate()].into(),
            r#use([parse().into(), resolve().into()]).into(),
        ])
    }),
    // used-unowned-b is used-fewer-b using import, which no package owns,
    // and used-unowned-a-fixed reaches parse and resolve from export as ./b
    // does, by owning import.
    ("used-unowned-b", || {
        with_chain_flaws([
            project().into(),
            script_format().into(),
            plain_export_format().into(),
            own![evaluate()].into(),
            r#use([import_morphism().into(), parse().into(), resolve().into()]).into(),
        ])
    }),
    ("used-unowned-a-fixed", || {
        chain(
            project(),
            [
                plain_export_format().into(),
                own![import_morphism(), parse(), resolve(), paths_check()].into(),
            ],
        )
    }),
    // used-unregistered-b is used-unowned-b registering none of the
    // flaws import reads, which import's owner, used-unowned-a-fixed,
    // registers.
    ("used-unregistered-b", || {
        register![
            project(),
            script_format(),
            plain_export_format(),
            malformed(),
            circular(),
            dangling(),
            own![evaluate()],
            r#use([import_morphism().into(), parse().into(), resolve().into()]),
        ]
    }),
    ("chain-b-render", || chain_b(project_render())),
    // chain-b-nooutputs is chain-b with a copy of import that declares no
    // outputs.
    ("chain-b-nooutputs", || {
        chain_b_using(
            project(),
            FileMorphism {
                outputs: Vec::new(),
                ..import_morphism()
            },
        )
    }),
    // Packages over one grid corpus: . owns export, and ./b uses it, and
    // owns import and list.
    ("chain-twice-a", || {
        chain(
            project(),
            [
                grid_format().into(),
                plain_export_format().into(),
                own![export_grid()].into(),
            ],
        )
    }),
    ("chain-twice-b", || {
        with_chain_flaws([
            project().into(),
            script_format().into(),
            grid_format().into(),
            plain_export_format().into(),
            r#use([export_grid().into()]).into(),
            own![import_morphism(), list()].into(),
        ])
    }),
    // Refusals.
    ("file-value-morphism", || {
        register![
            project(),
            script_format(),
            plain_export_format(),
            own![Morphism::<Export, Script> {
                name: Name::new("import"),
                description: "Imports the export.".to_owned(),
                outputs: Vec::new(),
                run: Arc::new(|_, _: &Export| -> Result<Script, Error> {
                    unreachable!("the registration refuses the morphism")
                }),
            }]
        ]
    }),
    ("file-no-product", || {
        refused(FileMorphism {
            product: Vec::new(),
            ..import_morphism()
        })
    }),
    ("file-product-flat", || {
        refused(import_with_product("*", "A file."))
    }),
    ("file-product-params", || {
        refused(import_with_product("params/*", "A parameter."))
    }),
    ("file-product-pattern", || {
        refused(import_with_product("parse/[", "A broken pattern."))
    }),
    // file-unregistered registers no format of import's product.
    ("file-unregistered", || {
        register![
            project(),
            root_package(),
            plain_export_format(),
            unterminated(),
            own![import_morphism()]
        ]
    }),
    ("file-product-nodesc", || {
        register![
            project(),
            root_package(),
            script_format(),
            plain_export_format(),
            unterminated(),
            own![import_with_product("parse/*", " ")]
        ]
    }),
];

#[cfg(test)]
mod tests {
    use std::any::type_name;

    use super::*;

    /// The rewrite table names Export and Unpacked as type_name does.
    #[test]
    fn type_names() {
        assert_eq!(
            [EXPORT_TYPE, UNPACKED_TYPE],
            [type_name::<Export>(), type_name::<Unpacked>()]
        );
    }

    /// bytes_to_upper maps letters to upper case, ASCII or not, and each
    /// byte of an invalid sequence to U+FFFD, as Go's bytes.ToUpper does.
    #[test]
    fn bytes_to_upper_is_gos() {
        assert_eq!(bytes_to_upper(b"a1 3\n"), b"A1 3\n");
        assert_eq!(bytes_to_upper("é1".as_bytes()), "É1".as_bytes());
        assert_eq!(
            bytes_to_upper(b"a\xe2\x82b"),
            "A\u{FFFD}\u{FFFD}B".as_bytes()
        );
    }
}
