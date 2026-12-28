// Ported from github.com/sdboyer/jenny/jenny.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, type_name};
use std::panic::Location;
use std::slice;
use std::sync::Arc;

use crate::Error;
use crate::describe::{Node, Op, decorates, func_symbol, node};
use crate::file::{File, Files, prefixer};
use crate::fs::{FS, FileMapper, jennystack, new_fs};
use crate::mermaid::mapper_name;
use crate::observe::{Call, Kind, Obs, anys, checked};
use crate::quote::quote;
use crate::shape::{ManyToMany, ManyToOne, OneToMany, OneToOne};

pub use ctor::Jenny;

/// The one place a [`Jenny`] is constructed, so that every Jenny's run func
/// has the shape [`new_jenny`] gives it. The module holds the type, its
/// constructor, its zero value, the two methods that read its run func and
/// the one that reads how it was composed.
mod ctor {
    use std::sync::Arc;

    use crate::Error;
    use crate::describe::Node;
    use crate::file::Files;
    use crate::observe::Obs;

    /// A jenny's run func, over one or more inputs. It tells the observer,
    /// if there is one, of each call it makes, and every operation passes
    /// the observer on to the jennies it runs.
    type Run<'a, I> = Arc<dyn Fn(Obs<'_>, &[I]) -> Result<Files, Error> + Send + Sync + 'a>;

    /// A Jenny is a single code generator, or a composition of them, that
    /// takes inputs of type I and produces [`Files`].
    ///
    /// Jennies are made from a [`GenFunc`](crate::GenFunc) with
    /// [`Builder::new`](crate::Builder::new), combined with
    /// [`pipeline`](crate::pipeline), adapted to another input type with
    /// [`Builder::adapt`](crate::Builder::adapt), and decorated with
    /// [`Jenny::prefix`], [`Jenny::map`] and [`Jenny::with`]. Whatever the
    /// arity of the GenFunc it was made from, every Jenny is used the same
    /// way.
    ///
    /// A Jenny is never invoked with zero inputs; it generates nothing
    /// instead.
    ///
    /// The default Jenny, Go's zero value, generates nothing.
    ///
    /// A Jenny borrows for `'a` whatever its generator funcs capture, and is
    /// cheap to clone: clones share the funcs.
    pub struct Jenny<'a, I> {
        run: Option<Run<'a, I>>,
        desc: Option<Arc<Node>>,
    }

    /// newJenny is the only place a Jenny is constructed. desc records how
    /// it was composed.
    pub(crate) fn new_jenny<'a, I>(
        run: impl Fn(Obs<'_>, &[I]) -> Result<Files, Error> + Send + Sync + 'a,
        desc: Node,
    ) -> Jenny<'a, I> {
        Jenny {
            run: Some(Arc::new(run)),
            desc: Some(Arc::new(desc)),
        }
    }

    impl<I> Default for Jenny<'_, I> {
        fn default() -> Self {
            Jenny {
                run: None,
                desc: None,
            }
        }
    }

    impl<I> Clone for Jenny<'_, I> {
        fn clone(&self) -> Self {
            Jenny {
                run: self.run.clone(),
                desc: self.desc.clone(),
            }
        }
    }

    impl<I> Jenny<'_, I> {
        pub(crate) fn r#gen(&self, obs: Obs<'_>, r#in: &[I]) -> Result<Files, Error> {
            match &self.run {
                Some(run) if !r#in.is_empty() => run(obs, r#in),
                _ => Ok(Files::default()),
            }
        }

        /// Whether the Jenny is the zero Jenny, [`Jenny::default`]: true
        /// exactly when every field holds Go's zero value, as Go's
        /// `reflect.Value.IsZero` reports of a Jenny. A Go caller asks it
        /// to tell a Jenny that was given from one that wasn't, so this
        /// stands in for it. Every Jenny made any other way, a decorated or
        /// piped zero Jenny among them, is not zero, as in Go.
        pub fn is_zero(&self) -> bool {
            self.run.is_none()
        }

        /// The node recording how the Jenny was composed: None for the zero
        /// Jenny. Go: the desc field, which [`Jenny::describe`] reads.
        pub(crate) fn desc(&self) -> Option<&Arc<Node>> {
            self.desc.as_ref()
        }
    }
}

pub(crate) use ctor::new_jenny;

/// The shapes of the generator funcs from which [`Builder::new`] makes a
/// jenny. Shared with the adapter funcs of [`Builder::adapt`].
mod sealed {
    use crate::Error;

    /// A func of one input.
    pub type OneIn<'a, I, O> = Box<dyn Fn(&I) -> Result<O, Error> + Send + Sync + 'a>;

    /// A func of many inputs.
    pub type ManyIn<'a, I, O> = Box<dyn Fn(&[I]) -> Result<O, Error> + Send + Sync + 'a>;

