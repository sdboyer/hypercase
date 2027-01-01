// Ported from github.com/sdboyer/hypercase/closing_sites_test.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! TestOneClosing: `report` is the one way a hypercase's notes fail its test, so
//! `close` gives every closing of a message about a hypercase; every other
//! message the runner writes is a site MESSAGE_SITES lists, saying what it
//! reports; and no note's body gives its closing's advice or names the
//! update.
//!
//! Go's test finds, with the type checker, every use of a testing value in
//! the package's non-test source. Here the types do part of that work: the
//! handles a node reports through, [`HANDLES`], are the crate's own, so no
//! code outside it holds one; a hypercase fails only with a HypercaseFailure, which
//! only `report` makes (choke_points' compile-fail checks show it from
//! outside the crate, and this test that within it no other code makes
//! one); and the handles' message methods take `fmt::Arguments`, so each
//! message is a `format_args!` at its call, whose literal names it. syn
//! reads the rest from the source, which knows no types but those it
//! writes: a binding is a handle where its declared type names one, or it
//! is a closure's parameter where the function the closure is given to
//! declares the closure's parameter as a handle. Every `format_args!` of
//! the source must be a handle's message, so a message that reached a
//! handle some other way would be refused.
//!
//! Code under a cfg that holds in tests alone, `test`, `doctest` and the
//! `testkit` feature (export_test.go's port), is left out, as Go leaves out
//! `_test.go` files.

mod source;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Block, Expr, FnArg, ImplItem, Item, Pat, Stmt, Token, Type, TypeParamBound, Visibility};

use source::{File, Func, Source, TempCrate, cfg_holds, load_source, stmt_holds, type_check};
use source::{type_name, type_names};

/// The handles through which the runner's nodes report: a node that is no
/// hypercase, and a hypercase. Go: *testing.T and testing.TB, and the types that
/// implement TB.
const HANDLES: &[&str] = &["NodeRun", "HypercaseRun"];

/// The methods of the handles, as the harness declares them for the rest
/// of the crate, that fail a node, write to its log or skip it, and those
/// that do none of these. Go: messageMethods and quietMethods.
const MESSAGE_METHODS: &[&str] = &["error", "fail", "log", "skip"];
const QUIET_METHODS: &[&str] = &["failed"];

/// Of the message methods, those whose message is a HypercaseFailure, which
/// only `report` makes: each call gives report's notes, as Go's report's
/// one t.Errorf does, so no call is a site.
const REPORT_METHODS: &[&str] = &["fail"];

/// A use of a handle, and where it is: what is the name of the message
/// method it is the receiver of, or `method <name>` for one neither list
/// sorts; and msg is the use's message: a message method's, as message
/// gives it, or the source of the call. text records, of a message
/// method's call, that its message is a literal that holds words past its
/// format specs, which name it. Go: site.
#[derive(Clone, Debug)]
struct Site {
    what: String,
    msg: String,
    at: String,
    text: bool,
}

/// A site MESSAGE_SITES lists: what it is, as a site names it, its
/// message, and what it reports, which is no hypercase's note. Go: messageSite.
type Row = (&'static str, &'static str, &'static str);

/// TestOneClosing.
#[test]
fn test_one_closing() {
    let s = load_source();
    let mut errs = Vec::new();
    let mut sites = message_sites(&s, &mut errs);
    one_report(&s, &mut errs);
    sites.remove("closing::choke::report");
    // MESSAGE_SITES lists a site by its message, so a message method's
    // call gives its message's words in the literal it formats, which
    // names it: a message made elsewhere and passed whole, as "{}" or a
    // variable, would be listed by what names no message, and match any.
    for (name, sts) in &sites {
        for st in sts {
            if !st.msg.is_empty()
                && !st.text
                && MESSAGE_METHODS.contains(&st.what.as_str())
                && !REPORT_METHODS.contains(&st.what.as_str())
            {
                errs.push(format!(
                    "{}: {name} uses {}, with the message {:?}, which holds no words of its own.\nMESSAGE_SITES lists a site by its message, so the message's words are the literal it formats, which names it: give them there, and the values as its arguments.",
                    st.at, st.what, st.msg
                ));
            }
        }
    }
    let mut names: BTreeSet<&str> = sites.keys().map(String::as_str).collect();
    for (name, _) in MESSAGE_SITES {
        names.insert(name);
    }
    for name in names {
        let mut listed: BTreeMap<(&str, &str), Vec<&Row>> = BTreeMap::new();
        for (n, rows) in MESSAGE_SITES {
            if *n != name {
                continue;
            }
            for w in rows.iter() {
                listed.entry((w.0, w.1)).or_default().push(w);
                if w.2.trim().is_empty() {
                    errs.push(format!(
                        "MESSAGE_SITES lists {name}'s use of {}, with the message {:?}, with no reason.",
                        w.0, w.1
                    ));
                }
            }
        }
        let mut found: BTreeMap<(&str, &str), Vec<&Site>> = BTreeMap::new();
        for st in sites.get(name).into_iter().flatten() {
            found
                .entry((st.what.as_str(), st.msg.as_str()))
                .or_default()
                .push(st);
        }
        for (k, sts) in &found {
            let n = listed.get(k).map_or(0, Vec::len);
            for st in sts.iter().skip(n) {
                errs.push(format!(
                    "{}: {name} uses {}, with the message {:?}, a site MESSAGE_SITES doesn't list.\nA message about a hypercase is a list of notes, which report fails its test with, so close gives its closings. If it is about no hypercase, list it in MESSAGE_SITES, under {name}, by what it is and its message, saying what it reports.",
                    st.at, st.what, st.msg
                ));
            }
        }
        for (k, ws) in &listed {
            let n = found.get(k).map_or(0, Vec::len);
            for w in ws.iter().skip(n) {
                errs.push(format!(
                    "MESSAGE_SITES lists, under {name}, a use of {} with the message {:?}, for {:?}, which no site is left to match: {name} has {n} such sites, and MESSAGE_SITES lists {}.",
                    w.0,
                    w.1,
                    w.2,
                    ws.len()
                ));
            }
        }
    }

    closing_words_checks(&s, &mut errs);
    assert!(errs.is_empty(), "{}", errs.join("\n\n"));
}

/// report is the one way a hypercase's notes fail its test: a HypercaseFailure is
/// what a hypercase fails with, and only report makes one. Go checks that
/// report's one use of a testing value is its t.Errorf; here report holds
/// no handle, and returns the HypercaseFailure a handle's REPORT_METHODS take.
/// Outside closing::choke the compiler refuses to make one, as its field
/// is private to it.
fn one_report(s: &Source, errs: &mut Vec<String>) {
    let mut fields = None;
    for f in s.files.iter().filter(|f| !f.test) {
        visit_items(&f.ast.items, &f.module, &mut |module, item| {
            if let Item::Struct(st) = item
                && st.ident == "HypercaseFailure"
            {
                fields = Some((module.join("::"), st.fields.clone()));
            }
        });
    }
    match fields {
        Some((module, fields)) if module == "closing::choke" => {
            for fd in fields.iter() {
                if !matches!(fd.vis, Visibility::Inherited) {
                    errs.push(format!(
                        "HypercaseFailure's field {} is visible outside closing::choke, so code there may make a HypercaseFailure, and fail a hypercase with what no note says.",
                        fd.ident.as_ref().map_or("0".to_string(), |i| i.to_string())
                    ));
                }
            }
        }
        Some((module, _)) => errs.push(format!(
            "HypercaseFailure is declared in {module}, and report's module is closing::choke."
        )),
        None => errs.push("the crate declares no HypercaseFailure".to_string()),
    }
    let report = s.func("closing::choke::report");
    for arg in &report.sig.inputs {
        if let FnArg::Typed(pt) = arg
            && type_names(&pt.ty, HANDLES)
        {
            errs.push(format!(
                "{}: report takes a handle, {}, and the boundary is the HypercaseFailure it returns.",
                report.file.at(pt.span()),
                report.file.src(&*pt.ty)
            ));
        }
    }
    let mut makers = Vec::new();
    for f in s.funcs() {
        let mut v = StructLits {
            name: "HypercaseFailure",
            found: Vec::new(),
        };
        v.visit_block(f.block);
        for span in v.found {
            makers.push(format!("{} in {}", f.file.at(span), f.key));
        }
    }
    if makers.len() != 1 || !makers[0].ends_with(" in closing::choke::report") {
        errs.push(format!(
            "the HypercaseFailures the crate makes are {makers:?}, and report makes the one."
        ));
    }
}

/// The struct literals of a type, by its name.
struct StructLits<'n> {
    name: &'n str,
    found: Vec<Span>,
}

impl<'ast> Visit<'ast> for StructLits<'_> {
    fn visit_expr_struct(&mut self, e: &'ast syn::ExprStruct) {
        if e.path.segments.last().is_some_and(|s| s.ident == self.name) {
            self.found.push(e.span());
        }
        visit::visit_expr_struct(self, e);
    }
    fn visit_stmt(&mut self, s: &'ast Stmt) {
        if stmt_holds(s) {
            visit::visit_stmt(self, s);
        }
    }
}

/// Calls `f` on each item of `items` in the build the checks read, and
/// those of inline modules, with the module each is in.
fn visit_items(items: &[Item], module: &[String], f: &mut impl FnMut(&[String], &Item)) {
    for item in items {
        if !item_holds(item) {
            continue;
        }
        f(module, item);
        if let Item::Mod(m) = item
            && let Some((_, items)) = &m.content
        {
            let mut sub = module.to_vec();
            sub.push(m.ident.to_string());
            visit_items(items, &sub, f);
        }
    }
}

fn item_holds(item: &Item) -> bool {
    let attrs = match item {
        Item::Const(x) => &x.attrs,
        Item::Enum(x) => &x.attrs,
        Item::Fn(x) => &x.attrs,
        Item::Impl(x) => &x.attrs,
        Item::Mod(x) => &x.attrs,
        Item::Static(x) => &x.attrs,
        Item::Struct(x) => &x.attrs,
        Item::Trait(x) => &x.attrs,
        Item::Type(x) => &x.attrs,
        Item::Use(x) => &x.attrs,
        _ => return true,
    };
    cfg_holds(attrs)
}

// ---------------------------------------------------------------------------
// Message sites.

/// Where a call gives a closure whose parameters are handles: for a
/// function's name, its type's (for a method or an associated function),
/// the index of the argument, past any receiver, and the indexes of the
/// closure's parameters that are handles, as the function declares them.
type ClosureHandles = HashMap<String, Vec<(Option<String>, usize, Vec<usize>)>>;

/// The message sites of each function of the source, by its name as
/// [`Func::key`] gives it, its closures' included. It reports in `errs` a
/// method of a handle that MESSAGE_METHODS and QUIET_METHODS don't sort,
/// and a `format_args!` that is no handle's message. Go: messageSites.
fn message_sites(s: &Source, errs: &mut Vec<String>) -> BTreeMap<String, Vec<Site>> {
    for m in REPORT_METHODS {
        assert!(MESSAGE_METHODS.contains(m), "{m} is no message method");
    }
    // The handles' methods, as the crate may call them.
    let mut sorted = BTreeSet::new();
    for f in s.files.iter().filter(|f| !f.test) {
        visit_items(&f.ast.items, &f.module, &mut |_, item| {
            let Item::Impl(imp) = item else {
                return;
            };
            let ty = type_name(&imp.self_ty);
            if imp.trait_.is_some() || !HANDLES.contains(&ty.as_str()) {
                return;
            }
            for ii in &imp.items {
                let ImplItem::Fn(m) = ii else {
                    continue;
                };
                if matches!(m.vis, Visibility::Inherited) || !cfg_holds(&m.attrs) {
                    continue;
                }
                let name = m.sig.ident.to_string();
                if !MESSAGE_METHODS.contains(&name.as_str())
                    && !QUIET_METHODS.contains(&name.as_str())
                {
                    errs.push(format!(
                        "{ty} has the method {name}, which test_one_closing doesn't sort: list it in MESSAGE_METHODS if it fails a node, writes to its log or skips it, and in QUIET_METHODS if it does none of these."
                    ));
                }
                sorted.insert(name);
            }
        });
    }
    for m in MESSAGE_METHODS.iter().chain(QUIET_METHODS) {
        if !sorted.contains(*m) {
            errs.push(format!(
                "test_one_closing sorts the method {m}, which no handle, {}, has.",
                HANDLES.join(" nor ")
            ));
        }
    }
    let funcs = s.funcs();
    let mut closures: ClosureHandles = HashMap::new();
    for f in &funcs {
        let mut i = 0;
        for arg in &f.sig.inputs {
            let FnArg::Typed(pt) = arg else {
                continue;
            };
            if let Some(ps) = closure_params(&pt.ty, &f.sig.generics) {
                let handles: Vec<usize> = ps
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| type_names(t, HANDLES))
                    .map(|(j, _)| j)
                    .collect();
                if !handles.is_empty() {
                    closures
                        .entry(f.name.clone())
                        .or_default()
                        .push((f.ty.clone(), i, handles));
                }
            }
            i += 1;
        }
    }
    let consts = Consts::of(s);
    let mut found: BTreeMap<String, Vec<Site>> = BTreeMap::new();
    for f in &funcs {
        let mut v = SiteVisitor {
            file: f.file,
            consts: &consts,
            closures: &closures,
            scopes: vec![HashMap::new()],
            given: HashMap::new(),
            accounted: HashSet::new(),
            sites: Vec::new(),
            stray: Vec::new(),
        };
        let receiver_is_handle = f.ty.as_deref().is_some_and(|t| HANDLES.contains(&t));
        for arg in &f.sig.inputs {
            match arg {
                FnArg::Receiver(_) => {
                    v.scopes[0].insert("self".to_string(), receiver_is_handle);
                }
                FnArg::Typed(pt) => {
                    for name in pat_names(&pt.pat) {
                        v.scopes[0].insert(name, type_names(&pt.ty, HANDLES));
                    }
                }
            }
        }
        v.visit_block(f.block);
        for (at, what) in v.stray {
            errs.push(format!(
                "{at}: {} {what}, which is no handle's message.\nA handle's message is a format_args! at its message method's call, whose literal names it, so MESSAGE_SITES can list it: make the message there.",
                f.key
            ));
        }
        if !v.sites.is_empty() {
            found.entry(f.key.clone()).or_default().extend(v.sites);
        }
    }
    found
}

