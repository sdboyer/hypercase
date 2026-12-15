// Ported from github.com/sdboyer/hypercase/lift.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::archive::Name;
use crate::decl::{CorpusType, Error, Output};
use crate::suite::{FileRunFn, RegisteredLift, Ty, ValueRunFn, typed};
use crate::t::T;

/// A value lift: a test that makes, from each input of the type it
/// consumes, a corpus type or the product of another lift, a value of the
/// type it reaches, which the tests past it consume. It runs once per
/// input, for whichever case first needs its product, and its own case is
/// tested once, as every test's is. Its case's files go under
/// `out/<name>/`: error.txt when its run returns an error, stderr.txt when
/// it writes to [`T::stderr`], and each file it writes with
/// [`T::write_file`], such as a rendering of its product. Go: Lift.
///
/// ```
/// # use std::rc::Rc;
/// # use hypercase::archive::Name;
/// # use hypercase::Lift;
/// let count: Lift<String, usize> = Lift {
///     name: Name::new("count"),
///     description: "Counts the lines.".to_owned(),
///     outputs: Vec::new(),
///     run: Rc::new(|_t, input: &String| Ok(input.lines().count())),
/// };
/// ```
///
/// A lift has its run. Go's Register refuses one with no Run, "the lift
/// count has no Run"; here it doesn't compile:
///
/// ```compile_fail,E0063
/// # use hypercase::archive::Name;
/// # use hypercase::Lift;
/// let count: Lift<String, usize> = Lift {
///     name: Name::new("count"),
///     description: "Counts the lines.".to_owned(),
///     outputs: Vec::new(),
/// };
/// ```
pub struct Lift<In: 'static, Out: 'static> {
    /// The test's name, and that of its directory, `out/<name>/`. Lifts and
    /// suites share one name space.
    pub name: Name,
    /// What the lift does. It is required.
    pub description: String,
    /// The declarations of the case's files, error.txt, stderr.txt and
    /// those `run` writes with [`T::write_file`], as a suite declares its
    /// outputs, each with a description.
    pub outputs: Vec<Output>,
    /// Makes the product from the input. An error it returns means only
    /// that the input has no product: it is the case's error.txt, and every
    /// test past the lift is stopped there. Whether erring was right is the
    /// lift's own call, made through its T, as a suite's test makes it. A
    /// [`T::fatal`], or any other end of its run but a return, is a fault,
    /// as a panic is: the input has no product, and the lift's case fails.
    /// The tests that read its product get it by reference, read-only.
    pub run: LiftRunFn<In, Out>,
}

/// A value lift's function: [`Lift::run`].
pub type LiftRunFn<In, Out> = Rc<dyn Fn(&T, &In) -> Result<Out, Error>>;

