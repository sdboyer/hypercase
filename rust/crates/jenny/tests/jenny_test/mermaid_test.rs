// Ported from github.com/sdboyer/jenny/mermaid_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// Go's DiagramDocs, which reads the source of Go packages, has no
// counterpart, so neither do the tests of it alone:
//
// - TestMermaidDocsErrors, of the errors DiagramDocs reports;
// - TestMermaidDocsMain, of DiagramDocs in a Go main package.
//
// The cases of TestMermaid and TestMermaidMapLabels that Go draws with
// DiagramDocs are drawn without it, as Go draws them without it: with no
// tooltips, and with each FileMapper that isn't a fn item labeled with the
// position of its Map call. A func that isn't a fn item is labeled with
// the position of the call it's given to, where Go gives the position of
// its declaration.

use jenny::{Error, File, Files, Jenny, bytes_mapper, input_name, new_file, pipeline, prefix};

use crate::common::{Group, Type};
use crate::example_lineage_test::{
    Lineage, PlacedSchema, go_package_from_dir, place_schemas, placed_go_types, schema_go_types,
    schemas_of, version_dir,
};
use crate::readme_test::{Field, Resource, api, go_format, routes};

/// groupTypes adapts a Group to the Types in it.
pub(crate) fn group_types(g: &Group) -> Result<Vec<Type>, Error> {
    Ok(g.types.clone())
}

fn all_types(gs: &[Group]) -> Result<Vec<Type>, Error> {
    Ok(gs.iter().flat_map(|g| g.types.clone()).collect())
}

/// typeIndex lists the names of the types it's given.
fn type_index(ts: &[Type]) -> Result<Option<File>, Error> {
    let names: Vec<&str> = ts.iter().map(|t| t.name.as_str()).collect();
    Ok(Some(new_file("index.txt", names.join(","), &[]).into()))
}

fn type_files(t: &Type) -> Result<Files, Error> {
    Ok(Files(vec![
        new_file(format!("{}.go", t.name), "", &[]).into(),
        new_file(format!("{}_test.go", t.name), "", &[]).into(),
    ]))
}

fn type_bundle(_: &[Type]) -> Result<Files, Error> {
    Ok(Files::default())
}

fn resource_dir(r: &Resource) -> String {
    r.name.clone()
}

