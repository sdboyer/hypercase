// Ported from github.com/sdboyer/hypercase/origin_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use jenny::fs::Fs;
use jenny::{Files, r#for};

use super::{Origin, RangeFault, base_origin, line_count, made_origin, overlay_origin};
use crate::FileMorphism;
use crate::archive::{
    Archive, Gap, InputId, Name, OUTCOME_FILE, Outcome, Section, VariantInput, View,
};
use crate::decl::{FormatType, FormatView, Output, Range, new_format_value};
use crate::internal::revmap;
use crate::perturbations::{PlannedVariant, VariantRun};
use crate::run::{AnInput, Runner, call};
use crate::stages::{CorpusPlan, MorphismKey, key};
use crate::suite::{RegisteredFormat, RegisteredMorphism, Ty, test_id};
use crate::toolchain::LANG;

// The types of TestOrigins' plan: a format, and the products of two
// file morphisms, a from the format and b from a's product.
struct OriginIn(FormatView);
struct OriginA(FormatView);
struct OriginB(FormatView);

impl FormatType for OriginIn {
    fn from_view(view: FormatView) -> OriginIn {
        OriginIn(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

impl FormatType for OriginA {
    fn from_view(view: FormatView) -> OriginA {
        OriginA(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

impl FormatType for OriginB {
    fn from_view(view: FormatView) -> OriginB {
        OriginB(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

// The statuses of a path of a variant's view against its base's.
const INHERITED: &str = "inherited"; // the base's file, untouched
const REPLACED: &str = "replaced"; // other bytes than the base's
const SAME: &str = "same"; // laid over the base with the base's bytes
const ADDED: &str = "added"; // a path the base lacks
const DELETED: &str = "deleted"; // a path of the base the variant removes

// The kinds of input: a base; a hand-written variant; a perturbation's
// variant staged on what the perturbation makes, as an update stages it and
// as a normal run does when the archive holds none of its inputs; and one
// staged on the inputs the archive commits, as a normal run does.
const KIND_BASE: &str = "base";
const KIND_VARIANT: &str = "variant";
const KIND_MADE: &str = "made";
const KIND_COMMITTED: &str = "committed";

/// The variant of the perturbation t, as this hypercase makes it, which an
/// input of the kinds made and committed is. Go: made.
fn made() -> InputId {
    InputId::perturbation("t", LANG.rust)
}

/// Where a hypercase of each kind commits a file of each status, with no bytes
/// morphism on the path, as an inputs file names it: the base's in/, or
/// the input's own in/, a perturbation's variant's without its language. A
/// deleted file has none.
fn own_section(kind: &str, status: &str) -> String {
    match (kind, status) {
        (KIND_BASE, INHERITED) => "in/".to_owned(),
        (KIND_VARIANT, INHERITED) => "in/".to_owned(),
        (KIND_VARIANT, REPLACED | SAME | ADDED) => "variant/v/in/".to_owned(),
        (KIND_MADE, INHERITED | SAME) => "in/".to_owned(),
        (KIND_MADE, REPLACED | ADDED) => "perturbation/t/in/".to_owned(),
        (KIND_COMMITTED, INHERITED) => "in/".to_owned(),
        (KIND_COMMITTED, REPLACED | SAME | ADDED) => "perturbation/t/in/".to_owned(),
        _ => String::new(),
    }
}

/// A copy of a view, as a jenny's files.
fn copies(view: &View) -> Result<Files, jenny::Error> {
    let mut out = Files::default();
    for p in view.paths() {
        let data = view.read_file(&p)?;
        out.0.push(jenny::new_file(p, data, &[]).into());
    }
    Ok(out)
}

/// A file morphism from In to Out whose product copies its input view.
fn copy_morphism<In: FormatType, Out: FormatType>(name: &'static str) -> Arc<RegisteredMorphism> {
    let j = r#for::<In>([]).new(name, |input: &In| copies(input.view()));
    let l: FileMorphism<In, Out> = FileMorphism {
        name: Name::new(name),
        description: String::new(),
        outputs: Vec::new(),
        product: vec![Output {
            pattern: "sheet/*".to_owned(),
            description: "The copy.".to_owned(),
            inputs: None,
        }],
        run: Arc::new(move |t, input: &In| {
            Ok(j.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
        }),
        product_type: PhantomData,
    };
    let mut l = l.morphism();
    l.owned = true;
    Arc::new(l)
}

/// A registered format of no directory, with the type T.
fn registered_format<T: FormatType>() -> Arc<RegisteredFormat> {
    Arc::new(RegisteredFormat {
        dir: String::new(),
        description: String::new(),
        go_type: Ty::of::<T>(),
        new: Arc::new(|v| Rc::new(new_format_value::<T>(v)) as Rc<dyn Any>),
        perturbations: Vec::new(),
    })
}

/// TestOrigins: the origin of the value a hypercase reads names, for each file
/// of the view the value comes from, the section the archive commits it in:
/// where a normal run reads it, and where an update writes it. It is
/// generated over every kind of input, every status of a path against the
/// base, zero, one and two file morphisms on the path, and both runs, and
/// checked against own_section: past a file morphism, every file is the
/// last one's product's, under <prefix>via/<morphism>/<lang>/, which the
/// origin names without the language, <prefix>via/<morphism>/<path>, as an
/// inputs file does, and without a perturbation's variant's language in the
/// prefix.
#[test]
fn test_origins() {
    let (t_in, t_a, t_b) = (
        Ty::of::<OriginIn>(),
        Ty::of::<OriginA>(),
        Ty::of::<OriginB>(),
    );
    let la = copy_morphism::<OriginIn, OriginA>("a");
    let lb = copy_morphism::<OriginA, OriginB>("b");
    let p = Arc::new(CorpusPlan {
        root: registered_format::<OriginIn>(),
        producer: HashMap::from([(t_a, la.clone()), (t_b, lb.clone())]),
        tests: Vec::new(),
        predicates: Vec::new(),
    });
    let products = HashMap::from([
        (key(&la), registered_format::<OriginA>()),
        (key(&lb), registered_format::<OriginB>()),
    ]);
    let consumes = [t_in, t_a, t_b];
    let last_morphism = ["", "a", "b"];

    let base: BTreeMap<String, String> = [("sheet/a", "1\n"), ("sheet/b", "2\n")]
        .into_iter()
        .map(|(p, d)| (p.to_owned(), d.to_owned()))
        .collect();
    let mut cases = 0;
    for kind in [KIND_BASE, KIND_VARIANT, KIND_MADE, KIND_COMMITTED] {
        let prefix = match kind {
            KIND_BASE => String::new(),
            KIND_VARIANT => "variant/v/".to_owned(),
            _ => made().prefix(),
        };
        let named = match kind {
            KIND_BASE => "",
            KIND_VARIANT => "variant/v/",
            _ => "perturbation/t/",
        };
        for status in [INHERITED, REPLACED, SAME, ADDED, DELETED] {
            if kind == KIND_BASE && status != INHERITED {
                continue;
            }
            // The view: the base's, with sheet/b replaced in every variant,
            // so that each is one, and the status applied to the path
            // under test, sheet/a, or, for an added path, sheet/c.
            let mut view = base.clone();
            let mut overlay = BTreeMap::new();
            let mut gone = Vec::new();
            let mut status_of: BTreeMap<&str, &str> =
                BTreeMap::from([("sheet/a", INHERITED), ("sheet/b", INHERITED)]);
            if kind != KIND_BASE {
                overlay.insert("sheet/b".to_owned(), "3\n".to_owned());
                status_of.insert("sheet/b", REPLACED);
            }
            match status {
                REPLACED => {
                    overlay.insert("sheet/a".to_owned(), "9\n".to_owned());
                    status_of.insert("sheet/a", REPLACED);
                }
                SAME => {
                    overlay.insert("sheet/a".to_owned(), base["sheet/a"].clone());
                    status_of.insert("sheet/a", SAME);
                }
                ADDED => {
                    overlay.insert("sheet/c".to_owned(), "5\n".to_owned());
                    status_of.insert("sheet/c", ADDED);
                }
                DELETED => {
                    gone.push("sheet/a".to_owned());
                    status_of.insert("sheet/a", DELETED);
                }
                _ => {}
            }
            view.extend(overlay.clone());
            for g in &gone {
                view.remove(g);
            }
            for update in [false, true] {
                if kind == KIND_COMMITTED && update {
                    continue; // an update stages a perturbation's variant on what it makes
                }
                for n in 0..3 {
                    let name = format!("{kind}/{status}/morphisms{n}/update{update}");
                    cases += 1;
                    let st = Staged {
                        name: &name,
                        kind,
                        prefix: &prefix,
                        base: &base,
                        overlay: &overlay,
                        gone: &gone,
                        view: &view,
                        update,
                    };
                    let Some(got) = st.origin(&p, &products, consumes[n]) else {
                        continue;
                    };
                    let paths = got.view.paths();
                    let want: Vec<String> = view.keys().cloned().collect();
                    assert_eq!(paths, want, "{name}: the view's paths");
                    for (path, st) in &status_of {
                        let mut want = format!(
                            "{named}{}",
                            revmap::product(&InputId::BASE, last_morphism[n], path)
                        );
                        if n == 0 {
                            want = format!("{}{path}", own_section(kind, st));
                        }
                        if *st == DELETED {
                            assert!(
                                got.view.stat(path).is_err(),
                                "{name}: the view holds {path}, which the variant deletes"
                            );
                            continue;
                        }
                        match got.view.read_file(path) {
                            Ok(data) => assert_eq!(
                                data,
                                view[*path].as_bytes(),
                                "{name}: the view's {path}"
                            ),
                            Err(err) => panic!("{name}: the view's {path}: {}", err),
                        }
                        assert_eq!(
                            got.section(path),
                            want,
                            "{name}: {path} ({st}) is committed in the wrong section"
                        );
                    }
                }
            }
        }
    }
    assert_eq!(cases, 3 * 2 * (1 + 5 + 5) + 3 * 5, "the grid's cases");
}

/// One case of TestOrigins' grid, to stage.
struct Staged<'a> {
    name: &'a str,
    kind: &'a str,
    prefix: &'a str,
    base: &'a BTreeMap<String, String>,
    overlay: &'a BTreeMap<String, String>,
    gone: &'a [String],
    view: &'a BTreeMap<String, String>,
    update: bool,
}

impl Staged<'_> {
    /// Stages the case as a run does, with the file morphisms on the
    /// plan's path to typ, and returns the origin of the value it reaches.
    /// The archive holds the base and the variant's sections, and, for a
    /// normal run, what an update writes for each file morphism: its
    /// accepted outcome, and its product, which copies its input view. Go:
    /// stageOrigin.
    fn origin(
        &self,
        p: &Arc<CorpusPlan>,
        products: &HashMap<MorphismKey, Arc<RegisteredFormat>>,
        typ: Ty,
    ) -> Option<Rc<Origin>> {
        let (name, kind, prefix) = (self.name, self.kind, self.prefix);
        // The input whose sections the prefix starts.
        let id = match prefix {
            "" => InputId::BASE,
            "variant/v/" => InputId::variant("v"),
            p if p == made().prefix() => made(),
            _ => panic!("{name}: no input of the prefix {prefix:?}"),
        };
        let mut sections = Vec::new();
        for (path, data) in self.base {
            sections.push(section(format!("in/{path}"), data.as_bytes()));
        }
        if kind == KIND_VARIANT || kind == KIND_COMMITTED {
            for (path, data) in self.overlay {
                sections.push(section(format!("{prefix}in/{path}"), data.as_bytes()));
            }
            if let Some(g) = self.gone.first() {
                sections.push(section(
                    format!("{prefix}delete"),
                    format!("{g}\n").as_bytes(),
                ));
            }
        }
        if !self.update {
            for l in ["a", "b"] {
                let test = test_id(l);
                sections.push(section(
                    id.out(&test, OUTCOME_FILE).to_string(),
                    &Outcome::Passed {
                        detail: None,
                        codes: Default::default(),
                        reads: Default::default(),
                    }
                    .format(),
                ));
                for (path, data) in self.view {
                    sections.push(section(id.via(&test, path).to_string(), data.as_bytes()));
                }
            }
        }
        let a = Archive {
            comment: Vec::new(),
            sections,
        }
        .check_with_written()
        .unwrap_or_else(|ps| panic!("{name}: the archive has problems: {ps:?}"));
        let b = a.archive().base();
        let committed: Option<VariantInput> = a.variants().into_iter().next();
        let from = match kind {
            KIND_BASE => base_origin(b.view()),
            KIND_VARIANT => {
                let committed = committed.expect("the archive's variant");
                overlay_origin(b.variant_view(&committed), &id, &committed.overlay)
            }
            KIND_MADE => {
                let made: BTreeMap<String, Vec<u8>> = self
                    .view
                    .iter()
                    .map(|(p, d)| (p.clone(), d.as_bytes().to_vec()))
                    .collect();
                let sections = b.variant_sections(&id, &made);
                made_origin(&made_variant(id.clone(), made, sections))
            }
            _ => {
                let committed = committed.expect("the archive's variant");
                let (v, problems) = b.input_view(&committed);
                if !problems.is_empty() {
                    panic!("{name}: the committed inputs give no view: {problems:?}");
                }
                overlay_origin(v.expect("a view"), &id, &committed.overlay)
            }
        };
        let r = Runner {
            update: self.update,
            products: products.clone(),
            ..Runner::default()
        };
        let c = AnInput {
            name: "origins/x".to_owned(),
            archive: "x".to_owned(),
            path: String::new(),
            id,
            about: Vec::new(),
            gaps_at: String::new(),
            a: Arc::new(a),
            flaws: Vec::new(),
            gaps: Vec::new(),
            shared: Default::default(),
            base: None,
            seen: Default::default(),
            state: RefCell::new(None),
            tr: None,
            morphism_cleanups: RefCell::new(Vec::new()),
        };
        assert!(c.set_view(&r, p, from).is_ok(), "the view");
        match c.state().stage(&r, &c, typ) {
            Ok((_, got)) => Some(got),
            Err(stop) => panic!("{name}: the input stopped at {}", stop.failed),
        }
    }
}

fn section(name: String, data: &[u8]) -> Section {
    Section {
        name,
        data: data.to_vec(),
    }
}

/// A perturbation's variant, `id`, on what the perturbation made, as
/// made_origin reads it: the made view, and the sections that record it.
fn made_variant(
    id: InputId,
    made: BTreeMap<String, Vec<u8>>,
    sections: Vec<Section>,
) -> PlannedVariant {
    PlannedVariant {
        id,
        about: Vec::new(),
        gaps_at: String::new(),
        flaws: Vec::new(),
        gaps: Vec::new(),
        committed: None,
        tr: None,
        gap: Gap::default(),
        marked: false,
        declined: String::new(),
        problem: String::new(),
        fix: String::new(),
        made,
        sections,
        run: VariantRun::Made { owner: true },
    }
}

/// TestRangeGrid: a range of a hypercase's input view holds when its Path names
/// a file of the view and it is the whole file, Start and End both 0, or
/// lines of it, from 1, End at or after Start and at or before the last.
/// Otherwise its fault is the first of: no path, an invalid path, a
/// directory, a path the view lacks, as a deleted one, one of Start and
/// End 0 and not both, End before Start, and End past the last line.
/// Generated over Start and End in {0, 1, 2, n, n+1}, files of 0, 1 and 3
/// lines, and every kind of path, and checked against an oracle that holds
/// the lines it reads. Go's -1, and its negative line fault, have no
/// counterpart: a decl::Range's lines are unsigned.
#[test]
fn test_range_grid() {
    let paths: [(&str, &[&str]); 5] = [
        ("file", &["sheet/x"]),
        ("deleted", &["sheet/gone"]),
        ("directory", &["sheet", "."]),
        (
            "invalid",
            &[
                "./sheet/x",
                "sheet/x/",
                "/sheet/x",
                "sheet//x",
                "..",
                "sheet/../sheet/x",
            ],
        ),
        ("empty", &[""]),
    ];
    for n in [0, 1, 3] {
        let mut data = String::new();
        for i in 0..n {
            data += &format!("line {}\n", i + 1);
        }
        // A variant that keeps the base's sheet/x and deletes sheet/gone.
        let a = Archive {
            comment: Vec::new(),
            sections: vec![
                section("in/sheet/x".to_owned(), data.as_bytes()),
                section("in/sheet/gone".to_owned(), b"gone\n"),
                section("variant/v/in/sheet/y".to_owned(), b"y\n"),
                section("variant/v/delete".to_owned(), b"sheet/gone\n"),
            ],
        }
        .check()
        .unwrap_or_else(|ps| panic!("{n} lines: the archive has problems: {ps:?}"));
        let v = a.variants().remove(0);
        let o = overlay_origin(
            a.archive().base().variant_view(&v),
            &InputId::variant("v"),
            &v.overlay,
        );
        let values = [0, 1, 2, n, n + 1];
        for (kind, ps) in paths {
            for path in ps {
                for start in values {
                    for end in values {
                        let r = Range {
                            path: (*path).to_owned(),
                            start,
                            end,
                        };
                        let (got, fault, lines) = o.check(&r);
                        let want = want_fault(kind, start, end, n);
                        if fault != want {
                            panic!("{n} lines: {r:?} ({kind}): fault {fault:?}, want {want:?}");
                        }
                        let mut want_range = revmap::Range::default();
                        if want == RangeFault::Held {
                            want_range = revmap::Range {
                                section: b"in/sheet/x".to_vec(),
                                start,
                                end,
                            };
                        }
                        assert_eq!(got, want_range, "{n} lines: {r:?}: the range");
                        if kind == "file" {
                            assert_eq!(lines, n, "{n} lines: {r:?}: the file's lines, by check");
                        }
                    }
                }
            }
        }
    }
}

/// TestRangeGrid's oracle: the lines of a file of n lines it holds, and the
/// fault of any other range, in check's order.
fn want_fault(kind: &str, start: usize, end: usize, n: usize) -> RangeFault {
    match kind {
        "empty" => return RangeFault::NoPath,
        "invalid" => return RangeFault::Invalid,
        "directory" => return RangeFault::Dir,
        "deleted" => return RangeFault::Absent,
        _ => {}
    }
    let mut holds = vec![(0, 0)];
    for s in 1..=n {
        for e in s..=n {
            holds.push((s, e));
        }
    }
    if holds.contains(&(start, end)) {
        RangeFault::Held
    } else if start == 0 || end == 0 {
        RangeFault::Half
    } else if end < start {
        RangeFault::Backward
    } else {
        RangeFault::Past
    }
}

/// TestRangeFaultWords: every fault has its own words, and none names a
/// range the view holds.
#[test]
fn test_range_fault_words() {
    let r = Range {
        path: "sheet/x".to_owned(),
        start: 3,
        end: 2,
    };
    // Go's rangeNoPath through rangePast, less rangeNegative.
    let faults = [
        RangeFault::NoPath,
        RangeFault::Invalid,
        RangeFault::Dir,
        RangeFault::Absent,
        RangeFault::Half,
        RangeFault::Backward,
        RangeFault::Past,
    ];
    let mut seen: HashMap<String, RangeFault> = HashMap::new();
    for f in faults {
        let w = f.says(&r, 1);
        assert!(!w.is_empty(), "fault {f:?} has no words");
        if let Some(g) = seen.get(&w) {
            panic!("faults {g:?} and {f:?} have the same words: {w}");
        }
        seen.insert(w, f);
    }
    let held = call(|_| {
        RangeFault::Held.says(&r, 1);
    });
    assert!(held.panicked, "a range the view holds has words");
    let past = RangeFault::Past.says(
        &Range {
            path: "sheet/x".to_owned(),
            start: 1,
            end: 4,
        },
        3,
    );
    assert_eq!(
        past, "its End, 4, is past the last line of sheet/x, which has 3 lines",
        "past the end"
    );
}

/// TestLineCount: a file's lines are those that end with a newline, and a
/// last one that doesn't.
#[test]
fn test_line_count() {
    for (data, want) in [
        ("", 0),
        ("\n", 1),
        ("\n\n", 2),
        ("a", 1),
        ("a\n", 1),
        ("a\nb", 2),
        ("a\nb\n", 2),
        ("a\n\nb", 3),
    ] {
        assert_eq!(line_count(data.as_bytes()), want, "{data:?}'s lines");
    }
}