    /// A func of one of the four shapes, with output O1 for one output and
    /// OM for many.
    pub enum Shape<'a, I, O1, OM> {
        OneToOne(OneIn<'a, I, O1>),
        OneToMany(OneIn<'a, I, OM>),
        ManyToOne(ManyIn<'a, I, O1>),
        ManyToMany(ManyIn<'a, I, OM>),
    }
}

pub(crate) use sealed::Shape;

/// GenFunc is the set of generator func signatures from which a [`Jenny`]
/// can be made: one or many inputs in, one or many [`File`]s out.
///
/// | Go                         | Rust                                       |
/// |----------------------------|--------------------------------------------|
/// | `func(I) (File, error)`    | `Fn(&I) -> Result<Option<File>, Error>`   |
/// | `func(I) (Files, error)`   | `Fn(&I) -> Result<Files, Error>`          |
/// | `func(...I) (File, error)` | `Fn(&[I]) -> Result<Option<File>, Error>` |
/// | `func(...I) (Files, error)`| `Fn(&[I]) -> Result<Files, Error>`        |
///
/// A generator func returns `None` or an empty Files to indicate it had
/// nothing to generate for its input(s). Generator funcs do not need to set
/// [`File::from`]; it is set for them.
///
/// S is one of the markers in [`shape`](crate::shape), which the compiler
/// infers from the func's signature; it is never written. A closure's
/// parameter must be annotated with its type (`|t: &Type| ...`), since
/// GenFunc is not itself an `Fn` bound.
///
/// GenFunc is sealed: it is implemented only for funcs of the four shapes.
pub trait GenFunc<'a, I, S> {
    #[doc(hidden)]
    fn into_shape(self) -> Shape<'a, I, Option<File>, Files>;
}

impl<'a, I, F> GenFunc<'a, I, OneToOne> for F
where
    F: Fn(&I) -> Result<Option<File>, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, I, Option<File>, Files> {
        Shape::OneToOne(Box::new(self))
    }
}

impl<'a, I, F> GenFunc<'a, I, OneToMany> for F
where
    F: Fn(&I) -> Result<Files, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, I, Option<File>, Files> {
        Shape::OneToMany(Box::new(self))
    }
}

impl<'a, I, F> GenFunc<'a, I, ManyToOne> for F
where
    F: Fn(&[I]) -> Result<Option<File>, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, I, Option<File>, Files> {
        Shape::ManyToOne(Box::new(self))
    }
}

impl<'a, I, F> GenFunc<'a, I, ManyToMany> for F
where
    F: Fn(&[I]) -> Result<Files, Error> + Send + Sync + 'a,
{
    fn into_shape(self) -> Shape<'a, I, Option<File>, Files> {
        Shape::ManyToMany(Box::new(self))
    }
}

