// Ported from github.com/sdboyer/jenny/tree.go (0b7b485).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{Any, TypeId, type_name};
use std::fmt;
use std::sync::Arc;

use crate::Error;
use crate::file::{File, Meta};
use crate::fs::{FileMapper, jennystack};
use crate::jenny::NamedJenny;

/// A func that renders a T to bytes.
type RenderFn<T> = Arc<dyn Fn(&T) -> Result<Vec<u8>, Error> + Send + Sync>;

/// Tree is a File whose content is a value of type T, such as a syntax
/// tree, which a render func turns into bytes.
///
/// A Tree lets [`FileMapper`]s work on the value rather than on bytes (see
/// [`tree_mapper`]). It holds only the value, never a rendered copy that
/// could go stale. It's rendered only when bytes are needed: when a
/// [`bytes_mapper`](crate::bytes_mapper) maps it, when it's added to an
/// [`FS`](crate::FS), or when render is called.
///
/// T can be any value that render turns into bytes: a tree from an AST
/// crate rendered by its printer, such as CUE's syntax rendered by its
/// formatter, or a type of your own. jenny never parses, formats or
/// inspects the value; formatting is whatever render does.
///
/// Work on the tree must come before work on the bytes. A BytesMapper turns
/// a Tree into [`Bytes`](crate::Bytes), so a TreeMapper for it after the
/// BytesMapper reports an error rather than finding no Tree.
///
/// Clones of a Tree share its value and its render func.
pub struct Tree<T> {
    pub(crate) meta: Meta,

    value: Arc<T>,
    render: RenderFn<T>,
}

impl<T> Clone for Tree<T> {
    fn clone(&self) -> Self {
        Tree {
            meta: self.meta.clone(),
            value: self.value.clone(),
            render: self.render.clone(),
        }
    }
}

/// NewTree returns a [`Tree`] at path, holding value, that render turns
/// into bytes.
///
/// Go's render func may be nil, which [`Tree::validate`] reports; a Rust
/// Tree always has one.
pub fn new_tree<T: Send + Sync + 'static>(
    path: impl Into<String>,
    value: T,
    render: impl Fn(&T) -> Result<Vec<u8>, Error> + Send + Sync + 'static,
    from: &[Arc<dyn NamedJenny>],
) -> Tree<T> {
    Tree {
        meta: Meta {
            path: path.into(),
            from: from.to_vec(),
        },
        value: Arc::new(value),
        render: Arc::new(render),
    }
}

impl<T> Tree<T> {
    /// Value returns the value the Tree holds.
    pub fn value(&self) -> &T {
        &self.value
    }

    /// Render implements [`File::render`] by calling the Tree's render func
    /// on its value.
    pub fn render(&self) -> Result<Vec<u8>, Error> {
        (self.render)(&self.value)
    }

    /// Validate implements [`File::validate`]. Go's also requires a render
    /// func, which a Rust Tree always has.
    pub fn validate(&self) -> Result<(), Error> {
        self.meta.validate()
    }

    /// Path implements [`File::path`].
    pub fn path(&self) -> &str {
        &self.meta.path
    }

    /// From implements [`File::from`].
    #[allow(clippy::wrong_self_convention)] // Go: From
    pub fn from(&self) -> &[Arc<dyn NamedJenny>] {
        &self.meta.from
    }

    /// FromString implements [`File::from_string`].
    #[allow(clippy::wrong_self_convention)] // Go: FromString
    pub fn from_string(&self) -> String {
        jennystack(&self.meta.from)
    }

    /// The Tree with value in place of its own.
    fn with_value(&self, value: T) -> Tree<T> {
        Tree {
            meta: self.meta.clone(),
            value: Arc::new(value),
            render: self.render.clone(),
        }
    }
}

impl<T> fmt::Debug for Tree<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tree")
            .field("type", &type_name::<T>())
            .field("path", &self.meta.path)
            .field("from", &jennystack(&self.meta.from))
            .finish_non_exhaustive()
    }
}

/// The type of a [`Tree`], recorded by [`Bytes`](crate::Bytes) rendered from
/// one. Go: the reflect.Type of a Tree[T].
#[derive(Clone, Copy, Debug)]
pub(crate) struct TreeType {
    id: TypeId,
    elem: &'static str,
}

impl TreeType {
    pub(crate) fn of<T: 'static>() -> TreeType {
        TreeType {
            id: TypeId::of::<T>(),
            elem: type_name::<T>(),
        }
    }
}

impl PartialEq for TreeType {
    fn eq(&self, other: &TreeType) -> bool {
        self.id == other.id
    }
}

/// The type's name, as Go's `%v` prints a reflect.Type: here
/// `jenny::Tree<T>`, with T as [`std::any::type_name`] gives it.
impl fmt::Display for TreeType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "jenny::Tree<{}>", self.elem)
    }
}

/// A [`Tree`] of any T, as a [`File`] holds one.
pub(crate) trait ErasedTree: Send + Sync {
    fn meta(&self) -> &Meta;
    fn with_meta(&self, meta: Meta) -> Arc<dyn ErasedTree>;
    fn render(&self) -> Result<Vec<u8>, Error>;
    fn validate(&self) -> Result<(), Error>;
    fn tree_type(&self) -> TreeType;
    fn as_any(&self) -> &dyn Any;
}

impl<T: Send + Sync + 'static> ErasedTree for Tree<T> {
    fn meta(&self) -> &Meta {
        &self.meta
    }

    fn with_meta(&self, meta: Meta) -> Arc<dyn ErasedTree> {
        Arc::new(Tree {
            meta,
            value: self.value.clone(),
            render: self.render.clone(),
        })
    }

    fn render(&self) -> Result<Vec<u8>, Error> {
        Tree::render(self)
    }

    fn validate(&self) -> Result<(), Error> {
        Tree::validate(self)
    }

    fn tree_type(&self) -> TreeType {
        TreeType::of::<T>()
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// TreeMapper returns a [`FileMapper`] that passes the value of every
/// `Tree<T>` through fn, and makes a Tree of the value fn returns. Every
/// other File, including a Tree of a different type, passes through
/// unchanged.
///
/// A file that a [`bytes_mapper`](crate::bytes_mapper) rendered from a
/// `Tree<T>` is an error: the tree work was meant for it, but ran after
/// byte work had already turned it into [`Bytes`](crate::Bytes). Put
/// TreeMappers before BytesMappers.
///
/// fn returns a new value; it is given the old one by reference. The value
/// isn't copied as a Tree passes through jennies, so if T holds a value
/// with interior mutability, a change through it also changes every other
/// File holding that value, such as one a generator func cached, or the
/// input to an earlier Map.
pub fn tree_mapper<'a, T: Send + Sync + 'static>(
    r#fn: impl Fn(&File, &T) -> Result<T, Error> + Send + Sync + 'a,
) -> FileMapper<'a> {
    FileMapper::new(move |f: File| {
        let Some(t) = f.as_tree::<T>() else {
            if let Some(b) = f.as_bytes() {
                if let Some(rendered_from) = b.rendered_from {
                    if rendered_from == TreeType::of::<T>() {
                        return Err(Error::new(format!(
                            "{} was rendered from a {rendered_from} by a BytesMapper before this TreeMapper ran: tree mappers must come before byte mappers",
                            f.path(),
                        )));
                    }
                }
            }
            return Ok(f);
        };
        let v = r#fn(&f, t.value())?;
        Ok(t.with_value(v).into())
    })
}
