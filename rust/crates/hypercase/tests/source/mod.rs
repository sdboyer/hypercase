// Ported from github.com/sdboyer/hypercase/typecheck_test.go (368a072).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! hypercase's own source, parsed, for the checks that read it: Go's
//! source, which typeCheck builds with the go command and the type checker.
//! Here it is the syntax trees syn parses, and the checks that read them
//! know no types but those the source writes.
//!
//! Go's loader refuses a non-test file that build constraints exclude,
//! which it can't read, so no check of the source misses one
//! (TestTypeCheckIgnored). The compiler reads a file only through a `mod`
//! item, so this loader refuses a `.rs` file under src/ that no `mod` item
//! reaches from src/lib.rs, which nothing compiles and no check would read.

// Each test target that reads the source uses a part of this module.
#![allow(dead_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use proc_macro2::Span;
use syn::spanned::Spanned;
use syn::visit::Visit;
use syn::{Attribute, Block, Expr, ImplItem, Item, Meta, Signature, Stmt, Token};

/// A crate's source, parsed: each file a `mod` item reaches from
/// src/lib.rs, in the order the items reach them. Go: source.
pub struct Source {
    pub files: Vec<File>,
}

/// One file of a crate's source.
pub struct File {
    /// The file's path from the crate's directory, with slashes, as
    /// `src/run.rs`.
    pub rel: String,
    /// The module the file is, from the crate root: `["internal", "walk"]`
    /// for src/internal/walk/mod.rs.
    pub module: Vec<String>,
    pub text: String,
    pub ast: syn::File,
    /// The file is reached only under a cfg that holds in tests alone, as
    /// `#[cfg(test)]`: it is test code, as Go's `_test.go` files are.
    pub test: bool,
    /// Where each line of `text` starts, in chars.
    lines: Vec<usize>,
}

impl File {
    /// Where a span starts, as `src/run.rs:12:5`. Go: the token.Position
    /// of a node.
    pub fn at(&self, span: Span) -> String {
        let lc = span.start();
        format!("{}:{}:{}", self.rel, lc.line, lc.column + 1)
    }

