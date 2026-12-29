// Ported from github.com/sdboyer/jenny/adapt.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::type_name;
use std::panic::Location;
use std::slice;

use crate::Error;
use crate::describe::{Node, Op, describe_all, func_symbol, node};
use crate::file::Files;
use crate::jenny::{Builder, Jenny, Shape, new_jenny};
use crate::mermaid::func_label;
use crate::observe::{Call, Kind, Obs, anys};
use crate::pipeline::pipeline;
use crate::shape::{ManyToMany, ManyToOne, OneToMany, OneToOne};

/// AdaptFunc is the set of func signatures that can adapt inputs of type P
/// to inputs of type A: one or many Ps in, one or many As out.
///
/// | Go                          | Rust                                 |
/// |-----------------------------|--------------------------------------|
/// | `func(P) (A, error)`        | `Fn(&P) -> Result<A, Error>`        |
/// | `func(P) ([]A, error)`      | `Fn(&P) -> Result<Vec<A>, Error>`   |
/// | `func(...P) (A, error)`     | `Fn(&[P]) -> Result<A, Error>`      |
/// | `func(...P) ([]A, error)`   | `Fn(&[P]) -> Result<Vec<A>, Error>` |
///
/// S is one of the markers in [`shape`](crate::shape), which the compiler
/// infers from the func's signature and from the jennies the func adapts
/// for; it is never written. A closure's parameter must be annotated with
/// its type (`|g: &Group| ...`), since AdaptFunc is not itself an `Fn`
/// bound.
///
/// AdaptFunc is sealed: it is implemented only for funcs of the four
/// shapes.
pub trait AdaptFunc<'a, P, A, S> {
    #[doc(hidden)]
    fn into_shape(self) -> Shape<'a, P, A, Vec<A>>;
}

impl<'a, P, A, F> AdaptFunc<'a, P, A, OneToOne> for F
where
    F: Fn(&P) -> Result<A, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, P, A, Vec<A>> {
        Shape::OneToOne(Box::new(self))
    }
}

impl<'a, P, A, F> AdaptFunc<'a, P, A, OneToMany> for F
where
    F: Fn(&P) -> Result<Vec<A>, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, P, A, Vec<A>> {
        Shape::OneToMany(Box::new(self))
    }
}

impl<'a, P, A, F> AdaptFunc<'a, P, A, ManyToOne> for F
where
    F: Fn(&[P]) -> Result<A, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, P, A, Vec<A>> {
        Shape::ManyToOne(Box::new(self))
    }
}

impl<'a, P, A, F> AdaptFunc<'a, P, A, ManyToMany> for F
where
    F: Fn(&[P]) -> Result<Vec<A>, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, P, A, Vec<A>> {
        Shape::ManyToMany(Box::new(self))
    }
}

impl<'a, P: 'static> Builder<'a, P> {
    /// Adapt returns a jenny that converts its inputs to type A with fn,
    /// then runs a [`pipeline`] of the provided jennies over the results.
    ///
    /// The signature of fn determines how the provided jennies are run,
    /// exactly as a [`GenFunc`](crate::GenFunc) signature determines how a
    /// jenny is called. A single-input fn is called once per input, and the
    /// pipeline runs once over the As from each call. A many-input fn is
    /// called once with all inputs, and the pipeline runs once over all the
    /// As.
    ///
    /// If fn produces no As, the pipeline does not run, so a fn that returns
    /// many As can also act as a filter. Go drops the nil As of a nilable
    /// type A, so that a single-input fn can filter too; a Rust value is
    /// never nil, and every A is kept.
    #[track_caller]
    pub fn adapt<A: 'static, F, S>(
        &self,
        r#fn: F,
        js: impl IntoIterator<Item = Jenny<'a, A>>,
    ) -> Jenny<'a, P>
    where
        F: AdaptFunc<'a, P, A, S>,
    {
        let js: Vec<Jenny<'a, A>> = js.into_iter().collect();
        let mut n = Node {
            out: type_name::<A>(),
            r#fn: func_symbol(&r#fn, Location::caller()),
            children: describe_all(&js),
            ..node(Op::Adapt, type_name::<P>())
        };
        let sub = pipeline(js);
        let name = func_label(&n.r#fn);

        // adapted takes what a call of fn returned when given in: it tells
        // obs of the call, and runs the pipeline over the As.
        let adapted = move |mut obs: Obs<'_>,
                            r#in: &[P],
                            r#as: Result<Vec<A>, Error>|
              -> Result<Files, Error> {
            obs.tell(|| Call {
                r#in: anys(r#in),
                out: r#as.as_deref().map(anys).unwrap_or_default(),
                err: r#as.as_ref().err().cloned(),
                ..Call::of(Kind::Adapter, &name)
            });
            match r#as {
                Err(err) => Err(Error::wrap(format!("adapter failed: {err}"), err)),
                Ok(r#as) => sub.r#gen(obs, &r#as),
            }
        };

        match r#fn.into_shape() {
            Shape::OneToOne(f) => {
                let run = self.each(move |obs, r#in: &P| {
                    adapted(obs, slice::from_ref(r#in), f(r#in).map(|a| vec![a]))
                });
                new_jenny(run, n)
            }
            Shape::OneToMany(f) => {
                let run =
                    self.each(move |obs, r#in: &P| adapted(obs, slice::from_ref(r#in), f(r#in)));
                n.many_out = true;
                new_jenny(run, n)
            }
            Shape::ManyToOne(f) => {
                n.many_in = true;
                new_jenny(
                    move |obs: Obs<'_>, r#in: &[P]| adapted(obs, r#in, f(r#in).map(|a| vec![a])),
                    n,
                )
            }
            Shape::ManyToMany(f) => {
                (n.many_in, n.many_out) = (true, true);
                new_jenny(
                    move |obs: Obs<'_>, r#in: &[P]| adapted(obs, r#in, f(r#in)),
                    n,
                )
            }
        }
    }
}
