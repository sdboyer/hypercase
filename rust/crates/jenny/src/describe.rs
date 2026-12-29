// Ported from github.com/sdboyer/jenny/describe.go (f3af700).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::any::{type_name, type_name_of_val};
use std::mem::size_of_val;
use std::panic::Location;
use std::sync::Arc;

use crate::jenny::Jenny;

/// op is the composition operation that made a Jenny.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Op {
    /// The zero Jenny.
    Empty,
    New,
    Pipeline,
    Prefix,
    Map,
    Adapt,
    PrefixBy,
    With,
}

/// node records how a Jenny was composed, so that [`Jenny::mermaid`] can
/// draw it without running it. A node is made once, when its Jenny is, and
/// never changes.
///
/// Go's node also has a site, where Map was called, because a Go func's
/// position is where the func is declared. Here a func's position is the
/// call it was given to, so for Map, `r#fn` is the site too.
#[derive(Debug)]
pub(crate) struct Node {
    pub(crate) op: Op,
    /// The Jenny's input type, as [`type_name`] gives it; P for Adapt.
    pub(crate) r#in: &'static str,
    /// Adapt: A.
    pub(crate) out: &'static str,
    /// New: the jenny's name.
    pub(crate) name: String,
    /// New, Adapt: the func takes `&[I]`.
    pub(crate) many_in: bool,
    /// New, Adapt: the func returns Files, or `Vec<A>`.
    pub(crate) many_out: bool,
    /// Prefix.
    pub(crate) dir: String,

    /// fn is the func the operation was given: the generator func for New,
    /// the adapter for Adapt, the directory func for PrefixBy, the wrapper
    /// for With and the FileMapper for Map.
    pub(crate) r#fn: Symbol,

    /// children are the jennies a Pipeline, Adapt or PrefixBy runs, or the
    /// one jenny a Prefix, Map or With decorates.
    pub(crate) children: Vec<Arc<Node>>,
}

/// A node for op over input type `in`, with every other field empty.
pub(crate) fn node(op: Op, r#in: &'static str) -> Node {
    Node {
        op,
        r#in,
        out: "",
        name: String::new(),
        many_in: false,
        many_out: false,
        dir: String::new(),
        r#fn: Symbol::default(),
        children: Vec::new(),
    }
}

/// symbol locates a func in source: by its declared name, if it has one,
/// and by the call it was given to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Symbol {
    /// The declared name: f, or T::f for an associated fn; empty for a
    /// closure, and for a func that isn't a fn item.
    pub(crate) name: String,
    /// The base name of the file of the call.
    pub(crate) file: String,
    pub(crate) line: u32,
}

impl<I> Jenny<'_, I> {
    /// describe returns the node recording how j was composed.
    pub(crate) fn describe(&self) -> Arc<Node> {
        match self.desc() {
            Some(n) => n.clone(),
            None => Arc::new(node(Op::Empty, type_name::<I>())),
        }
    }
}

pub(crate) fn describe_all<I>(js: &[Jenny<'_, I>]) -> Vec<Arc<Node>> {
    js.iter().map(Jenny::describe).collect()
}

/// decorates returns a node for op applied to j.
pub(crate) fn decorates<I>(op: Op, j: &Jenny<'_, I>) -> Node {
    Node {
        children: vec![j.describe()],
        ..node(op, type_name::<I>())
    }
}

/// funcSymbol locates the func value fn, given to the call at site.
///
/// Go reads a func's name and position from the runtime. Here the name is
/// the path [`type_name`] gives the type of a fn item, and the position is
/// the call's, through `#[track_caller]`. Only a fn item has a type that
/// is both of size zero and named by a path: a closure's type name holds
/// `{{closure}}`, and a fn pointer, a reference or a box of a func, or a
/// [`FileMapper`](crate::FileMapper), has a size.
pub(crate) fn func_symbol<F>(r#fn: &F, site: &Location<'_>) -> Symbol {
    let name = if size_of_val(r#fn) == 0 {
        split_symbol(type_name_of_val(r#fn))
    } else {
        String::new()
    };
    Symbol {
        name,
        file: base_name(site.file()),
        line: site.line(),
    }
}

/// splitSymbol returns the declared name of the fn item whose type name is
/// sym, such as `a::b::T<u8>::f` or `<a::b::T as a::b::Tr>::f`: f, or T::f
/// for an associated fn. The name is empty for a closure.
///
/// A path doesn't say which of its segments are modules and which a type.
/// Rust's naming conventions do: a type is UpperCamelCase, and a module and
/// a fn are snake_case. So the segment before f is T if it starts with an
/// uppercase letter.
pub(crate) fn split_symbol(sym: &str) -> String {
    let (self_ty, rest) = match sym.strip_prefix('<') {
        Some(q) => {
            let Some((inner, rest)) = closing(q).and_then(|close| {
                let (inner, rest) = (q.get(..close)?, q.get(close..)?);
                Some((inner, rest.strip_prefix('>')?))
            }) else {
                return String::new();
            };
            let self_ty = find_top(inner, " as ")
                .and_then(|i| inner.get(..i))
                .unwrap_or(inner);
            (Some(self_ty), rest)
        }
        None => (None, sym),
    };
    let rest = strip_type_args(rest);
    let parts: Vec<&str> = rest.split("::").filter(|p| !p.is_empty()).collect();
    if parts.iter().any(|p| is_closure(p)) {
        return String::new();
    }
    let Some((f, before)) = parts.split_last() else {
        return String::new();
    };
    let ty = match self_ty {
        Some(t) => Some(last_segment(&strip_type_args(t)).to_owned()),
        None => before
            .last()
            .filter(|p| p.starts_with(char::is_uppercase))
            .map(|p| (*p).to_owned()),
    };
    match ty {
        Some(t) => format!("{t}::{f}"),
        None => (*f).to_owned(),
    }
}

/// isClosure reports whether elem, a segment of a type name, is one the
/// compiler made, such as `{{closure}}`, rather than a declared name.
fn is_closure(elem: &str) -> bool {
    elem.starts_with("{{")
}

/// The last `::`-separated segment of a path.
fn last_segment(p: &str) -> &str {
    p.rsplit("::").next().unwrap_or(p)
}

/// The index of the `>` that closes the `<` before s, or None.
fn closing(s: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut prev = '\0';
    for (i, r) in s.char_indices() {
        match r {
            '<' => depth += 1,
            '>' if prev != '-' => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return Some(i),
            },
            _ => {}
        }
        prev = r;
    }
    None
}

/// The index of the first pat in s outside any `<…>`.
fn find_top(s: &str, pat: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut prev = '\0';
    for (i, r) in s.char_indices() {
        match r {
            '<' => depth += 1,
            '>' if prev != '-' => depth = depth.saturating_sub(1),
            _ if depth == 0 && s.get(i..).is_some_and(|t| t.starts_with(pat)) => return Some(i),
            _ => {}
        }
        prev = r;
    }
    None
}

/// stripTypeArgs removes the bracketed type arguments from a name. The `>`
/// of a `->` closes nothing.
fn strip_type_args(s: &str) -> String {
    if !s.contains('<') {
        return s.to_owned();
    }
    let mut b = String::with_capacity(s.len());
    let mut depth = 0usize;
    let mut prev = '\0';
    for r in s.chars() {
        match r {
            '<' => depth += 1,
            '>' if prev != '-' => depth = depth.saturating_sub(1),
            _ if depth == 0 => b.push(r),
            _ => {}
        }
        prev = r;
    }
    b
}

pub(crate) fn base_name(file: &str) -> String {
    let file = file.replace('\\', "/");
    file.rsplit('/').next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod describe_internal_test;
