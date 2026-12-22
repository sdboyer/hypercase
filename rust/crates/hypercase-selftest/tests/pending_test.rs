// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! A test that pending.txt lists passes only where it fails as its reason
//! allows ([`common::pending_verdict`]): a test listed as `form` on its
//! comparison with its transcript, and a test listed for a part of
//! catching up on any panic.

mod common;

use common::pending_verdict;

/// What [`hypercase_selftest::sandbox::Sandbox::done`] panics with where
/// the run of `test` differs from the transcript `name`, after the errors
/// `noted`.
fn report(test: &str, noted: &[&str], name: &str) -> String {
    let mut errors: Vec<String> = noted.iter().map(|e| e.to_string()).collect();
    errors.push(format!(
        "the run differs from testdata/transcripts/{name}:\n\n(the difference)"
    ));
    format!("{test}: {}", errors.join("\n\n"))
}

#[test]
fn form_failing_on_its_comparison_passes() {
    let msg = report("TestA", &[], "TestA.txt");
    assert_eq!(pending_verdict("TestA", "form", Some(&msg)), Ok(()));
}

#[test]
fn form_failing_on_its_comparison_after_other_errors_passes() {
    let msg = report(
        "TestA",
        &[
            "the run failed, and should pass:\nexit 101",
            "the output doesn't hold \"a\"",
        ],
        "TestA.txt",
    );
    assert_eq!(pending_verdict("TestA", "form", Some(&msg)), Ok(()));
}

#[test]
fn form_subtest_failing_on_its_comparison_passes() {
    let msg = report("TestA/b", &[], "TestA-b.txt");
    assert_eq!(pending_verdict("TestA/b", "form", Some(&msg)), Ok(()));
}

#[test]
fn form_panicking_elsewhere_fails() {
    let msg = "testdata/fixtures/basic: No such file or directory (os error 2)";
    assert_eq!(
        pending_verdict("TestA", "form", Some(msg)),
        Err("TestA fails, but pending.txt lists it as pending (form), which requires it to fail on its comparison with testdata/transcripts/TestA.txt. It panicked with:\ntestdata/fixtures/basic: No such file or directory (os error 2)".to_owned())
    );
}

#[test]
fn form_failing_on_other_errors_alone_fails() {
    let msg = "TestA: the run failed, and should pass:\nexit 101";
    assert!(pending_verdict("TestA", "form", Some(msg)).is_err());
}

#[test]
fn form_failing_on_another_transcript_fails() {
    let msg = report("TestA", &[], "TestB.txt");
    assert!(pending_verdict("TestA", "form", Some(&msg)).is_err());
}

#[test]
fn form_quoting_its_comparison_in_another_error_fails() {
    let msg =
        "TestA: the output doesn't hold \"the run differs from testdata/transcripts/TestA.txt:\"";
    assert!(pending_verdict("TestA", "form", Some(msg)).is_err());
}

#[test]
fn form_passing_fails() {
    assert_eq!(
        pending_verdict("TestA", "form", None),
        Err(
            "TestA passes, but pending.txt lists it as pending (form): remove its entry".to_owned()
        )
    );
}

/// A test that waits on a part of catching up passes however it fails, so
/// a change that breaks it in another way goes unseen until the part is
/// ported (#217).
#[test]
fn part_panicking_anywhere_passes() {
    let msg = "called `Option::unwrap()` on a `None` value";
    assert_eq!(pending_verdict("TestA", "C8", Some(msg)), Ok(()));
}

#[test]
fn part_passing_fails() {
    assert_eq!(
        pending_verdict("TestA", "C8", None),
        Err("TestA passes, but pending.txt lists it as pending (C8): remove its entry".to_owned())
    );
}
