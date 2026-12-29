// Ported from github.com/sdboyer/jenny/observe_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// A Call's in and out borrow what they hold for the observer's call alone,
// so the recorder keeps what callLine writes of them, with the rest of the
// Call. Go's keeps the Call.
//
// Rust's types rule out a generator func or FileMapper that returns a File
// along with an error, a nil File, a pointer to a File, and a nil A from an
// adapter, which jenny would drop. The cases and parts of Go's tests that
// rely on them are listed in each test's documentation.
//
// Files::validate reports the paths several Files share in a fixed order,
// so the results of GenerateWith and Generate are compared as they are. Go
// sorts the errors that a joined error joins first, with sortedErr, since
// its Validate reports them in map order.

use std::any::Any;
use std::panic::{self, AssertUnwindSafe};
use std::slice;
use std::sync::Mutex;

use jenny::{
    Call, Error, File, Files, Jenny, Kind, bytes_mapper, r#move, new_file, pipeline, tree_mapper,
};

use crate::adapt_test::{gr, groups};
use crate::common::{Group, Type, ab, contents, is, m2m, m2o, o2o, ty, typ};
use crate::example_lineage_test::{
    Lineage, PlacedSchema, go_package_from_dir, lineages, place_schemas, placed_go_types,
    schema_go_types, schemas_of, version_dir,
};
use crate::example_test::{
    self, SchemaForGen, base_registry, go_types, latest_majors_or_x, slash_header, ts_types,
    ts_veneer_index,
};
use crate::example_tree_test::{ast_header, go_header, go_type_tree, ts_header, ts_paths_tree};
use crate::mermaid_test::group_types;
use crate::prefixby_test::dir_of;
use crate::readme_test::{
    Resource, api, field, go_format, go_type, header, resources, routes, ts_index, ts_index_file,
    ts_paths, ts_version_file, ver, versions,
};

/// Go: errBoom. Each is a new error, which `is` finds where the
/// error a Call holds went, since a Call holds the error itself.
fn boom() -> Error {
    Error::new("boom")
}

/// What the recorder keeps of a Call: what callLine writes of its in and
/// out, which borrow for the observer's call alone, and the rest of it.
struct Recorded {
    kind: Kind,
    name: String,
    r#in: Vec<String>,
    out: Vec<String>,
    files: Files,
    err: Option<Error>,
}

/// recorder is an observer that keeps every Call it's told of.
#[derive(Default)]
struct Recorder {
    calls: Vec<Recorded>,
}

impl Recorder {
    fn observe(&mut self, c: Call<'_>) {
        self.calls.push(Recorded {
            kind: c.kind,
            name: c.name,
            r#in: c.r#in.iter().map(|v| value(*v)).collect(),
            out: c.out.iter().map(|v| value(*v)).collect(),
            files: c.files,
            err: c.err,
        });
    }

    /// lines returns each Call recorded, as callLine writes it.
    fn lines(&self) -> Vec<String> {
        self.calls.iter().map(call_line).collect()
    }
}

/// callLine writes a Call as its kind and name, then what it holds, leaving
/// out what's empty.
fn call_line(c: &Recorded) -> String {
    let mut s = format!("{} {}", c.kind, c.name);
    if !c.r#in.is_empty() {
        s += &format!(" in=[{}]", c.r#in.join(", "));
    }
    if !c.out.is_empty() {
        s += &format!(" out=[{}]", c.out.join(", "));
    }
    if !c.files.is_empty() {
        let fl: Vec<String> = c.files.iter().map(file_value).collect();
        s += &format!(" files=[{}]", fl.join(", "));
    }
    if let Some(err) = &c.err {
        s += &format!(" err={err}");
    }
    s
}

/// value writes a value a Call holds. Go: values, which writes any other
/// value with fmt.Sprint; the tests that are given other values only count
/// the Calls.
fn value(v: &dyn Any) -> String {
    if let Some(t) = v.downcast_ref::<Type>() {
        return t.name.clone();
    }
    if let Some(g) = v.downcast_ref::<Group>() {
        return g.name.clone();
    }
    if let Some(f) = v.downcast_ref::<File>() {
        return file_value(f);
    }
    if let Some(s) = v.downcast_ref::<String>() {
        return s.clone();
    }
    "?".to_owned()
}

fn file_value(f: &File) -> String {
    format!("{} ({})", f.path(), f.from_string())
}

