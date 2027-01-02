// Ported from github.com/sdboyer/hypercase/strip_test.go (8359db6).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The strip self-tests' declarations, over the fixture strip: a workspace
//! of two packages over one corpus root. The root package owns import,
//! parse and resolve, and the check hypercases; ./b uses them, and owns
//! evaluate, list, the perturbation louder and the check products. Its
//! archives hold only hand-written sections: an export, prices, with the
//! hand-written variant doubled, which import makes a script of, and a
//! script, plain, with the hand-written variant more.

use hypercase::decl::Format;
use hypercase::{Item, Owned, RegisterOption, Registration, Used, root, root_package, r#use};

use super::chain::{
    Export, chain, chain_flaws, export_check, export_format, import_morphism, list, louder,
    plain_export_format,
};
use super::morphisms::{evaluate, parse, resolve};
use super::outcomes::hypercases_check;
use super::{Registered, echo, project, script_format};

/// The strip self-tests' declaration sets, by name. Go:
/// stripRegistrations.
pub const REGISTRATIONS: &[(&str, Registered)] = &[
    ("strip-a", || {
        chain(project(), [export_format().into(), owned_a().into()])
    }),
    ("strip-b", || {
        strip_b(
            export_format(),
            crate::own![evaluate(), list(), louder(), export_check()],
        )
    }),
    // louder dropped from the export type, as both packages register it.
    ("strip-a-plain", || {
        chain(project(), [plain_export_format().into(), owned_a().into()])
    }),
    ("strip-b-plain", || {
        strip_b(
            plain_export_format(),
            crate::own![evaluate(), list(), export_check()],
        )
    }),
    // A corpus root inside the workspace-root corpus's testdata/, with its
    // own root-package check.
    ("strip-inner", || {
        crate::register![
            project(),
            root("testdata/inner"),
            root_package(),
            script_format(),
            crate::own![echo()],
        ]
    }),
];

/// What the root package owns: import, parse, resolve and the check
/// hypercases. Go: strip-a's own(importMorphism, parse, resolve, hypercasesCheck).
fn owned_a() -> RegisterOption {
    hypercase::own([
        Owned::from(import_morphism()),
        parse().into(),
        resolve().into(),
        hypercases_check().into(),
    ])
}

/// Registers ./b of the fixture strip, with the export type `export` and
/// the tests it owns. Go: stripB.
pub(super) fn strip_b(export: Format<Export>, owned: RegisterOption) -> Registration {
    let mut r = Registration::new();
    r.register(
        [
            Item::from(project()),
            script_format().into(),
            export.into(),
            r#use([
                Used::from(import_morphism()),
                parse().into(),
                resolve().into(),
            ])
            .into(),
            owned.into(),
        ]
        .into_iter()
        .chain(chain_flaws().into_iter().map(Item::from)),
    );
    r
}
