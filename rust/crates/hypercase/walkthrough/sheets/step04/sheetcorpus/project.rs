// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step04/sheetcorpus/project.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step04/sheetcorpus/project.rs

use std::sync::Arc;

use hypercase::archive::Name;
use hypercase::decl::{Flaw, Project, UpdateVar};

use crate::inputs::positions;

pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: Some(Arc::new(positions)),
        issue_links: Vec::new(),
    }
}

// doc:begin flaws
pub fn circular() -> Flaw {
    Flaw {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

// doc:end flaws