/// observed runs j with a recorder, and checks that it returns what
/// Generate does.
fn observed<I>(j: &Jenny<'_, I>, r#in: &[I]) -> (Recorder, Result<Files, Error>) {
    let mut rec = Recorder::default();
    let r = j.generate_with(|c| rec.observe(c), r#in);
    same_result(j, r#in, &r);
    (rec, r)
}

/// sameResult checks that r is what j.generate(in) returns.
fn same_result<I>(j: &Jenny<'_, I>, r#in: &[I], r: &Result<Files, Error>) {
    assert_eq!(
        outcome(r),
        outcome(&j.generate(r#in)),
        "generate_with's result differs from generate's"
    );
}

/// The Files in r, as result writes them, or its error's message.
fn outcome(r: &Result<Files, Error>) -> Result<Vec<String>, String> {
    r.as_ref().map(result).map_err(Error::to_string)
}

/// result returns, in order, each File's path, From and kind, and its
/// rendered content or the error rendering it.
fn result(fl: &Files) -> Vec<String> {
    fl.iter()
        .map(|f| {
            let data = f
                .render()
                .map(|d| String::from_utf8_lossy(&d).into_owned())
                .map_err(|err| err.to_string());
            format!("{f:?} {data:?}")
        })
        .collect()
}

/// failing returns errBoom if any of ts is named "fail".
fn failing(ts: &[Type]) -> Result<(), Error> {
    match ts.iter().any(|t| t.name == "fail") {
        true => Err(boom()),
        false => Ok(()),
    }
}

/// groupsFailing returns errBoom if any of gs is named "fail".
fn groups_failing(gs: &[Group]) -> Result<(), Error> {
    match gs.iter().any(|g| g.name == "fail") {
        true => Err(boom()),
        false => Ok(()),
    }
}

/// The calls a jenny is to make, as callLine writes them.
type Want = Vec<&'static str>;

/// intoGen moves a File under gen/.
fn into_gen(f: File) -> Result<File, Error> {
    let p = format!("gen/{}", f.path());
    Ok(r#move(f, &p))
}

/// Go: TestKindString. Go's case of Kind(9), a Kind outside the four, has
/// no counterpart.
#[test]
fn test_kind_string() {
    for (k, want) in [
        (Kind::Generator, "generator"),
        (Kind::Adapter, "adapter"),
        (Kind::Mapper, "mapper"),
        (Kind::Check, "check"),
    ] {
        assert_eq!(k.to_string(), want, "{k:?}");
    }
}

/// Each generator func call is reported with the inputs it was given, the
/// Files jenny stamped, and the error as the func returned it. A path that
/// isn't relative fails New's check. Go: TestGenerateWithGenerator, whose
/// funcs return a File for "fail" along with the error; a Rust func returns
/// one or the other.
#[test]
fn test_generate_with_generator() {
    let file =
        |t: &Type, ext: &str| -> File { new_file(format!("{}.{ext}", t.name), "", &[]).into() };
    let names = |ts: &[Type]| -> String {
        let ss: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
        ss.join("+")
    };
    let arities: Vec<(&str, Jenny<'_, Type>, Want, Want, Want)> = vec![
        (
            "o2o",
            ty().new("O2O", move |t: &Type| -> Result<Option<File>, Error> {
                failing(slice::from_ref(t))?;
                Ok(Some(file(t, "o2o")))
            }),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]",
                "generator O2O in=[b] files=[b.o2o (O2O)]",
                "mapper into_gen in=[a.o2o (O2O)] files=[gen/a.o2o (O2O)]",
                "mapper into_gen in=[b.o2o (O2O)] files=[gen/b.o2o (O2O)]",
            ],
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]",
                "generator O2O in=[fail] err=boom",
            ],
            vec![
                "generator O2O in=[/abs] files=[/abs.o2o (O2O)]",
                "check O2O err=/abs.o2o: File paths must be relative",
            ],
        ),
        (
            "o2m",
            ty().new("O2M", move |t: &Type| -> Result<Files, Error> {
                failing(slice::from_ref(t))?;
                Ok(Files(vec![file(t, "o2m.1"), file(t, "o2m.2")]))
            }),
            vec![
                "generator O2M in=[a] files=[a.o2m.1 (O2M), a.o2m.2 (O2M)]",
                "generator O2M in=[b] files=[b.o2m.1 (O2M), b.o2m.2 (O2M)]",
                "mapper into_gen in=[a.o2m.1 (O2M)] files=[gen/a.o2m.1 (O2M)]",
                "mapper into_gen in=[a.o2m.2 (O2M)] files=[gen/a.o2m.2 (O2M)]",
                "mapper into_gen in=[b.o2m.1 (O2M)] files=[gen/b.o2m.1 (O2M)]",
                "mapper into_gen in=[b.o2m.2 (O2M)] files=[gen/b.o2m.2 (O2M)]",
            ],
            vec![
                "generator O2M in=[a] files=[a.o2m.1 (O2M), a.o2m.2 (O2M)]",
                "generator O2M in=[fail] err=boom",
            ],
            vec![
                "generator O2M in=[/abs] files=[/abs.o2m.1 (O2M), /abs.o2m.2 (O2M)]",
                "check O2M err=/abs.o2m.1: File paths must be relative\n/abs.o2m.2: File paths must be relative",
            ],
        ),
        (
            "m2o",
            ty().new("M2O", move |ts: &[Type]| -> Result<Option<File>, Error> {
                failing(ts)?;
                Ok(Some(new_file(format!("{}.m2o", names(ts)), "", &[]).into()))
            }),
            vec![
                "generator M2O in=[a, b] files=[a+b.m2o (M2O)]",
                "mapper into_gen in=[a+b.m2o (M2O)] files=[gen/a+b.m2o (M2O)]",
            ],
            vec!["generator M2O in=[a, fail] err=boom"],
            vec![
                "generator M2O in=[/abs] files=[/abs.m2o (M2O)]",
                "check M2O err=/abs.m2o: File paths must be relative",
            ],
        ),
        (
            "m2m",
            ty().new("M2M", move |ts: &[Type]| -> Result<Files, Error> {
                failing(ts)?;
                Ok(ts.iter().map(|t| file(t, "m2m")).collect())
            }),
            vec![
                "generator M2M in=[a, b] files=[a.m2m (M2M), b.m2m (M2M)]",
                "mapper into_gen in=[a.m2m (M2M)] files=[gen/a.m2m (M2M)]",
                "mapper into_gen in=[b.m2m (M2M)] files=[gen/b.m2m (M2M)]",
            ],
            vec!["generator M2M in=[a, fail] err=boom"],
            vec![
                "generator M2M in=[/abs] files=[/abs.m2m (M2M)]",
                "check M2M err=/abs.m2m: File paths must be relative",
            ],
        ),
    ];
    for (name, j, ok, fails, invalid) in arities {
        for (j, r#in, want) in [
            (j.clone().map(into_gen), ab(), ok),
            (j.clone(), vec![typ("a"), typ("fail")], fails),
            (j, vec![typ("/abs")], invalid),
        ] {
            let (rec, r) = observed(&j, &r#in);
            assert_eq!(rec.lines(), want, "{name}: calls on {in:?}", r#in = r#in);
            errs_labeled(&rec, &r);
        }
    }
}

/// errsIn checks that each error reported is in GenerateWith's error.
fn errs_in(rec: &Recorder, r: &Result<Files, Error>) {
    for c in &rec.calls {
        if let Some(cerr) = &c.err {
            assert!(
                matches!(r, Err(err) if is(err, cerr)),
                "{}: {} is not in generate_with's error {:?}",
                call_line(c),
                cerr,
                r.as_ref().err().map(Error::to_string)
            );
        }
    }
}

/// errsLabeled checks that each error reported is in GenerateWith's error,
/// and that that error isn't the error as reported, which jenny labels.
fn errs_labeled(rec: &Recorder, r: &Result<Files, Error>) {
    errs_in(rec, r);
    for c in &rec.calls {
        if let (Some(cerr), Err(err)) = (&c.err, r) {
            assert_ne!(
                err.to_string(),
                cerr.to_string(),
                "{}: generate_with's error is the error as reported, unlabeled",
                call_line(c)
            );
        }
    }
}

/// The Files a Generator Call holds are its own: changing the Files
/// GenerateWith returns doesn't change them. Go:
/// TestGenerateWithGeneratorFilesAreFresh.
#[test]
fn test_generate_with_generator_files_are_fresh() {
    let mut rec = Recorder::default();
    let mut fl = ty()
        .new("M2M", m2m)
        .generate_with(|c| rec.observe(c), &ab())
        .unwrap();
    fl[0] = new_file("changed", "", &[]).into();
    assert_eq!(
        rec.lines(),
        ["generator M2M in=[a, b] files=[a.m2m (M2M), b.m2m (M2M)]"]
    );
}

/// firstType adapts a Group to its first Type.
fn first_type(g: &Group) -> Result<Type, Error> {
    groups_failing(slice::from_ref(g))?;
    Ok(g.types[0].clone())
}

/// eachType adapts a Group to its Types.
fn each_type(g: &Group) -> Result<Vec<Type>, Error> {
    groups_failing(slice::from_ref(g))?;
    Ok(g.types.clone())
}

/// joinGroups adapts Groups to one Type named for all of them.
fn join_groups(gs: &[Group]) -> Result<Type, Error> {
    groups_failing(gs)?;
    let names: Vec<&str> = gs.iter().map(|g| g.name.as_str()).collect();
    Ok(typ(&names.join("+")))
}

/// everyType adapts Groups to all their Types.
fn every_type(gs: &[Group]) -> Result<Vec<Type>, Error> {
    groups_failing(gs)?;
    Ok(gs.iter().flat_map(|g| g.types.clone()).collect())
}

/// A case of test_generate_with_adapter: a jenny, the inputs it succeeds
/// on, and the calls it makes on them and on inputs that fail.
struct AdaptCase<'a> {
    name: &'static str,
    j: Jenny<'a, Group>,
    ok_in: Vec<Group>,
    ok: Want,
    fails: Want,
}

/// Each adapter func call is reported with the inputs it was given and the
/// As it returned, or the error as it returned it, before the pipeline it
/// feeds runs. Go: TestGenerateWithAdapter, whose adapters return pointers
/// to Types, with nil among them, which the report includes and jenny
/// drops. A Rust adapter's As are never nil, so here the adapters return
/// Types, and no nil after them; a one-to-one adapter can't return no
/// Type, so it isn't given the Group that has none.
#[test]
fn test_generate_with_adapter() {
    let pt = jenny::r#for::<Type>([]);
    let sub = pt.new("Names", |ts: &[Type]| -> Result<Option<File>, Error> {
        let names: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
        Ok(Some(
            new_file(format!("{}.txt", names.join(",")), "", &[]).into(),
        ))
    });
    let none = Group {
        name: "none".to_owned(),
        types: Vec::new(),
    };
    let fail = Group {
        name: "fail".to_owned(),
        types: vec![typ("x")],
    };
    let mut with_none = groups();
    with_none.push(none);

    let tests = vec![
        AdaptCase {
            name: "one to one",
            j: gr().adapt(first_type, [sub.clone()]),
            ok_in: groups(),
            ok: vec![
                "adapter first_type in=[g1] out=[a]",
                "generator Names in=[a] files=[a.txt (Names)]",
                "adapter first_type in=[g2] out=[c]",
                "generator Names in=[c] files=[c.txt (Names)]",
            ],
            fails: vec![
                "adapter first_type in=[g1] out=[a]",
                "generator Names in=[a] files=[a.txt (Names)]",
                "adapter first_type in=[fail] err=boom",
            ],
        },
        AdaptCase {
            name: "one to many",
            j: gr().adapt(each_type, [sub.clone()]),
            ok_in: with_none.clone(),
            ok: vec![
                "adapter each_type in=[g1] out=[a, b]",
                "generator Names in=[a, b] files=[a,b.txt (Names)]",
                "adapter each_type in=[g2] out=[c]",
                "generator Names in=[c] files=[c.txt (Names)]",
                "adapter each_type in=[none]",
            ],
            fails: vec![
                "adapter each_type in=[g1] out=[a, b]",
                "generator Names in=[a, b] files=[a,b.txt (Names)]",
                "adapter each_type in=[fail] err=boom",
            ],
        },
        AdaptCase {
            name: "many to one",
            j: gr().adapt(join_groups, [sub.clone()]),
            ok_in: with_none.clone(),
            ok: vec![
                "adapter join_groups in=[g1, g2, none] out=[g1+g2+none]",
                "generator Names in=[g1+g2+none] files=[g1+g2+none.txt (Names)]",
            ],
            fails: vec!["adapter join_groups in=[g1, fail] err=boom"],
        },
        AdaptCase {
            name: "many to many",
            j: gr().adapt(every_type, [sub]),
            ok_in: with_none,
            ok: vec![
                "adapter every_type in=[g1, g2, none] out=[a, b, c]",
                "generator Names in=[a, b, c] files=[a,b,c.txt (Names)]",
            ],
            fails: vec!["adapter every_type in=[g1, fail] err=boom"],
        },
    ];
    for AdaptCase {
        name,
        j,
        ok_in,
        ok,
        fails,
    } in tests
    {
        for (r#in, want) in [
            (ok_in, ok),
            (vec![groups()[0].clone(), fail.clone()], fails),
        ] {
            let (rec, r) = observed(&j, &r#in);
            assert_eq!(rec.lines(), want, "{name}: calls");
            errs_labeled(&rec, &r);
        }
    }

    // An adapter that isn't a fn item is named for the call it's given to.
    let types = |g: &Group| -> Result<Vec<Type>, Error> { Ok(g.types.clone()) };
    let (literal, line) = (gr().adapt(types, [ty().new("M2O", m2o)]), line!());
    let (rec, _) = observed(&literal, &groups()[..1]);
    assert_eq!(
        rec.lines(),
        [
            format!("adapter func@observe_test.rs:{line} in=[g1] out=[a, b]"),
            "generator M2O in=[a, b] files=[index.m2o (M2O)]".to_owned(),
        ],
        "func literal"
    );
}

/// Each FileMapper call is reported with the File it was given and the File
/// it returned, or the error as it returned it. Go:
/// TestGenerateWithMapper. Its case "pointer", of a mapper that returns a
/// pointer to a File, which is reported as the File it points to, and its
/// subtests "returns nil" and "returns *Bytes", of a mapper that returns a
/// nil File, which fails Map's check, have no counterpart. Its failsOnB
/// returns the File along with the error.
#[test]
fn test_generate_with_mapper() {
    let o = ty().new("O2O", o2o);
    let upper = bytes_mapper(|_: &File, b: Vec<u8>| {
        Ok(String::from_utf8_lossy(&b).to_uppercase().into_bytes())
    });
    let (method, method_line) = (o.clone().map(upper.clone()), line!());
    let (function, function_line) = (jenny::map(upper, [o.clone()]), line!());
    let fails_on_b = |f: File| -> Result<File, Error> {
        if f.path() == "b.o2o" {
            return Err(boom());
        }
        Ok(f)
    };

    let tests: Vec<(&str, Jenny<'_, Type>, Vec<String>)> = vec![
        (
            "named",
            o.clone().map(into_gen),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "mapper into_gen in=[a.o2o (O2O)] files=[gen/a.o2o (O2O)]".to_owned(),
            ],
        ),
        (
            "BytesMapper, by Jenny.Map",
            method.clone(),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                format!(
                    "mapper @observe_test.rs:{method_line} in=[a.o2o (O2O)] files=[a.o2o (O2O)]"
                ),
            ],
        ),
        (
            "BytesMapper, by Map",
            function,
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                format!(
                    "mapper @observe_test.rs:{function_line} in=[a.o2o (O2O)] files=[a.o2o (O2O)]"
                ),
            ],
        ),
    ];
    for (name, j, want) in tests {
        let (rec, _) = observed(&j, &ab()[..1]);
        assert_eq!(rec.lines(), want, "{name}");
    }

    // The content is the File's after the mapper.
    let (rec, _) = observed(&method, &ab()[..1]);
    assert_eq!(rec.calls.len(), 2, "calls are {:?}", rec.lines());
    assert_eq!(
        contents(&rec.calls[1].files)["a.o2o"],
        "A",
        "the mapper's File"
    );
    // A mapper that returns new content leaves what an earlier Call holds as
    // it was.
    assert_eq!(
        contents(&rec.calls[0].files)["a.o2o"],
        "a",
        "the generator's File, after the mapper"
    );

    // error
    let (j, line) = (o.map(fails_on_b), line!());
    let (rec, r) = observed(&j, &ab());
    assert_eq!(
        rec.lines(),
        [
            "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
            "generator O2O in=[b] files=[b.o2o (O2O)]".to_owned(),
            format!("mapper @observe_test.rs:{line} in=[a.o2o (O2O)] files=[a.o2o (O2O)]"),
            format!("mapper @observe_test.rs:{line} in=[b.o2o (O2O)] err=boom"),
        ],
        "error"
    );
    errs_labeled(&rec, &r);
}

