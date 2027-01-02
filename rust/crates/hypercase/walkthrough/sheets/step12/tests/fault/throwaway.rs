// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step12/sheetcorpus/fault_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step12/tests/fault/throwaway.rs

//! The child of the fault test, tests/fault_test.rs: a corpus test target
//! over the throwaway corpus root the test makes, in which the test runs
//! it. Go's child is the sheetcorpus package's own test binary, whose init
//! registers what this registers when SHEETS_STEP10_THROWAWAY is set, and
//! whose TestImportFault then runs hypercase.Test; here it is a binary of
//! its own, whose registration is the value main takes.

use hypercase::Registration;

fn registration() -> Registration {
    // No root-package check: in an update it only says it runs in normal
    // runs, and the child's output is to be import's fault alone.
    let mut r = Registration::new();
    r.register([
        step12::project().into(),
        hypercase::root(".").into(),
        step12::malformed().into(),
        step12::circular().into(),
        step12::dangling().into(),
        step12::unterminated().into(),
        step12::stray_quote().into(),
        step12::out_of_range().into(),
        step12::sheet_format().into(),
        step12::csv_format().into(),
        hypercase::own([step12::import().into()]).into(),
        hypercase::own([step12::looped().into(), step12::renamed().into()]).into(),
    ]);
    r
}

fn main() {
    hypercase::main(registration)
}