/// inTests moves test files into a tests directory.
fn in_tests(j: Jenny<'_, Type>) -> Jenny<'_, Type> {
    j.map(tests_dir)
}

fn tests_dir(f: File) -> Result<File, Error> {
    if f.path().ends_with("_test.go") {
        let p = format!("tests/{}", f.path());
        return Ok(jenny::r#move(f, &p));
    }
    Ok(f)
}

fn stamp(f: File) -> Result<File, Error> {
    Ok(f)
}

/// typeGens holds generator funcs as methods. Go's Docs is a method value
/// of a typeGens; here it's an associated fn, with no receiver to bind.
struct TypeGens;

impl TypeGens {
    /// Docs writes a type's documentation.
    fn docs(t: &Type) -> Result<Option<File>, Error> {
        Ok(Some(new_file(format!("{}.md", t.name), "", &[]).into()))
    }
}

/// typeCopy copies its input, whatever its type.
fn type_copy<T>(_: &T) -> Result<Option<File>, Error> {
    Ok(None)
}

/// box holds a value. Go: box, which is a Rust keyword.
struct Boxed<T>(#[allow(dead_code)] T);

/// boxType puts a Type in a box.
fn box_type(t: &Type) -> Result<Boxed<Type>, Error> {
    Ok(Boxed(t.clone()))
}

/// typeFields adapts a Type to its fields, of which a Type in these tests
/// has none.
fn type_fields(_: &Type) -> Result<Vec<Field>, Error> {
    Ok(Vec::new())
}

fn all_fields(_: &[Type]) -> Result<Vec<Field>, Error> {
    Ok(Vec::new())
}

fn field_files(_: &Field) -> Result<Files, Error> {
    Ok(Files::default())
}

fn field_index(_: &[Field]) -> Result<Option<File>, Error> {
    Ok(None)
}

/// Draws j. Go: mermaid, which returns a func that draws it.
fn mermaid<I>(j: Jenny<'_, I>) -> String {
    j.mermaid()
}

/// The front matter and first line every diagram starts with.
const FRONT: &str = r#"---
config:
  layout: elk
  themeCSS: "span.edgeLabel { display: inline-block; padding: 3px 8px; }"
---
flowchart LR
"#;

/// Go: TestMermaid.
#[test]
fn test_mermaid() {
    let (group, typ, field) = (
        jenny::r#for::<Group>([]),
        jenny::r#for::<Type>([]),
        jenny::r#for::<Field>([]),
    );
    let index = typ.new("Index", type_index);
    let files = typ.new("Files", type_files);

    let lin = jenny::r#for([input_name(|l: &Lineage| l.name.clone())]);
    let sch = jenny::r#for([input_name(version_dir)]);
    let placed = jenny::r#for([input_name(|p: &PlacedSchema| p.dir.clone())]);
    let zero: Jenny<'_, Type> = Jenny::default();

    // A type declared in a fn is named as any other.
    struct Unlisted;
    let lineage_name = |l: &Lineage| l.name.clone();
    let to_unlisted = |_: &Group| -> Result<Unlisted, Error> { Ok(Unlisted) };

    let schemas = lin.adapt(
        schemas_of,
        [sch.prefix_by(version_dir, [sch.new("GoTypes", schema_go_types)])],
    );
    let (by_lineage, by_lineage_line) = (lin.prefix_by(lineage_name, [schemas]), line!());
    let (lineage_prefix_by, map_line) = (by_lineage.map(go_package_from_dir()), line!());

    let (unlisted, unlisted_line) = (group.adapt(to_unlisted, []), line!());

    for (name, got, want) in [
        (
            // A single-input adapter runs the jennies in it once per input,
            // so a many-input jenny in it makes a file per input. Each func
            // that can return many multiplies the count by a factor of its
            // own.
            "counts",
            mermaid(pipeline([
                group.adapt(
                    group_types,
                    [
                        files.clone(),
                        typ.adapt(type_fields, [field.new("FieldFiles", field_files)]),
                        typ.adapt(all_fields, [field.new("FieldIndex", field_index)]),
                    ],
                ),
                group.adapt(all_types, [index.clone()]),
            ])),
            r#"    n0(["`**Group** ×n`"])
    subgraph n1["` `"]
        subgraph n2["` `"]
            n3(["`**Type**
*group\_types* ×k₁`"])
            n4["`**Files** ×k₂`"]
            subgraph n6["` `"]
                n7(["`**Field**
*type\_fields* ×k₃`"])
                n8["`**FieldFiles** ×k₄`"]
            end
            n9(["`**Field**
*all\_fields* ×k₅`"])
            n10["`**FieldIndex**`"]
        end
        n11(["`**Type**
*all\_types* ×k₆`"])
        n12["`**Index**`"]
    end
    n5["`./`"]@{ shape: folder }
    n0 --> n3
    n3 --> n4
    n4 -.-|"n·k₁·k₂"| n5
    n3 --> n7
    n7 --> n8
    n8 -.-|"n·k₁·k₃·k₄"| n5
    n3 ==> n9
    n9 ==> n10
    n10 -.-|"n"| n5
    n0 ==> n11
    n11 ==> n12
    n12 -.-|"1"| n5
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n2,n6 each
"#
            .to_owned(),
        ),
        (
            // A many-input jenny inside a PrefixBy is run once per input.
            "PrefixBy",
            mermaid(
                api()
                    .prefix_by(resource_dir, [api().new("Routes", routes)])
                    .prefix("web"),
            ),
            r#"    n0(["`**Resource** ×n`"])
    subgraph n1["` `"]
        subgraph n2["`**PrefixBy** resource\_dir`"]
            n3["`**Routes**`"]
        end
    end
    n4["`web/{Resource}/`"]@{ shape: folder }
    n0 ==> n3
    n3 -.-|"n"| n4
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n2 each
"#
            .to_owned(),
        ),
        (
            "With",
            mermaid(files.clone().with([in_tests]).prefix("gen").map(stamp)),
            r#"    n0(["`**Type** ×n`"])
    subgraph n1["` `"]
        subgraph n2["`**Map** stamp`"]
            subgraph n3["`**With** in\_tests`"]
                subgraph n4["`**Map** tests\_dir`"]
                    n5["`**Files** ×k`"]
                end
            end
        end
    end
    n6["`gen/`"]@{ shape: folder }
    n0 --> n5
    n5 -.-|"n·k"| n6
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
            .to_owned(),
        ),
        (
            // Pipelines are drawn as the jennies they run, and a Prefix
            // only as the directory files are placed in. A jenny used twice
            // has the same factor each time.
            "pipelines",
            mermaid(pipeline([
                pipeline([index.clone(), files.clone()]),
                prefix("one", [index.clone()]),
                pipeline::<Type>([]),
                zero.clone().prefix("empty"),
                prefix("both", [index.clone(), files.clone()]).prefix("outer"),
            ])),
            r#"    n0(["`**Type** ×n`"])
    subgraph n1["` `"]
        n2["`**Index**`"]
        n4["`**Files** ×k`"]
        n5["`**Index**`"]
        n7["`(empty)`"]
        n8["`**Index**`"]
        n10["`**Files** ×k`"]
    end
    n3["`./`"]@{ shape: folder }
    n6["`one/`"]@{ shape: folder }
    n9["`outer/both/`"]@{ shape: folder }
    n0 ==> n2
    n2 -.-|"1"| n3
    n0 --> n4
    n4 -.-|"n·k"| n3
    n0 ==> n5
    n5 -.-|"1"| n6
    n0 --> n7
    n0 ==> n8
    n8 -.-|"1"| n9
    n0 --> n10
    n10 -.-|"n·k"| n9
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
            .to_owned(),
        ),
        (
            "zero Jenny",
            mermaid(zero.clone()),
            r#"    n0(["`**Type** ×n`"])
    subgraph n1["` `"]
        n2["`(empty)`"]
    end
    n0 --> n2
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
            .to_owned(),
        ),
        (
            // A many-input jenny that returns Files makes some number of
            // files in all.
            "many outputs",
            mermaid(pipeline([files.clone(), typ.new("Bundle", type_bundle)])),
            r#"    n0(["`**Type** ×n`"])
    subgraph n1["` `"]
        n2["`**Files** ×k₁`"]
        n4["`**Bundle** ×k₂`"]
    end
    n3["`./`"]@{ shape: folder }
    n0 --> n2
    n2 -.-|"n·k₁"| n3
    n0 ==> n4
    n4 -.-|"k₂"| n3
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
            .to_owned(),
        ),
        (
            // Characters Mermaid or markdown would read as markup are
            // escaped, and types are written without their module paths.
            "escaping",
            mermaid(
                jenny::r#for::<Boxed<Field>>([])
                    .new("a_b*c\"d<e>#f&g`h~i\\j", type_copy::<Boxed<Field>>)
                    .prefix("_x_"),
            ),
            r#"    n0(["`**Boxed#lt;Field#gt;** ×n`"])
    subgraph n1["` `"]
        n2["`**a\_b\*c#quot;d#lt;e#gt;#35;f#amp;g'h\~i\\j**`"]
    end
    n3["`\_x\_/`"]@{ shape: folder }
    n0 --> n2
    n2 -.-|"n"| n3
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
            .to_owned(),
        ),
        (
            "lineage, PrefixBy",
            mermaid(lineage_prefix_by),
            [
                r#"    n0(["`**Lineage** ×n`"])
    subgraph n1["` `"]
        subgraph n2["`**Map** @mermaid\_test.rs:"#,
                &map_line.to_string(),
                r#"`"]
            subgraph n3["`**PrefixBy** func@mermaid\_test.rs:"#,
                &by_lineage_line.to_string(),
                r#"`"]
                subgraph n4["` `"]
                    n5(["`**Schema**
*schemas\_of* ×k`"])
                    subgraph n6["`**PrefixBy** version\_dir`"]
                        n7["`**GoTypes**`"]
                    end
                end
            end
        end
    end
    n8["`{Lineage}/{Schema}/`"]@{ shape: folder }
    n0 --> n5
    n5 --> n7
    n7 -.-|"n·k"| n8
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n3,n4,n6 each
"#,
            ]
            .concat(),
        ),
        (
            "lineage, Adapt",
            mermaid(lin.adapt(place_schemas, [placed.new("GoTypes", placed_go_types)])),
            r#"    n0(["`**Lineage** ×n`"])
    subgraph n1["` `"]
        subgraph n2["` `"]
            n3(["`**PlacedSchema**
*place\_schemas* ×k`"])
            n4["`**GoTypes**`"]
        end
    end
    n5["`./`"]@{ shape: folder }
    n0 --> n3
    n3 --> n4
    n4 -.-|"n·k"| n5
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n2 each
"#
            .to_owned(),
        ),
        (
            // Go's case "docs", which gives associated fns, generic fns, a
            // type declared in a fn and an Adapt their tooltips: drawn
            // without them.
            "docs",
            mermaid(pipeline([
                group.adapt(
                    group_types,
                    [
                        typ.new("Docs", TypeGens::docs),
                        typ.new("Copy", type_copy::<Type>),
                        index.clone().map(stamp),
                        typ.adapt(
                            box_type,
                            [jenny::r#for::<Boxed<Type>>([])
                                .new("Boxed", type_copy::<Boxed<Type>>)],
                        ),
                    ],
                ),
                prefix("unlisted", [unlisted]),
            ])),
            [
                r#"    n0(["`**Group** ×n`"])
    subgraph n1["` `"]
        subgraph n2["` `"]
            n3(["`**Type**
*group\_types* ×k`"])
            n4["`**Docs**`"]
            n6["`**Copy**`"]
            subgraph n7["`**Map** stamp`"]
                n8["`**Index**`"]
            end
            subgraph n9["` `"]
                n10(["`**Boxed#lt;Type#gt;**
*box\_type*`"])
                n11["`**Boxed**`"]
            end
        end
        subgraph n12["` `"]
            n13(["`**Unlisted**
*func@mermaid\_test.rs:"#,
                &unlisted_line.to_string(),
                r#"*`"])
            n14["`(empty)`"]
        end
    end
    n5["`./`"]@{ shape: folder }
    n0 --> n3
    n3 --> n4
    n4 -.-|"n·k"| n5
    n3 --> n6
    n6 -.-|"n·k"| n5
    n3 ==> n8
    n8 -.-|"n"| n5
    n3 --> n10
    n10 --> n11
    n11 -.-|"n·k"| n5
    n0 --> n13
    n13 --> n14
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n2,n9,n12 each
"#,
            ]
            .concat(),
        ),
    ] {
        assert_eq!(got, FRONT.to_owned() + &want, "{name}: diagram mismatch");
    }
}

/// Go: TestMermaidMapLabels, less its cases with DiagramDocs. A FileMapper
/// that isn't a fn item is labeled with where Map was called. Go's case
/// "literal with docs" is the case "literal", without.
#[test]
fn test_mermaid_map_labels() {
    let index = jenny::r#for::<Type>([]).new("Index", type_index);
    let bytes = bytes_mapper(|_: &File, b: Vec<u8>| Ok(b));
    let (method, method_line) = (index.clone().map(bytes), line!());
    let (function, function_line) = (jenny::map(go_format(), [index.clone()]), line!());
    let (literal, literal_line) = (index.clone().map(|f: File| Ok(f)), line!());

    for (name, j, label) in [
        (
            "method",
            method,
            format!("@mermaid\\_test.rs:{method_line}"),
        ),
        (
            "func",
            function,
            format!("@mermaid\\_test.rs:{function_line}"),
        ),
        (
            "literal",
            literal,
            format!("@mermaid\\_test.rs:{literal_line}"),
        ),
    ] {
        let got = j.mermaid();
        let want = format!("**Map** {label}`");
        assert!(got.contains(&want), "{name}: no {want:?} in\n{got}");
    }
}