/// A failed check of jenny's own is reported after the calls whose results
/// failed it, named for the operation that checked, with the failure as
/// Err. Go: TestGenerateWithChecks. Its case "New", of a generator func
/// that returns a nil File, has no counterpart; test_generate_with_generator
/// fails New's check with a path instead.
#[test]
fn test_generate_with_checks() {
    let o = ty().new("O2O", o2o);
    let bad_dir = |t: &Type| -> String {
        if t.name == "b" {
            return "/abs".to_owned();
        }
        dir_of(t)
    };
    // Other collides with O2O at one path, as in Go, whose Files.Validate
    // reports collisions at several paths in map order.
    let other = ty().new("Other", |_: &[Type]| -> Result<Option<File>, Error> {
        Ok(Some(new_file("a.o2o", "", &[]).into()))
    });
    let id = |t: &Type| -> Result<Type, Error> { Ok(t.clone()) };
    let (adapted, adapted_line) = (ty().adapt(id, [o.clone(), other.clone()]), line!());
    let to_same = |f: File| -> Result<File, Error> { Ok(r#move(f, "same")) };
    let (same, same_line) = (o.clone().map(to_same), line!());

    let tests: Vec<(&str, Jenny<'_, Type>, Vec<String>)> = vec![
        (
            "Pipeline",
            pipeline([o.clone(), other.clone()]),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "generator O2O in=[b] files=[b.o2o (O2O)]".to_owned(),
                "generator Other in=[a, b] files=[a.o2o (Other)]".to_owned(),
                "check Pipeline err=multiple files at path a.o2o from jennies: 'O2O', 'Other'"
                    .to_owned(),
            ],
        ),
        // Adapt runs its jennies as a Pipeline.
        (
            "Pipeline in Adapt",
            adapted,
            vec![
                format!("adapter func@observe_test.rs:{adapted_line} in=[a] out=[a]"),
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "generator Other in=[a] files=[a.o2o (Other)]".to_owned(),
                "check Pipeline err=multiple files at path a.o2o from jennies: 'O2O', 'Other'"
                    .to_owned(),
                format!("adapter func@observe_test.rs:{adapted_line} in=[b] out=[b]"),
                "generator O2O in=[b] files=[b.o2o (O2O)]".to_owned(),
                "generator Other in=[b] files=[a.o2o (Other)]".to_owned(),
            ],
        ),
        (
            "Prefix",
            o.clone().prefix("/abs"),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "generator O2O in=[b] files=[b.o2o (O2O)]".to_owned(),
                "check Prefix err=/abs/a.o2o: File paths must be relative\n/abs/b.o2o: File paths must be relative".to_owned(),
            ],
        ),
        (
            "Map",
            same,
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "generator O2O in=[b] files=[b.o2o (O2O)]".to_owned(),
                format!("mapper @observe_test.rs:{same_line} in=[a.o2o (O2O)] files=[same (O2O)]"),
                format!("mapper @observe_test.rs:{same_line} in=[b.o2o (O2O)] files=[same (O2O)]"),
                "check Map err=multiple files at path same from jennies: 'O2O', 'O2O'".to_owned(),
            ],
        ),
        (
            "PrefixBy",
            ty().prefix_by(|_: &Type| "same".to_owned(), [ty().new("M2O", m2o)]),
            vec![
                "generator M2O in=[a] files=[index.m2o (M2O)]".to_owned(),
                "generator M2O in=[b] files=[index.m2o (M2O)]".to_owned(),
                "check PrefixBy err=multiple files at path same/index.m2o from jennies: 'M2O', 'M2O'"
                    .to_owned(),
            ],
        ),
        // The input whose directory fails is reported with the failure.
        (
            "PrefixBy directory",
            ty().prefix_by(bad_dir, [o.clone()]),
            vec![
                "generator O2O in=[a] files=[a.o2o (O2O)]".to_owned(),
                "check PrefixBy in=[b] err=/abs: File paths must be relative".to_owned(),
            ],
        ),
    ];
    for (name, j, want) in tests {
        let (rec, r) = observed(&j, &ab());
        assert_eq!(rec.lines(), want, "{name}");
        assert!(r.is_err(), "{name}: generate_with succeeded");
        // Only New's check and PrefixBy's directory check are labeled where
        // they're made. The rest are in GenerateWith's error as they are, or
        // labeled with an input by a single-input Adapt, and `is`
        // finds them either way.
        errs_in(&rec, &r);
    }

    // Checks that pass aren't reported.
    let (rec, _) = observed(
        &jenny::prefix("p", [o.clone(), ty().prefix_by(dir_of, [o]).map(into_gen)]),
        &ab(),
    );
    for c in &rec.calls {
        assert_ne!(
            c.kind,
            Kind::Check,
            "a passing check was reported: {}",
            call_line(c)
        );
    }
}

