// Ported from github.com/sdboyer/hypercase/listings_test.go.
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! The listings of hypercase's own corpus: a corpus's directory, and the
//! suite that lists its inputs, as every reader of a corpus lists them. Go:
//! listings_test.go.

use std::sync::Arc;

use hypercase::archive::{Name, View};
use hypercase::decl::{Format, FormatType, FormatView, Inputs, Output};
use hypercase::internal::walk::{EntryError, inputs};
use hypercase::{Suite, T};

/// A corpus's directory, under the input view's one tree, dir/: its
/// entries, files and directories. Go: CorpusDir.
pub struct CorpusDir(FormatView);

impl FormatType for CorpusDir {
    fn from_view(view: FormatView) -> CorpusDir {
        CorpusDir(view)
    }

    fn view(&self) -> &View {
        self.0.view()
    }
}

/// The format of listings. Go: corpusDirFormat.
pub fn corpus_dir_format() -> Format<CorpusDir> {
    Format {
        dir: Name::new("listings"),
        description: "A corpus's directory, under in/dir/: its entries, the archives and whatever else a person or a program leaves beside them, files and directories.".to_owned(),
        perturbations: Vec::new(),
    }
}

/// The suite that lists the inputs of a corpus's directory, outside an
/// update and during one. Go: listingSuite.
pub fn listing() -> Suite<CorpusDir> {
    Suite {
        name: Name::new("listing"),
        description: "Lists the inputs of the corpus's directory with walk.Inputs, the one listing every reader of a corpus shares, as a normal run lists them and as an update does, while other packages' writes may be in flight.".to_owned(),
        probe: None,
        outputs: vec![Output {
            pattern: "listing.txt".to_owned(),
            description: "The inputs listed, by name and path, outside an update and during one; or the refusal of the first entry that is no input, with its fix.".to_owned(),
            inputs: Some(Inputs::All),
        }],
        run: Arc::new(|t: &T, input: &CorpusDir| {
            let mut b = String::new();
            for (when, in_flight) in [("outside an update", false), ("during an update", true)] {
                b += &format!("{when}:\n");
                match inputs(input.view(), "dir", in_flight) {
                    Err(err) => match err.find::<EntryError>() {
                        Some(e) => {
                            b += &format!("  refused: {}\n", e.message(&e.path).replace('\n', "\n  "));
                        }
                        None => t.fatal(format!("listing dir/: {err}")),
                    },
                    Ok(listed) if listed.is_empty() => b += "  no input\n",
                    Ok(listed) => {
                        for i in listed {
                            b += &format!("  {}, at {}\n", i.name, i.path);
                        }
                    }
                }
            }
            t.write_file("listing.txt", b);
        }),
        classifier: None,
    }
}