    /// A node's source, with its words single-spaced. Go: src.
    pub fn src(&self, node: &impl Spanned) -> String {
        let span = node.span();
        let (start, end) = (span.start(), span.end());
        let chars: Vec<char> = self.text.chars().collect();
        let from = self.lines[start.line - 1] + start.column;
        let to = self.lines[end.line - 1] + end.column;
        let s: String = chars[from..to].iter().collect();
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// hypercase's source, as type_check gives it, or the test fails. Go:
/// loadSource.
pub fn load_source() -> Source {
    type_check(Path::new(env!("CARGO_MANIFEST_DIR")))
        .unwrap_or_else(|err| panic!("parsing the crate's source: {err}"))
}

/// Parses the source of the crate in `dir`: src/lib.rs and each file a
/// `mod` item reaches from it, following `#[path]` and the layouts of
/// `name.rs` and `name/mod.rs`. It refuses a `.rs` file under src/ that no
/// `mod` item reaches, which nothing compiles, so no check of the source
/// misses what it holds. Go: typeCheck.
pub fn type_check(dir: &Path) -> Result<Source, String> {
    let mut s = Source { files: Vec::new() };
    let mut reached = BTreeSet::new();
    s.read(dir, "src/lib.rs", Vec::new(), false, &mut reached)?;
    let mut all = BTreeSet::new();
    walk(dir, Path::new("src"), &mut all)?;
    let unreached: Vec<&String> = all.difference(&reached).collect();
    if !unreached.is_empty() {
        let names: Vec<&str> = unreached.iter().map(|s| s.as_str()).collect();
        return Err(format!(
            "no mod item reaches {} from src/lib.rs, so nothing compiles them, and a check of the source would miss what they hold. Reach each file with a mod item, or delete it",
            names.join(", ")
        ));
    }
    Ok(s)
}

/// Adds each `.rs` file under `dir/rel` to `out`, by its path from `dir`.
fn walk(dir: &Path, rel: &Path, out: &mut BTreeSet<String>) -> Result<(), String> {
    let full = dir.join(rel);
    let entries = fs::read_dir(&full).map_err(|e| format!("{}: {e}", full.display()))?;
    for e in entries {
        let e = e.map_err(|e| format!("{}: {e}", full.display()))?;
        let rel = rel.join(e.file_name());
        let ty = e
            .file_type()
            .map_err(|e| format!("{}: {e}", rel.display()))?;
        if ty.is_dir() {
            walk(dir, &rel, out)?;
        } else if rel.extension().is_some_and(|x| x == "rs") {
            out.insert(slashed(&rel));
        }
    }
    Ok(())
}

fn slashed(p: &Path) -> String {
    p.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

impl Source {
    /// Parses the file `rel` of the crate in `dir`, the module `module`,
    /// and the files its `mod` items reach.
    fn read(
        &mut self,
        dir: &Path,
        rel: &str,
        module: Vec<String>,
        test: bool,
        reached: &mut BTreeSet<String>,
    ) -> Result<(), String> {
        if !reached.insert(rel.to_string()) {
            return Err(format!("two mod items reach {rel}"));
        }
        let path = dir.join(rel);
        let text = fs::read_to_string(&path).map_err(|e| format!("{rel}: {e}"))?;
        let ast = syn::parse_file(&text).map_err(|e| {
            let lc = e.span().start();
            format!("{rel}:{}:{}: {e}", lc.line, lc.column + 1)
        })?;
        let mut lines = vec![0];
        for (i, c) in text.chars().enumerate() {
            if c == '\n' {
                lines.push(i + 1);
            }
        }
        // The directory a file's own `mod name;` items look in: its own
        // for lib.rs and mod.rs, and name/ beside it for name.rs.
        let file_dir = Path::new(rel).parent().map(slashed).unwrap_or_default();
        let base = Path::new(rel)
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let child_dir = if base == "lib" || base == "mod" {
            file_dir.clone()
        } else {
            format!("{file_dir}/{base}")
        };
        let mut mods = Vec::new();
        collect_mods(&ast.items, &child_dir, &file_dir, &module, test, &mut mods)?;
        self.files.push(File {
            rel: rel.to_string(),
            module,
            text,
            ast,
            test,
            lines,
        });
        for m in mods {
            // A module's file is name.rs or name/mod.rs, whichever exists.
            let rel = if m.alt.is_empty() || dir.join(&m.rel).exists() {
                m.rel
            } else if dir.join(&m.alt).exists() {
                m.alt
            } else {
                return Err(format!(
                    "the mod item {} reaches neither {} nor {}",
                    m.module.join("::"),
                    m.rel,
                    m.alt
                ));
            };
            self.read(dir, &rel, m.module, m.test, reached)?;
        }
        Ok(())
    }
}

/// A file a `mod` item reaches.
struct ModFile {
    rel: String,
    /// The other layout's file, `name/mod.rs` for `name.rs`.
    alt: String,
    module: Vec<String>,
    test: bool,
}

/// The files the `mod name;` items of `items` reach, looking in
/// `child_dir`, or, for `#[path]`, from `file_dir`; and those of their
/// inline modules', below them.
fn collect_mods(
    items: &[Item],
    child_dir: &str,
    file_dir: &str,
    module: &[String],
    test: bool,
    out: &mut Vec<ModFile>,
) -> Result<(), String> {
    for item in items {
        let Item::Mod(m) = item else {
            continue;
        };
        let test = test || !cfg_holds(&m.attrs);
        let mut sub = module.to_vec();
        sub.push(m.ident.to_string());
        let path = path_attr(&m.attrs);
        if let Some((_, items)) = &m.content {
            if path.is_some() {
                return Err(format!(
                    "the inline module {} has a #[path], which the source check doesn't follow",
                    sub.join("::")
                ));
            }
            let dir = format!("{child_dir}/{}", m.ident);
            collect_mods(items, &dir, &dir, &sub, test, out)?;
            continue;
        }
        let (rel, alt) = match path {
            Some(p) => (format!("{file_dir}/{p}"), String::new()),
            None => {
                let flat = format!("{child_dir}/{}.rs", m.ident);
                let nested = format!("{child_dir}/{}/mod.rs", m.ident);
                (flat, nested)
            }
        };
        out.push(ModFile {
            rel,
            alt,
            module: sub,
            test,
        });
    }
    Ok(())
}

/// A `#[path = "..."]` attribute's path.
fn path_attr(attrs: &[Attribute]) -> Option<String> {
    for a in attrs {
        if let Meta::NameValue(nv) = &a.meta
            && nv.path.is_ident("path")
            && let Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) = &nv.value
        {
            return Some(s.value());
        }
    }
    None
}

/// Whether the cfgs of `attrs` hold in the build the checks read: the
/// library as a project's code builds it, with no `test`, `doctest` or
/// the `testkit` feature, which stand for Go's `_test.go` files
/// (`testkit` ports export_test.go). It panics on a cfg it can't tell.
pub fn cfg_holds(attrs: &[Attribute]) -> bool {
    attrs.iter().filter(|a| a.path().is_ident("cfg")).all(|a| {
        let m: Meta = a
            .parse_args()
            .unwrap_or_else(|e| panic!("a cfg the source check can't read: {e}"));
        predicate(&m)
    })
}

fn predicate(m: &Meta) -> bool {
    match m {
        Meta::Path(p) if p.is_ident("test") || p.is_ident("doctest") => false,
        Meta::NameValue(nv) if nv.path.is_ident("feature") => match &nv.value {
            Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(s),
                ..
            }) if s.value() == "testkit" => false,
            _ => panic!("the source check can't tell whether a cfg's feature holds"),
        },
        Meta::List(l) => {
            let inner = l
                .parse_args_with(syn::punctuated::Punctuated::<Meta, Token![,]>::parse_terminated)
                .unwrap_or_else(|e| panic!("a cfg the source check can't read: {e}"));
            let mut each = inner.iter().map(predicate);
            if l.path.is_ident("not") {
                !each.next().expect("not(...) holds one cfg")
            } else if l.path.is_ident("all") {
                each.all(|b| b)
            } else if l.path.is_ident("any") {
                each.any(|b| b)
            } else {
                panic!("the source check can't tell whether a cfg holds")
            }
        }
        _ => panic!("the source check can't tell whether a cfg holds"),
    }
}

