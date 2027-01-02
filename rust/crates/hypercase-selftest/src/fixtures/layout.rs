// Ported from github.com/sdboyer/hypercase/layout_test.go (160facc3).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The declarations of the tests of where a run looks.

use hypercase::{root, root_package};

use super::{Registered, echo, project, script_format};
use crate::{own, register};

/// The layout tests' declaration sets: echo over the workspace-root corpus,
/// and over the corpus root x/other, with no root-package check, for a
/// package away from the corpus root; and echo, with the root-package
/// check, over the corpus root sub, and over the corpus root gone. Go:
/// layoutRegistrations.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("layout-echo", || {
        register![project(), script_format(), own![echo()]]
    }),
    ("layout-deep", || {
        register![project(), root("x/other"), script_format(), own![echo()]]
    }),
    ("layout-nested", || {
        register![
            project(),
            root("sub"),
            root_package(),
            script_format(),
            own![echo()]
        ]
    }),
    ("layout-gone", || {
        register![
            project(),
            root("gone"),
            root_package(),
            script_format(),
            own![echo()]
        ]
    }),
];