fn group_doc(g: &Group) -> Result<Option<File>, Error> {
    Ok(Some(new_file(format!("{}.md", g.name), "", &[]).into()))
}

/// Calls are reported in the order they're made, through every operation:
/// each operation passes the observer on to the jennies it runs. Go:
/// TestGenerateWithOrder.
#[test]
fn test_generate_with_order() {
    let j = jenny::map(
        into_gen,
        [
            gr().new("Docs", group_doc),
            gr().prefix_by(
                |g: &Group| g.name.clone(),
                [gr().adapt(
                    group_types,
                    [ty().new("O2O", o2o).prefix("t"), ty().new("M2O", m2o)],
                )],
            ),
        ],
    );
    let (rec, r) = observed(&j, &groups());
    r.unwrap();
    assert_eq!(
        rec.lines(),
        [
            "generator Docs in=[g1] files=[g1.md (Docs)]",
            "generator Docs in=[g2] files=[g2.md (Docs)]",
            "adapter group_types in=[g1] out=[a, b]",
            "generator O2O in=[a] files=[a.o2o (O2O)]",
            "generator O2O in=[b] files=[b.o2o (O2O)]",
            "generator M2O in=[a, b] files=[index.m2o (M2O)]",
            "adapter group_types in=[g2] out=[c]",
            "generator O2O in=[c] files=[c.o2o (O2O)]",
            "generator M2O in=[c] files=[index.m2o (M2O)]",
            "mapper into_gen in=[g1.md (Docs)] files=[gen/g1.md (Docs)]",
            "mapper into_gen in=[g2.md (Docs)] files=[gen/g2.md (Docs)]",
            "mapper into_gen in=[g1/t/a.o2o (O2O)] files=[gen/g1/t/a.o2o (O2O)]",
            "mapper into_gen in=[g1/t/b.o2o (O2O)] files=[gen/g1/t/b.o2o (O2O)]",
            "mapper into_gen in=[g1/index.m2o (M2O)] files=[gen/g1/index.m2o (M2O)]",
            "mapper into_gen in=[g2/t/c.o2o (O2O)] files=[gen/g2/t/c.o2o (O2O)]",
            "mapper into_gen in=[g2/index.m2o (M2O)] files=[gen/g2/index.m2o (M2O)]",
        ]
    );
}

