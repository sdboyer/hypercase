// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step11/sheetcorpus/fault_test.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step11/tests/fault/throwaway.rs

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
        step11::project().into(),
        hypercase::root(".").into(),
        step11::malformed().into(),
        step11::circular().into(),
        step11::dangling().into(),
        step11::unterminated().into(),
        step11::stray_quote().into(),
        step11::out_of_range().into(),
        step11::sheet_format().into(),
        step11::csv_format().into(),
        hypercase::own([step11::import().into()]).into(),
        hypercase::own([step11::looped().into(), step11::renamed().into()]).into(),
    ]);
    r
}

fn main() {
    hypercase::main(registration)
}
