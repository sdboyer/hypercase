// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step05/sheetcorpus/project.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step05/sheetcorpus/project.rs

use std::rc::Rc;

use hypercase::archive::Name;
use hypercase::decl::{Project, Property, UpdateVar};

use crate::inputs::positions;

pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: Some(Rc::new(positions)),
        issue_links: Vec::new(),
    }
}

pub fn circular() -> Property {
    Property {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

// doc:begin properties
pub fn malformed() -> Property {
    Property {
        name: Name::new("malformed"),
        description: "Some cell holds neither a number nor a formula.".to_owned(),
    }
}

pub fn dangling() -> Property {
    Property {
        name: Name::new("dangling"),
        description: "Some formula refers to a cell the sheet doesn't have.".to_owned(),
    }
}

// doc:end properties