impl<'a, I: 'a> Jenny<'a, I> {
    /// Generate runs the jenny over the provided inputs and returns the
    /// resulting Files, which are guaranteed to meet the invariants of
    /// [`Files::validate`]. [`Jenny::generate_with`] does the same, and
    /// reports each call the jenny makes.
    pub fn generate(&self, r#in: &[I]) -> Result<Files, Error> {
        self.r#gen(Obs::none(), r#in)
    }

    /// GenerateFS is like [`Jenny::generate`], but returns the results as an
    /// [`FS`].
    pub fn generate_fs(&self, r#in: &[I]) -> Result<FS, Error> {
        let fl = self.generate(r#in)?;
        let mut jfs = new_fs();
        jfs.add(&fl)?;
        Ok(jfs)
    }

    /// Prefix returns a jenny that prepends dir to the path of every File
    /// the receiver generates.
    pub fn prefix(self, dir: &str) -> Jenny<'a, I> {
        let mut n = decorates(Op::Prefix, &self);
        n.dir = dir.to_owned();
        let dir = dir.to_owned();
        new_jenny(
            move |mut obs: Obs<'_>, r#in: &[I]| {
                let fl = self.r#gen(obs.reborrow(), r#in)?;
                let out: Files = fl
                    .into_iter()
                    .map(|f| f.with_path(prefixer(&dir)))
                    .collect();
                checked(&mut obs, "Prefix", out.validate())?;
                Ok(out)
            },
            n,
        )
    }

    /// Map returns a jenny that passes every File the receiver generates
    /// through fm.
    #[track_caller]
    pub fn map(self, fm: impl Into<FileMapper<'a>>) -> Jenny<'a, I> {
        let mut n = decorates(Op::Map, &self);
        n.r#fn = func_symbol(&fm, Location::caller());
        let name = mapper_name(&n.r#fn);
        let fm = fm.into();
        new_jenny(
            move |mut obs: Obs<'_>, r#in: &[I]| {
                let fl = self.r#gen(obs.reborrow(), r#in)?;
                let out = map_files(obs.reborrow(), &name, fl, &fm)?;
                checked(&mut obs, "Map", out.validate())?;
                Ok(out)
            },
            n,
        )
    }

    /// With applies each of the provided wrappers to the receiver, in order.
    /// It is the hook for wrappers defined outside this crate.
    ///
    /// Wrappers of different types are passed boxed, as
    /// `Box<dyn FnOnce(Jenny<'a, I>) -> Jenny<'a, I>>`.
    ///
    /// The jenny that With returns runs the jenny the last wrapper returns.
    /// It is a Jenny of its own, so that [`Jenny::mermaid`] can draw each
    /// wrapper: even a wrapped zero Jenny is not zero.
    #[track_caller]
    pub fn with<W>(self, wrappers: impl IntoIterator<Item = W>) -> Jenny<'a, I>
    where
        W: FnOnce(Jenny<'a, I>) -> Jenny<'a, I>,
    {
        let site = Location::caller();
        let mut j = self;
        for w in wrappers {
            let sym = func_symbol(&w, site);
            let wrapped = w(j);
            let mut n = decorates(Op::With, &wrapped);
            n.r#fn = sym;
            // Go keeps the run func of the jenny w returns, which may be
            // nil; this one runs it, which generates the same.
            j = new_jenny(move |obs: Obs<'_>, r#in: &[I]| wrapped.r#gen(obs, r#in), n);
        }
        j
    }
}

/// mapFiles passes each File through fm, telling obs of each call as a
/// Mapper called name. Go's FileMapper can return a nil File, which fails
/// Map's check; a [`FileMapper`] always returns a File.
pub(crate) fn map_files(
    mut obs: Obs<'_>,
    name: &str,
    fl: Files,
    fm: &FileMapper<'_>,
) -> Result<Files, Error> {
    let mut out = Files(Vec::with_capacity(fl.len()));
    for f in fl {
        let (path, from) = (f.path().to_owned(), f.from().to_vec());
        // fm takes f, so the observer is told of a copy.
        let given = obs.is_set().then(|| f.clone());
        let r = fm.call(f);
        if let Some(given) = &given {
            obs.tell(|| Call {
                r#in: vec![given as &dyn Any],
                files: r.iter().cloned().collect(),
                err: r.as_ref().err().cloned(),
                ..Call::of(Kind::Mapper, name)
            });
        }
        match r {
            Ok(nf) => out.push(nf),
            Err(err) => {
                return Err(Error::wrap(
                    format!(
                        "postprocessing of {path} from {} failed: {err}",
                        jennystack(&from)
                    ),
                    err,
                ));
            }
        }
    }
    Ok(out)
}

/// A func that derives a human-readable name for an input.
type InputNameFn<'a, I> = Arc<dyn Fn(&I) -> String + Send + Sync + 'a>;

/// Builder makes jennies that take inputs of type I. Create one with
/// [`for`](fn@crate::for).
pub struct Builder<'a, I> {
    pub(crate) input_name: Option<InputNameFn<'a, I>>,
}

impl<I> Clone for Builder<'_, I> {
    fn clone(&self) -> Self {
        Builder {
            input_name: self.input_name.clone(),
        }
    }
}

/// A func that configures a [`Builder`].
type OptionFn<'a, I> = Box<dyn FnOnce(&mut Builder<'a, I>) + 'a>;

/// BuilderOption configures a [`Builder`]. Go: Option.
pub struct BuilderOption<'a, I>(OptionFn<'a, I>);

/// InputName sets a func that derives a human-readable name for an input.
/// When set, errors from single-input jennies made by the Builder identify
/// the input that caused them.
pub fn input_name<'a, I: 'a>(
    r#fn: impl Fn(&I) -> String + Send + Sync + 'a,
) -> BuilderOption<'a, I> {
    let r#fn: InputNameFn<'a, I> = Arc::new(r#fn);
    BuilderOption(Box::new(move |b: &mut Builder<'a, I>| {
        b.input_name = Some(r#fn);
    }))
}

/// For returns a Builder for jennies that take inputs of type I.
pub fn r#for<'a, I>(opts: impl IntoIterator<Item = BuilderOption<'a, I>>) -> Builder<'a, I> {
    let mut b = Builder { input_name: None };
    for opt in opts {
        (opt.0)(&mut b);
    }
    b
}

