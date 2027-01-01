// Ported from github.com/sdboyer/hypercase/lift.go (38d7609).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::Any;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::Arc;

use crate::archive::Name;
use crate::decl::{CorpusType, Error, Output};
use crate::suite::{FileRunFn, RegisteredMorphism, Ty, ValueRunFn, typed};
use crate::t::T;

/// A value morphism: a test that makes, from each input of the type it
/// consumes, a corpus type or the product of another morphism, a value of the
/// type it reaches, which the tests past it consume. It runs once per input,
/// for whichever hypercase first needs its product, and its own hypercase is tested once,
/// as every test's is. Its hypercase's files go under `out/<name>/<lang>/`:
/// error.txt when its run returns an error, stderr.txt when it writes to
/// [`T::stderr`], and each file it writes with [`T::write_file`], such as a
/// rendering of its product. Go: Morphism.
///
/// ```
/// # use std::sync::Arc;
/// # use hypercase::archive::Name;
/// # use hypercase::Morphism;
/// let count: Morphism<String, usize> = Morphism {
///     name: Name::new("count"),
///     description: "Counts the lines.".to_owned(),
///     outputs: Vec::new(),
///     run: Arc::new(|_t, input: &String| Ok(input.lines().count())),
/// };
/// ```
///
/// A morphism has its run. Go's Register refuses one with no Run, "the
/// morphism count has no Run"; here it doesn't compile:
///
/// ```compile_fail,E0063
/// # use hypercase::archive::Name;
/// # use hypercase::Morphism;
/// let count: Morphism<String, usize> = Morphism {
///     name: Name::new("count"),
///     description: "Counts the lines.".to_owned(),
///     outputs: Vec::new(),
/// };
/// ```
pub struct Morphism<In: 'static, Out: 'static> {
    /// The test's name, and that of its directory, `out/<name>/<lang>/`.
    /// Morphisms and suites share one name space.
    pub name: Name,
    /// What the morphism does. It is required.
    pub description: String,
    /// The declarations of the hypercase's files, error.txt, stderr.txt and
    /// those `run` writes with [`T::write_file`], as a suite declares its
    /// outputs, each with a description.
    pub outputs: Vec<Output>,
    /// Makes the product from the input. An error it returns means only that
    /// the input has no product: it is the hypercase's error.txt, and every
    /// test past the morphism is stopped there. Whether erring was right is the
    /// morphism's own call, made through its T, as a suite's test makes it. A
    /// [`decl::InputFault`](crate::decl::InputFault) says instead that the
    /// input can't be judged at all, which fails the hypercase. A [`T::fatal`],
    /// or any other end of its run but a return, is a fault, as a panic is: the
    /// input has no product, and the morphism's hypercase fails. The tests that
    /// read its product get it by reference, read-only.
    pub run: MorphismRunFn<In, Out>,
}

/// A value morphism's function: [`Morphism::run`].
pub type MorphismRunFn<In, Out> = Arc<dyn Fn(&T, &In) -> Result<Out, Error> + Send + Sync>;

