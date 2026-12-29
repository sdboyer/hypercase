// Ported from github.com/sdboyer/jenny/mermaid.go (6ed1519).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::HashMap;
use std::sync::Arc;

use crate::describe::{Node, Op, Symbol};
use crate::jenny::Jenny;
use crate::paths::path_join;

impl<I> Jenny<'_, I> {
    /// Mermaid returns a Mermaid flowchart of how the jenny is composed,
    /// drawn from its declaration alone: nothing is generated.
    ///
    /// The flowchart reads left to right, from the input type to the
    /// directories files are placed under. Input types are rounded, and
    /// each jenny made with [`Builder::new`](crate::Builder::new) is a box.
    /// An arrow runs from a type to each jenny and each
    /// [`Builder::adapt`](crate::Builder::adapt) that's given it: a thin one
    /// to a func that takes one input, called once per input, and a thick
    /// one to a func that takes `&[I]`, called once with all of them. An
    /// Adapt is drawn as the type it converts to, over the name of its
    /// adapter func.
    ///
    /// Each jenny has a dotted line to the directory its files are placed
    /// under, as far as that's known before anything runs:
    /// [`Jenny::prefix`] is drawn only there, `{T}` is the directory a
    /// [`Builder::prefix_by`](crate::Builder::prefix_by) over Ts picks, and
    /// a FileMapper that moves files isn't accounted for. The line is
    /// labeled with how many files the jenny makes, in terms of n, the
    /// number of inputs given to the jenny Mermaid is called on. A jenny
    /// that returns [`Files`](crate::Files), and an adapter that returns a
    /// Vec, is marked with a factor of its own, ×k, or ×k₁, ×k₂ and so on,
    /// for how many it returns each time it's called. A count is the most
    /// a jenny makes: a `None` File or an empty Files makes fewer.
    ///
    /// A frame titled with a FileMapper or a wrapper surrounds the jennies
    /// a [`Jenny::map`] or [`Jenny::with`] applies to. A dashed frame
    /// surrounds the jennies that are run once per input: those in an
    /// Adapt whose adapter takes one input, and those in a PrefixBy. Within
    /// one, a jenny that takes `&[I]` is given only what's made from one
    /// input at a time.
    ///
    /// Types are named as [`std::any::type_name`] gives them, without
    /// their module paths, and funcs by their declared names. A func that
    /// isn't a fn item, such as a closure, is labeled `func@` and the file
    /// and line of the call it was given to; a FileMapper that isn't, `@`
    /// and those of its Map call.
    ///
    /// The flowchart's front matter selects the ELK layout, which GitHub
    /// provides, and pads the labels on lines.
    pub fn mermaid(&self) -> String {
        let root = self.describe();
        let mut d = Diagram {
            body: String::new(),
            dirs: HashMap::new(),
            dir_defs: Vec::new(),
            edges: Vec::new(),
            each: Vec::new(),
            factors: fan_outs(&root),
            ids: 0,
            depth: 0,
        };
        d.render(&root)
    }
}

struct Diagram {
    body: String,
    /// Directory node IDs, by directory.
    dirs: HashMap<String, String>,
    /// Directory nodes, in the order they're first used.
    dir_defs: Vec<String>,
    edges: Vec<String>,
    /// The frames around jennies run once per input.
    each: Vec<String>,
    factors: HashMap<*const Node, String>,
    ids: usize,
    depth: usize,
}

/// scope is what a jenny in the diagram is run over.
#[derive(Clone)]
struct Scope {
    /// The node its inputs come from.
    from: String,
    /// How many inputs there are in all, as a product of factors.
    card: Vec<String>,
    /// How many times a func that takes `&[I]` is called, as a product.
    calls: Vec<String>,
    /// The directory its files are placed in.
    path: String,
}