/// The parameters' types of the closure a parameter of type `t` takes:
/// `impl Fn*(..)`, `Box<dyn Fn*(..)>`, or a type parameter bound by
/// `Fn*(..)` in `generics`.
fn closure_params(t: &Type, generics: &syn::Generics) -> Option<Vec<Type>> {
    fn from_bounds<'a>(bounds: impl Iterator<Item = &'a TypeParamBound>) -> Option<Vec<Type>> {
        for b in bounds {
            if let TypeParamBound::Trait(tb) = b
                && let Some(seg) = tb.path.segments.last()
                && ["Fn", "FnMut", "FnOnce"].contains(&seg.ident.to_string().as_str())
                && let syn::PathArguments::Parenthesized(p) = &seg.arguments
            {
                return Some(p.inputs.iter().map(|a| a.ty.clone()).collect());
            }
        }
        None
    }
    match t {
        Type::ImplTrait(it) => from_bounds(it.bounds.iter()),
        Type::TraitObject(to) => from_bounds(to.bounds.iter()),
        Type::Reference(r) => closure_params(&r.elem, generics),
        Type::Paren(p) => closure_params(&p.elem, generics),
        Type::Path(p) => {
            let seg = p.path.segments.last()?;
            if seg.ident == "Box"
                && let syn::PathArguments::AngleBracketed(a) = &seg.arguments
                && let Some(syn::GenericArgument::Type(inner)) = a.args.first()
            {
                return closure_params(inner, generics);
            }
            if p.path.segments.len() != 1 {
                return None;
            }
            for gp in &generics.params {
                if let syn::GenericParam::Type(tp) = gp
                    && tp.ident == seg.ident
                    && let Some(ps) = from_bounds(tp.bounds.iter())
                {
                    return Some(ps);
                }
            }
            for wp in generics.where_clause.iter().flat_map(|w| &w.predicates) {
                if let syn::WherePredicate::Type(pt) = wp
                    && seg.ident == type_name(&pt.bounded_ty)
                    && let Some(ps) = from_bounds(pt.bounds.iter())
                {
                    return Some(ps);
                }
            }
            None
        }
        _ => None,
    }
}

/// The names a pattern binds.
fn pat_names(p: &Pat) -> Vec<String> {
    struct Names(Vec<String>);
    impl<'ast> Visit<'ast> for Names {
        fn visit_pat_ident(&mut self, p: &'ast syn::PatIdent) {
            self.0.push(p.ident.to_string());
            visit::visit_pat_ident(self, p);
        }
        fn visit_expr(&mut self, _: &'ast Expr) {}
        fn visit_type(&mut self, _: &'ast Type) {}
    }
    let mut v = Names(Vec::new());
    v.visit_pat(p);
    v.0
}

/// Where a span starts, as a key.
fn start(span: Span) -> (usize, usize) {
    let lc = span.start();
    (lc.line, lc.column)
}

/// Finds the message sites of one function.
struct SiteVisitor<'a> {
    file: &'a File,
    consts: &'a Consts,
    closures: &'a ClosureHandles,
    /// The bindings in scope, the innermost last: whether each is a
    /// handle.
    scopes: Vec<HashMap<String, bool>>,
    /// The closures a call gives where the function declares their
    /// parameters as handles, by where they start, and those parameters'
    /// indexes.
    given: HashMap<(usize, usize), Vec<usize>>,
    /// The `format_args!`s that are a handle's message, by where they
    /// start.
    accounted: HashSet<(usize, usize)>,
    sites: Vec<Site>,
    /// What is no handle's message, and where.
    stray: Vec<(String, String)>,
}

impl SiteVisitor<'_> {
    fn is_handle(&self, e: &Expr) -> bool {
        let Expr::Path(p) = e else {
            return false;
        };
        let Some(id) = p.path.get_ident() else {
            return false;
        };
        let name = id.to_string();
        for sc in self.scopes.iter().rev() {
            if let Some(h) = sc.get(&name) {
                return *h;
            }
        }
        false
    }

    /// Records, of a call of `name`, of the type `ty` if known, the
    /// closures among its `args` whose parameters are handles.
    fn give(&mut self, name: &str, ty: Option<&str>, args: &Punctuated<Expr, Token![,]>) {
        let Some(fs) = self.closures.get(name) else {
            return;
        };
        for (fty, i, handles) in fs {
            if ty.is_some() && fty.as_deref() != ty {
                continue;
            }
            if let Some(Expr::Closure(c)) = args.iter().nth(*i) {
                self.given.insert(start(c.span()), handles.clone());
            }
        }
    }

    /// Records a handle's method `m` called with `args`, at `at`.
    fn method(&mut self, m: &str, args: &[&Expr], call: &impl Spanned, at: Span) {
        let at_s = self.file.at(at);
        if QUIET_METHODS.contains(&m) || REPORT_METHODS.contains(&m) {
            return;
        }
        if !MESSAGE_METHODS.contains(&m) {
            self.sites.push(Site {
                what: format!("method {m}"),
                msg: self.file.src(call),
                at: at_s,
                text: false,
            });
            return;
        }
        let (msg, text) = match args.first() {
            None => (String::new(), false),
            Some(a) => {
                if let Expr::Macro(mac) = a
                    && mac.mac.path.is_ident("format_args")
                {
                    self.accounted.insert(start(mac.span()));
                }
                message(self.file, self.consts, a)
            }
        };
        self.sites.push(Site {
            what: m.to_string(),
            msg,
            at: at_s,
            text,
        });
    }

    /// Visits a macro's arguments, where they parse as expressions.
    fn visit_mac(&mut self, mac: &syn::Macro) {
        if mac.path.is_ident("format_args") && !self.accounted.contains(&start(mac.span())) {
            self.stray
                .push((self.file.at(mac.span()), "makes a format_args!".to_string()));
        }
        if let Ok(args) = mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            for a in &args {
                self.visit_expr(a);
            }
        }
    }
}

impl<'ast> Visit<'ast> for SiteVisitor<'_> {
    fn visit_stmt(&mut self, s: &'ast Stmt) {
        if stmt_holds(s) {
            visit::visit_stmt(self, s);
        }
    }

    fn visit_item(&mut self, item: &'ast Item) {
        // A function declared in a function's body is part of it, with
        // its own parameters.
        if let Item::Fn(f) = item
            && cfg_holds(&f.attrs)
        {
            let mut sc = HashMap::new();
            for arg in &f.sig.inputs {
                if let FnArg::Typed(pt) = arg {
                    for name in pat_names(&pt.pat) {
                        sc.insert(name, type_names(&pt.ty, HANDLES));
                    }
                }
            }
            self.scopes.push(sc);
            self.visit_block(&f.block);
            self.scopes.pop();
        }
    }

    fn visit_expr_closure(&mut self, c: &'ast syn::ExprClosure) {
        let given = self.given.remove(&start(c.span())).unwrap_or_default();
        let mut sc = HashMap::new();
        for (j, p) in c.inputs.iter().enumerate() {
            let typed = match p {
                Pat::Type(pt) => type_names(&pt.ty, HANDLES),
                _ => false,
            };
            for name in pat_names(p) {
                sc.insert(name, typed || given.contains(&j));
            }
        }
        self.scopes.push(sc);
        self.visit_expr(&c.body);
        self.scopes.pop();
    }

    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        let name = e.method.to_string();
        self.give(&name, None, &e.args);
        if self.is_handle(&e.receiver) {
            let args: Vec<&Expr> = e.args.iter().collect();
            self.method(&name, &args, e, e.method.span());
        }
        visit::visit_expr_method_call(self, e);
    }

    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        if let Expr::Path(p) = &*e.func {
            let segs: Vec<String> = p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if let [.., ty, m] = &segs[..]
                && HANDLES.contains(&ty.as_str())
            {
                // A handle's method called as a function: its first
                // argument is the handle.
                let args: Vec<&Expr> = e.args.iter().skip(1).collect();
                self.method(m, &args, e, p.span());
                for a in &e.args {
                    self.visit_expr(a);
                }
                return;
            }
            let name = segs.last().cloned().unwrap_or_default();
            let ty = match &segs[..] {
                [.., ty, _] if ty.chars().next().is_some_and(char::is_uppercase) => {
                    Some(ty.clone())
                }
                _ => None,
            };
            self.give(&name, ty.as_deref(), &e.args);
        }
        visit::visit_expr_call(self, e);
    }

    fn visit_expr_path(&mut self, e: &'ast syn::ExprPath) {
        // A handle's method taken as a value.
        let segs: Vec<String> = e
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if let [.., ty, m] = &segs[..]
            && HANDLES.contains(&ty.as_str())
        {
            self.method(m, &[], e, e.span());
        }
        visit::visit_expr_path(self, e);
    }

    fn visit_expr_macro(&mut self, e: &'ast syn::ExprMacro) {
        self.visit_mac(&e.mac);
    }

    fn visit_stmt_macro(&mut self, s: &'ast syn::StmtMacro) {
        self.visit_mac(&s.mac);
    }
}

/// A message method's message, as MESSAGE_SITES names it: the literal of
/// the `format_args!` it is given, with each constant it formats folded
/// in (see [`fold`]), and its words single-spaced, or, where it is given
/// none, the argument's source. text reports that the message is a literal
/// that holds words past its format specs. Go: message.
fn message(file: &File, consts: &Consts, arg: &Expr) -> (String, bool) {
    if let Expr::Macro(mac) = arg
        && mac.mac.path.is_ident("format_args")
        && let Ok(args) = mac
            .mac
            .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        && let Some(Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(lit),
            ..
        })) = args.first()
    {
        let rest: Vec<&Expr> = args.iter().skip(1).collect();
        let v = fold(&lit.value(), &rest, consts);
        return (spaced(&v), words(&replace_specs(&v, " ")) > 0);
    }
    (file.src(arg), false)
}

