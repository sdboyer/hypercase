// Ported from github.com/sdboyer/jenny/observe.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::fmt;

use crate::Error;
use crate::file::Files;
use crate::jenny::Jenny;

/// Kind says which part of a jenny made a [`Call`].
///
/// Go's Kind is an int, so its String also names a Kind outside the four,
/// as `Kind(9)`; this one has only the four.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Generator is a generator func, given to
    /// [`Builder::new`](crate::Builder::new).
    Generator,
    /// Adapter is an adapter func, given to
    /// [`Builder::adapt`](crate::Builder::adapt).
    Adapter,
    /// Mapper is a [`FileMapper`](crate::FileMapper), given to
    /// [`Jenny::map`] or [`map`](crate::map).
    Mapper,
    /// Check is a check of jenny's own: the [`Files::validate`] that
    /// [`Builder::new`](crate::Builder::new), [`pipeline`](crate::pipeline),
    /// [`Jenny::prefix`], [`Jenny::map`] and
    /// [`Builder::prefix_by`](crate::Builder::prefix_by) apply to what they
    /// make, and PrefixBy's check of the directory it's given for an input.
    Check,
}

/// String writes the Kind's name in lower case, such as "generator". Go:
/// String.
impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Kind::Generator => "generator",
            Kind::Adapter => "adapter",
            Kind::Mapper => "mapper",
            Kind::Check => "check",
        })
    }
}

/// A Call is one call a jenny made while generating, as
/// [`Jenny::generate_with`] reports it when the call returns.
///
/// What a Call holds depends on its kind:
///
/// - Generator: one call of a generator func. `in` holds the inputs it was
///   given: one, for a func that takes `&I` and is called once per input,
///   or all of them, for a func that takes `&[I]`. `files` holds the Files
///   it returned, as jenny goes on with them: stamped with the jenny's name
///   (see [`File::from`](crate::File::from)).
/// - Adapter: one call of an adapter func. `in` holds the inputs it was
///   given, as for a generator func, and `out` the As it returned.
/// - Mapper: one call of a [`FileMapper`](crate::FileMapper), on one File.
///   `in` holds the [`File`](crate::File) it was given, and `files` the
///   File it returned.
/// - Check: a check of jenny's own that failed, with the failure as `err`.
///   For PrefixBy's check of the directory it's given for an input, `in`
///   holds that input, which no other Call reports. A Check's `out` and
///   `files` are empty. Checks that pass aren't reported.
///
/// The `err` of a func's call is the error the func returned, before jenny
/// names the jenny or the input in it, or adds to it in any other way. When
/// it's set, `files` and `out` are empty.
///
/// `name` identifies what was called. A func is named as [`Jenny::mermaid`]
/// labels it:
///
/// - Generator: the name given to [`Builder::new`](crate::Builder::new).
/// - Adapter: the adapter func's declared name, such as "versions", or
///   "T::f" for an associated fn. A func that isn't a fn item, such as a
///   closure, has no name, so it's "func@" and the file and line of the
///   Adapt call it was given to, as in "func@gen.rs:12".
/// - Mapper: the FileMapper's declared name, if it's a fn item. Any other,
///   such as a FileMapper made by [`bytes_mapper`](crate::bytes_mapper) or
///   [`tree_mapper`](crate::tree_mapper), is "@" and the file and line of
///   the Map call it was given to, as in "@gen.rs:30".
///
/// A Check is named for the operation that checked: the jenny's name for
/// Builder::new's check of the Files its func returned, and otherwise
/// "Pipeline", "Prefix", "Map" or "PrefixBy". [`prefix`](crate::prefix),
/// [`map`](crate::map), [`Builder::adapt`](crate::Builder::adapt) and
/// Builder::prefix_by each run their jennies as a Pipeline, so two of those
/// jennies that make a File at the same path fail a "Pipeline" check.
///
/// `in` and `out` hold each value as `&dyn Any`, which
/// [`downcast_ref`](https://doc.rust-lang.org/std/any/trait.Any.html#method.downcast_ref)
/// turns back into the type it is: the input type of the jenny or adapter
/// that made the call, the type an adapter converts to, or `File` for a
/// Mapper's `in`. They borrow the values for the observer's call alone: an
/// adapter's As, for one, are gone once the jennies it feeds have run.
/// `files` holds copies of the Files, which an observer may keep. A File's
/// content never changes in place, so nothing the run does afterwards
/// changes them; the copies of a [`Tree`](crate::Tree) share its value, as
/// clones of a Tree do.
#[derive(Clone, Debug)]
pub struct Call<'c> {
    pub kind: Kind,
    pub name: String,
    pub r#in: Vec<&'c dyn Any>,
    pub out: Vec<&'c dyn Any>,
    pub files: Files,
    pub err: Option<Error>,
}

