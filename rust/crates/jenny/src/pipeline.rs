// Ported from github.com/sdboyer/jenny/pipeline.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;

use crate::Error;
use crate::describe::{Node, Op, describe_all, node};
use crate::file::Files;
use crate::fs::FileMapper;
use crate::jenny::{Jenny, new_jenny};
use crate::observe::{Obs, checked};

/// Pipeline returns a jenny that runs each of the provided jennies, in
/// order, over the same inputs.
///
/// The Files from all the jennies share one relative path namespace.
/// Pipeline does not modify paths, and it is an error for two Files to have
/// the same path (per [`Files::validate`]).
pub fn pipeline<'a, I: 'a>(js: impl IntoIterator<Item = Jenny<'a, I>>) -> Jenny<'a, I> {
    let js: Vec<Jenny<'a, I>> = js.into_iter().collect();
    let n = Node {
        children: describe_all(&js),
        ..node(Op::Pipeline, type_name::<I>())
    };
    new_jenny(
        move |mut obs: Obs<'_>, r#in: &[I]| {
            let mut all = Files::default();
            let mut errs: Vec<Error> = Vec::new();
            for j in &js {
                match j.r#gen(obs.reborrow(), r#in) {
                    Ok(fl) => all.extend(fl),
                    Err(err) => errs.push(err),
                }
            }
            if let Some(err) = Error::join(errs) {
                return Err(err);
            }
            checked(&mut obs, "Pipeline", all.validate())?;
            Ok(all)
        },
        n,
    )
}

/// Prefix returns a [`pipeline`] of the provided jennies, with dir prepended
/// to the path of every File they generate.
pub fn prefix<'a, I: 'a>(dir: &str, js: impl IntoIterator<Item = Jenny<'a, I>>) -> Jenny<'a, I> {
    pipeline(js).prefix(dir)
}

/// Map returns a [`pipeline`] of the provided jennies, with every File they
/// generate passed through fm.
#[track_caller]
pub fn map<'a, I: 'a>(
    fm: impl Into<FileMapper<'a>>,
    js: impl IntoIterator<Item = Jenny<'a, I>>,
) -> Jenny<'a, I> {
    pipeline(js).map(fm)
}
