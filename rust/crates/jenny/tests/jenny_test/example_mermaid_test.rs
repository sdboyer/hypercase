// Ported from github.com/sdboyer/jenny/example_mermaid_test.go (f3af700).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use jenny::{Error, File, new_file};

#[allow(clippy::ptr_arg)] // a GenFunc over String, as Go's over string
fn gen_go(s: &String) -> Result<Option<File>, Error> {
    Ok(Some(new_file(format!("{s}.go"), "", &[]).into()))
}

fn gen_index(_: &[String]) -> Result<Option<File>, Error> {
    Ok(Some(new_file("index.go", "", &[]).into()))
}

/// Mermaid draws how a jenny is composed, from its declaration alone.
/// Here, Go makes a file per input, n in all, and Index makes one file from
/// all of them, both in gen. Paste the output into anything that renders
/// Mermaid. Go: ExampleJenny_Mermaid.
#[test]
fn example_jenny_mermaid() {
    let str = jenny::r#for::<String>([]);
    let r#gen = jenny::prefix("gen", [str.new("Go", gen_go), str.new("Index", gen_index)]);

    let diagram = r#gen.mermaid();
    assert_eq!(
        diagram,
        r#"---
config:
  layout: elk
  themeCSS: "span.edgeLabel { display: inline-block; padding: 3px 8px; }"
---
flowchart LR
    n0(["`**String** ×n`"])
    subgraph n1["` `"]
        n2["`**Go**`"]
        n4["`**Index**`"]
    end
    n3["`gen/`"]@{ shape: folder }
    n0 --> n2
    n2 -.-|"n"| n3
    n0 ==> n4
    n4 -.-|"1"| n3
    classDef hidden fill:none,stroke:none
    class n1 hidden
"#
    );
}