impl Call<'_> {
    /// A Call of kind made by name, holding nothing else.
    pub(crate) fn of(kind: Kind, name: &str) -> Call<'static> {
        Call {
            kind,
            name: name.to_owned(),
            r#in: Vec::new(),
            out: Vec::new(),
            files: Files::default(),
            err: None,
        }
    }
}

/// The observer a run tells of each call it makes, if it has one. Go: obs,
/// a `func(Call)` that may be nil.
pub(crate) struct Obs<'o>(Option<&'o mut dyn FnMut(Call<'_>)>);

impl<'o> Obs<'o> {
    /// No observer. Go: a nil obs.
    pub(crate) fn none() -> Obs<'static> {
        Obs(None)
    }

    /// The observer f.
    pub(crate) fn of(f: &'o mut dyn FnMut(Call<'_>)) -> Obs<'o> {
        Obs(Some(f))
    }

    /// The same observer, to pass on to a run this one makes.
    pub(crate) fn reborrow(&mut self) -> Obs<'_> {
        match &mut self.0 {
            Some(f) => Obs(Some(&mut **f)),
            None => Obs(None),
        }
    }

    /// Whether there is an observer. Go: `obs != nil`.
    pub(crate) fn is_set(&self) -> bool {
        self.0.is_some()
    }

    /// tell tells the observer, if there is one, of the Call that make
    /// makes. Go: `if obs != nil { obs(c) }`.
    pub(crate) fn tell<'c>(&mut self, make: impl FnOnce() -> Call<'c>) {
        if let Some(f) = &mut self.0 {
            f(make());
        }
    }
}

impl<'a, I: 'a> Jenny<'a, I> {
    /// GenerateWith is [`Jenny::generate`], telling obs of each call the
    /// jenny makes as the call returns: each call of a generator func, an
    /// adapter func or a [`FileMapper`](crate::FileMapper), and each check
    /// of jenny's own that fails. See [`Call`] for what each holds.
    ///
    /// obs is called on the thread running generate_with, in the order the
    /// calls are made. A [`Kind::Check`] is reported after the calls whose
    /// results it checked. [`Builder::new`](crate::Builder::new) checks what
    /// its func returned for every input at once, so for a func that takes
    /// one input, its Check comes after the call for the last input. obs
    /// must not change, through interior mutability, an input or a Tree's
    /// value that a Call holds, and given one that doesn't, generate_with
    /// returns exactly what generate returns. A panic in obs propagates.
    ///
    /// obs is told of the calls the jenny's composition makes, and of
    /// nothing that happens inside them. A generator func that calls another
    /// jenny's generate runs that jenny unobserved, since generator funcs
    /// aren't given obs: obs is told of the generator func's call alone. A
    /// wrapper given to [`Jenny::with`] is observed as the jenny it returns.
    /// One that builds on its jenny with jenny's operations, such as map,
    /// prefix or [`Builder::prefix_by`](crate::Builder::prefix_by), is
    /// observed throughout. One that calls its jenny's generate inside a
    /// generator func hides that jenny's calls.
    ///
    /// Go's GenerateWith takes a nil obs to mean none, and is then Generate;
    /// here generate is the run without one.
    pub fn generate_with(&self, mut obs: impl FnMut(Call<'_>), r#in: &[I]) -> Result<Files, Error> {
        self.r#gen(Obs::of(&mut obs), r#in)
    }
}

/// checked tells obs of the error in r, a failure of a check of jenny's own
/// that the operation called name made, and returns r.
pub(crate) fn checked(obs: &mut Obs<'_>, name: &str, r: Result<(), Error>) -> Result<(), Error> {
    if let Err(err) = &r {
        obs.tell(|| Call {
            err: Some(err.clone()),
            ..Call::of(Kind::Check, name)
        });
    }
    r
}

/// anys returns each element of s as a `&dyn Any`.
pub(crate) fn anys<T: Any>(s: &[T]) -> Vec<&dyn Any> {
    s.iter().map(|v| v as &dyn Any).collect()
}