impl Diagram {
    fn render(&mut self, root: &Arc<Node>) -> String {
        let from = self.id();
        self.line(&format!(
            "{from}([\"`**{}** ×n`\"])",
            esc_label(&type_label(root.r#in))
        ));
        // Everything between the input and the directories is framed, so
        // that the directories line up to the right of it.
        let all = self.id();
        self.subgraph(&all, " ", |d| {
            d.item(
                root,
                Scope {
                    from,
                    card: vec!["n".to_owned()],
                    calls: Vec::new(),
                    path: String::new(),
                },
            );
        });
        let mut b = String::new();
        // Mermaid draws an edge label on a background sized to its text,
        // with no padding, so the counts are padded.
        b += "---\nconfig:\n  layout: elk\n  themeCSS: \"span.edgeLabel { display: inline-block; padding: 3px 8px; }\"\n---\nflowchart LR\n";
        b += &self.body;
        for group in [&self.dir_defs, &self.edges] {
            for s in group {
                b += "    ";
                b += s;
                b += "\n";
            }
        }
        b += "    classDef hidden fill:none,stroke:none\n";
        b += &format!("    class {all} hidden\n");
        if !self.each.is_empty() {
            b += "    classDef each fill:none,stroke-dasharray:4 3\n";
            b += &format!("    class {} each\n", self.each.join(","));
        }
        b
    }

    fn item(&mut self, n: &Arc<Node>, mut sc: Scope) {
        match n.op {
            Op::Prefix => {
                sc.path = path_join(&sc.path, &n.dir);
                self.decorated(n, sc);
            }
            Op::Map => {
                let id = self.id();
                let title = format!("**Map** {}", esc_label(&mapper_name(&n.r#fn)));
                self.subgraph(&id, &title, |d| d.decorated(n, sc));
            }
            Op::With => {
                let id = self.id();
                let title = format!("**With** {}", esc_label(&func_label(&n.r#fn)));
                self.subgraph(&id, &title, |d| d.decorated(n, sc));
            }
            Op::Pipeline => self.items(&n.children, &sc),
            Op::Adapt => {
                if n.many_in {
                    self.adapt(n, &sc);
                    return;
                }
                self.each_frame(" ", |d| d.adapt(n, &sc));
            }
            Op::PrefixBy => {
                sc.path = path_join(&sc.path, &format!("{{{}}}", type_label(n.r#in)));
                sc.calls = sc.card.clone();
                let title = format!("**PrefixBy** {}", esc_label(&func_label(&n.r#fn)));
                self.each_frame(&title, |d| d.items(&n.children, &sc));
            }
            Op::New => self.leaf(n, &sc),
            Op::Empty => self.empty(&sc),
        }
    }

    /// Draws the one jenny that n, a Prefix, Map or With, decorates.
    fn decorated(&mut self, n: &Arc<Node>, sc: Scope) {
        for c in n.children.iter().take(1) {
            self.item(c, sc.clone());
        }
    }

    /// items draws the jennies ns, flattening the Pipelines among them, or
    /// an empty jenny if there are none.
    fn items(&mut self, ns: &[Arc<Node>], sc: &Scope) {
        let ns = flatten(ns);
        if ns.is_empty() {
            self.empty(sc);
        }
        for n in &ns {
            self.item(n, sc.clone());
        }
    }

    /// adapt draws an Adapt as the type it converts to, and the jennies it
    /// runs over that type.
    fn adapt(&mut self, n: &Arc<Node>, sc: &Scope) {
        let id = self.id();
        let label = format!(
            "**{}**\n*{}*{}",
            esc_label(&type_label(n.out)),
            esc_label(&func_label(&n.r#fn)),
            self.factor(n)
        );
        self.line(&format!("{id}([\"`{label}`\"])"));
        self.feed(&sc.from, &id, n.many_in);
        let calls = if n.many_in {
            sc.calls.clone()
        } else {
            sc.card.clone()
        };
        let inner = Scope {
            card: times(&calls, self.factors.get(&Arc::as_ptr(n))),
            from: id,
            calls,
            path: sc.path.clone(),
        };
        self.items(&n.children, &inner);
    }

    fn leaf(&mut self, n: &Arc<Node>, sc: &Scope) {
        let id = self.id();
        let factor = self.factor(n);
        self.line(&format!("{id}[\"`**{}**{factor}`\"]", esc_label(&n.name)));
        self.feed(&sc.from, &id, n.many_in);
        let count = if n.many_in { &sc.calls } else { &sc.card };
        let count = times(count, self.factors.get(&Arc::as_ptr(n)));
        self.output(&id, &count, &sc.path);
    }

    fn empty(&mut self, sc: &Scope) {
        let id = self.id();
        self.line(&format!("{id}[\"`(empty)`\"]"));
        self.feed(&sc.from, &id, false);
    }

    /// factor is the mark of the factor n multiplies what it's given by, if
    /// it can return many.
    fn factor(&self, n: &Arc<Node>) -> String {
        match self.factors.get(&Arc::as_ptr(n)) {
            Some(f) if !f.is_empty() => format!(" ×{f}"),
            _ => String::new(),
        }
    }

    fn subgraph(&mut self, id: &str, title: &str, body: impl FnOnce(&mut Diagram)) {
        self.line(&format!("subgraph {id}[\"`{title}`\"]"));
        self.depth += 1;
        body(self);
        self.depth -= 1;
        self.line("end");
    }

    /// eachFrame draws a dashed frame, around jennies run once per input.
    fn each_frame(&mut self, title: &str, body: impl FnOnce(&mut Diagram)) {
        let id = self.id();
        self.each.push(id.clone());
        self.subgraph(&id, title, body);
    }

    /// feed draws the arrow from a type to a func it's given to: thick for
    /// a func that takes `&[I]`.
    fn feed(&mut self, from: &str, to: &str, many: bool) {
        let arrow = if many { " ==> " } else { " --> " };
        self.edges.push(format!("{from}{arrow}{to}"));
    }

    /// output draws the dotted line from a jenny to the directory its files
    /// are placed in, labeled with how many files it makes.
    fn output(&mut self, from: &str, count: &[String], dir: &str) {
        let id = match self.dirs.get(dir) {
            Some(id) => id.clone(),
            None => {
                let id = self.id();
                self.dirs.insert(dir.to_owned(), id.clone());
                self.dir_defs.push(format!(
                    "{id}[\"`{}`\"]@{{ shape: folder }}",
                    esc_label(&dir_label(dir))
                ));
                id
            }
        };
        self.edges
            .push(format!("{from} -.-|\"{}\"| {id}", product(count)));
    }

    fn id(&mut self) -> String {
        let id = format!("n{}", self.ids);
        self.ids += 1;
        id
    }

    /// line writes a line of the diagram's body. Only the first line of s
    /// is indented: further lines continue a label, and must not be.
    fn line(&mut self, s: &str) {
        self.body += &"    ".repeat(self.depth + 1);
        self.body += s;
        self.body += "\n";
    }
}

/// flatten returns ns with every Pipeline among them replaced by the
/// jennies it runs, which is the same thing.
fn flatten(ns: &[Arc<Node>]) -> Vec<Arc<Node>> {
    let mut out = Vec::new();
    for n in ns {
        if n.op == Op::Pipeline {
            out.extend(flatten(&n.children));
        } else {
            out.push(n.clone());
        }
    }
    out
}

/// mapperName names the FileMapper given to a Map without reading source:
/// by its own name if it's a fn item, and otherwise by the position of the
/// Map call. Go's mapperLabel, which names it with the expression Map was
/// called with instead, given DiagramDocs, has no counterpart.
pub(crate) fn mapper_name(r#fn: &Symbol) -> String {
    if !r#fn.name.is_empty() {
        return r#fn.name.clone();
    }
    format!("@{}:{}", r#fn.file, r#fn.line)
}

/// fanOuts names the factor that each jenny that returns Files, and each
/// adapter that returns a Vec, multiplies what it's given by: k if there's
/// one, and otherwise k₁, k₂ and so on, in the order they're drawn.
fn fan_outs(root: &Arc<Node>) -> HashMap<*const Node, String> {
    fn walk(n: &Arc<Node>, many: &mut Vec<*const Node>) {
        if n.many_out && !many.contains(&Arc::as_ptr(n)) {
            many.push(Arc::as_ptr(n));
        }
        for c in &n.children {
            walk(c, many);
        }
    }
    let mut many = Vec::new();
    walk(root, &mut many);
    let one = many.len() == 1;
    many.into_iter()
        .enumerate()
        .map(|(i, n)| {
            if one {
                return (n, "k".to_owned());
            }
            let sub: String = (i + 1)
                .to_string()
                .chars()
                .filter_map(|r| char::from_u32(r as u32 - '0' as u32 + '₀' as u32))
                .collect();
            (n, format!("k{sub}"))
        })
        .collect()
}

/// times returns the product fs multiplied by f, if there is an f.
fn times(fs: &[String], f: Option<&String>) -> Vec<String> {
    let mut out = fs.to_vec();
    if let Some(f) = f.filter(|f| !f.is_empty()) {
        out.push(f.clone());
    }
    out
}

fn product(fs: &[String]) -> String {
    if fs.is_empty() {
        return "1".to_owned();
    }
    fs.join("·")
}

/// dirLabel is a directory, as its node shows it.
fn dir_label(dir: &str) -> String {
    if dir.is_empty() {
        return "./".to_owned();
    }
    format!("{dir}/")
}

pub(crate) fn func_label(r#fn: &Symbol) -> String {
    if !r#fn.name.is_empty() {
        return r#fn.name.clone();
    }
    format!("func@{}:{}", r#fn.file, r#fn.line)
}

/// typeName is t, a name [`std::any::type_name`] gives, without the module
/// path of each type in it: `alloc::vec::Vec<a::b::T>` is `Vec<T>`. Go
/// writes a type as the package that declares it does.
pub(crate) fn type_label(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    // The identifier being read: a module's name, if `::` follows it.
    let mut ident = String::new();
    let mut chars = t.chars().peekable();
    while let Some(r) = chars.next() {
        if r.is_alphanumeric() || r == '_' {
            ident.push(r);
            continue;
        }
        if r == ':' && !ident.is_empty() && chars.peek() == Some(&':') {
            chars.next();
            ident.clear();
            continue;
        }
        out += &ident;
        ident.clear();
        out.push(r);
    }
    out + &ident
}

/// escLabel makes s safe within a Mermaid markdown string: the characters
/// Mermaid or HTML would read as markup are written as entities, a
/// backtick, which would end the string, as a quote, and the characters
/// markdown reads as emphasis are escaped.
pub(crate) fn esc_label(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for r in s.chars() {
        match r {
            '#' => out += "#35;",
            '"' => out += "#quot;",
            '&' => out += "#amp;",
            '<' => out += "#lt;",
            '>' => out += "#gt;",
            '`' => out += "'",
            '\\' => out += r"\\",
            '*' => out += r"\*",
            '_' => out += r"\_",
            '~' => out += r"\~",
            _ => out.push(r),
        }
    }
    out
}
