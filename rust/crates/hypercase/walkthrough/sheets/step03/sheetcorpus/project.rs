// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step03/sheetcorpus/project.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step03/sheetcorpus/project.rs

use hypercase::decl::{Project, UpdateVar};

pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}