impl<'a, I: 'static> Builder<'a, I> {
    /// each turns a single-input func into a many-input func, calling fn
    /// once per input and labeling errors with the input's name.
    pub(crate) fn each(
        &self,
        r#fn: impl Fn(Obs<'_>, &I) -> Result<Files, Error> + Send + Sync + 'a,
    ) -> impl Fn(Obs<'_>, &[I]) -> Result<Files, Error> + Send + Sync + 'a {
        let input_name = self.input_name.clone();
        move |mut obs: Obs<'_>, r#in: &[I]| {
            let mut all = Files::default();
            let mut errs = Vec::new();
            for item in r#in {
                match r#fn(obs.reborrow(), item) {
                    Ok(fl) => all.extend(fl),
                    Err(mut err) => {
                        if let Some(input_name) = &input_name {
                            err = Error::wrap(
                                format!("{err} for input {}", quote(&input_name(item))),
                                err,
                            );
                        }
                        errs.push(err);
                    }
                }
            }
            match Error::join(errs) {
                Some(err) => Err(err),
                None => Ok(all),
            }
        }
    }

    /// New makes a named Jenny from a generator func of any [`GenFunc`]
    /// arity.
    ///
    /// The name identifies the jenny in errors and in the [`File::from`] of
    /// every File it generates.
    ///
    /// # Panics
    ///
    /// New panics if name is empty.
    #[allow(clippy::new_ret_no_self)] // Go: New, which makes a Jenny
    #[track_caller]
    pub fn new<F, S>(&self, name: &str, r#fn: F) -> Jenny<'a, I>
    where
        F: GenFunc<'a, I, S>,
    {
        if name.is_empty() {
            panic!("jenny: New requires a non-empty name");
        }
        let nj: Arc<dyn NamedJenny> = Arc::new(Name(name.to_owned()));
        let generated = generated(nj);

        let mut n = Node {
            name: name.to_owned(),
            r#fn: func_symbol(&r#fn, Location::caller()),
            ..node(Op::New, type_name::<I>())
        };
        let run: BoxedRun<'a, I> = match r#fn.into_shape() {
            Shape::OneToOne(f) => {
                Box::new(self.each(move |obs, r#in: &I| {
                    generated(obs, slice::from_ref(r#in), single(f(r#in)))
                }))
            }
            Shape::OneToMany(f) => {
                n.many_out = true;
                Box::new(
                    self.each(move |obs, r#in: &I| generated(obs, slice::from_ref(r#in), f(r#in))),
                )
            }
            Shape::ManyToOne(f) => {
                n.many_in = true;
                Box::new(move |obs: Obs<'_>, r#in: &[I]| generated(obs, r#in, single(f(r#in))))
            }
            Shape::ManyToMany(f) => {
                (n.many_in, n.many_out) = (true, true);
                Box::new(move |obs: Obs<'_>, r#in: &[I]| generated(obs, r#in, f(r#in)))
            }
        };

        let name = name.to_owned();
        new_jenny(
            move |mut obs: Obs<'_>, r#in: &[I]| {
                let fl = run(obs.reborrow(), r#in)?;
                if let Err(err) = checked(&mut obs, &name, fl.validate()) {
                    return Err(Error::wrap(
                        format!("{name} returned invalid Files: {err}"),
                        err,
                    ));
                }
                Ok(fl)
            },
            n,
        )
    }
}

/// A jenny's run func, boxed.
type BoxedRun<'a, I> = Box<dyn Fn(Obs<'_>, &[I]) -> Result<Files, Error> + Send + Sync + 'a>;

/// generated returns a func that takes what a call of the generator func of
/// the jenny nj returned when given in: it stamps the Files with nj, tells
/// obs of the call, and names the jenny in the error.
fn generated<I: 'static>(
    nj: Arc<dyn NamedJenny>,
) -> impl Fn(Obs<'_>, &[I], Result<Files, Error>) -> Result<Files, Error> + Send + Sync {
    move |mut obs: Obs<'_>, r#in: &[I], r: Result<Files, Error>| {
        // Stamp each file. A gen func may return Files it holds on to (e.g.
        // a cache); it returns a copy of them, which the stamp is added to.
        let r = r.map(|fl| -> Files { fl.into_iter().map(|f| f.stamped(nj.clone())).collect() });
        let name = nj.jenny_name();
        obs.tell(|| Call {
            r#in: anys(r#in),
            files: r.as_ref().cloned().unwrap_or_default(),
            err: r.as_ref().err().cloned(),
            ..Call::of(Kind::Generator, &name)
        });
        r.map_err(|err| Error::wrap(format!("{name}: {err}"), err))
    }
}

fn single(r: Result<Option<File>, Error>) -> Result<Files, Error> {
    match r? {
        None => Ok(Files::default()),
        Some(f) => Ok(Files(vec![f])),
    }
}

/// NamedJenny is a named element of a [`File::from`] stack.
pub trait NamedJenny: Send + Sync {
    /// Go: JennyName.
    fn jenny_name(&self) -> String;
}

/// The name of a jenny made by [`Builder::new`]. Go: namedJenny.
struct Name(String);

impl NamedJenny for Name {
    fn jenny_name(&self) -> String {
        self.0.clone()
    }
}
