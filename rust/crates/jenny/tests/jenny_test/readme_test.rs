// Ported from github.com/sdboyer/jenny/readme_test.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// The examples in this file are the README walkthrough of Go's jenny.
//
// Go's mapper that formats Go source does so with go/format, which has no
// Rust counterpart; format_source stands in for it, as a byte renderer that
// aligns what go/format aligns in the source these generators write. The
// outputs are Go's.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use jenny::{Builder, Error, File, FileMapper, Files, bytes_mapper, bytes_of, new_file, pipeline};

use crate::common::{contents, quote};

#[derive(Clone)]
pub struct Field {
    pub name: String,
    pub r#type: String,
}

/// Resource is one resource in an API definition.
#[derive(Clone)]
pub struct Resource {
    pub name: String,
    pub fields: Vec<Field>,
    /// API versions that serve this resource
    pub versions: Vec<i64>,
}

/// Version is one API version of a Resource.
#[derive(Clone)]
pub struct Version {
    pub resource: Resource,
    pub n: i64,
}

pub fn field(name: &str, r#type: &str) -> Field {
    Field {
        name: name.to_owned(),
        r#type: r#type.to_owned(),
    }
}

pub fn resources() -> Vec<Resource> {
    vec![
        Resource {
            name: "playlist".to_owned(),
            fields: vec![field("name", "string"), field("interval", "int")],
            versions: vec![1, 2],
        },
        Resource {
            name: "team".to_owned(),
            fields: vec![field("name", "string"), field("email", "string")],
            versions: vec![1],
        },
    ]
}

pub fn api() -> Builder<'static, Resource> {
    jenny::r#for([jenny::input_name(|r: &Resource| r.name.clone())])
}

pub fn ver() -> Builder<'static, Version> {
    jenny::r#for([jenny::input_name(|v: &Version| {
        format!("{}/v{}", v.resource.name, v.n)
    })])
}

pub fn title(s: &str) -> String {
    s[..1].to_uppercase() + &s[1..]
}

pub static GO_FIELD_TYPES: LazyLock<BTreeMap<&str, &str>> =
    LazyLock::new(|| [("string", "string"), ("int", "int64")].into());

pub fn go_type(r: &Resource) -> Result<Option<File>, Error> {
    let mut b = format!("package api\n\ntype {} struct {{\n", title(&r.name));
    for f in &r.fields {
        let Some(t) = GO_FIELD_TYPES.get(f.r#type.as_str()) else {
            return Err(Error::new(format!(
                "unsupported field type {}",
                quote(&f.r#type)
            )));
        };
        b += &format!("\t{} {t}\n", title(&f.name));
    }
    b += "}\n";
    Ok(Some(new_file(format!("{}.go", r.name), b, &[]).into()))
}

pub fn routes(rs: &[Resource]) -> Result<Option<File>, Error> {
    let mut b = "package api\n\nvar Routes = map[string]any{\n".to_owned();
    for r in rs {
        b += &format!(
            "\t{}: {}{{}},\n",
            quote(&format!("/{}", r.name)),
            title(&r.name)
        );
    }
    b += "}\n";
    Ok(Some(new_file("routes.go", b, &[]).into()))
}

pub fn versions(r: &Resource) -> Result<Vec<Version>, Error> {
    Ok(r.versions
        .iter()
        .map(|&n| Version {
            resource: r.clone(),
            n,
        })
        .collect())
}

pub fn ts_paths(v: &Version) -> Result<Option<File>, Error> {
    let data = format!(
        "export const path = {};\n",
        quote(&format!("/api/v{}/{}", v.n, v.resource.name))
    );
    Ok(Some(
        new_file(format!("{}/v{}.ts", v.resource.name, v.n), data, &[]).into(),
    ))
}

pub fn ts_index(vs: &[Version]) -> Result<Option<File>, Error> {
    let mut b = String::new();
    for v in vs {
        b += &format!("export * as v{} from \"./v{}\";\n", v.n, v.n);
    }
    Ok(Some(
        new_file(format!("{}/index.ts", vs[0].resource.name), b, &[]).into(),
    ))
}

/// A stand-in for Go's go/format.Source: it aligns the second column of
/// each run of consecutive lines indented by one tab that have one, as
/// go/format aligns the types of a struct's fields and the values of a
/// composite literal's keys. The generators of these tests write Go source
/// that is otherwise formatted.
pub fn format_source(src: &[u8]) -> Result<Vec<u8>, Error> {
    let text = std::str::from_utf8(src).map_err(|_| Error::new("source is not UTF-8"))?;
    let cols = |l: &str| -> Option<(String, String)> {
        let rest = l.strip_prefix('\t')?;
        if rest.starts_with('\t') {
            return None;
        }
        let (a, b) = rest.split_once(' ')?;
        Some((a.to_owned(), b.to_owned()))
    };
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let mut j = i;
        while j < lines.len() && cols(lines[j]).is_some() {
            j += 1;
        }
        if j == i {
            out.push(lines[i].to_owned());
            i += 1;
            continue;
        }
        let run: Vec<(String, String)> = lines[i..j].iter().filter_map(|l| cols(l)).collect();
        let width = run
            .iter()
            .map(|(a, _)| a.chars().count())
            .max()
            .unwrap_or(0);
        for (a, b) in run {
            out.push(format!("\t{a:<width$} {b}"));
        }
        i = j;
    }
    Ok(out.join("\n").into_bytes())
}

