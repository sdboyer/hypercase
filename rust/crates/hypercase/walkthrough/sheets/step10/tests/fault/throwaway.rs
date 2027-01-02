// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus/fault_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step10/tests/fault/throwaway.rs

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
        step10::project().into(),
        hypercase::root(".").into(),
        step10::malformed().into(),
        step10::circular().into(),
        step10::dangling().into(),
        step10::unterminated().into(),
        step10::stray_quote().into(),
        step10::out_of_range().into(),
        step10::sheet_format().into(),
        step10::csv_format().into(),
        hypercase::own([step10::import().into()]).into(),
        hypercase::own([step10::looped().into(), step10::renamed().into()]).into(),
    ]);
    r
}

fn main() {
    hypercase::main(registration)
}
