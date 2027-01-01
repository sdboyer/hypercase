// Ported from github.com/sdboyer/hypercase/step9_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Step 9: issue links.

mod common;

use common::*;

/// The registry records the project's issue links, sorted, so hypercase
/// report can read them, and a change to them changes the registry.
#[test]
fn test_issue_links() {
    run("TestIssueLinks", || {
        let mut s = sandbox("TestIssueLinks", "basic");
        let r = s.update("echo-links", &[]);
        s.passes(&r);
        s.cat("testdata/hypercase/rust/_top/registry.json");
        let r = s.normal("echo-links", &[]);
        s.passes(&r);
        let r = s.normal("echo", &[]);
        s.fails(
            &r,
            &[
                "testdata/hypercase/rust/_top/registry.json differs from what the package registers (-committed +registered):",
                r#"-       "pattern": "recipes#(\\d+)","#,
            ],
        );
        s.done();
    });
}

/// A link whose pattern doesn't compile, or that has no URL, is refused at
/// registration, whichever hypercases the harness's filter selects.
#[test]
fn test_issue_link_refusals() {
    let mut s = sandbox("TestIssueLinkRefusals", "basic");
    for (reg, want) in [
        (
            "bad-link-pattern",
            r#"hypercase: the project's issue link pattern "sheets#(\\d+" is not a regular expression:"#,
        ),
        (
            "link-no-url",
            r#"hypercase: the project's issue link pattern "sheets#(\\d+)" has no URL."#,
        ),
    ] {
        let r = s.normal(reg, &[]);
        s.fails(&r, &[want]);
        s.no_results(&r);
        let r = s.normal(reg, &["--exact", ""]);
        s.fails(&r, &[want]);
    }
    s.done();
}