/// Go: the mapper that formats Go source with go/format.
pub fn go_format() -> FileMapper<'static> {
    bytes_mapper(|_: &File, src: Vec<u8>| format_source(&src))
}

pub fn header() -> FileMapper<'static> {
    bytes_mapper(|f: &File, src: Vec<u8>| {
        let mut out =
            format!("// Code generated by {}. DO NOT EDIT.\n\n", f.from_string()).into_bytes();
        out.extend(src);
        Ok(out)
    })
}

/// Go: listFiles, which sorts the Files it is given in place.
fn list_files(out: &mut String, fl: &mut Files) {
    fl.sort_by(|a, b| a.path().cmp(b.path()));
    for f in fl.iter() {
        *out += &format!("{} ({})\n", f.path(), f.from_string());
    }
}

/// Go: listFiles of a Files and an error.
fn list_result(out: &mut String, r: Result<Files, Error>) {
    match r {
        Ok(mut fl) => list_files(out, &mut fl),
        Err(err) => *out += &format!("{err}\n"),
    }
}

/// Go: Example_readmeGenerator.
#[test]
fn example_readme_generator() {
    let go_types = api().new("GoTypes", go_type);

    let mut out = String::new();
    list_result(&mut out, go_types.generate(&resources()));

    let invoice = Resource {
        name: "invoice".to_owned(),
        fields: vec![field("total", "decimal")],
        versions: vec![],
    };
    let mut rs = resources();
    rs.push(invoice);
    list_result(&mut out, go_types.generate(&rs));
    assert_eq!(
        out,
        "\
playlist.go (GoTypes)
team.go (GoTypes)
GoTypes: unsupported field type \"decimal\" for input \"invoice\"
"
    );
}

/// Go: Example_readmeManyInputs.
#[test]
fn example_readme_many_inputs() {
    let fl = api().new("Routes", routes).generate(&resources()).unwrap();
    let data = bytes_of(&fl[0]).unwrap();
    assert_eq!(
        String::from_utf8_lossy(data),
        "\
package api

var Routes = map[string]any{
\t\"/playlist\": Playlist{},
\t\"/team\": Team{},
}
"
    );
}

/// Go: Example_readmePipeline.
#[test]
fn example_readme_pipeline() {
    let mut out = String::new();
    let r#gen = pipeline([api().new("GoTypes", go_type), api().new("Routes", routes)]);
    list_result(&mut out, r#gen.generate(&resources()));

    let clash = pipeline([
        api().new("GoTypes", go_type),
        api().new("Bundle", |_: &[Resource]| -> Result<Option<File>, Error> {
            Ok(Some(new_file("playlist.go", "", &[]).into()))
        }),
    ]);
    list_result(&mut out, clash.generate(&resources()));
    assert_eq!(
        out,
        "\
playlist.go (GoTypes)
routes.go (Routes)
team.go (GoTypes)
multiple files at path playlist.go from jennies: 'GoTypes', 'Bundle'
"
    );
}

/// Go: Example_readmeDecorate.
#[test]
fn example_readme_decorate() {
    let r#gen = jenny::map(
        header(),
        [jenny::prefix(
            "pkg/api",
            [api().new("GoTypes", go_type), api().new("Routes", routes)],
        )
        .map(go_format())],
    );
    let mut fl = r#gen.generate(&resources()).unwrap();
    let mut out = String::new();
    list_files(&mut out, &mut fl);
    out += &String::from_utf8_lossy(bytes_of(&fl[0]).unwrap());
    assert_eq!(
        out,
        "\
pkg/api/playlist.go (GoTypes)
pkg/api/routes.go (Routes)
pkg/api/team.go (GoTypes)
// Code generated by GoTypes. DO NOT EDIT.

package api

type Playlist struct {
\tName     string
\tInterval int64
}
"
    );
}

/// Go: Example_readmeAdapt.
#[test]
fn example_readme_adapt() {
    let r#gen = api()
        .adapt(
            versions,
            [
                ver().new("TSPaths", ts_paths),
                ver().new("TSIndex", ts_index),
            ],
        )
        .prefix("web/src/api");

    let mut fl = r#gen.generate(&resources()).unwrap();
    let mut out = String::new();
    list_files(&mut out, &mut fl);
    out += &String::from_utf8_lossy(bytes_of(&fl[0]).unwrap());
    assert_eq!(
        out,
        "\
web/src/api/playlist/index.ts (TSIndex)
web/src/api/playlist/v1.ts (TSPaths)
web/src/api/playlist/v2.ts (TSPaths)
web/src/api/team/index.ts (TSIndex)
web/src/api/team/v1.ts (TSPaths)
export * as v1 from \"./v1\";
export * as v2 from \"./v2\";
"
    );
}