/// The attributes of an expression.
pub fn expr_attrs(e: &Expr) -> &[Attribute] {
    match e {
        Expr::Array(x) => &x.attrs,
        Expr::Assign(x) => &x.attrs,
        Expr::Async(x) => &x.attrs,
        Expr::Await(x) => &x.attrs,
        Expr::Binary(x) => &x.attrs,
        Expr::Block(x) => &x.attrs,
        Expr::Break(x) => &x.attrs,
        Expr::Call(x) => &x.attrs,
        Expr::Cast(x) => &x.attrs,
        Expr::Closure(x) => &x.attrs,
        Expr::Const(x) => &x.attrs,
        Expr::Continue(x) => &x.attrs,
        Expr::Field(x) => &x.attrs,
        Expr::ForLoop(x) => &x.attrs,
        Expr::Group(x) => &x.attrs,
        Expr::If(x) => &x.attrs,
        Expr::Index(x) => &x.attrs,
        Expr::Infer(x) => &x.attrs,
        Expr::Let(x) => &x.attrs,
        Expr::Lit(x) => &x.attrs,
        Expr::Loop(x) => &x.attrs,
        Expr::Macro(x) => &x.attrs,
        Expr::Match(x) => &x.attrs,
        Expr::MethodCall(x) => &x.attrs,
        Expr::Paren(x) => &x.attrs,
        Expr::Path(x) => &x.attrs,
        Expr::Range(x) => &x.attrs,
        Expr::RawAddr(x) => &x.attrs,
        Expr::Reference(x) => &x.attrs,
        Expr::Repeat(x) => &x.attrs,
        Expr::Return(x) => &x.attrs,
        Expr::Struct(x) => &x.attrs,
        Expr::Try(x) => &x.attrs,
        Expr::TryBlock(x) => &x.attrs,
        Expr::Tuple(x) => &x.attrs,
        Expr::Unary(x) => &x.attrs,
        Expr::Unsafe(x) => &x.attrs,
        Expr::While(x) => &x.attrs,
        Expr::Yield(x) => &x.attrs,
        _ => &[],
    }
}

/// Whether a statement is in the build the checks read.
pub fn stmt_holds(s: &Stmt) -> bool {
    match s {
        Stmt::Local(l) => cfg_holds(&l.attrs),
        Stmt::Item(_) => true,
        Stmt::Expr(e, _) => cfg_holds(expr_attrs(e)),
        Stmt::Macro(m) => cfg_holds(&m.attrs),
    }
}

/// A function of the source, with a body: a free function or a method,
/// in the build the checks read.
pub struct Func<'a> {
    /// The function's name as the checks list it: a method's as
    /// `Type::method`, its impl's type's last segment, whatever the
    /// module and the type's parameters (Go: `type.method`); a free
    /// function's as `module::function`, its module's path from the crate
    /// root, or `crate::function` at the root (Go: the function's name, in
    /// its one package).
    pub key: String,
    pub name: String,
    /// The type of a method's impl, or the trait of a trait's default
    /// method.
    pub ty: Option<String>,
    pub file: &'a File,
    pub sig: &'a Signature,
    pub block: &'a Block,
}

