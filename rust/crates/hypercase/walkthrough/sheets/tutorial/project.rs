// Ported from github.com/sdboyer/hypercase/walkthrough/sheets/tutorial/project.go (95db1046).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The tutorial's project, which each of its steps from 3 on registers, and
//! the conversion of a file system into the files a file converter or a
//! perturbation's jenny returns. Go: the package tutorial.

use std::error::Error;
use std::fmt;

use hypercase::decl::{Project, UpdateVar};
use jenny::Files;
use jenny::fs::{Fs, Step, walk_dir};

pub fn project() -> Project {
    Project {
        update_var: UpdateVar::new("SHEETS_UPDATE_GOLDEN"),
        render_error: None,
        codes: None,
        positions: None,
        issue_links: Vec::new(),
    }
}

/// Converts a file system into jenny's files for file converters and
/// perturbations. The error it is given, it returns: a [`jenny::Error`] as
/// it is, and any other as a jenny error whose text is the error's and
/// whose source is the error itself. Go: Files.
pub fn files(
    fsys: Result<Box<dyn Fs>, Box<dyn Error + Send + Sync>>,
) -> Result<Files, jenny::Error> {
    let fsys = fsys.map_err(|err| match err.downcast::<jenny::Error>() {
        Ok(err) => *err,
        Err(err) => jenny::Error::typed(Given(err)),
    })?;
    let mut fl = Files::default();
    walk_dir(&*fsys, ".", &mut |p, d, err| {
        if let Some(err) = err {
            return Err(err);
        }
        if d.is_some_and(|d| d.is_dir()) {
            return Ok(Step::Continue);
        }
        let data = fsys.read_file(p)?;
        fl.push(jenny::new_file(p, data, &[]).into());
        Ok(Step::Continue)
    })?;
    Ok(fl)
}

/// An error [`files`] is given that isn't a [`jenny::Error`]. Its text is
/// the error's, and its source is the error itself.
#[derive(Debug)]
struct Given(Box<dyn Error + Send + Sync>);

impl fmt::Display for Given {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.0, f)
    }
}

impl Error for Given {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&*self.0)
    }
}