/// Each call is reported as it returns, before the next call is made. Go:
/// TestGenerateWithReportsAsCallsReturn.
#[test]
fn test_generate_with_reports_as_calls_return() {
    let log = Mutex::new(Vec::<String>::new());
    let r#gen = |t: &Type| -> Result<Option<File>, Error> {
        log.lock().unwrap().push(format!("called {}", t.name));
        o2o(t)
    };
    let adapt = |g: &Group| -> Result<Vec<Type>, Error> {
        log.lock().unwrap().push(format!("called {}", g.name));
        Ok(g.types.clone())
    };
    let mapper = |f: File| -> Result<File, Error> {
        log.lock().unwrap().push(format!("called {}", f.path()));
        Ok(f)
    };
    let j = gr().adapt(adapt, [ty().new("O2O", r#gen).map(mapper)]);
    j.generate_with(|c| log.lock().unwrap().push(c.kind.to_string()), &groups())
        .unwrap();
    assert_eq!(
        *log.lock().unwrap(),
        [
            "called g1",
            "adapter",
            "called a",
            "generator",
            "called b",
            "generator",
            "called a.o2o",
            "mapper",
            "called b.o2o",
            "mapper",
            "called g2",
            "adapter",
            "called c",
            "generator",
            "called c.o2o",
            "mapper",
        ]
    );
}

/// An observer that ignores what it's told changes nothing in any
/// operation, every check that fails included. Go:
/// TestGenerateWithNilObserver, of GenerateWith given a nil observer, which
/// is Generate; here generate is the run without an observer, so each case
/// runs with one that does nothing. Its cases "New check" and "Map nil
/// File", of a nil File, have no counterpart.
#[test]
fn test_generate_with_nil_observer() {
    let o = ty().new("O2O", o2o);
    let zero = Jenny::<Type>::default();
    let id = |t: &Type| -> Result<Type, Error> { Ok(t.clone()) };
    let tests: Vec<(&str, Jenny<'_, Type>)> = vec![
        (
            "ok",
            jenny::map(
                into_gen,
                [
                    o.clone().prefix("p"),
                    ty().prefix_by(dir_of, [ty().adapt(id, [ty().new("M2M", m2m)])]),
                ],
            ),
        ),
        (
            "generator error",
            ty().new("Fails", |_: &Type| -> Result<Option<File>, Error> {
                Err(boom())
            }),
        ),
        (
            "adapter error",
            ty().adapt(
                |_: &Type| -> Result<Type, Error> { Err(boom()) },
                [o.clone()],
            ),
        ),
        (
            "mapper error",
            o.clone()
                .map(|_: File| -> Result<File, Error> { Err(boom()) }),
        ),
        ("Pipeline check", pipeline([o.clone(), o.clone()])),
        ("Prefix check", o.clone().prefix("/abs")),
        (
            "Map check",
            o.clone()
                .map(|f: File| -> Result<File, Error> { Ok(r#move(f, "same")) }),
        ),
        (
            "PrefixBy check",
            ty().prefix_by(|_: &Type| String::new(), [ty().new("M2O", m2o)]),
        ),
        (
            "PrefixBy dir",
            ty().prefix_by(|_: &Type| "/abs".to_owned(), [o.clone()]),
        ),
        ("zero Jenny", zero.clone()),
        ("zero in Pipeline", pipeline([zero, o])),
    ];
    for (name, j) in tests {
        assert_eq!(
            outcome(&j.generate_with(|_| {}, &ab())),
            outcome(&j.generate(&ab())),
            "{name}"
        );
    }
}

/// Nothing is reported when nothing is called. Go:
/// TestGenerateWithNothingCalled.
#[test]
fn test_generate_with_nothing_called() {
    let zero = Jenny::<Type>::default();
    let (rec, _) = observed(&zero, &ab());
    assert!(
        rec.calls.is_empty(),
        "a zero Jenny reported {:?}",
        rec.lines()
    );
    let (rec, _) = observed(&pipeline([ty().new("O2O", o2o), ty().new("M2O", m2o)]), &[]);
    assert!(
        rec.calls.is_empty(),
        "a jenny given no inputs reported {:?}",
        rec.lines()
    );
}

/// A panic in the observer propagates out of GenerateWith. Go:
/// TestGenerateWithObserverPanics.
#[test]
fn test_generate_with_observer_panics() {
    struct Sentinel;
    let r = panic::catch_unwind(AssertUnwindSafe(|| {
        let _ = ty()
            .new("O2O", o2o)
            .generate_with(|_| panic::panic_any(Sentinel), &ab());
    }));
    match r {
        Ok(()) => panic!("generate_with returned"),
        Err(p) => assert!(
            p.is::<Sentinel>(),
            "recovered something other than the observer's panic"
        ),
    }
}

/// A wrapper given to With is observed as the jenny it returns: through
/// jenny's operations, as the repo's own wrappers are built, and not inside
/// a generator func that calls Generate. Go: TestGenerateWithWith.
#[test]
fn test_generate_with_with() {
    let o = ty().new("O2O", o2o);
    let composes = |j: Jenny<'static, Type>| ty().prefix_by(dir_of, [j.map(into_gen)]);
    let hides = |j: Jenny<'static, Type>| ty().new("Hides", move |ts: &[Type]| j.generate(ts));

    let (rec, _) = observed(&o.clone().with([composes]), &ab());
    assert_eq!(
        rec.lines(),
        [
            "generator O2O in=[a] files=[a.o2o (O2O)]",
            "mapper into_gen in=[a.o2o (O2O)] files=[gen/a.o2o (O2O)]",
            "generator O2O in=[b] files=[b.o2o (O2O)]",
            "mapper into_gen in=[b.o2o (O2O)] files=[gen/b.o2o (O2O)]",
        ],
        "composing wrapper"
    );

    let (rec, _) = observed(&o.with([hides]), &ab());
    assert_eq!(
        rec.lines(),
        ["generator Hides in=[a, b] files=[a.o2o (Hides:O2O), b.o2o (Hides:O2O)]"],
        "wrapper calling generate"
    );
}

/// A recording observer changes nothing GenerateWith returns, run over the
/// pipelines of the repo's examples, as each example builds them, on their
/// inputs and on inputs that fail. Go: TestGenerateWithChangesNoResult.
#[test]
fn test_generate_with_changes_no_result() {
    let invoice = Resource {
        name: "invoice".to_owned(),
        fields: vec![field("total", "decimal")],
        versions: Vec::new(),
    };
    let clash = vec![
        resources()[0].clone(),
        Resource {
            name: "PLAYLIST".to_owned(),
            fields: Vec::new(),
            versions: vec![1],
        },
    ];
    let mut with_invoice = resources();
    with_invoice.push(invoice);
    let readme = jenny::map(
        header(),
        [
            jenny::prefix(
                "pkg/api",
                [api().new("GoTypes", go_type), api().new("Routes", routes)],
            )
            .map(go_format()),
            api()
                .adapt(
                    versions,
                    [
                        ver().new("TSPaths", ts_paths),
                        ver().new("TSIndex", ts_index),
                    ],
                )
                .prefix("web/src/api"),
        ],
    );
    let readme_prefix_by = api()
        .prefix_by(
            |r: &Resource| r.name.clone(),
            [api().adapt(
                versions,
                [
                    ver().new("TSPaths", ts_version_file),
                    ver().new("TSIndex", ts_index_file),
                ],
            )],
        )
        .prefix("web/src/api");
    let readme_clash = pipeline([
        api().new("GoTypes", go_type),
        api().new("Bundle", |_: &[Resource]| -> Result<Option<File>, Error> {
            Ok(Some(new_file("playlist.go", "", &[]).into()))
        }),
    ]);
    let trees = pipeline([
        api().new("GoTypes", go_type_tree),
        api().adapt(versions, [ver().new("TSPaths", ts_paths_tree)]),
    ])
    .map(tree_mapper(ast_header))
    .map(tree_mapper(ts_header));
    let mixed = jenny::map(
        go_header,
        [
            api().new("GoTypes", go_type_tree),
            api().new("Routes", routes),
        ],
    );
    for (name, j, r#in) in [
        ("Example_readme", &readme, resources()),
        ("Example_readme, failing", &readme, with_invoice.clone()),
        ("Example_readme, clashing", &readme, clash.clone()),
        ("Example_readmePrefixBy", &readme_prefix_by, resources()),
        ("Example_readmePrefixBy, clashing", &readme_prefix_by, clash),
        ("Example_readmePipeline", &readme_clash, resources()),
        ("ExampleTreeMapper_typeScript", &trees, resources()),
        ("ExampleFileMapper", &mixed, with_invoice),
    ] {
        let (rec, _) = observed(j, &r#in);
        assert!(!rec.calls.is_empty(), "{name}: nothing was reported");
    }

    let lin = jenny::r#for([jenny::input_name(|l: &Lineage| l.name.clone())]);
    let sch = jenny::r#for([jenny::input_name(version_dir)]);
    let placed = jenny::r#for([jenny::input_name(|p: &PlacedSchema| p.dir.clone())]);
    let lineage_prefix_by = lin
        .prefix_by(
            |l: &Lineage| l.name.clone(),
            [lin.adapt(
                schemas_of,
                [sch.prefix_by(version_dir, [sch.new("GoTypes", schema_go_types)])],
            )],
        )
        .map(go_package_from_dir());
    let mut twice = lineages();
    twice.extend(lineages());
    for (name, j) in [
        ("Example_lineagePrefixBy", lineage_prefix_by),
        (
            "Example_lineageAdapt",
            lin.adapt(place_schemas, [placed.new("GoTypes", placed_go_types)]),
        ),
    ] {
        let (rec, _) = observed(&j, &twice);
        assert!(!rec.calls.is_empty(), "{name}: nothing was reported");
    }

    // Example
    let kind = jenny::r#for([jenny::input_name(|k: &example_test::Kind| {
        k.machine_name.clone()
    })]);
    let sfg = jenny::r#for::<SchemaForGen>([]);
    let core_kinds_gen = jenny::map(
        slash_header("kinds/gen.go"),
        [
            kind.new("GoTypes", go_types).prefix("pkg/kinds"),
            kind.new("BaseCoreRegistry", base_registry)
                .prefix("pkg/registry/corekind"),
            kind.adapt(latest_majors_or_x, [sfg.new("TSTypes", ts_types)])
                .prefix("packages/grafana-schema/src/raw"),
            kind.new("TSVeneerIndex", ts_veneer_index)
                .prefix("packages/grafana-schema/src"),
        ],
    );
    let kinds = vec![
        example_test::Kind {
            machine_name: "dashboard".to_owned(),
            stable: true,
            majors: vec![0, 1],
        },
        example_test::Kind {
            machine_name: "playlist".to_owned(),
            stable: false,
            majors: Vec::new(),
        },
    ];
    let mut repeated = kinds.clone();
    repeated.push(kinds[1].clone());
    for r#in in [kinds, repeated] {
        let (rec, _) = observed(&core_kinds_gen, &r#in);
        assert!(!rec.calls.is_empty(), "Example: nothing was reported");
    }

    // ExampleJenny_With
    let tests_apart = |j: Jenny<'static, String>| {
        j.map(|f: File| -> Result<File, Error> {
            if f.path().ends_with("_test.go") {
                let p = format!("tests/{}", f.path());
                return Ok(r#move(f, &p));
            }
            Ok(f)
        })
    };
    let j = jenny::r#for::<String>([]).new("Go", |s: &String| -> Result<Files, Error> {
        Ok(Files(vec![
            new_file(format!("{s}.go"), "", &[]).into(),
            new_file(format!("{s}_test.go"), "", &[]).into(),
        ]))
    });
    let (rec, _) = observed(
        &j.with([tests_apart]).prefix("gen"),
        &["user".to_owned(), "User".to_owned()],
    );
    assert!(
        !rec.calls.is_empty(),
        "ExampleJenny_With: nothing was reported"
    );
}