impl Source {
    /// The functions of the source's non-test files, and of their items
    /// in the build the checks read, in the order the files give them.
    pub fn funcs(&self) -> Vec<Func<'_>> {
        let mut out = Vec::new();
        for f in &self.files {
            if !f.test {
                funcs_of(f, &f.ast.items, &f.module, &mut out);
            }
        }
        out
    }

    /// The function named `key`, as funcs names it, which must be one.
    /// Go: funcDecl.
    pub fn func(&self, key: &str) -> Func<'_> {
        let mut found: Vec<Func<'_>> = self.funcs().into_iter().filter(|f| f.key == key).collect();
        match found.len() {
            1 => found.remove(0),
            0 => panic!("the crate declares no function {key}"),
            n => panic!("the crate declares {n} functions {key}"),
        }
    }
}

fn funcs_of<'a>(f: &'a File, items: &'a [Item], module: &[String], out: &mut Vec<Func<'a>>) {
    for item in items {
        match item {
            Item::Fn(x) if cfg_holds(&x.attrs) => {
                let mut key = module.to_vec();
                if key.is_empty() {
                    key.push("crate".to_string());
                }
                key.push(x.sig.ident.to_string());
                out.push(Func {
                    key: key.join("::"),
                    name: x.sig.ident.to_string(),
                    ty: None,
                    file: f,
                    sig: &x.sig,
                    block: &x.block,
                });
            }
            Item::Impl(x) if cfg_holds(&x.attrs) => {
                let ty = type_name(&x.self_ty);
                for ii in &x.items {
                    if let ImplItem::Fn(m) = ii
                        && cfg_holds(&m.attrs)
                    {
                        out.push(Func {
                            key: format!("{ty}::{}", m.sig.ident),
                            name: m.sig.ident.to_string(),
                            ty: Some(ty.clone()),
                            file: f,
                            sig: &m.sig,
                            block: &m.block,
                        });
                    }
                }
            }
            Item::Trait(x) if cfg_holds(&x.attrs) => {
                let ty = x.ident.to_string();
                for ti in &x.items {
                    if let syn::TraitItem::Fn(m) = ti
                        && let Some(block) = &m.default
                        && cfg_holds(&m.attrs)
                    {
                        out.push(Func {
                            key: format!("{ty}::{}", m.sig.ident),
                            name: m.sig.ident.to_string(),
                            ty: Some(ty.clone()),
                            file: f,
                            sig: &m.sig,
                            block,
                        });
                    }
                }
            }
            Item::Mod(m) if cfg_holds(&m.attrs) => {
                if let Some((_, items)) = &m.content {
                    let mut sub = module.to_vec();
                    sub.push(m.ident.to_string());
                    funcs_of(f, items, &sub, out);
                }
            }
            _ => {}
        }
    }
}

/// A type's name: its path's last segment, less its parameters, through
/// references.
pub fn type_name(t: &syn::Type) -> String {
    match t {
        syn::Type::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default(),
        syn::Type::Reference(r) => type_name(&r.elem),
        syn::Type::Paren(p) => type_name(&p.elem),
        syn::Type::Group(g) => type_name(&g.elem),
        _ => String::new(),
    }
}

/// Whether a type names one of `names` anywhere in it, as `&mut
/// NodeRun<'_>` names NodeRun.
pub fn type_names(t: &syn::Type, names: &[&str]) -> bool {
    struct Find<'n> {
        names: &'n [&'n str],
        found: bool,
    }
    impl<'ast> Visit<'ast> for Find<'_> {
        fn visit_ident(&mut self, i: &'ast proc_macro2::Ident) {
            if self.names.iter().any(|n| i == n) {
                self.found = true;
            }
        }
    }
    let mut v = Find {
        names,
        found: false,
    };
    v.visit_type(t);
    v.found
}

/// A crate in a temporary directory, of the files given, by their paths
/// from the crate's directory, removed when dropped. Go: tempPackage.
pub struct TempCrate(pub PathBuf);

impl TempCrate {
    pub fn new(files: &[(&str, &str)]) -> TempCrate {
        static N: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "hypercase-source-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        for (rel, data) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, data).unwrap();
        }
        TempCrate(dir)
    }
}

impl Drop for TempCrate {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