/// A file lift: a lift whose product is files, the input view of the corpus
/// type `Out`. Its product is committed in the input's archive under
/// `via/<name>/`, laid out as the type's in/ would be:
/// `via/<name>/sheet/A1` is sheet/A1 in the view its readers get. A normal
/// run gives the tests past it the committed product, and an update the
/// product the lift makes. The files its run writes with
/// [`T::write_file`] are its case's, under `out/<name>/`, as a value
/// lift's are, and never part of the product. Go: FileLift.
///
/// ```
/// # use std::marker::PhantomData;
/// # use std::rc::Rc;
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{CorpusType, CorpusView};
/// # use hypercase::FileLift;
/// # struct Grid(CorpusView);
/// # impl CorpusType for Grid {
/// #     fn from_view(v: CorpusView) -> Grid { Grid(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let grid = jenny::r#for::<String>([])
///     .new("grid", |_: &String| -> Result<jenny::Files, jenny::Error> { Ok(jenny::Files::default()) });
/// let import: FileLift<String, Grid> = FileLift {
///     name: Name::new("import"),
///     description: "Makes a grid of the lines.".to_owned(),
///     outputs: Vec::new(),
///     product: Vec::new(),
///     run: Rc::new(move |t, input: &String| {
///         Ok(grid.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
///     }),
///     product_type: PhantomData,
/// };
/// ```
///
/// A file lift has its run, and its product is a corpus type. Go's
/// Register refuses one with no Run, "the file lift import has no Run",
/// and a value lift whose product is shaped as a corpus type is no file
/// lift; here neither compiles:
///
/// ```compile_fail,E0063
/// # use std::marker::PhantomData;
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{CorpusType, CorpusView};
/// # use hypercase::FileLift;
/// # struct Grid(CorpusView);
/// # impl CorpusType for Grid {
/// #     fn from_view(v: CorpusView) -> Grid { Grid(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let import: FileLift<String, Grid> = FileLift {
///     name: Name::new("import"),
///     description: "Makes a grid of the lines.".to_owned(),
///     outputs: Vec::new(),
///     product: Vec::new(),
///     product_type: PhantomData,
/// };
/// ```
///
/// ```compile_fail,E0277
/// # use std::marker::PhantomData;
/// # use std::rc::Rc;
/// # use hypercase::archive::Name;
/// # use hypercase::FileLift;
/// let import: FileLift<String, usize> = FileLift {
///     name: Name::new("import"),
///     description: "Makes a grid of the lines.".to_owned(),
///     outputs: Vec::new(),
///     product: Vec::new(),
///     run: Rc::new(|_t, _input: &String| Ok(jenny::Files::default())),
///     product_type: PhantomData,
/// };
/// ```
pub struct FileLift<In: 'static, Out: CorpusType> {
    /// The test's name, and that of its directory, `out/<name>/`, and of
    /// its product's, `via/<name>/`. Lifts and suites share one name space.
    pub name: Name,
    /// What the lift does. It is required.
    pub description: String,
    /// The declarations of the case's files, error.txt, stderr.txt and
    /// those `run` writes with [`T::write_file`], as a suite declares its
    /// outputs, each with a description.
    pub outputs: Vec<Output>,
    /// The declarations of the product's files, by their paths in its
    /// input view, as `outputs` declares the case's files: sheet/*. Each
    /// file is in a tree, a top-level directory of the view, and the tree
    /// params is reserved, as in every input view. A file no declaration
    /// matches fails the lift's case, and so does one that two match.
    pub product: Vec<Output>,
    /// Makes the product's files from the input, by their paths in its
    /// input view, through the jenny pipeline that makes them, which it
    /// calls with `generate_with(|c| t.calls(c), …)`: [`T::calls`] records
    /// each call the pipeline makes, and a run that returns a product with
    /// no call recorded, an empty one included, fails the lift's case. The
    /// framework validates the files as a jenny FS does, and a file it
    /// refuses fails the case. An error the run returns means only that the
    /// input has no product, as a value lift's does.
    pub run: FileLiftRunFn<In>,
    /// The corpus type the product is.
    pub product_type: PhantomData<fn() -> Out>,
}

/// A file lift's function: [`FileLift::run`].
pub type FileLiftRunFn<In> = Rc<dyn Fn(&T, &In) -> Result<jenny::Files, Error>>;

impl<In: 'static, Out: 'static> Lift<In, Out> {
    /// The lift's registered form, which its registration owns or only
    /// uses. Go: Lift.lift.
    pub(crate) fn lift(self) -> RegisteredLift {
        let run = self.run;
        RegisteredLift {
            name: self.name.as_str().to_owned(),
            description: self.description,
            outputs: self.outputs,
            input: Ty::of::<In>(),
            output: Ty::of::<Out>(),
            owned: false,
            run: Some(Rc::new(move |t: &T, input: &dyn Any| {
                let out = run(t, typed::<In>(input))?;
                Ok(Rc::new(out) as Rc<dyn Any>)
            }) as ValueRunFn),
            file: false,
            files: None,
            product: Vec::new(),
        }
    }
}

impl<In: 'static, Out: CorpusType> FileLift<In, Out> {
    /// The lift's registered form, which its registration owns or only
    /// uses. Go: FileLift.lift.
    pub(crate) fn lift(self) -> RegisteredLift {
        let run = self.run;
        RegisteredLift {
            name: self.name.as_str().to_owned(),
            description: self.description,
            outputs: self.outputs,
            input: Ty::of::<In>(),
            output: Ty::of::<Out>(),
            owned: false,
            run: None,
            file: true,
            files: Some(
                Rc::new(move |t: &T, input: &dyn Any| run(t, typed::<In>(input))) as FileRunFn,
            ),
            product: self.product,
        }
    }
}
