// Ported from the tests of github.com/sdboyer/jenny (6ed1519), which are in
// the external test package jenny_test: one module per _test.go file.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! Go's tests and examples of jenny. Each test is named for the Go test or
//! example it ports. Where Go's checks something that Rust's types rule
//! out, such as a nil File, a nil pointer, concurrent use or a context, the
//! module says so: whole tests are listed at its top, cases and parts in the
//! test's documentation. The examples that render Go with go/ast,
//! go/parser and go/format use stand-ins that render bytes, which the
//! modules describe. Go's tests of DiagramDocs, which reads the source of
//! Go packages, have no counterpart, and mermaid_test lists them.

mod adapt_test;
mod common;
mod example_api_test;
mod example_lineage_test;
mod example_mermaid_test;
mod example_test;
mod example_tree_test;
mod fs_conflict_test;
mod fs_iofs_test;
mod fs_test;
mod fs_verify_test;
mod jenny_test;
mod mermaid_test;
mod nil_test;
mod observe_test;
mod paths_test;
mod pipeline_test;
mod prefixby_test;
mod readme_test;
mod tree_test;
