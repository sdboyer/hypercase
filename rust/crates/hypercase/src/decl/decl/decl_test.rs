// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::{InputFault, IssueLink, UpdateVar};

/// The message of the panic `f` ends with.
fn panic_message(f: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(f)).expect_err("it panics");
    if let Some(s) = payload.downcast_ref::<String>() {
        return s.clone();
    }
    payload
        .downcast_ref::<&str>()
        .expect("a string payload")
        .to_string()
}

/// The project's update variable is an environment variable's name, and
/// its constructor refuses any other with the refusal Go's Register gives,
/// which register.go's addProject words. Go has no test of its own here:
/// the root package's tests run registrations that hypercase refuses.
#[test]
fn test_update_var_refusal() {
    for ok in ["X", "SHEETS_UPDATE", "A1_2"] {
        assert_eq!(UpdateVar::new(ok).as_str(), ok);
    }
    for bad in ["", "x", "1X", "X-Y", "_X", "SHEETS UPDATE", "É"] {
        let got = panic_message(|| {
            UpdateVar::new(bad);
        });
        let want = format!(
            "hypercase: the project's UpdateVar, {}, is not an environment variable's name: uppercase ASCII letters, digits and underscores, starting with a letter. Name the variable that runs an update, such as RECIPES_UPDATE_GOLDEN.",
            jenny::quote::quote(bad)
        );
        assert_eq!(got, want, "UpdateVar::new({bad:?})");
    }
}

/// An issue link's pattern is a regular expression, and it has a URL: its
/// constructor refuses either with the refusal Go's Register gives, as
/// TestIssueLinkRefusals' transcript holds it. That test, which runs the
/// registrations, is the root package's.
#[test]
fn test_issue_link_refusals() {
    let l = IssueLink::new(r"sheets#(\d+)", "https://example.com/sheets/issues/$1");
    assert_eq!(l.pattern(), r"sheets#(\d+)");
    assert_eq!(l.url(), "https://example.com/sheets/issues/$1");
    assert_eq!(
        panic_message(|| {
            IssueLink::new(r"sheets#(\d+", "https://example.com/sheets/issues/$1");
        }),
        r#"hypercase: the project's issue link pattern "sheets#(\\d+" is not a regular expression: error parsing regexp: missing closing ): `sheets#(\d+`. Fix the pattern."#
    );
    for url in ["", " \t\n", "\u{a0}"] {
        assert_eq!(
            panic_message(|| {
                IssueLink::new(r"sheets#(\d+)", url);
            }),
            r#"hypercase: the project's issue link pattern "sheets#(\\d+)" has no URL. Give the template of the issue's URL, such as https://example.com/sheets/issues/$1."#,
            "the URL {url:?}"
        );
    }
}

/// An InputFault gives its err's text, formatted with the flags given, and
/// its source is err. One whose err's text is empty, or only space, says it
/// gives no reason, so the note of a hypercase whose error is the fault doesn't
/// end at "can't be judged:". Go: TestInputFault, whose nil hypercases Rust
/// can't make.
#[test]
fn test_input_fault() {
    for (err, text) in [
        ("the view has no sheet/ tree", "the view has no sheet/ tree"),
        ("", "no reason given"),
        (" \n", "no reason given"),
    ] {
        let fault = InputFault { err: err.into() };
        assert_eq!(fault.to_string(), text, "the text of a fault of {err:?}");
        let source = std::error::Error::source(&fault).map(|e| e.to_string());
        assert_eq!(source.as_deref(), Some(err), "the source of a fault of {err:?}");
    }
    // A reason's text is formatted as err formats it, with the flags given.
    let fault = InputFault { err: "no tree".into() };
    assert_eq!(format!("{fault:>9}"), "  no tree", "a fault padded to 9");
    let fault = InputFault { err: "".into() };
    assert_eq!(
        format!("{fault:>17}"),
        "  no reason given",
        "a fault of no reason padded to 17"
    );
}
