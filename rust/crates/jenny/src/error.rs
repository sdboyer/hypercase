// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The error type of jenny, which hypercase shares: a generator func
//! returns one, and so do the jennies, converters and suites built on them,
//! so that an error passes between the two crates unchanged.
//!
//! An [`Error`] is a message, an error of a type of its own (an
//! [`std::io::Error`], or a type such as [`DriftError`](crate::DriftError)
//! that a caller looks for with [`Error::find`]), a message about an error
//! it wraps, or several errors at once. Its text is the message alone: a
//! wrapping error's message includes the wrapped error's text where it says
//! so, as in `"reading x: file does not exist"`.

use std::error::Error as StdError;
use std::fmt;
use std::io;
use std::sync::Arc;

/// An error. Cloning one shares it.
#[derive(Clone)]
pub struct Error(Arc<Repr>);

enum Repr {
    /// A message.
    Msg(String),
    /// A message about the error it wraps, which [`Error::find`] searches.
    Wrap(String, Error),
    /// Several errors at once. Its text is theirs, one to a line.
    Join(Vec<Error>),
    /// An error of a type of its own, which [`Error::find`] returns.
    Typed(Box<dyn StdError + Send + Sync>),
}

impl Error {
    /// An error with the message `msg`.
    pub fn new(msg: impl Into<String>) -> Error {
        Error(Arc::new(Repr::Msg(msg.into())))
    }

    /// An error with the message `msg` that wraps `err`. The message is the
    /// whole text: it holds err's text only where the caller put it there.
    pub fn wrap(msg: impl Into<String>, err: impl Into<Error>) -> Error {
        Error(Arc::new(Repr::Wrap(msg.into(), err.into())))
    }

    /// An error that is all of errs, or `None` where there are none. Its
    /// text is each error's, in order, one to a line.
    pub fn join(errs: impl IntoIterator<Item = Error>) -> Option<Error> {
        let errs: Vec<Error> = errs.into_iter().collect();
        if errs.is_empty() {
            return None;
        }
        Some(Error(Arc::new(Repr::Join(errs))))
    }

    /// An error that is `err`, an error of a type of its own, which
    /// [`Error::find`] returns.
    pub fn typed(err: impl StdError + Send + Sync + 'static) -> Error {
        Error(Arc::new(Repr::Typed(Box::new(err))))
    }

    /// The first error of type `T` in the error and those it wraps, depth
    /// first, a joined error's in order, and the sources of errors of types
    /// of their own.
    pub fn find<T: StdError + 'static>(&self) -> Option<&T> {
        let mut found = None;
        self.walk(&mut |e| {
            found = e.downcast_ref::<T>();
            found.is_some()
        });
        found
    }

    /// The error itself, if it is an error of type `T` of its own: unlike
    /// [`Error::find`], it looks at no error this one wraps, nor at the
    /// sources of a typed error.
    pub fn downcast_ref<T: StdError + 'static>(&self) -> Option<&T> {
        match &*self.0 {
            Repr::Typed(e) => e.downcast_ref::<T>(),
            Repr::Msg(_) | Repr::Wrap(..) | Repr::Join(_) => None,
        }
    }

    /// Whether the error or one it wraps is an error of type `T` for which
    /// `pred` holds.
    pub fn any<T: StdError + 'static>(&self, pred: impl Fn(&T) -> bool) -> bool {
        self.walk(&mut |e| e.downcast_ref::<T>().is_some_and(&pred))
    }

    /// Whether the error or one it wraps says that a file does not exist:
    /// a [`NotExist`](crate::fs::NotExist), or an [`io::Error`] of kind
    /// [`io::ErrorKind::NotFound`].
    pub fn is_not_exist(&self) -> bool {
        self.find::<crate::fs::NotExist>().is_some()
            || self.any(|e: &io::Error| e.kind() == io::ErrorKind::NotFound)
    }

    /// Whether the error or one it wraps says that a file already exists:
    /// an [`Exist`](crate::fs::Exist), or an [`io::Error`] of kind
    /// [`io::ErrorKind::AlreadyExists`].
    pub fn is_exist(&self) -> bool {
        self.find::<crate::fs::Exist>().is_some()
            || self.any(|e: &io::Error| e.kind() == io::ErrorKind::AlreadyExists)
    }

    /// Whether `other` is this error itself, not merely one with the same
    /// text.
    pub fn same(&self, other: &Error) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The errors this one wraps: one for a wrapping error, each of a
    /// joined error's, and none for any other.
    pub fn wrapped(&self) -> Vec<Error> {
        match &*self.0 {
            Repr::Wrap(_, e) => vec![e.clone()],
            Repr::Join(errs) => errs.clone(),
            Repr::Msg(_) | Repr::Typed(_) => Vec::new(),
        }
    }

    /// Calls f with each error of a type of its own in the tree, and with
    /// the sources of each, until f returns true; reports whether it did.
    fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a (dyn StdError + 'static)) -> bool) -> bool {
        match &*self.0 {
            Repr::Msg(_) => false,
            Repr::Wrap(_, e) => e.walk(f),
            Repr::Join(errs) => errs.iter().any(|e| e.walk(f)),
            Repr::Typed(e) => {
                let mut cur: Option<&'a (dyn StdError + 'static)> = Some(&**e);
                while let Some(e) = cur {
                    if let Some(inner) = e.downcast_ref::<Error>() {
                        return inner.walk(f);
                    }
                    if f(e) {
                        return true;
                    }
                    cur = e.source();
                }
                false
            }
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &*self.0 {
            Repr::Msg(m) | Repr::Wrap(m, _) => f.write_str(m),
            Repr::Join(errs) => {
                for (i, e) in errs.iter().enumerate() {
                    if i > 0 {
                        f.write_str("\n")?;
                    }
                    fmt::Display::fmt(e, f)?;
                }
                Ok(())
            }
            Repr::Typed(e) => fmt::Display::fmt(e, f),
        }
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Error({:?})", self.to_string())
    }
}

