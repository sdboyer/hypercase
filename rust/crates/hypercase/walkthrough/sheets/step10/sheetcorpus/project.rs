// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/step10/sheetcorpus/project.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

// walkthrough/sheets/step10/sheetcorpus/project.rs

use std::error::Error;
use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Flaw, IssueLink, Project, UpdateVar};
use jenny::fs::Fs;

use crate::inputs::positions;

pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: Some(Arc::new(render_error)),
        codes: Some(Arc::new(|err: &(dyn Error + 'static)| {
            match sheet_error(err) {
                Some(e) => vec![e.code.clone()],
                None => Vec::new(),
            }
        })),
        positions: Some(Arc::new(positions)),
        issue_links: vec![IssueLink::new(
            r"sheets#(\d+)",
            "https://example.com/sheets/issues/$1",
        )],
    }
}

/// The first [`sheet::Error`] among err and the errors it wraps, which
/// `source` gives, and, in a [`jenny::Error`], the errors it joins, which
/// [`jenny::Error::find`] reads: the error of parse or resolve itself, or
/// the one import's jenny returns. Go: errors.As.
fn sheet_error<'a>(err: &'a (dyn Error + 'static)) -> Option<&'a sheet::Error> {
    std::iter::successors(Some(err), |&e| e.source()).find_map(|e| {
        match e.downcast_ref::<jenny::Error>() {
            Some(j) => j.find::<sheet::Error>(),
            None => e.downcast_ref::<sheet::Error>(),
        }
    })
}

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

pub fn circular() -> Flaw {
    Flaw {
        name: Name::new("circular"),
        description: "Some cell's formula refers back to itself, directly or through other cells."
            .to_owned(),
    }
}

pub fn malformed() -> Flaw {
    Flaw {
        name: Name::new("malformed"),
        description: "Some cell holds neither a number nor a formula.".to_owned(),
    }
}

pub fn dangling() -> Flaw {
    Flaw {
        name: Name::new("dangling"),
        description: "Some formula refers to a cell the sheet doesn't have.".to_owned(),
    }
}
