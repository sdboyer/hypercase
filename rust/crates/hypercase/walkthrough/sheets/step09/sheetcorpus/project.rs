// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step09/sheetcorpus/project.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step09/sheetcorpus/project.rs

use std::error::Error;
use std::rc::Rc;

use hypercase::archive::{Name, View};
use hypercase::decl::{IssueLink, Project, Property, UpdateVar};
use jenny::fs::Fs;

use crate::inputs::positions;

// doc:begin project
pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: Some(Rc::new(render_error)),
        codes: Some(Rc::new(|err: &(dyn Error + 'static)| {
            match err.downcast_ref::<sheet::Error>() {
                Some(e) => vec![e.code.clone()],
                None => Vec::new(),
            }
        })),
        positions: Some(Rc::new(positions)),
        issue_links: vec![IssueLink::new(
            r"sheets#(\d+)",
            "https://example.com/sheets/issues/$1",
        )],
    }
}

// doc:end project

/// Writes the error's text, then quotes each line it points at. A position
/// about a file as a whole names only the file.
fn render_error(input: &View, err: &(dyn Error + 'static)) -> Vec<u8> {
    let positions = sheet::positions(err);
    let mut out = format!("{err}\n").into_bytes();
    for p in positions.unwrap_or_default() {
        if p.line == 0 {
            out.extend_from_slice(format!("  {}\n", p.path).as_bytes());
            continue;
        }
        let line = line_at(input, &p.path, p.line);
        if !line.is_empty() {
            out.extend_from_slice(format!("  {}:{}: ", p.path, p.line).as_bytes());
            out.extend_from_slice(&line);
            out.push(b'\n');
        } else {
            out.extend_from_slice(format!("  {}:{}\n", p.path, p.line).as_bytes());
        }
    }
    out
}

/// Line n, counted from 1, of the file at path in input, or nothing when
/// there is no such line.
fn line_at(input: &View, path: &str, n: usize) -> Vec<u8> {
    let Ok(b) = input.read_file(path) else {
        return Vec::new();
    };
    b.split(|&c| c == b'\n')
        .nth(n - 1)
        .unwrap_or_default()
        .to_vec()
}

pub fn circular() -> Property {
    Property {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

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