impl StdError for Error {
    fn source(&self) -> Option<&(dyn StdError + 'static)> {
        match &*self.0 {
            Repr::Wrap(_, e) => Some(e),
            Repr::Typed(e) => e.source(),
            Repr::Msg(_) | Repr::Join(_) => None,
        }
    }
}

impl From<String> for Error {
    fn from(msg: String) -> Error {
        Error::new(msg)
    }
}

impl From<&str> for Error {
    fn from(msg: &str) -> Error {
        Error::new(msg)
    }
}

impl From<io::Error> for Error {
    fn from(err: io::Error) -> Error {
        Error::typed(err)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    struct Mine(u8);

    impl fmt::Display for Mine {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "mine {}", self.0)
        }
    }

    impl StdError for Mine {}

    #[test]
    fn text() {
        let base = Error::new("base");
        assert_eq!(base.to_string(), "base");
        let wrapped = Error::wrap(format!("reading x: {base}"), base.clone());
        assert_eq!(wrapped.to_string(), "reading x: base");
        let joined = Error::join([base.clone(), wrapped.clone()]).unwrap();
        assert_eq!(joined.to_string(), "base\nreading x: base");
        assert!(Error::join([]).is_none());
        assert_eq!(Error::typed(Mine(3)).to_string(), "mine 3");
    }

    #[test]
    fn find() {
        let typed = Error::typed(Mine(7));
        let wrapped = Error::wrap("outer", typed.clone());
        let joined = Error::join([Error::new("a"), wrapped.clone()]).unwrap();
        assert_eq!(joined.find::<Mine>().map(|m| m.0), Some(7));
        assert!(Error::new("plain").find::<Mine>().is_none());
        assert!(wrapped.any(|m: &Mine| m.0 == 7));
        assert!(!wrapped.any(|m: &Mine| m.0 == 8));
    }

    #[test]
    fn downcast_ref() {
        let typed = Error::typed(Mine(5));
        assert_eq!(typed.downcast_ref::<Mine>().map(|m| m.0), Some(5));
        assert!(
            Error::wrap("outer", typed.clone())
                .downcast_ref::<Mine>()
                .is_none()
        );
        assert!(
            Error::join([typed.clone()])
                .unwrap()
                .downcast_ref::<Mine>()
                .is_none()
        );
        assert!(Error::new("mine 5").downcast_ref::<Mine>().is_none());
        let around = Error::typed(Around(typed));
        assert!(around.downcast_ref::<Around>().is_some());
        assert!(around.downcast_ref::<Mine>().is_none());
    }

    #[derive(Debug)]
    struct Around(Error);

    impl fmt::Display for Around {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "around: {}", self.0)
        }
    }

    impl StdError for Around {
        fn source(&self) -> Option<&(dyn StdError + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn find_through_a_typed_source() {
        let e = Error::typed(Around(Error::wrap("w", Error::typed(Mine(4)))));
        assert_eq!(e.find::<Mine>().map(|m| m.0), Some(4));
        assert!(e.find::<Around>().is_some());
        assert!(Error::typed(Around(Error::typed(crate::fs::NotExist))).is_not_exist());
    }

    #[test]
    fn not_exist() {
        let io = Error::from(io::Error::from(io::ErrorKind::NotFound));
        assert!(Error::wrap("open x", io).is_not_exist());
        assert!(Error::wrap("open x", Error::typed(crate::fs::NotExist)).is_not_exist());
        assert!(!Error::new("file does not exist").is_not_exist());
        let exist = Error::from(io::Error::from(io::ErrorKind::AlreadyExists));
        assert!(exist.is_exist() && !exist.is_not_exist());
    }

    #[test]
    fn same() {
        let a = Error::new("a");
        assert!(a.same(&a.clone()));
        assert!(!a.same(&Error::new("a")));
    }
}