/// A format literal with each spec whose argument is a constant of the
/// crate, with no format of its own, made the constant's words. Go's
/// format is a constant, which may hold another concatenated into it, as
/// `"%s.\n"+walk.LinkFix+"."` holds LinkFix; a Rust format literal holds
/// no constant, so the source passes it as an argument, as
/// `walk::LINK_FIX.replacen("%s", it, 1)`, or as toolchain's wording,
/// `TEST_COMMAND.rust`, which [`Consts::value`] reads.
fn fold(lit: &str, args: &[&Expr], consts: &Consts) -> String {
    let mut positional = Vec::new();
    let mut named = HashMap::new();
    for a in args {
        if let Expr::Assign(x) = a
            && let Expr::Path(p) = &*x.left
            && let Some(id) = p.path.get_ident()
        {
            named.insert(id.to_string(), &*x.right);
        } else {
            positional.push(*a);
        }
    }
    let mut out = String::new();
    let mut next = 0;
    let mut rest = lit;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("{{") || rest.starts_with("}}") {
            out.push_str(&rest[..2]);
            rest = &rest[2..];
            continue;
        }
        if c == '{'
            && let Some(end) = rest.find('}')
        {
            let spec = &rest[1..end];
            let (arg, format) = spec.split_once(':').unwrap_or((spec, ""));
            let value = if arg.is_empty() {
                next += 1;
                positional.get(next - 1).and_then(|e| consts.value(e))
            } else if let Ok(n) = arg.parse::<usize>() {
                positional.get(n).and_then(|e| consts.value(e))
            } else if let Some(e) = named.get(arg) {
                consts.value(e)
            } else {
                consts.str(arg)
            };
            match value {
                Some(v) if format.is_empty() => out.push_str(&v),
                _ => out.push_str(&rest[..=end]),
            }
            rest = &rest[end + 1..];
            continue;
        }
        out.push(c);
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// `s` with its words single-spaced.
fn spaced(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `s` with each format spec, as Rust's format strings have them, made
/// `with`: a `{...}` whole, with its argument, by position or by name, and
/// its format, its fill, alignment, sign, width and precision, each a
/// number, an argument (`1$`, `name$`) or `*`, and its type, and each `{{`
/// and `}}`. Go: formatVerb, which matches fmt's verbs.
fn replace_specs(s: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("{{") || rest.starts_with("}}") {
            out.push_str(with);
            rest = &rest[2..];
        } else if c == '{'
            && let Some(end) = rest.find('}')
        {
            out.push_str(with);
            rest = &rest[end + 1..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The sentences and clauses of a literal, each lower-cased, with each
/// format spec as %, and its words single-spaced. Go: sentences.
fn sentences(s: &str) -> Vec<String> {
    replace_specs(s, "%")
        .split(['.', ';', ':', '!', '?', '\n'])
        .filter_map(|sn| {
            let w: Vec<String> = sn.split_whitespace().map(str::to_lowercase).collect();
            (!w.is_empty()).then(|| w.join(" "))
        })
        .collect()
}

/// The words of a sentence that hold a letter. Go: words.
fn words(sn: &str) -> usize {
    sn.split_whitespace()
        .filter(|w| w.chars().any(char::is_alphabetic))
        .count()
}

/// TestMessageSitesFollowed: a binding is a handle where its declared type
/// names one: a function's parameter, or a method's, whichever way a call
/// reaches it, or a closure's. A closure's parameter with no declared type
/// is one where the function the closure is given to declares it as one.
/// A handle passed on is no site: Go lists a testing value passed to a
/// type parameter, which here can't be a handle's message, as only a
/// binding whose type names a handle has its methods.
#[test]
fn test_message_sites_followed() {
    let dir = TempCrate::new(&[
        ("src/lib.rs", &format!("mod harness;\n\n{FOLLOWED}")),
        ("src/harness.rs", HARNESS),
    ]);
    let s = type_check(&dir.0).unwrap();
    let mut errs = Vec::new();
    let mut got: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (name, sites) in message_sites(&s, &mut errs) {
        for st in sites {
            got.entry(name.clone())
                .or_default()
                .push(format!("{} {}", st.what, st.msg));
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    let want: BTreeMap<String, Vec<String>> = [
        ("crate::take", vec!["log taken"]),
        ("R::take", vec!["log taken by r"]),
        ("crate::planned", vec!["log planned", "error typed"]),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.into_iter().map(String::from).collect()))
    .collect();
    assert_eq!(got, want, "the sites, by function");
}

/// A harness for the self-tests: a handle whose methods the lists sort,
/// and a function that gives a closure a handle.
const HARNESS: &str = r#"
pub(crate) struct NodeRun<'a>(&'a mut Vec<String>);
pub(crate) struct HypercaseRun<'a>(&'a mut Vec<String>);

impl NodeRun<'_> {
    pub(crate) fn log(&mut self, msg: std::fmt::Arguments<'_>) {}
    pub(crate) fn error(&mut self, msg: std::fmt::Arguments<'_>) {}
    pub(crate) fn skip(&mut self, msg: std::fmt::Arguments<'_>) {}
    pub(crate) fn fail(&mut self, f: Failure) {}
    pub(crate) fn failed(&self) -> bool { false }
}

pub(crate) struct Plan;

impl Plan {
    pub(crate) fn work(&mut self, f: impl FnOnce(&mut u8, &mut NodeRun<'_>)) {}
}
"#;

const FOLLOWED: &str = r#"
use harness::{NodeRun, Plan};

struct R;

fn keep<T>(x: T) -> T { x }

fn take(t: &mut NodeRun<'_>) { t.log(format_args!("taken")) }

impl R {
    fn take(&self, t: &mut NodeRun<'_>) { t.log(format_args!("taken by r")) }
}

fn generic(t: &mut NodeRun<'_>) { keep(t); }

fn plain(t: &mut NodeRun<'_>) { take(t) }

fn method(t: &mut NodeRun<'_>) { R::take(&R, t) }

fn planned(p: &mut Plan) {
    p.work(|_, t| t.log(format_args!("planned")));
    let f = |t: &mut NodeRun<'_>| t.error(format_args!("typed"));
    p.work(|t, _| { let _ = t; });
}
"#;

/// TestFormatVerbs: replace_specs takes each format spec whole, its
/// argument by position or by name and its format among them, so a
/// message method's message that is format specs alone holds no words of
/// its own, and test_one_closing refuses it. An argument a literal names
/// in a spec, `{msg}`, is a value, not a word of the message.
#[test]
fn test_format_verbs() {
    for v in [
        "{}",
        "{0}",
        "{12}",
        "{msg}",
        "{:?}",
        "{:#?}",
        "{0:?}",
        "{msg:?}",
        "{:x}",
        "{:#010b}",
        "{:+}",
        "{:>8}",
        "{:<width$}",
        "{:^1$}",
        "{:*^9}",
        "{:08.3}",
        "{:.*}",
        "{:.prec$}",
        "{0:>1$.2$}",
        "{:e}",
        "{{",
        "}}",
    ] {
        let got = replace_specs(&format!("a {v} b"), "%");
        assert_eq!(
            got,
            "a % b",
            "replace_specs makes {got:?} of {:?}",
            format!("a {v} b")
        );
    }
    let dir = TempCrate::new(&[
        ("src/lib.rs", &format!("mod harness;\n\n{VERBS}")),
        ("src/harness.rs", HARNESS),
    ]);
    let s = type_check(&dir.0).unwrap();
    let mut errs = Vec::new();
    let mut got = BTreeMap::new();
    for (name, sites) in message_sites(&s, &mut errs) {
        for st in sites {
            got.insert(name.clone(), st.text);
        }
    }
    assert!(errs.is_empty(), "{}", errs.join("\n"));
    let want: BTreeMap<String, bool> = [
        ("crate::indexed", false),
        ("crate::starred", false),
        ("crate::named", false),
        ("crate::worded", true),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect();
    assert_eq!(
        got, want,
        "whether each function's message holds words of its own"
    );
}

const VERBS: &str = r#"
use harness::NodeRun;

fn indexed(t: &mut NodeRun<'_>, msg: &str, fix: &str) { t.error(format_args!("{0}\n{1}", msg, fix)) }

fn starred(t: &mut NodeRun<'_>, n: usize, msg: &str) { t.error(format_args!("{:>1$}: {}", n, n, msg)) }

fn named(t: &mut NodeRun<'_>, msg: &str) { t.error(format_args!("{msg}")) }

fn worded(t: &mut NodeRun<'_>, msg: &str) { t.error(format_args!("the hypercase {msg} fails")) }
"#;

// ---------------------------------------------------------------------------
// The words of notes and closings.

/// A note's body is what is wrong, never what to do: no sentence of a
/// body holds a sentence of a closing's of three words or more, or is one
/// of two, counting the words that hold a letter. A literal that both
/// reach, as from a helper that names what both refer to, is neither's
/// own. A closing's advice says what to do, and what an update does is its
/// claims' to say, which the self-tests' closings check: no literal of its
/// advice names an update. And no note's body mentions the update, which
/// is its closing's to name: no literal of a body says "update", in any
/// input, or holds the literals update_cmd formats the update command with.
/// The rest of Go's TestOneClosing.
fn closing_words_checks(s: &Source, errs: &mut Vec<String>) {
    let consts = Consts::of(s);
    let (advice, claimed, bodies) = closing_words(s, &consts, errs);
    for a in &advice {
        let lower = replace_specs(&a.text, " ").to_lowercase();
        for w in lower.split(|c: char| !c.is_alphabetic() && c != '\'') {
            if w.strip_suffix("'s").unwrap_or(w) == "update" || w == "updates" {
                errs.push(format!(
                    "{}: a closing's advice says {:?}, which names an update.\nWhat an update does is the closing's claims' to say, which the self-tests' closings check against what it does: say it in a field of Claims, or say nothing of it.",
                    a.at, a.text
                ));
                break;
            }
        }
    }
    let mut advice = advice;
    advice.extend(claimed);
    // The literals update_cmd formats the update command with.
    let u = s.func("Runner::update_cmd");
    let mut cmd = Vec::new();
    let mut lits = Literals {
        consts: &consts,
        out: &mut cmd,
    };
    lits.visit_block(u.block);
    if cmd.is_empty() {
        errs.push("update_cmd formats the update command with no literal".to_string());
        return;
    }
    for b in &bodies {
        let text = replace_specs(&b.text, "%");
        if text.to_lowercase().contains("update") {
            errs.push(format!(
                "{}: a note's body says {:?}, which mentions the update.\nA body says what is wrong; what the update does, and that it is the fix, is the closing's to say: say it in a field of Claims, or say nothing of it.",
                b.at, b.text
            ));
        }
        for c in &cmd {
            if text.contains(&replace_specs(c, "%")) {
                errs.push(format!(
                    "{}: a note's body says {:?}, which holds the update command's words, {c:?}.\nA body says what is wrong; what the update does, and that it is the fix, is the closing's to say: say it in a field of Claims, or say nothing of it.",
                    b.at, b.text
                ));
            }
        }
    }
    let mut both = HashSet::new();
    for a in &advice {
        for b in &bodies {
            if a.at == b.at {
                both.insert(a.at.clone());
            }
        }
    }
    // A closing's sentence, and the closing's words it is from.
    let mut said: BTreeMap<String, String> = BTreeMap::new();
    for a in &advice {
        if both.contains(&a.at) {
            continue;
        }
        for sn in sentences(&a.text) {
            if words(&sn) >= 2 {
                said.insert(sn, a.text.clone());
            }
        }
    }
    for b in &bodies {
        if both.contains(&b.at) {
            continue;
        }
        for sn in sentences(&b.text) {
            let padded = format!(" {sn} ");
            for (c, from) in &said {
                if sn == *c || words(c) >= 3 && padded.contains(&format!(" {c} ")) {
                    errs.push(format!(
                        "{}: a note's body says {c:?}, which a closing says, in {from:?}: give it in the note's default closing.",
                        b.at
                    ));
                }
            }
        }
    }
}

/// A string a literal or a constant gives, and where. Go: text.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Text {
    text: String,
    at: String,
}

/// The string constants of the crate, by name: a `const` of a string, or
/// of a struct whose fields are strings, as toolchain's facts are. A name
/// two constants of different values have is none.
struct Consts(HashMap<String, Option<ConstVal>>);

#[derive(Clone, Debug, PartialEq)]
enum ConstVal {
    Str(String),
    Fields(BTreeMap<String, String>),
}

impl Consts {
    fn of(s: &Source) -> Consts {
        let mut m: HashMap<String, Option<ConstVal>> = HashMap::new();
        let mut add = |name: String, e: &Expr| {
            let v = match e {
                Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(l),
                    ..
                }) => ConstVal::Str(l.value()),
                Expr::Struct(st) => {
                    let mut fs = BTreeMap::new();
                    for fv in &st.fields {
                        if let syn::Member::Named(n) = &fv.member
                            && let Expr::Lit(syn::ExprLit {
                                lit: syn::Lit::Str(l),
                                ..
                            }) = &fv.expr
                        {
                            fs.insert(n.to_string(), l.value());
                        }
                    }
                    ConstVal::Fields(fs)
                }
                _ => return,
            };
            match m.get(&name) {
                None => {
                    m.insert(name, Some(v));
                }
                Some(Some(old)) if *old == v => {}
                Some(_) => {
                    m.insert(name, None);
                }
            }
        };
        for f in s.files.iter().filter(|f| !f.test) {
            visit_items(&f.ast.items, &f.module, &mut |_, item| match item {
                Item::Const(c) => add(c.ident.to_string(), &c.expr),
                Item::Impl(imp) => {
                    for ii in &imp.items {
                        if let ImplItem::Const(c) = ii
                            && cfg_holds(&c.attrs)
                        {
                            add(c.ident.to_string(), &c.expr);
                        }
                    }
                }
                _ => {}
            });
        }
        Consts(m)
    }

    /// The string constant `name`.
    fn str(&self, name: &str) -> Option<String> {
        match self.0.get(name) {
            Some(Some(ConstVal::Str(s))) => Some(s.clone()),
            _ => None,
        }
    }

    /// The words of a constant expression: a string constant, a field of
    /// a constant of fields, as `TEST_COMMAND.rust`, or a constant whose
    /// Go verbs a call fills, as `LINK_FIX.replacen("%s", it, 1)`, with
    /// what fills it as its words, where it is a constant, or a format
    /// spec, `{}`, where it is a value.
    fn value(&self, e: &Expr) -> Option<String> {
        match e {
            Expr::Path(p) if p.qself.is_none() => {
                self.str(&p.path.segments.last()?.ident.to_string())
            }
            Expr::Field(f) => {
                let (Expr::Path(p), syn::Member::Named(n)) = (&*f.base, &f.member) else {
                    return None;
                };
                match self.0.get(&p.path.segments.last()?.ident.to_string()) {
                    Some(Some(ConstVal::Fields(fs))) => fs.get(&n.to_string()).cloned(),
                    _ => None,
                }
            }
            Expr::MethodCall(m) if m.method == "replacen" || m.method == "replace" => {
                let v = self.value(&m.receiver)?;
                let Some(Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(pat),
                    ..
                })) = m.args.first()
                else {
                    return Some(v);
                };
                let with = m
                    .args
                    .iter()
                    .nth(1)
                    .and_then(|w| self.value(w))
                    .unwrap_or_else(|| "{}".to_string());
                if m.method == "replace" {
                    return Some(v.replace(&pat.value(), &with));
                }
                match m.args.iter().nth(2) {
                    Some(Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(n),
                        ..
                    })) => Some(v.replacen(&pat.value(), &with, n.base10_parse().ok()?)),
                    _ => None,
                }
            }
            Expr::Paren(p) => self.value(&p.expr),
            Expr::Group(g) => self.value(&g.expr),
            Expr::Reference(r) => self.value(&r.expr),
            _ => None,
        }
    }
}

/// Collects the string literals and constants a block names, and those of
/// its macros' arguments. Go: the constants of updateCmd's body.
struct Literals<'a> {
    consts: &'a Consts,
    out: &'a mut Vec<String>,
}

impl<'ast> Visit<'ast> for Literals<'_> {
    fn visit_expr(&mut self, e: &'ast Expr) {
        if let Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(l),
            ..
        }) = e
        {
            self.out.push(l.value());
            return;
        }
        if let Some(v) = self.consts.value(e)
            && !matches!(e, Expr::MethodCall(_))
        {
            self.out.push(v);
            return;
        }
        if let Expr::Macro(m) = e {
            if let Ok(args) = m
                .mac
                .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
            {
                for a in &args {
                    self.visit_expr(a);
                }
            }
            return;
        }
        visit::visit_expr(self, e);
    }
    fn visit_stmt(&mut self, s: &'ast Stmt) {
        if stmt_holds(s) {
            visit::visit_stmt(self, s);
        }
    }
}

/// What the literals of the source flow into: a function's binding, by
/// the function's index and the binding's name; a struct's field, by the
/// struct's name and the field's; or what a function returns. Go:
/// types.Object.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Obj {
    Local(usize, String),
    Field(String, String),
    Fn(usize),
}

/// What is assigned to each binding and field, the calls of each function,
/// and what it returns, through the source's functions, each expression
/// with the function it is in. syn knows no types, so a call or a field
/// is resolved by the types the source writes (see [`Flow::type_of`]):
/// a method by its receiver's type, and a field by its base's, or, where
/// the source writes no type for them, by its name, where one type has a
/// method or one struct a field of that name; and a function by its path
/// and the `use` items of its file.
struct Flow<'a> {
    funcs: Vec<Func<'a>>,
    consts: &'a Consts,
    /// Each function's parameters' names, past its receiver.
    params: Vec<Vec<String>>,
    receiver: Vec<bool>,
    /// The names each function binds, its closures' among them, with the
    /// type the source writes for each, or the expression it binds first.
    bindings: Vec<HashMap<String, Binding>>,
    /// Each struct's fields' types, by the struct's name.
    structs: HashMap<String, HashMap<String, Type>>,
    /// The structs that declare each field name.
    owners: HashMap<String, Vec<String>>,
    /// The types that have a method of each name.
    method_types: HashMap<String, BTreeSet<String>>,
    /// Each file's `use` items: what each name it imports is, as a path.
    imports: HashMap<String, HashMap<String, Vec<String>>>,
    assigned: HashMap<Obj, Vec<(usize, Expr)>>,
    calls: HashMap<usize, Vec<(usize, Vec<Expr>)>>,
    returns: HashMap<usize, Vec<(usize, Expr)>>,
}

/// A name a function binds: the type the source writes for it, or what it
/// binds.
#[derive(Default)]
struct Binding {
    ty: Option<Type>,
    init: Option<Expr>,
}

/// The methods whose result is their receiver's value, through the
/// wrappers [`strip`] removes.
const PASSTHROUGH: &[&str] = &[
    "as_deref",
    "as_mut",
    "as_ref",
    "borrow",
    "borrow_mut",
    "clone",
    "deref",
    "expect",
    "get_mut",
    "to_owned",
    "unwrap",
    "unwrap_or_default",
];

/// The functions that port what Go's standard library does, as fmt writes
/// bytes into a string, where Go's flows read only a call's arguments: what
/// a call of one returns is what its arguments give at that call, and not
/// what every call's give.
const CONVERSIONS: &[&str] = &["internal::utf8::to_string", "perturbations::trim_newline"];

/// The crates outside hypercase a path may name.
fn external(first: &str) -> bool {
    !["crate", "self", "super"].contains(&first)
}

impl<'a> Flow<'a> {
    fn new(s: &'a Source, consts: &'a Consts) -> Flow<'a> {
        let funcs = s.funcs();
        let mut structs: HashMap<String, HashMap<String, Type>> = HashMap::new();
        let mut owners: HashMap<String, Vec<String>> = HashMap::new();
        let mut imports = HashMap::new();
        for f in s.files.iter().filter(|f| !f.test) {
            visit_items(&f.ast.items, &f.module, &mut |_, item| {
                if let Item::Struct(st) = item {
                    let fields = structs.entry(st.ident.to_string()).or_default();
                    for fd in &st.fields {
                        if let Some(id) = &fd.ident {
                            fields.insert(id.to_string(), fd.ty.clone());
                            owners
                                .entry(id.to_string())
                                .or_default()
                                .push(st.ident.to_string());
                        }
                    }
                }
            });
            let mut m = HashMap::new();
            for item in &f.ast.items {
                if let Item::Use(u) = item
                    && cfg_holds(&u.attrs)
                {
                    use_tree(&u.tree, &mut Vec::new(), &mut m);
                }
            }
            imports.insert(f.rel.clone(), m);
        }
        let mut method_types: HashMap<String, BTreeSet<String>> = HashMap::new();
        let mut params = Vec::new();
        let mut receiver = Vec::new();
        let mut bindings = Vec::new();
        for f in &funcs {
            let mut ps = Vec::new();
            let mut bs: HashMap<String, Binding> = HashMap::new();
            let mut recv = false;
            for arg in &f.sig.inputs {
                match arg {
                    FnArg::Receiver(_) => recv = true,
                    FnArg::Typed(pt) => {
                        ps.push(match &*pt.pat {
                            Pat::Ident(id) => id.ident.to_string(),
                            _ => "_".to_string(),
                        });
                        for n in pat_names(&pt.pat) {
                            bs.entry(n).or_insert(Binding {
                                ty: Some((*pt.ty).clone()),
                                init: None,
                            });
                        }
                    }
                }
            }
            if recv && let Some(ty) = &f.ty {
                method_types
                    .entry(f.name.clone())
                    .or_default()
                    .insert(ty.clone());
            }
            let mut b = Bound(HashMap::new());
            b.visit_block(f.block);
            for (n, binding) in b.0 {
                bs.entry(n).or_insert(binding);
            }
            params.push(ps);
            receiver.push(recv);
            bindings.push(bs);
        }
        let mut flow = Flow {
            funcs,
            consts,
            params,
            receiver,
            bindings,
            structs,
            owners,
            method_types,
            imports,
            assigned: HashMap::new(),
            calls: HashMap::new(),
            returns: HashMap::new(),
        };
        for i in 0..flow.funcs.len() {
            let mut c = Collect {
                flow: &flow,
                i,
                closures: 0,
                assigned: Vec::new(),
                calls: Vec::new(),
                returns: Vec::new(),
            };
            let block = flow.funcs[i].block;
            c.visit_block(block);
            if let Some(last) = block.stmts.last()
                && let Stmt::Expr(tail, None) = last
                && stmt_holds(last)
            {
                c.returns.push(tail.clone());
            }
            let (assigned, calls, returns) = (c.assigned, c.calls, c.returns);
            for (o, e) in assigned {
                flow.assigned.entry(o).or_default().push((i, e));
            }
            for (f, args) in calls {
                flow.calls.entry(f).or_default().push((i, args));
            }
            for e in returns {
                flow.returns.entry(i).or_default().push((i, e));
            }
        }
        flow
    }

    /// The type the source writes for an expression of the function
    /// `ctx`, by its name, through references and the wrappers [`strip`]
    /// removes: a binding's declared type or its value's, a field's
    /// declared type, what a function or method declares it returns, a
    /// struct literal's.
    fn type_of(&self, ctx: usize, e: &Expr, depth: usize) -> Option<String> {
        if depth > 8 {
            return None;
        }
        let own = self.funcs[ctx].ty.as_deref();
        match e {
            Expr::Path(p) => {
                let id = p.path.get_ident()?.to_string();
                if id == "self" {
                    return own.map(str::to_string);
                }
                let b = self.bindings[ctx].get(&id)?;
                match (&b.ty, &b.init) {
                    (Some(t), _) => strip(t, own),
                    (None, Some(init)) => self.type_of(ctx, init, depth + 1),
                    _ => None,
                }
            }
            Expr::Field(f) => {
                let syn::Member::Named(n) = &f.member else {
                    return None;
                };
                let t = self.type_of(ctx, &f.base, depth + 1)?;
                strip(self.structs.get(&t)?.get(&n.to_string())?, Some(&t))
            }
            Expr::MethodCall(m) => {
                let name = m.method.to_string();
                if PASSTHROUGH.contains(&name.as_str()) {
                    return self.type_of(ctx, &m.receiver, depth + 1);
                }
                let t = self.type_of(ctx, &m.receiver, depth + 1)?;
                let f = (0..self.funcs.len()).find(|&i| {
                    self.funcs[i].name == name && self.funcs[i].ty.as_deref() == Some(&t)
                })?;
                ret(&self.funcs[f].sig.output, Some(&t))
            }
            Expr::Call(c) => {
                let Expr::Path(p) = &*c.func else {
                    return None;
                };
                let segs: Vec<String> = p
                    .path
                    .segments
                    .iter()
                    .map(|s| s.ident.to_string())
                    .collect();
                match &segs[..] {
                    [.., q, name]
                        if q == "Self" || q.chars().next().is_some_and(char::is_uppercase) =>
                    {
                        let q = if q == "Self" {
                            own?.to_string()
                        } else {
                            q.clone()
                        };
                        match (0..self.funcs.len()).find(|&i| {
                            self.funcs[i].name == *name && self.funcs[i].ty.as_deref() == Some(&q)
                        }) {
                            Some(f) => ret(&self.funcs[f].sig.output, Some(&q)),
                            None if name == "default" || name == "new" => Some(q),
                            None => None,
                        }
                    }
                    _ => {
                        let fs = self.resolve_call(ctx, &c.func);
                        match fs[..] {
                            [f] => ret(&self.funcs[f].sig.output, None),
                            _ => None,
                        }
                    }
                }
            }
            Expr::Struct(st) => {
                let last = st.path.segments.last()?.ident.to_string();
                if last == "Self" {
                    own.map(str::to_string)
                } else {
                    Some(last)
                }
            }
            Expr::Paren(x) => self.type_of(ctx, &x.expr, depth + 1),
            Expr::Group(x) => self.type_of(ctx, &x.expr, depth + 1),
            Expr::Reference(x) => self.type_of(ctx, &x.expr, depth + 1),
            Expr::Try(x) => self.type_of(ctx, &x.expr, depth + 1),
            Expr::Unary(x) if matches!(x.op, syn::UnOp::Deref(_)) => {
                self.type_of(ctx, &x.expr, depth + 1)
            }
            Expr::Cast(x) => strip(&x.ty, own),
            _ => None,
        }
    }

    /// The fields `name` of `base`, read in the function `ctx`: of the
    /// struct the source writes for the base, or else of the one struct
    /// that declares a field of the name, or of each struct of
    /// [`STARTS`], for a name only they declare.
    fn field(&self, ctx: usize, base: &Expr, name: &str) -> Vec<Obj> {
        if let Some(t) = self.type_of(ctx, base, 0)
            && self.structs.get(&t).is_some_and(|fs| fs.contains_key(name))
        {
            return vec![Obj::Field(t, name.to_string())];
        }
        let owners = self.owners.get(name).map_or(&[][..], Vec::as_slice);
        if owners.len() == 1 || STARTS.iter().any(|(f, sts)| *f == name && sts == &owners) {
            owners
                .iter()
                .map(|o| Obj::Field(o.clone(), name.to_string()))
                .collect()
        } else {
            Vec::new()
        }
    }

    /// The functions a call of the path `func`, in the function `ctx`,
    /// calls: an associated function of the type the path names, or a free
    /// function the path names, as the file's `use` items import it.
    fn resolve_call(&self, ctx: usize, func: &Expr) -> Vec<usize> {
        let Expr::Path(p) = func else {
            return Vec::new();
        };
        let segs: Vec<String> = p
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        let own = &self.funcs[ctx];
        match &segs[..] {
            [] => Vec::new(),
            [name] if self.bindings[ctx].contains_key(name) => Vec::new(),
            [.., q, name] if q == "Self" || q.chars().next().is_some_and(char::is_uppercase) => {
                let q = if q == "Self" {
                    own.ty.clone()
                } else {
                    Some(q.clone())
                };
                (0..self.funcs.len())
                    .filter(|&i| self.funcs[i].name == *name && self.funcs[i].ty == q)
                    .collect()
            }
            [first, rest @ ..] => {
                let imports = &self.imports[&own.file.rel];
                // The path from the crate root, as far as the file's use
                // items tell; a module named by none is the crate's.
                let full: Vec<String> = match imports.get(first) {
                    Some(p) => p.iter().chain(rest).cloned().collect(),
                    None => segs.clone(),
                };
                if full.len() > 1 && external(&full[0]) && imports.contains_key(first) {
                    return Vec::new();
                }
                if segs.len() == 1 && !imports.contains_key(first) {
                    // A function of the file's own module, or one a glob
                    // imports.
                    let local: Vec<usize> = (0..self.funcs.len())
                        .filter(|&i| {
                            self.funcs[i].ty.is_none()
                                && self.funcs[i].name == *first
                                && self.funcs[i].file.module == own.file.module
                        })
                        .collect();
                    if !local.is_empty() {
                        return local;
                    }
                }
                let name = full.last().unwrap();
                let module = full.len().checked_sub(2).map(|i| full[i].clone());
                (0..self.funcs.len())
                    .filter(|&i| {
                        let f = &self.funcs[i];
                        f.ty.is_none()
                            && f.name == *name
                            && module.as_ref().is_none_or(|m| {
                                ["crate", "self", "super"].contains(&m.as_str())
                                    || f.key.split("::").any(|s| s == m)
                            })
                    })
                    .collect()
            }
        }
    }

    /// The methods a call of `name` on `recv`, in the function `ctx`,
    /// calls: of the type the source writes for the receiver, or of the
    /// one type that has a method of the name.
    fn resolve_method(&self, ctx: usize, recv: &Expr, name: &str) -> Vec<usize> {
        let ty = match self.type_of(ctx, recv, 0) {
            Some(t) => Some(t),
            None => match self.method_types.get(name) {
                Some(ts) if ts.len() == 1 => ts.iter().next().cloned(),
                _ => None,
            },
        };
        let Some(ty) = ty else {
            return Vec::new();
        };
        (0..self.funcs.len())
            .filter(|&i| {
                self.receiver[i]
                    && self.funcs[i].name == name
                    && self.funcs[i].ty.as_deref() == Some(&ty)
            })
            .collect()
    }

    /// The texts that flow into `o`, each object once over `seen`. Go:
    /// flows.
    fn flows(&self, o: &Obj, seen: &mut HashSet<Obj>) -> Vec<Text> {
        if !seen.insert(o.clone()) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for (ctx, e) in self.assigned.get(o).into_iter().flatten() {
            out.extend(self.in_expr(*ctx, e, seen));
        }
        if let Obj::Fn(f) = o {
            for (ctx, e) in self.returns.get(f).into_iter().flatten() {
                out.extend(self.in_expr(*ctx, e, seen));
            }
        }
        if let Obj::Local(f, name) = o
            && let Some(k) = self.params[*f].iter().position(|p| p == name)
        {
            for (ctx, args) in self.calls.get(f).into_iter().flatten() {
                if let Some(a) = args.get(k) {
                    out.extend(self.in_expr(*ctx, a, seen));
                }
            }
        }
        out
    }

    /// The texts an expression of the function `ctx` gives. Go: in.
    fn in_expr(&self, ctx: usize, e: &Expr, seen: &mut HashSet<Obj>) -> Vec<Text> {
        let mut v = In {
            flow: self,
            ctx,
            seen,
            whole: 0,
            out: Vec::new(),
        };
        v.visit_expr(e);
        v.out
    }

    /// The texts a function's whole body gives, each of its statements'.
    /// Go: in of a body.
    fn in_body(&self, ctx: usize, seen: &mut HashSet<Obj>) -> Vec<Text> {
        let mut v = In {
            flow: self,
            ctx,
            seen,
            whole: 1,
            out: Vec::new(),
        };
        v.visit_block(self.funcs[ctx].block);
        v.out
    }

    fn index(&self, key: &str) -> usize {
        let found: Vec<usize> = (0..self.funcs.len())
            .filter(|&i| self.funcs[i].key == key)
            .collect();
        match found[..] {
            [i] => i,
            _ => panic!("the crate declares {} functions {key}", found.len()),
        }
    }
}

/// A type's name, through references and the wrappers whose value is
/// another's (Box, Rc, Arc, RefCell, Cell, Ref, RefMut, Option, and a
/// Result's value), with Self as `own`.
fn strip(t: &Type, own: Option<&str>) -> Option<String> {
    match t {
        Type::Reference(r) => strip(&r.elem, own),
        Type::Paren(p) => strip(&p.elem, own),
        Type::Group(g) => strip(&g.elem, own),
        Type::Path(p) => {
            let seg = p.path.segments.last()?;
            let name = seg.ident.to_string();
            if [
                "Box", "Rc", "Arc", "RefCell", "Cell", "Ref", "RefMut", "Option", "Result",
            ]
            .contains(&name.as_str())
                && let syn::PathArguments::AngleBracketed(a) = &seg.arguments
                && let Some(syn::GenericArgument::Type(inner)) = a.args.first()
            {
                return strip(inner, own);
            }
            if name == "Self" {
                return own.map(str::to_string);
            }
            Some(name)
        }
        _ => None,
    }
}

/// What a function declares it returns, by name, as [`strip`] gives it.
fn ret(r: &syn::ReturnType, own: Option<&str>) -> Option<String> {
    match r {
        syn::ReturnType::Default => None,
        syn::ReturnType::Type(_, t) => strip(t, own),
    }
}

/// Adds what a `use` tree imports to `out`: each name, by the path it
/// stands for.
fn use_tree(t: &syn::UseTree, prefix: &mut Vec<String>, out: &mut HashMap<String, Vec<String>>) {
    match t {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            use_tree(&p.tree, prefix, out);
            prefix.pop();
        }
        syn::UseTree::Name(n) => {
            let mut full = prefix.clone();
            full.push(n.ident.to_string());
            let name = if n.ident == "self" {
                prefix.last().cloned().unwrap_or_default()
            } else {
                n.ident.to_string()
            };
            if n.ident == "self" {
                full.pop();
            }
            out.insert(name, full);
        }
        syn::UseTree::Rename(r) => {
            let mut full = prefix.clone();
            full.push(r.ident.to_string());
            if r.ident == "self" {
                full.pop();
            }
            out.insert(r.rename.to_string(), full);
        }
        syn::UseTree::Glob(_) => {}
        syn::UseTree::Group(g) => {
            for t in &g.items {
                use_tree(t, prefix, out);
            }
        }
    }
}

/// The arguments of a macro, where they parse as expressions.
fn mac_args(mac: &syn::Macro) -> Vec<Expr> {
    mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        .map(|p| p.into_iter().collect())
        .unwrap_or_default()
}

/// The names a block binds, in its patterns, with the type the source
/// writes for each or the expression a `let` binds it to first.
struct Bound(HashMap<String, Binding>);

impl<'ast> Visit<'ast> for Bound {
    fn visit_local(&mut self, l: &'ast syn::Local) {
        if let Pat::Type(pt) = &l.pat {
            for n in pat_names(&pt.pat) {
                self.0.entry(n).or_insert(Binding {
                    ty: Some((*pt.ty).clone()),
                    init: None,
                });
            }
        } else if let Pat::Ident(id) = &l.pat
            && let Some(init) = &l.init
        {
            self.0.entry(id.ident.to_string()).or_insert(Binding {
                ty: None,
                init: Some((*init.expr).clone()),
            });
        }
        visit::visit_local(self, l);
    }
    fn visit_expr_closure(&mut self, c: &'ast syn::ExprClosure) {
        for p in &c.inputs {
            if let Pat::Type(pt) = p {
                for n in pat_names(&pt.pat) {
                    self.0.entry(n).or_insert(Binding {
                        ty: Some((*pt.ty).clone()),
                        init: None,
                    });
                }
            }
        }
        visit::visit_expr_closure(self, c);
    }
    fn visit_pat(&mut self, p: &'ast Pat) {
        for n in pat_names(p) {
            self.0.entry(n).or_default();
        }
        visit::visit_pat(self, p);
    }
    fn visit_item(&mut self, _: &'ast Item) {}
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for a in mac_args(mac) {
            self.visit_expr(&a);
        }
    }
}

/// Collects one function's assignments, calls and returns.
struct Collect<'f, 'a> {
    flow: &'f Flow<'a>,
    i: usize,
    /// How many closures deep the visit is: a return in a closure is the
    /// closure's.
    closures: usize,
    assigned: Vec<(Obj, Expr)>,
    calls: Vec<(usize, Vec<Expr>)>,
    returns: Vec<Expr>,
}

impl Collect<'_, '_> {
    /// The objects an assignment's left side may be.
    fn target(&self, e: &Expr) -> Vec<Obj> {
        match e {
            Expr::Path(p) => p
                .path
                .get_ident()
                .map(|id| id.to_string())
                .filter(|id| self.flow.bindings[self.i].contains_key(id))
                .map(|id| Obj::Local(self.i, id))
                .into_iter()
                .collect(),
            Expr::Field(f) => match &f.member {
                syn::Member::Named(n) => self.flow.field(self.i, &f.base, &n.to_string()),
                syn::Member::Unnamed(_) => Vec::new(),
            },
            Expr::Paren(p) => self.target(&p.expr),
            Expr::Unary(u) => self.target(&u.expr),
            _ => Vec::new(),
        }
    }
}

impl<'ast> Visit<'ast> for Collect<'_, '_> {
    fn visit_stmt(&mut self, s: &'ast Stmt) {
        if stmt_holds(s) {
            visit::visit_stmt(self, s);
        }
    }
    fn visit_item(&mut self, _: &'ast Item) {}

    fn visit_local(&mut self, l: &'ast syn::Local) {
        if let Some(init) = &l.init {
            let pat = match &l.pat {
                Pat::Type(pt) => &*pt.pat,
                p => p,
            };
            match (pat, &*init.expr) {
                (Pat::Ident(id), e) => self
                    .assigned
                    .push((Obj::Local(self.i, id.ident.to_string()), e.clone())),
                (Pat::Tuple(pt), Expr::Tuple(et)) if pt.elems.len() == et.elems.len() => {
                    for (p, e) in pt.elems.iter().zip(&et.elems) {
                        if let Pat::Ident(id) = p {
                            self.assigned
                                .push((Obj::Local(self.i, id.ident.to_string()), e.clone()));
                        }
                    }
                }
                _ => {}
            }
        }
        visit::visit_local(self, l);
    }

    fn visit_expr_assign(&mut self, e: &'ast syn::ExprAssign) {
        for o in self.target(&e.left) {
            self.assigned.push((o, (*e.right).clone()));
        }
        visit::visit_expr_assign(self, e);
    }

    fn visit_expr_binary(&mut self, e: &'ast syn::ExprBinary) {
        if let syn::BinOp::AddAssign(_) = e.op {
            for o in self.target(&e.left) {
                self.assigned.push((o, (*e.right).clone()));
            }
        }
        visit::visit_expr_binary(self, e);
    }

    fn visit_expr_struct(&mut self, e: &'ast syn::ExprStruct) {
        let st = match e.path.segments.last().map(|s| s.ident.to_string()) {
            Some(s) if s == "Self" => self.flow.funcs[self.i].ty.clone(),
            s => s,
        };
        if let Some(st) = st {
            for fv in &e.fields {
                if let syn::Member::Named(n) = &fv.member {
                    self.assigned
                        .push((Obj::Field(st.clone(), n.to_string()), fv.expr.clone()));
                }
            }
        }
        visit::visit_expr_struct(self, e);
    }

    fn visit_expr_call(&mut self, e: &'ast syn::ExprCall) {
        for f in self.flow.resolve_call(self.i, &e.func) {
            let skip = usize::from(self.flow.receiver[f]);
            self.calls
                .push((f, e.args.iter().skip(skip).cloned().collect()));
        }
        visit::visit_expr_call(self, e);
    }

    fn visit_expr_method_call(&mut self, e: &'ast syn::ExprMethodCall) {
        for f in self
            .flow
            .resolve_method(self.i, &e.receiver, &e.method.to_string())
        {
            self.calls.push((f, e.args.iter().cloned().collect()));
        }
        visit::visit_expr_method_call(self, e);
    }

    fn visit_expr_closure(&mut self, e: &'ast syn::ExprClosure) {
        self.closures += 1;
        visit::visit_expr_closure(self, e);
        self.closures -= 1;
    }

    fn visit_expr_return(&mut self, e: &'ast syn::ExprReturn) {
        if self.closures == 0
            && let Some(x) = &e.expr
        {
            self.returns.push((**x).clone());
        }
        visit::visit_expr_return(self, e);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for a in mac_args(mac) {
            self.visit_expr(&a);
        }
    }
}

/// Finds the texts an expression gives: its literals and the constants it
/// names, and what flows into the bindings and fields it reads and the
/// functions it calls.
///
/// A Go expression holds no statement but in a function literal, whose
/// body `in` reads whole. A Rust block, `if`, `match` or loop is an
/// expression whose statements are a Go function's statements, which
/// `in` doesn't read: what they assign, call and return [`Collect`]
/// records. So an expression's block gives only its value, its tail, and
/// an `if` or `match` only its branches' values; a loop, a `return`, a
/// `continue` give none. A Result's `?` gives none either: it takes the
/// value and the error apart, as Go's `v, err := f()` does, whose
/// assignment Go records nothing of, its sides' lengths differing. A
/// closure's body, a function literal's, is read whole, as a body
/// [`Flow::in_body`] reads.
struct In<'f, 'a, 's> {
    flow: &'f Flow<'a>,
    ctx: usize,
    seen: &'s mut HashSet<Obj>,
    /// How many closures' or bodies' whole statements deep the visit is.
    whole: usize,
    out: Vec<Text>,
}

impl In<'_, '_, '_> {
    /// What a block gives as a value: its tail's texts.
    fn value(&mut self, b: &Block) {
        if let Some(last) = b.stmts.last()
            && let Stmt::Expr(tail, None) = last
            && stmt_holds(last)
        {
            self.visit_expr(tail);
        }
    }

    fn text(&mut self, text: String, span: Span) {
        let at = self.flow.funcs[self.ctx].file.at(span);
        self.out.push(Text { text, at });
    }

    /// What a name a function reads gives: a binding's flow, or a
    /// constant's words.
    fn name(&mut self, name: &str, span: Span) {
        if self.flow.bindings[self.ctx].contains_key(name) {
            let got = self
                .flow
                .flows(&Obj::Local(self.ctx, name.to_string()), self.seen);
            self.out.extend(got);
        } else if let Some(v) = self.flow.consts.str(name) {
            self.text(v, span);
        }
    }
}

impl<'ast> Visit<'ast> for In<'_, '_, '_> {
    fn visit_expr(&mut self, e: &'ast Expr) {
        match e {
            Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(l),
                ..
            }) => self.text(l.value(), l.span()),
            Expr::Path(p) => {
                if let Some(id) = p.path.get_ident() {
                    self.name(&id.to_string(), p.span());
                } else if let Some(v) = self.flow.consts.value(e) {
                    self.text(v, p.span());
                }
            }
            Expr::Field(f) => {
                if let Some(v) = self.flow.consts.value(e) {
                    self.text(v, f.span());
                    return;
                }
                if let syn::Member::Named(n) = &f.member {
                    for o in self.flow.field(self.ctx, &f.base, &n.to_string()) {
                        let got = self.flow.flows(&o, self.seen);
                        self.out.extend(got);
                    }
                }
                self.visit_expr(&f.base);
            }
            Expr::Call(c) => {
                for f in self.flow.resolve_call(self.ctx, &c.func) {
                    if CONVERSIONS.contains(&self.flow.funcs[f].key.as_str()) {
                        continue;
                    }
                    let got = self.flow.flows(&Obj::Fn(f), self.seen);
                    self.out.extend(got);
                }
                if !matches!(&*c.func, Expr::Path(_)) {
                    self.visit_expr(&c.func);
                }
                for a in &c.args {
                    self.visit_expr(a);
                }
            }
            Expr::MethodCall(m) => {
                for f in self
                    .flow
                    .resolve_method(self.ctx, &m.receiver, &m.method.to_string())
                {
                    let got = self.flow.flows(&Obj::Fn(f), self.seen);
                    self.out.extend(got);
                }
                self.visit_expr(&m.receiver);
                for a in &m.args {
                    self.visit_expr(a);
                }
            }
            Expr::Closure(c) => {
                self.whole += 1;
                self.visit_expr(&c.body);
                self.whole -= 1;
            }
            _ if self.whole > 0 => visit::visit_expr(self, e),
            Expr::Block(b) => self.value(&b.block),
            Expr::Unsafe(b) => self.value(&b.block),
            Expr::If(i) => {
                self.value(&i.then_branch);
                if let Some((_, els)) = &i.else_branch {
                    self.visit_expr(els);
                }
            }
            Expr::Match(m) => {
                for arm in &m.arms {
                    self.visit_expr(&arm.body);
                }
            }
            Expr::Loop(_)
            | Expr::While(_)
            | Expr::ForLoop(_)
            | Expr::Return(_)
            | Expr::Continue(_)
            | Expr::Break(_)
            | Expr::Try(_) => {}
            _ => visit::visit_expr(self, e),
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let args = mac_args(mac);
        let named: HashSet<String> = args
            .iter()
            .filter_map(|a| match a {
                Expr::Assign(x) => match &*x.left {
                    Expr::Path(p) => p.path.get_ident().map(|i| i.to_string()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        for a in &args {
            self.visit_expr(a);
            // A name a literal's spec captures, as `{u}`, is what the
            // literal formats there.
            if let Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(l),
                ..
            }) = a
            {
                for name in captured(&l.value()) {
                    if !named.contains(&name) {
                        self.name(&name, l.span());
                    }
                }
            }
        }
    }

    fn visit_stmt(&mut self, s: &'ast Stmt) {
        if stmt_holds(s) {
            visit::visit_stmt(self, s);
        }
    }
    fn visit_item(&mut self, _: &'ast Item) {}
    fn visit_pat(&mut self, _: &'ast Pat) {}
    fn visit_type(&mut self, _: &'ast Type) {}
}

/// The names a format literal's specs capture, as `{u}` and `{u:?}`.
fn captured(lit: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = lit;
    while let Some(c) = rest.chars().next() {
        if rest.starts_with("{{") || rest.starts_with("}}") {
            rest = &rest[2..];
        } else if c == '{'
            && let Some(end) = rest.find('}')
        {
            let spec = &rest[1..end];
            let arg = spec.split_once(':').map_or(spec, |(a, _)| a);
            if arg
                .chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c == '_')
            {
                out.push(arg.to_string());
            }
            rest = &rest[end + 1..];
        } else {
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// The literals that make the advice of the crate's closings, those of
/// what their claims say, and those that make its notes' bodies, however
/// an expression gives them: in a note's or a closing's literal or an
/// assignment to its field, or in what is assigned to a binding, a field
/// or a parameter they take, or what a function they call returns,
/// followed to the literals and constants, through every module of the
/// crate, archive's among them. What a function of another crate or the
/// standard library returns is data to it, as what the corpus holds is.
/// Go: closingWords.
fn closing_words(
    s: &Source,
    consts: &Consts,
    errs: &mut Vec<String>,
) -> (Vec<Text>, Vec<Text>, Vec<Text>) {
    // The fields the flows start from are all the crate's of their names:
    // a field whose base's type the source doesn't write is followed by
    // its name.
    for (field, sts) in STARTS {
        let mut declared = Vec::new();
        for f in s.files.iter().filter(|f| !f.test) {
            visit_items(&f.ast.items, &f.module, &mut |_, item| {
                if let Item::Struct(x) = item
                    && x.fields
                        .iter()
                        .any(|fd| fd.ident.as_ref().is_some_and(|i| i == field))
                {
                    declared.push(x.ident.to_string());
                }
            });
        }
        declared.sort();
        if declared != *sts {
            errs.push(format!(
                "the structs that declare a field {field} are {declared:?}, and the words of a closing's {field} are followed by the field's name, which must be {sts:?}'s alone."
            ));
        }
    }
    let flow = Flow::new(s, consts);
    let start = |field: &'static str| -> Vec<Obj> {
        let sts = STARTS
            .iter()
            .find(|(f, _)| *f == field)
            .map_or(&[][..], |(_, sts)| sts);
        sts.iter()
            .map(|st| Obj::Field(st.to_string(), field.to_string()))
            .collect()
    };
    let mut seen = HashSet::new();
    let mut advice = Vec::new();
    for o in start("advice") {
        advice.extend(flow.flows(&o, &mut seen));
    }
    // What claims say is the words of the functions that render them.
    let mut claimed = Vec::new();
    for name in ["Staging::text", "Staging::does", "closing::staged"] {
        claimed.extend(flow.in_body(flow.index(name), &mut seen));
    }
    seen.clear();
    let mut bodies = Vec::new();
    for o in start("body") {
        bodies.extend(flow.flows(&o, &mut seen));
    }
    // A literal reaches by more than one way, as a field's value and as
    // what a function returns: each is given once.
    fn once(ts: Vec<Text>) -> Vec<Text> {
        let mut had = HashSet::new();
        ts.into_iter().filter(|t| had.insert(t.clone())).collect()
    }
    (once(advice), once(claimed), once(bodies))
}

/// The fields the flows of [`closing_words`] start from, each by the
/// structs that declare it, sorted: a closing's advice and a note's body,
/// and those of a fault of T's, which the runner gives a note of and its
/// closing. Go follows a fault's fields by their objects, from where the
/// runner gives them.
const STARTS: &[(&str, &[&str])] = &[
    ("advice", &["Closing", "TFault"]),
    ("body", &["Note", "TFault"]),
];

// ---------------------------------------------------------------------------
// MESSAGE_SITES.

/// The sites of each function but report, each by what it is and its
/// message, with what it reports, which is no hypercase's note. Their order is
/// free. A function is named as [`Func::key`] names it, and a message as
/// [`message`] gives it. Go: messageSites, each of whose rows is one here,
/// under the function that ports the one Go lists it under, but those of
/// Go's testing values. Go lists where the package passes, keeps or uses a
/// testing.TB, or a T, which embeds one, and runT's report of a cleanup's
/// panic past a Goexit through that embedded testing.TB: a T here holds no
/// handle, so none of these is a site. And Go's runner.stopped skips a hypercase
/// past a morphism that returned no product and no error, which a Rust
/// morphism can't: its run returns one or the other. The rows of a corpus
/// type's from_view that panics, and of the archive it stops, have no row
/// in Go, whose corpus type's constructor is hypercase's own and can't
/// panic.
const MESSAGE_SITES: &[(&str, &[Row])] = &[
    (
        "AnInput::view_or_stop",
        &[
            (
                "error",
                "The corpus type {}'s from_view panicked on {}: {}",
                "a corpus type's from_view's panic, on the input whose view it was given, which stops the archive",
            ),
            ("log", "stack of the panic: {}", "the stack of that panic"),
        ],
    ),
    (
        "run::emit_hypercases",
        &[(
            "skip",
            "{}: {}'s hypercase doesn't run, since {why}.",
            "a hypercase of an archive that stopped before it, as a corpus type's from_view panicked: it fails nothing",
        )],
    ),
    (
        "AnInput::run_morphism_cleanups",
        &[
            (
                "error",
                "A cleanup of the morphism {} on {} panicked: {}",
                "a morphism's cleanup's panic, on the input's Go test, past every hypercase of the input",
            ),
            ("log", "stack of the panic: {}", "the stack of that panic"),
        ],
    ),
    (
        "Runner::applies_to_no_input",
        &[
            (
                "error",
                "the suite {} applies to no input: {what} no archive whose hypercases run. A suite that applies to no input checks nothing. Add an input it applies to.",
                "a suite with no archive whose hypercases run",
            ),
            (
                "error",
                "the suite {} applies to no input: its probe says no to every input of {}. A suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.",
                "a suite whose probe says no to every input",
            ),
        ],
    ),
    (
        "Runner::check_archive",
        &[
            (
                "error",
                "reading {rel}: {}",
                "an archive that can't be read, in the root-package check",
            ),
            (
                "error",
                "{rel} has problems of form, so no test runs on it, and no update writes its files: {} Fix the archive by hand.",
                "an archive's problems of form, in the root-package check",
            ),
            (
                "error",
                "{rel}: {} Write the input's description, in prose, as the archive's comment, the text before its first section.",
                "an archive with no description, in the root-package check",
            ),
            (
                "error",
                "{rel}: {} Write each variant's description, in prose, in its about section.",
                "a variant with no description, in the root-package check",
            ),
            (
                "error",
                "{rel}: {section} states {name}, and no registry under {} lists a flaw of that name. Declare the flaw, or correct the line.",
                "a flaws line naming no registered flaw, in the root-package check",
            ),
            (
                "error",
                "{rel}: {section} states {st}, and no registry under {} lists a property of that name. Declare the property, or correct the line.",
                "a properties line naming no registered property, in the root-package check",
            ),
            (
                "error",
                "{rel}: {section}, line {}, names {}, and no corpus type of testdata/{corpus}/ in a {} registry lists a perturbation named {}. List the perturbation, or remove the line.",
                "a gap naming no perturbation, in the root-package check",
            ),
            (
                "error",
                "{rel}: {section}, line {}, names {}, and no {} registry has a test named {} over the corpus {corpus}. Register the test, or remove the line.",
                "a gap naming no test, in the root-package check",
            ),
            (
                "error",
                "reading the files of {rel} in the harness directories: {err}",
                "the files of an archive's hypercases in the harness directories of the corpus root's registries, which can't be read, in the root-package check",
            ),
        ],
    ),
    (
        "Runner::check_descriptions",
        &[
            (
                "error",
                "the flaw {} has no description. Add one: it says what the fact about an input is, in prose.",
                "a flaw with no description",
            ),
            (
                "error",
                "the property {} has no description. Add one: it says what the fact about an input is, in prose.",
                "a property with no description",
            ),
            (
                "error",
                "the corpus type {}, of testdata/{}/, has no description. Add one: it says what the type's inputs are, in prose.",
                "a corpus type with no description",
            ),
            (
                "error",
                "the perturbation {}, of the corpus type {}, has no description. Add one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.",
                "a perturbation with no description",
            ),
            (
                "error",
                "the morphism {} declares the product file {} with no description. Add one: it says what the files hold, in prose.",
                "a morphism's product file declared with no description",
            ),
            (
                "error",
                "the suite {}'s classifier {} has no description. Add one: it says what the classifier's details mean, in prose.",
                "a classifier with no description",
            ),
            (
                "error",
                "the corpus check {} has no description. Add one: it says what the check asserts, in prose.",
                "a corpus check with no description",
            ),
            (
                "error",
                "the hypothesis {} has no description. Add one: it says what the hypothesis claims, in prose.",
                "a hypothesis with no description",
            ),
            (
                "error",
                "the cross-check {} has no description. Add one: it says what the cross-check's tests have in common, in prose.",
                "a cross-check with no description",
            ),
            (
                "error",
                "the hypothesis {}'s predicate has no description. Add one: it says how the predicate classifies an input, in prose.",
                "a predicate with no description",
            ),
        ],
    ),
    (
        "Runner::find_repo",
        &[
            (
                "error",
                "the run finds no repository of the package: {err}. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. A package download is in no repository, so a run from one finds none. Run the package's tests in a git checkout of its repository.",
                "a package in no git repository, as root::NoRepoError words it",
            ),
            (
                "error",
                "finding the package's repository: {err}",
                "the package's git repository, which can't be found",
            ),
            (
                "error",
                "the package's path from the top of its repository is {err}, so no registry is named for it. The run writes nothing. Rename the package's directory.",
                "a package whose path from the top of its repository names no registry's file",
            ),
            (
                "error",
                "finding the repository of {}: {err}",
                "the git repository of the corpus root, which can't be found",
            ),
            (
                "error",
                "{} is outside the package's repository, whose top is {}, from the workspace root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing. Pass hypercase.Root a corpus root in the package's repository.",
                "a corpus root outside the package's git repository",
            ),
            (
                "error",
                "finding {} in the package's repository: {err}",
                "the corpus root's path from the top of the package's repository, which can't be read",
            ),
            (
                "error",
                "finding the repository of the workspace root: {err}",
                "the git repository of the workspace root, which can't be found",
            ),
            (
                "error",
                "finding the workspace root in the package's repository: {err}",
                "the workspace root's path from the top of the package's repository, which can't be read",
            ),
        ],
    ),
    (
        "Runner::find_root",
        &[(
            "error",
            "the run can't find {}, which the package passes to hypercase.Root: it looked for the directory {}, from the workspace root, and none is there, so it writes nothing. Make the directory, or pass hypercase.Root the corpus root's path from the workspace root.",
            "the corpus root, whose directory isn't there",
        )],
    ),
    (
        "Runner::refuse_target",
        &[(
            "error",
            "{} was written by the run of the test target {}, and this run is of {}, a test target of the crate of {}. A crate has one test target that calls hypercase::main, so the run writes nothing. Where {} is another target of the crate, call hypercase::main from one of the two alone. Where {} is {} renamed, give it its name {} again, or delete {}/ and run {} to write it again.",
            "a registry in the package's harness directory that another test target's run wrote",
        )],
    ),
    (
        "Runner::check_registry",
        &[
            (
                "error",
                "reading {}: {}",
                "the directory of the package's registry, which an update can't read",
            ),
            (
                "error",
                "{} is a temp file left by a write that was cut short. Delete it.",
                "a temp file of the package's registry a write left, in an update",
            ),
            (
                "error",
                "reading {}: {}",
                "the directory of the language's harness directories, which an update can't read",
            ),
            (
                "error",
                "{} is a temp file left by a write that was cut short. Delete it.",
                "the temp directory of the package's harness directory a first update left, in an update",
            ),
            (
                "error",
                "reading {}: {}",
                "the registry, which can't be read",
            ),
            (
                "error",
                "writing {}: {}",
                "the registry, which an update can't write",
            ),
            (
                "error",
                "{} is missing. It records what the package registers, for tools and for the root-package check. Run {} to write it.",
                "a missing registry",
            ),
            (
                "error",
                "{} differs from what the package registers (-committed +registered): {} Run {} to write it, and read the diff before committing.",
                "a registry that differs from what the package registers",
            ),
        ],
    ),
    (
        "Runner::check_relations",
        &[
            (
                "error",
                "the file morphism {}'s product, {}, is a corpus type the package doesn't register. Register the corpus type, whose input view the morphism's product is.",
                "a file morphism's product, a corpus type the package doesn't register",
            ),
            (
                "log",
                "No test runs until the registrations agree.",
                "that no test runs until the registrations agree",
            ),
        ],
    ),
    (
        "Runner::check_statements",
        &[
            (
                "error",
                "the {kind} {name} declares the output {} with no Inputs. State where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.",
                "an error.txt declared with no Inputs",
            ),
            (
                "error",
                "the {kind} {name} declares the output {} with no Inputs, and the pattern matches error.txt. State decl.AllInputs, or change the pattern so it doesn't match error.txt and declare error.txt on its own, with decl.FromPositions or decl.AllInputs, and the rest with a decl.InputsFunc or decl.AllInputs.",
                "an output declared with no Inputs whose pattern matches error.txt",
            ),
            (
                "error",
                "the {kind} {name} declares the output {} with no Inputs. State where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.",
                "an output declared with no Inputs",
            ),
            (
                "error",
                "the morphism {} declares the product file {} with no Inputs. State where its files come from: a decl.InputsFunc, which maps each file to the lines of the morphism's input view it comes from, or decl.AllInputs.",
                "a morphism's product file declared with no Inputs",
            ),
            (
                "error",
                "the project has no Positions, and {} {states} decl.FromPositions, which takes error.txt's ranges from it. Give the decl.Project its Positions, which finds where an error points, or state decl.AllInputs in place of decl.FromPositions.",
                "declarations that state FromPositions in a project with no Positions",
            ),
        ],
    ),
    (
        "Runner::check_hypothesis_relations",
        &[
            (
                "error",
                "the hypothesis {} classifies inputs by the property {}, and the package registers no property of that name. Register the property.",
                "a hypothesis whose property the package doesn't register, before any hypercase runs",
            ),
            (
                "error",
                "the hypothesis {} classifies inputs by a property named {}, which the package registers with another description. Keep one declaration of {}, with one description: register it, and give it to the hypothesis.",
                "a hypothesis whose property the package registers with another description, before any hypercase runs",
            ),
        ],
    ),
    (
        "Runner::check_perturbation_relations",
        &[
            (
                "error",
                "the package owns the perturbation {}, of the corpus type {}, and registers no such corpus type. Register the corpus type, which lists the perturbation in its Perturbations.",
                "an owned perturbation of a corpus type the package doesn't register",
            ),
            (
                "error",
                "the package owns the perturbation {}, and the corpus type {} lists no perturbation of that name. List the perturbation in the type's Perturbations, or remove it from hypercase.Own.",
                "an owned perturbation its corpus type doesn't list",
            ),
            (
                "error",
                "the package owns a perturbation named {} that differs from the one the corpus type {} lists. Own the declaration the type lists: declare the perturbation once, and use that declaration in both places.",
                "an owned perturbation that differs from the one its corpus type lists",
            ),
        ],
    ),
    (
        "Runner::compare_langs",
        &[
            (
                "error",
                "{rel}: {} and {} commit different files. {} A test of one name is one test, which each language runs, so on each variant, the base included, its hypercases in every language commit the same files. Fix the code of the language whose files are wrong, then run that language's update: {}'s is {}, and {}'s is {}.",
                "the hypercases of a test that two languages run, on one input, whose committed files differ between them, in the root-package check",
            ),
            (
                "error",
                "{rel}: {} and {} are different variants. {} A perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: {}'s is {}, and {}'s is {}.",
                "the variants of a perturbation that two languages run, of one input, whose committed sections differ between them, in the root-package check",
            ),
            (
                "error",
                "{rel}: {}, line {}, marks {}, which is the same variant as {}: the gap is closed. Remove the line.",
                "a gap that marks a perturbation's variant that the variants of every other language that runs the perturbation match, a closed gap, in the root-package check",
            ),
        ],
    ),
    (
        "Runner::declined",
        &[(
            "skip",
            "{}: {} declines the base: {}",
            "a variant its perturbation declines, with no note, which it skips: it fails nothing",
        )],
    ),
    (
        "Runner::list_corpora",
        &[
            (
                "error",
                "{} is a temp file left by a write that was cut short. {}.",
                "a temp file a write left in a corpus's directory, as walk::inputs refuses it, in a normal run, before any hypercase runs",
            ),
            (
                "error",
                "{} is no archive a run reads: {}. {}.",
                "an entry of a corpus's directory that is no input, as walk::inputs refuses it, before any hypercase runs",
            ),
            (
                "error",
                "reading {}: {err}",
                "a corpus directory that can't be read, before any hypercase runs",
            ),
            (
                "error",
                "reading {}: {}",
                "a corpus directory that can't be walked for symbolic links, before any hypercase runs",
            ),
            (
                "error",
                "{reason}. Remove {}, or replace it with a copy of what it names, if it names anything.",
                "the symbolic links in place of testdata/ or of a corpus's directory, or in one, as walk::link_reason words them, before any hypercase runs",
            ),
        ],
    ),
    (
        "Runner::plan_corpus",
        &[
            (
                "log",
                "{} has problems of form, so no test runs on it, and no update writes its files. The root-package check reports them.",
                "an archive whose problems of form keep its hypercases from running, which the root-package check reports",
            ),
            (
                "error",
                "reading the files of {}: {}",
                "the files of an archive's hypercases in the harness directories the package reads, which can't be read",
            ),
        ],
    ),
    (
        "Runner::read_archives",
        &[("error", "reading {}: {}", "an archive that can't be read")],
    ),
    (
        "Runner::plan_paths",
        &[
            (
                "error",
                "from the corpus type {}, of testdata/{}/, {}, which {}, is reached {how}: {} There must be exactly one path to each type a test consumes. Remove a morphism, or give the paths distinct product types.",
                "a type reached by more than one path, before any hypercase runs",
            ),
            (
                "error",
                "{} fs.FS, which no corpus type is. A morphism consumes a corpus type, for the raw trees, or a stage another morphism reaches; only a suite runs over the raw input view, by naming a Corpus. Declare a decl.Type for the archives' directory, and consume it.",
                "a test that consumes fs.FS, before any hypercase runs",
            ),
            (
                "error",
                "{} {}, which no registered corpus type reaches. Register the morphism that produces it, or the corpus type.",
                "a type no corpus type reaches, before any hypercase runs",
            ),
            (
                "log",
                "No test runs until each type a test consumes is reached by one path.",
                "that no test runs until each type has one path",
            ),
        ],
    ),
    (
        "Runner::refuse_links",
        &[
            (
                "error",
                "reading {}: {}, so the update wrote nothing. Fix what failed, then run {} again.",
                "testdata/, which an update can't read for symbolic links, so it writes nothing",
            ),
            (
                "error",
                "{reason}, so the update wrote nothing. Remove {}, or replace it with a copy of what it names, if it names anything, then run {} again.",
                "the symbolic links under testdata/, or testdata/ itself as one, as walk::link_reason words them, which an update writes nothing through",
            ),
        ],
    ),
    (
        "Runner::refuse_registries",
        &[
            (
                "log",
                "The update fails on none of the disagreements of the registries of {}: {} The workspace's update runs packages one after another, and a later package's update may yet write some of the registries. The normal run after it fails on each disagreement still there, and says how to end it: cargo test --workspace",
                "the disagreements of the corpus root's registries, in an update, which fails on none of them",
            ),
            (
                "error",
                "the registries of {} disagree: {} {}",
                "a disagreement of the corpus root's registries, as registry::declare words it, with how to end it, before any hypercase runs",
            ),
            (
                "error",
                "reading the registries of {}: {}",
                "the corpus root's registries, which can't be read, before any hypercase runs",
            ),
            (
                "log",
                "The update fails on none of the registries the run refuses: {} The workspace's update runs packages one after another, and a later package's update may yet write some of them. The normal run after it fails on each still refused, and says how to end it: cargo test --workspace",
                "the registries the corpus root's registry set refuses, in an update, which fails on none of them",
            ),
            (
                "error",
                "{reg} has git's conflict markers at byte {}. An update writes every file under testdata/hypercase/, and no one merges them by hand: take the main branch's side of every file under testdata/hypercase/, run each language's update until it changes nothing, then run the tests normally.",
                "a registry of the repository a merge left git's conflict markers in, as conflict::Error words it, with how to end the conflict, before any hypercase runs",
            ),
            (
                "error",
                "{reg} is a registry, and {}. Delete its harness directory, {dir}, or restore its package's tests.",
                "a registry of the repository whose package has no tests, before any hypercase runs",
            ),
            (
                "error",
                "{reg} is a temp file left by a write that was cut short. Delete it.",
                "a temp file a write left among the repository's registries, of any package, in a normal run, before any hypercase runs",
            ),
            (
                "error",
                "{reg} is a registry, and {err}. Delete its harness directory, {dir}, and run its package's tests by the package's real path.",
                "a registry of the repository whose package's path goes through a symbolic link, before any hypercase runs",
            ),
            (
                "error",
                "{reg} is a registry, and {err}. Delete its harness directory, {dir}, and pass hypercase.Root, in its package, a corpus root in the package's repository.",
                "a registry of the repository whose package is in a repository nested in it, before any hypercase runs",
            ),
            (
                "error",
                "{reg} is a registry, and {err}. Delete its harness directory, {dir}, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.",
                "a registry of the repository whose corpus root registry::check_root refuses, before any hypercase runs",
            ),
            (
                "error",
                "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it. Delete it, or run the update that writes its registry.json.",
                "a harness directory with no registry, before any hypercase runs",
            ),
            (
                "error",
                "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it. Fix the file, or delete its harness directory, {dir}.",
                "a registry.json no update writes, by its head, before any hypercase runs",
            ),
            (
                "error",
                "{reg} can't be read: {err}, so the run can't tell what corpus root it names, or the update that writes it. Fix the file, or delete it.",
                "a file of the repository's registries no update writes, by its place or its name, before any hypercase runs",
            ),
            (
                "error",
                "{reg} can't be read: {err}. Run {} to write it.",
                "the package's own registry, which the registry set refuses, before any hypercase runs",
            ),
            (
                "error",
                "{reg} can't be read: {err}. Run the update of the {} package in {} to write it.",
                "another package's registry, which the registry set refuses, before any hypercase runs",
            ),
        ],
    ),
    (
        "Runner::require_root_check",
        &[(
            "error",
            "for {}, {e}. {}",
            "a language of the corpus root's registries none of which records the root-package check, as registry::RootCheckError words it",
        )],
    ),
    (
        "Runner::root_check",
        &[
            (
                "error",
                "{}, each in a {l} registry, register the root-package check for {}. It runs once per corpus root in each language. Register it in one package of the language.",
                "a root-package check registered twice in one language",
            ),
            (
                "error",
                "the morphism {} is used by {}, and no package owns it, so its error is recorded nowhere. Own the morphism in one of them: give it to hypercase.Own in place of hypercase.Use.",
                "a morphism packages use and no package owns, in the root-package check",
            ),
            (
                "error",
                "{}, each in a {l} registry, classify inputs by a predicate for the property {name}. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each. Give the predicate to one hypothesis, and let the others classify by statements.",
                "a property two packages' hypotheses of one language each give a predicate, in the root-package check",
            ),
            (
                "error",
                "{} is a temp file left by a write that was cut short. {}.",
                "a temp file a write left in a corpus's directory, as walk::inputs refuses it, in the root-package check",
            ),
            (
                "error",
                "{} is no archive a run reads: {}. {}.",
                "an entry of a corpus's directory that is no input, as walk::inputs refuses it, in the root-package check",
            ),
            (
                "error",
                "reading {}: {err}",
                "a corpus's directory, which can't be read, in the root-package check",
            ),
            (
                "error",
                "reading {}: {}",
                "testdata/, which can't be read, in the root-package check",
            ),
            (
                "error",
                "{reason}. Remove {}, or replace it with a copy of what it names, if it names anything.",
                "the symbolic links under testdata/, or testdata/ itself as one, as walk::link_reason words them, in the root-package check",
            ),
            (
                "error",
                "{rel} holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/. Move the archives into one, or delete them.",
                "archives directly under testdata/, in the root-package check",
            ),
            (
                "error",
                "{rel} holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus. Declare a decl.Type with that Dir, or move or delete the archives.",
                "a directory of archives no registry declares, in the root-package check",
            ),
        ],
    ),
    (
        "Runner::run_hypercase",
        &[
            (
                "log",
                "stack of the panic: {}",
                "the stack of a panic, after report gives the panic's note: a log, it fails nothing",
            ),
            (
                "log",
                "stack of the panic: {}",
                "the stack of a panic of a run whose error says its input can't be judged, after report gives the panic's note: a log, it fails nothing",
            ),
            (
                "log",
                "{} wrote to stdout: {}",
                "what a run whose error says its input can't be judged wrote to stdout, which no stdout.txt records, after report gives the fault's note: a log, it fails nothing",
            ),
            (
                "log",
                "{} wrote to stderr: {}",
                "what a run whose error says its input can't be judged wrote to stderr, which no stderr.txt records, after report gives the fault's note: a log, it fails nothing",
            ),
        ],
    ),
    (
        "Runner::judge_check",
        &[
            (
                "error",
                "{} panicked: {} Fix the check. An update writes no findings.",
                "a corpus check, or a hypothesis's evaluation, that panicked",
            ),
            (
                "error",
                "{} fails: {err}. An update writes no findings.",
                "a hypothesis that can't be evaluated",
            ),
            (
                "error",
                "{} can't read the inputs no rust test runs over: {}. An update writes no findings. {}.",
                "a hypothesis that looks for inputs no test of its language runs over in a directory with an entry that is no input, as walk::inputs refuses it",
            ),
            (
                "error",
                "{} fails: {err} An update writes no findings.",
                "a cross-check whose tests don't agree, or that names a test with no hypercase",
            ),
            (
                "error",
                "the corpus check {} fails: {err} The hypercases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.",
                "a corpus check that failed",
            ),
            (
                "error",
                "{} gave an empty finding. Fix the check: a finding says something, on one line. An update writes no findings.",
                "a corpus check's empty finding",
            ),
            (
                "error",
                "{} gave a finding that holds a newline: {}. Fix the check: a finding is one line. An update writes no findings.",
                "a corpus check's finding with a newline",
            ),
            (
                "error",
                "reading {}: {}",
                "a corpus check's findings file, which can't be read",
            ),
            (
                "error",
                "writing {}: {}",
                "a corpus check's findings file, which an update can't write",
            ),
            (
                "error",
                "writing {}: {}",
                "a corpus check's findings file, which an update can't write",
            ),
            (
                "error",
                "{}, {}'s findings, has no golden. Run {} to write it, and read it before committing.",
                "a corpus check's or a hypothesis's findings with no golden",
            ),
            (
                "error",
                "{}, {}'s findings, differs (-golden +got): {} If the change is intended, run {} and read the diff before committing.",
                "a corpus check's or a hypothesis's findings that differ from their golden",
            ),
        ],
    ),
    (
        "Runner::run_check",
        &[
            (
                "skip",
                "the hypothesis {} classifies inputs by its predicate, and the hypercases of {} didn't run, so the predicate didn't classify them. A run that runs every hypercase evaluates it.",
                "a hypothesis whose predicate's inputs' tests didn't run, as under a filter or --skip, which it skips: it fails nothing",
            ),
            (
                "skip",
                "the hypothesis {} can't be evaluated yet: {}. The workspace's update runs packages one after another, so a later package's update may yet write the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.",
                "a hypothesis whose every fault a registry yet to be written may settle, in an update, which it skips: a package whose update runs later may write its registry",
            ),
            (
                "skip",
                "the cross-check {} can't be checked yet: {} The workspace's update runs packages one after another, so a later package's update may yet write the files it compares, and this update writes no findings for the cross-check. An update checks it once those files settle, and until then a normal run fails on it.",
                "a cross-check whose every fault rests on a test another package registers, in an update, which it skips: a package whose update runs later may write the files it compares",
            ),
        ],
    ),
    (
        "Runner::skipped",
        &[(
            "skip",
            "{}: {}'s probe says the input isn't for it: {why}",
            "a hypercase whose probe says the input isn't for it, with no note, which it skips: it fails nothing",
        )],
    ),
    (
        "Runner::stopped",
        &[
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where {} holds no {}, the morphism's outcome, which the hypercases past it read in a normal run.",
                "a hypercase before which the input stopped at a morphism with no committed outcome, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the morphism {}, on {}'s path, has the committed outcome {}, in {}, {}, which records that the input stopped at {}.",
                "a hypercase past a file morphism whose committed outcome records that the input stopped at another morphism, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where {}, {}, records the morphism's outcome as {}.",
                "a hypercase before which the input stopped at a file morphism by its committed outcome, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where the morphism says the input can't be judged, so it has no product for the input.",
                "a hypercase before which the input stopped at a morphism whose error says the input can't be judged, which the morphism's own hypercase reports, and which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where the morphism returned an error, so it has no product for the input, and {}, {}, records the error.",
                "a hypercase before which the input stopped at a morphism whose committed error matches, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where the morphism returned an error, so it has no product for the input.",
                "a hypercase before which the input stopped at a morphism that returned an error no section records yet, as in an update, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where {}, {}, records the morphism's error.",
                "a hypercase before which the input stopped at a file morphism by its committed error, which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where the morphism has no product for the input: its run ended before it returned.",
                "a hypercase before which the input stopped at a morphism whose run ended through FailNow, which the morphism's own hypercase reports, and which it skips: it fails nothing",
            ),
            (
                "skip",
                "{}: the input stopped at {}, on {}'s path, where the morphism panicked on the input.",
                "a hypercase before which the input stopped at a morphism that panicked, which the morphism's own hypercase reports, and which it skips: it fails nothing",
            ),
        ],
    ),
    (
        "Runner::stale_files",
        &[
            (
                "error",
                "reading {}: {}",
                "the package's harness directory, which can't be read, before any hypercase runs",
            ),
            (
                "error",
                "reading {}: {}",
                "the checks/ directory of the package's harness directory, which can't be read, before any hypercase runs",
            ),
            (
                "error",
                "reading {}: {}",
                "a corpus's directory in the package's harness directory, which can't be read, before any hypercase runs",
            ),
            (
                "error",
                "{} is a temp file left by a write that was cut short. Delete it.",
                "a temp file a write left in the package's harness directory, before any hypercase runs",
            ),
            (
                "error",
                "{} is a file a harness directory has no place for: {NO_PLACE}. Delete it, or run hypercase strip, which removes it.",
                "an entry of the package's harness directory that the layout has no place for, before any hypercase runs",
            ),
            (
                "error",
                "{} is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base. Delete it, or run hypercase strip, which removes it.",
                "a perturbation's declined member, in a packed file of the package's harness directory, whose bytes aren't UTF-8, before any hypercase runs",
            ),
            (
                "error",
                "{} is a member a packed file has no place for: {}. Delete it, or run hypercase strip, which removes it.",
                "a member of a packed file of the package's harness directory that the layout has no place for, before any hypercase runs",
            ),
            (
                "error",
                "{} is left by an update, and no update of the package writes it any longer: {}. Run {} to delete it.",
                "a stale entry of the package's harness directory, in a normal run, before any hypercase runs",
            ),
            (
                "error",
                "taking the lock of {} to delete what no update writes: {}",
                "the corpus root's lock, which the update can't take to delete the stale entries of the package's harness directory",
            ),
            (
                "error",
                "deleting {}: {}",
                "a stale entry of the package's harness directory, which the update can't delete",
            ),
            (
                "error",
                "deleting the members of {} that no update writes: {}",
                "a packed file of the package's harness directory, which the update can't rewrite without its stale members",
            ),
            (
                "error",
                "deleting the directories it emptied in {}: {}",
                "the directories of the package's harness directory that the update emptied, which it can't delete",
            ),
        ],
    ),
    (
        "Runner::used_paths",
        &[
            (
                "error",
                "the morphism {} is used by {user} on the path {}, and {owner}, which owns it, doesn't run it over testdata/{}/, so no package writes its hypercases of that corpus's inputs, which {user}'s hypercases past it are built through. A package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either {owner} runs {name} over testdata/{}/ by that path, or {user} doesn't reach {name} from testdata/{}/. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If one holds already, a registry is stale. {}",
                "a morphism used from a corpus its owner doesn't run it over, in the root-package check",
            ),
            (
                "error",
                "the morphism {} is used by {user} on the path {}, and {owner}, which owns it, runs it on the path {}, so no package writes the hypercases of {name} that {user}'s hypercases past it are built through. A package that uses a morphism reaches it from each corpus by the path the morphism's owner does: either {user} reaches {name} from testdata/{}/ by {owner}'s path, or {owner} by {user}'s. Making a way true may need other registrations to change, such as a morphism that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale. {}",
                "a morphism used by a path other than its owner's, in the root-package check",
            ),
        ],
    ),
    (
        "Runner::write",
        &[
            (
                "error",
                "taking the lock of {} to write the files of {rel}: {err}",
                "the corpus root's lock, which the update can't take to write the files of an archive's hypercases",
            ),
            (
                "error",
                "reading {rel} again: {err}",
                "an archive the update can't read again before it writes the files of its hypercases",
            ),
            (
                "error",
                "{rel} changed while the update ran: its bytes differ from those its hypercases ran on, so the update wrote nothing for it. Run {} again.",
                "an archive that changed while the update ran, for which it writes nothing",
            ),
            (
                "error",
                "writing the files of {rel}: {err}",
                "the files of an archive's hypercases, which the update can't write in the package's harness directory",
            ),
        ],
    ),
    (
        "checks::run_checks",
        &[
            (
                "skip",
                "{} can't read its hypercases yet: the run refuses registries of {}, and says why of each. The workspace's update runs packages one after another, so a later package's update may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them.",
                "a corpus check or hypothesis whose corpus root's registry set is refused, in an update, which skips it",
            ),
            (
                "error",
                "{} can't read its hypercases: the run refuses registries of {}, and says why of each. No check runs, and an update writes no findings.",
                "a corpus check or hypothesis whose corpus root's registry set the run refuses",
            ),
            (
                "skip",
                "{} can't read its hypercases yet: the registries of {} disagree, and the run says how. The workspace's update runs packages one after another, so a later package's update may yet write some of them, and this update writes no findings for the check. An update runs it once the registries agree, and until then a normal run fails on them.",
                "a corpus check or hypothesis whose corpus root's registries disagree, in an update, which skips it",
            ),
            (
                "error",
                "{} can't read its hypercases: the registries of {} disagree, and the run says how. No check runs, and an update writes no findings.",
                "a corpus check or hypothesis whose corpus root's registries disagree",
            ),
            (
                "error",
                "{} can't read its hypercases: {} Fix what the message names. No check runs, and an update writes no findings.",
                "a corpus check or hypothesis that can't read its hypercases",
            ),
            (
                "error",
                "{} can't read its hypercases: {}. No check runs, and an update writes no findings. {}.",
                "a corpus check or hypothesis whose corpus has an entry that is no input, as walk::inputs refuses it",
            ),
        ],
    ),
    (
        "run::check_test_descriptions",
        &[
            (
                "error",
                "the {kind} {name} has no description. Add one: it says what the {kind} does, in prose.",
                "a test with no description",
            ),
            (
                "error",
                "the {kind} {name} declares the output {} with no description. Add one: it says what the files hold, in prose.",
                "a test's output declared with no description",
            ),
        ],
    ),
    (
        "run::check_registered",
        &[
            (
                "error",
                "{what} {verb} {}, and the package registers no flaw of that name. Register the flaw, or remove it from {list}.",
                "a flaw a registration names that the package doesn't register",
            ),
            (
                "error",
                "{what} {verb} a flaw named {}, which the package registers with another description. Keep one declaration of {}, with one description: register it, and list it in {list}.",
                "a flaw registered with two descriptions",
            ),
        ],
    ),
    (
        "run::new_runner",
        &[
            (
                "error",
                "the package registered no decl.Project. Register the project, with its UpdateVar, in the registration the test target passes to hypercase::main.",
                "a package that registers no project",
            ),
            (
                "error",
                "{} is set to {}. Set it to 1 to run an update, or unset it.",
                "an update variable set to other than 1",
            ),
            (
                "error",
                "finding the test target's binary: {}",
                "the test target's binary, which can't be found, so the run has no target's name to record",
            ),
            (
                "error",
                "finding the package's directory: {}",
                "the package's directory, which can't be found",
            ),
            (
                "error",
                "finding the workspace root: {}",
                "the workspace root, which can't be found",
            ),
            (
                "error",
                "{err}. The run writes nothing. Move the package to a directory hypercase registers packages in, or make its directory a workspace of its own, with a workspace table in its Cargo.toml.",
                "a package in a directory where hypercase registers none",
            ),
            (
                "error",
                "reading {}: {}",
                "the package's manifest, or the workspace's, which can't be read for the package's test files",
            ),
            (
                "error",
                "{manifest}: {err}. A harness's test files are inside its directory, where the readers of its registry match its test file patterns, so the run writes nothing. Move the test file into the package's directory, and give its path relative to it.",
                "a test target of the package's manifest whose file is outside the package's directory",
            ),
            (
                "error",
                "{manifest}: {err}. hypercase reads a manifest's lines, not its whole TOML, so the run writes nothing, rather than record test file patterns that may not be the package's. Give each test target a [[test]] table, with its name and path each a string on a line of its own, and give autotests as true or false, and the edition as a string or edition.workspace = true, in the [package] table. Where that table has a workspace key, give autotests, or the edition as a string.",
                "a line of the package's manifest that gives a key that decides its test targets in a form hypercase doesn't read",
            ),
            (
                "error",
                "{manifest}: {err}. The run writes nothing. Run hypercase::main from a test target that a [[test]] table of the manifest gives.",
                "a package's manifest that turns off its tests directory's test targets and gives none in a [[test]] table",
            ),
            (
                "error",
                "{manifest}: {err}. The run writes nothing. Give the edition as a string on a line of the [package] table, or of the workspace's [workspace.package] table, in {}.",
                "a package that inherits an edition the workspace's manifest gives in no form hypercase reads, where the edition decides its test targets",
            ),
            (
                "error",
                "reading the package's path from the top of its repository: {err}",
                "the package's path from the top of its repository, which can't be read for symbolic links",
            ),
            (
                "error",
                "every reader would refuse the package's registry: {}. The run writes nothing. Run the package's tests by its real path.",
                "a package whose path from the top of its repository goes through a symbolic link, as registry::LinkError words it",
            ),
            (
                "error",
                "reading the path of {} from the top of its repository: {err}",
                "the corpus root's path from the top of its repository, which can't be read",
            ),
            (
                "error",
                "every reader would refuse the package's registry: {err}. The run writes nothing. Pass hypercase.Root the corpus root's real path, a directory of the package's repository.",
                "a corpus root whose path from the top of its repository goes through a symbolic link, as registry::RootError words it",
            ),
            (
                "error",
                "reading the package's test files: {err}",
                "the package's test files, which can't be read",
            ),
            (
                "error",
                "every reader would refuse the package's registry: {}. The run writes nothing. Run hypercase::main from a test file those patterns cover.",
                "a package none of whose files its registry's test file patterns match, as registry::StaleError words it",
            ),
            (
                "error",
                "the package registers the root-package check for the workspace-root corpus, and is not the workspace's root package, {}. Register hypercase.RootPackage() in the workspace's root package, or pass this package's corpus root with hypercase.Root.",
                "a root-package check for the workspace-root corpus registered outside the root package",
            ),
        ],
    ),
    (
        "run::plan",
        &[(
            "log",
            "The root-package check for {} runs in normal runs, so it runs after the update: cargo test --workspace",
            "when the root-package check runs, in an update",
        )],
    ),
    (
        "perturbations::emit_variant",
        &[
            (
                "skip",
                "{}: the perturbation {} failed on the base, and the package that owns it reports why.",
                "a variant whose perturbation failed on the base, which the perturbation's owner reports: it fails nothing",
            ),
            (
                "skip",
                "{} doesn't run, since {why}.",
                "a variant of an archive that stopped before it, as a corpus type's from_view panicked: it fails nothing",
            ),
        ],
    ),
];