/// A file morphism: a morphism whose product is files, the input view of the
/// corpus type `Out`. Its product is committed in the input's archive under
/// `via/<name>/<lang>/`, laid out as the type's in/ would be:
/// `via/<name>/<lang>/sheet/A1` is sheet/A1 in the view its readers get. A
/// normal run gives the tests past it the committed product, and an update the
/// product the morphism makes. The files its run writes with [`T::write_file`]
/// are its hypercase's, under `out/<name>/<lang>/`, as a value morphism's are, and
/// never part of the product. Go: FileMorphism.
///
/// ```
/// # use std::marker::PhantomData;
/// # use std::sync::Arc;
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{CorpusType, CorpusView};
/// # use hypercase::FileMorphism;
/// # struct Grid(CorpusView);
/// # impl CorpusType for Grid {
/// #     fn from_view(v: CorpusView) -> Grid { Grid(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let grid = jenny::r#for::<String>([])
///     .new("grid", |_: &String| -> Result<jenny::Files, jenny::Error> { Ok(jenny::Files::default()) });
/// let import: FileMorphism<String, Grid> = FileMorphism {
///     name: Name::new("import"),
///     description: "Makes a grid of the lines.".to_owned(),
///     outputs: Vec::new(),
///     product: Vec::new(),
///     run: Arc::new(move |t, input: &String| {
///         Ok(grid.generate_with(|c| t.calls(c), std::slice::from_ref(input))?)
///     }),
///     product_type: PhantomData,
/// };
/// ```
///
/// A file morphism has its run, and its product is a corpus type. Go's
/// Register refuses one with no Run, "the file morphism import has no
/// Run", and a value morphism whose product is shaped as a corpus type is
/// no file morphism; here neither compiles:
///
/// ```compile_fail,E0063
/// # use std::marker::PhantomData;
/// # use hypercase::archive::{Name, View};
/// # use hypercase::decl::{CorpusType, CorpusView};
/// # use hypercase::FileMorphism;
/// # struct Grid(CorpusView);
/// # impl CorpusType for Grid {
/// #     fn from_view(v: CorpusView) -> Grid { Grid(v) }
/// #     fn view(&self) -> &View { self.0.view() }
/// # }
/// let import: FileMorphism<String, Grid> = FileMorphism {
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
/// # use std::sync::Arc;
/// # use hypercase::archive::Name;
/// # use hypercase::FileMorphism;
/// let import: FileMorphism<String, usize> = FileMorphism {
///     name: Name::new("import"),
///     description: "Makes a grid of the lines.".to_owned(),
///     outputs: Vec::new(),
///     product: Vec::new(),
///     run: Arc::new(|_t, _input: &String| Ok(jenny::Files::default())),
///     product_type: PhantomData,
/// };
/// ```
pub struct FileMorphism<In: 'static, Out: CorpusType> {
    /// The test's name, and that of its directory, `out/<name>/<lang>/`, and of
    /// its product's, `via/<name>/<lang>/`. Morphisms and suites share one
    /// name space.
    pub name: Name,
    /// What the morphism does. It is required.
    pub description: String,
    /// The declarations of the hypercase's files, error.txt, stderr.txt and
    /// those `run` writes with [`T::write_file`], as a suite declares its
    /// outputs, each with a description.
    pub outputs: Vec<Output>,
    /// The declarations of the product's files, by their paths in its
    /// input view, as `outputs` declares the hypercase's files: sheet/*. Each
    /// file is in a tree, a top-level directory of the view, and the tree
    /// params is reserved, as in every input view. A file no declaration
    /// matches fails the morphism's hypercase, and so does one that two match.
    pub product: Vec<Output>,
    /// Makes the product's files from the input, by their paths in its
    /// input view, through the jenny pipeline that makes them, which it
    /// calls with `generate_with(|c| t.calls(c), …)`: [`T::calls`] records
    /// each call the pipeline makes, and a run that returns a product with
    /// no call recorded, an empty one included, fails the morphism's hypercase.
    /// The framework validates the files as a jenny FS does, and a file it
    /// refuses fails the hypercase. An error the run returns means only that the
    /// input has no product, as a value morphism's does.
    pub run: FileMorphismRunFn<In>,
    /// The corpus type the product is.
    pub product_type: PhantomData<fn() -> Out>,
}

/// A file morphism's function: [`FileMorphism::run`].
pub type FileMorphismRunFn<In> = Arc<dyn Fn(&T, &In) -> Result<jenny::Files, Error> + Send + Sync>;

impl<In: 'static, Out: 'static> Morphism<In, Out> {
    /// The morphism's registered form, which its registration owns or only
    /// uses. Go: Morphism.morphism.
    pub(crate) fn morphism(self) -> RegisteredMorphism {
        let run = self.run;
        RegisteredMorphism {
            name: self.name.as_str().to_owned(),
            description: self.description,
            outputs: self.outputs,
            input: Ty::of::<In>(),
            output: Ty::of::<Out>(),
            owned: false,
            run: Some(Arc::new(move |t: &T, input: &dyn Any| {
                let out = run(t, typed::<In>(input))?;
                Ok(Rc::new(out) as Rc<dyn Any>)
            }) as ValueRunFn),
            file: false,
            files: None,
            product: Vec::new(),
        }
    }
}

impl<In: 'static, Out: CorpusType> FileMorphism<In, Out> {
    /// The morphism's registered form, which its registration owns or only
    /// uses. Go: FileMorphism.morphism.
    pub(crate) fn morphism(self) -> RegisteredMorphism {
        let run = self.run;
        RegisteredMorphism {
            name: self.name.as_str().to_owned(),
            description: self.description,
            outputs: self.outputs,
            input: Ty::of::<In>(),
            output: Ty::of::<Out>(),
            owned: false,
            run: None,
            file: true,
            files: Some(
                Arc::new(move |t: &T, input: &dyn Any| run(t, typed::<In>(input))) as FileRunFn,
            ),
            product: self.product,
        }
    }
}