pub fn ts_version_file(v: &Version) -> Result<Option<File>, Error> {
    let data = format!(
        "export const path = {};\n",
        quote(&format!("/api/v{}/{}", v.n, v.resource.name))
    );
    Ok(Some(new_file(format!("v{}.ts", v.n), data, &[]).into()))
}

pub fn ts_index_file(vs: &[Version]) -> Result<Option<File>, Error> {
    let mut b = String::new();
    for v in vs {
        b += &format!("export * as v{} from \"./v{}\";\n", v.n, v.n);
    }
    Ok(Some(new_file("index.ts", b, &[]).into()))
}

/// Go: Example_readmePrefixBy.
#[test]
fn example_readme_prefix_by() {
    let r#gen = api()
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

    // The same output as Example_readmeAdapt, file for file.
    let want = api()
        .adapt(
            versions,
            [
                ver().new("TSPaths", ts_paths),
                ver().new("TSIndex", ts_index),
            ],
        )
        .prefix("web/src/api")
        .generate(&resources())
        .unwrap();
    let mut got = r#gen.generate(&resources()).unwrap();
    let mut out = format!("{}\n", contents(&want) == contents(&got));
    list_files(&mut out, &mut got);
    assert_eq!(
        out,
        "\
true
web/src/api/playlist/index.ts (TSIndex)
web/src/api/playlist/v1.ts (TSPaths)
web/src/api/playlist/v2.ts (TSPaths)
web/src/api/team/index.ts (TSIndex)
web/src/api/team/v1.ts (TSPaths)
"
    );
}

/// Go: Example_readme.
#[test]
fn example_readme() {
    let r#gen = jenny::map(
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
    let mut out = String::new();
    list_result(&mut out, r#gen.generate(&resources()));
    assert_eq!(
        out,
        "\
pkg/api/playlist.go (GoTypes)
pkg/api/routes.go (Routes)
pkg/api/team.go (GoTypes)
web/src/api/playlist/index.ts (TSIndex)
web/src/api/playlist/v1.ts (TSPaths)
web/src/api/playlist/v2.ts (TSPaths)
web/src/api/team/index.ts (TSIndex)
web/src/api/team/v1.ts (TSPaths)
"
    );
}

/// The diagram in Go's README is the generator from Example_readme, drawn.
/// Go: TestReadmeMermaid, which reads the README's diagram. The README
/// isn't ported, and Go draws its diagram with DiagramDocs, which has no
/// counterpart: the diagram here is the README's less the tooltips, and
/// with header and go_format labeled with where Map was called.
#[test]
fn test_readme_mermaid() {
    let go = jenny::prefix(
        "pkg/api",
        [api().new("GoTypes", go_type), api().new("Routes", routes)],
    );
    let (go, go_format_line) = (go.map(go_format()), line!());
    let ts = [
        ver().new("TSPaths", ts_paths),
        ver().new("TSIndex", ts_index),
    ];
    let ts = api().adapt(versions, ts).prefix("web/src/api");
    let (r#gen, header_line) = (jenny::map(header(), [go, ts]), line!());

    let want = [
        r#"---
config:
  layout: elk
  themeCSS: "span.edgeLabel { display: inline-block; padding: 3px 8px; }"
---
flowchart LR
    n0(["`**Resource** ×n`"])
    subgraph n1["` `"]
        subgraph n2["`**Map** @readme\_test.rs:"#,
        &header_line.to_string(),
        r#"`"]
            subgraph n3["`**Map** @readme\_test.rs:"#,
        &go_format_line.to_string(),
        r#"`"]
                n4["`**GoTypes**`"]
                n6["`**Routes**`"]
            end
            subgraph n7["` `"]
                n8(["`**Version**
*versions* ×k`"])
                n9["`**TSPaths**`"]
                n11["`**TSIndex**`"]
            end
        end
    end
    n5["`pkg/api/`"]@{ shape: folder }
    n10["`web/src/api/`"]@{ shape: folder }
    n0 --> n4
    n4 -.-|"n"| n5
    n0 ==> n6
    n6 -.-|"1"| n5
    n0 --> n8
    n8 --> n9
    n9 -.-|"n·k"| n10
    n8 ==> n11
    n11 -.-|"n"| n10
    classDef hidden fill:none,stroke:none
    class n1 hidden
    classDef each fill:none,stroke-dasharray:4 3
    class n7 each
"#,
    ]
    .concat();
    assert_eq!(r#gen.mermaid(), want, "the README's diagram");
}
