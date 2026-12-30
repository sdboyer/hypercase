// Ported from github.com/sdboyer/hypercase/cmd/hypercase/sections.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

use std::collections::BTreeMap;
use std::io::{self, Write};

use hypercase::archive::{Archive, CheckedArchive};
use hypercase::internal::json::Encoder;
use hypercase::internal::root as introot;
use hypercase::internal::view::Section;
use hypercase::internal::{base64, osfs, subtree, walk};
use jenny::fs::OsError;

use crate::cobra::{Cmd, Command, Flag, Kind, Parsed, Refusal, Tree};
use crate::{Context, Failure, Runner};

/// The sections command. Go: sectionsCommand.
pub(crate) const SECTIONS: Command<Runner> = Command {
    use_line: "sections [--json] <archive>",
    short: "Write the sections of an archive merged with what updates wrote for it",
    flags: &[Flag {
        name: "json",
        usage: "write each section's name and bytes as JSON instead of its name alone",
        kind: Kind::OnceBool,
    }],
    args: sections_args,
    run: run_sections,
};

/// Checks sections' command line: it takes one archive, whose path isn't
/// empty. Go: sectionsCommand.args.
fn sections_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    let path = tree.path(cmd);
    if parsed.args.len() != 1 {
        return Err(Refusal::Usage(format!(
            "{path} takes one archive, and was given {}.",
            parsed.args.len()
        )));
    }
    if parsed.args[0].is_empty() {
        return Err(Refusal::Usage(format!(
            "{path}: the archive's path is empty."
        )));
    }
    Ok(())
}

/// Runs `hypercase sections`. Go: sectionsCommand.run.
fn run_sections(ctx: &mut Context<'_>, _: &str, parsed: &Parsed) -> Result<(), Failure> {
    let a = read_sections(ctx.dir, &parsed.args[0]).map_err(|err| Failure::Ran(err.to_string()))?;
    let written = if parsed.bool("json") {
        write_sections_json(ctx.stdout, a.archive())
    } else {
        write_sections(ctx.stdout, a.archive())
    };
    // As the report's, a failed write's error is the errno's text alone,
    // where Go's names the file it wrote.
    written.map_err(|err| Failure::Ran(format!("writing the sections: {}", OsError(err))))
}

/// The archive at `p`, relative to `dir` or absolute, merged with its
/// packed files, as [`subtree::read_archive`] reads it, under the corpus
/// root its path gives: the directory its `testdata/` is in. Its messages
/// name the corpus root as a run does, by its path from its workspace
/// root, and each other path relative to `dir`. Go: readSections.
fn read_sections(dir: &str, p: &str) -> Result<CheckedArchive, jenny::Error> {
    let dir = osfs::abs(dir).map_err(|err| {
        jenny::Error::new(format!(
            "finding the current directory failed: {err}.\nRun sections from a directory that exists."
        ))
    })?;
    let abs = if jenny::fs::is_abs(p) {
        jenny::fs::clean(p)
    } else {
        jenny::fs::join(&[&dir, p])
    };
    let parts: Vec<&str> = abs.split('/').collect();
    let n = parts.len();
    // The archive's path from its corpus root, testdata/<corpus>/<name>.txtar,
    // where it is one; else from its nearest directory named testdata, or
    // its file name, whose refusal says where an archive is.
    let rel = if n >= 3 && introot::is_testdata(parts[n - 3]) {
        parts[n - 3..].join("/")
    } else {
        match parts.iter().rposition(|p| introot::is_testdata(p)) {
            Some(i) => parts[i..].join("/"),
            None => parts[n - 1].to_owned(),
        }
    };
    if let Some(e) = walk::archive_path(&rel) {
        return Err(jenny::Error::new(format!(
            "{p}: {}, so no run reads it as an input.\n{}.",
            e.reason, e.fix
        )));
    }
    let corpus_root = jenny::fs::dir(&jenny::fs::dir(&jenny::fs::dir(&abs)));
    let workspace = introot::workspace(&corpus_root).map_err(|err| {
        jenny::Error::new(format!(
            "finding the workspace of the corpus root {} failed: {err}.\nName an archive of a corpus root in a Cargo workspace: a run names the corpus root by its path from the workspace root.",
            introot::rel(&dir, &corpus_root)
        ))
    })?;
    // The workspace root is the corpus root or a directory above it.
    let c = introot::parse_corpus_root(&introot::rel(&workspace, &corpus_root))
        .expect("a corpus root's path from its workspace root");
    let name = introot::archive_name(parts[n - 1]).unwrap_or(parts[n - 1]);
    subtree::read_archive(&corpus_root, parts[n - 2], name, &abs, &c.named(), &dir)
}

/// Writes the name of each of the archive's sections, a line each, in the
/// archive's order. Go: writeSections.
fn write_sections(w: &mut dyn Write, a: &Archive) -> io::Result<()> {
    let mut out = String::new();
    for s in &a.sections {
        out.push_str(&s.name);
        out.push('\n');
    }
    w.write_all(out.as_bytes())
}

/// Writes the archive's sections, in its order, as indented JSON, ending
/// with a newline, with no character escaped for HTML, as view --json
/// writes its model, each section as the model writes an archive's: its
/// name and its data, its bytes as text where they are UTF-8, and else
/// their base64, which `base64` records, so that a reader gets back the
/// bytes exactly. A map of the one member `sections` is written as Go's
/// struct of that one field is. Go: writeSectionsJSON.
fn write_sections_json(w: &mut dyn Write, a: &Archive) -> io::Result<()> {
    let sections: Vec<Section> = a
        .sections
        .iter()
        .map(|s| match std::str::from_utf8(&s.data) {
            Ok(text) => Section {
                name: s.name.clone(),
                data: text.to_owned(),
                ..Section::default()
            },
            Err(_) => Section {
                name: s.name.clone(),
                data: base64::encode(&s.data),
                base64: true,
                ..Section::default()
            },
        })
        .collect();
    let out = BTreeMap::from([("sections", sections)]);
    let mut enc = Encoder::new();
    enc.set_escape_html(false);
    enc.set_indent("  ");
    w.write_all(
        &enc.encode(&out)
            .expect("an archive's sections always encode"),
    )
}
