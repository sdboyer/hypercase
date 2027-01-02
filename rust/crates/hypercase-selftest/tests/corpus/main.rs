// Ported from github.com/sdboyer/hypercase/corpus_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's own corpus is the workspace-root corpus, testdata/<corpus>/
//! at the workspace root, which is the repository's top, as Go's is the
//! module-root corpus there. This test target registers the suites of it
//! that Rust runs, the names suite and the listing suite, which Go's root
//! package runs too, so on each variant their hypercases in both languages
//! commit the same files. It names the workspace root as its corpus root, so it
//! registers the root-package check from a package elsewhere. It runs the
//! corpus's inputs at once, as Go's root package does.
//! HYPERCASE_UPDATE_GOLDEN is its update variable, as it is Go's, so
//! `HYPERCASE_UPDATE_GOLDEN=1 cargo test --workspace` writes its outputs and
//! its registry. Go: corpus_test.go.

mod listings;
mod names;

use hypercase::Registration;
use hypercase::decl::{Project, UpdateVar};

/// The project of hypercase's own corpus. Go: corpusProject.
fn project() -> Project {
    Project {
        update_var: UpdateVar::new("HYPERCASE_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}

/// Registers the suites of hypercase's own corpus that Rust runs. Go:
/// registerCorpus.
fn registration() -> Registration {
    let mut r = Registration::new();
    r.register([
        project().into(),
        hypercase::root(".").into(),
        hypercase::root_package().into(),
        hypercase::concurrent_inputs().into(),
        names::name_lists_format().into(),
        names::names().into(),
        listings::corpus_dir_format().into(),
        listings::listing().into(),
    ]);
    r
}

fn main() {
    hypercase::main(registration)
}
