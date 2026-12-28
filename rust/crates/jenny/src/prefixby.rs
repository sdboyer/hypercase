// Ported from github.com/sdboyer/jenny/prefixby.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, type_name};
use std::panic::Location;
use std::slice;

use crate::Error;
use crate::describe::{Node, Op, describe_all, func_symbol, node};
use crate::file::Files;
use crate::jenny::{Builder, Jenny, new_jenny};
use crate::observe::{Call, Kind, Obs, checked};
use crate::paths::{check_path, path_clean};
use crate::pipeline::pipeline;
use crate::quote::quote;

impl<'a, I: 'static> Builder<'a, I> {
    /// PrefixBy returns a [`pipeline`] of the provided jennies that runs
    /// once per input, with the directory dir returns for that input
    /// prepended to the path of every File generated from it. It is
    /// [`Jenny::prefix`] with a directory that depends on the input.
    ///
    /// dir's func shape decides how the pipeline runs, as an
    /// [`AdaptFunc`](crate::AdaptFunc)'s does: dir takes one input, so the
    /// pipeline runs once per input, and each File comes from exactly one
    /// input. A many-input jenny in the pipeline is therefore called once
    /// per input, with that input alone, and makes one File per directory.
    /// A many-input jenny meant to see every input belongs beside PrefixBy,
    /// not inside it.
    ///
    /// The directory follows the same path rules as Prefix: it must be
    /// relative, slash-separated and portable (per
    /// [`File::validate`](crate::File::validate)) once cleaned with Go's
    /// `path.Clean`. A directory that doesn't is an error for that input,
    /// labeled with the input's name given [`input_name`](crate::input_name).
    /// An empty directory, or one that cleans to ".", means no prefix, as it
    /// does for Prefix. Files from different inputs share one path
    /// namespace, so two inputs that place a File at the same path are an
    /// error, per [`Files::validate`].
    ///
    /// PrefixBy sees the inputs it's given. Inside a [`Builder::adapt`]
    /// subtree, those are the adapted inputs; to prefix by the parent input,
    /// apply a PrefixBy from the parent's Builder outside the Adapt.
    #[track_caller]
    pub fn prefix_by(
        &self,
        dir: impl Fn(&I) -> String + Send + Sync + 'a,
        js: impl IntoIterator<Item = Jenny<'a, I>>,
    ) -> Jenny<'a, I> {
        let js: Vec<Jenny<'a, I>> = js.into_iter().collect();
        let n = Node {
            r#fn: func_symbol(&dir, Location::caller()),
            children: describe_all(&js),
            ..node(Op::PrefixBy, type_name::<I>())
        };
        let sub = pipeline(js);
        let input_name = self.input_name.clone();
        new_jenny(
            move |mut obs: Obs<'_>, r#in: &[I]| {
                let mut all = Files::default();
                let mut errs: Vec<Error> = Vec::new();
                for item in r#in {
                    let d = path_clean(&dir(item));
                    if d != "." {
                        if let Err(err) = check_path(&d) {
                            obs.tell(|| Call {
                                r#in: vec![item as &dyn Any],
                                err: Some(err.clone()),
                                ..Call::of(Kind::Check, "PrefixBy")
                            });
                            let mut err = Error::wrap(format!("PrefixBy: {err}"), err);
                            if let Some(input_name) = &input_name {
                                err = Error::wrap(
                                    format!("{err} for input {}", quote(&input_name(item))),
                                    err,
                                );
                            }
                            errs.push(err);
                            continue;
                        }
                    }
                    match sub
                        .clone()
                        .prefix(&d)
                        .r#gen(obs.reborrow(), slice::from_ref(item))
                    {
                        Ok(fl) => all.extend(fl),
                        Err(err) => errs.push(err),
                    }
                }
                if let Some(err) = Error::join(errs) {
                    return Err(err);
                }
                checked(&mut obs, "PrefixBy", all.validate())?;
                Ok(all)
            },
            n,
        )
    }
}
