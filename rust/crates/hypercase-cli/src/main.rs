// Ported from github.com/sdboyer/hypercase/cmd/hypercase/main.go (14b8f25f).
// Copyright Sam Boyer. Licensed under the Apache License, Version 2.0.

//! `hypercase`, hypercase's command line.
//!
//! Usage:
//!
//! ```text
//! hypercase find [--root dir] [--code code]... [--issue ref]... [--test name/lang]... [--json] [word...]
//! hypercase report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>
//! hypercase sections [--json] <archive>
//! hypercase strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]
//! hypercase view [--root dir] [--base rev] [--rev rev] [--json]
//! ```
//!
//! Each command takes its flags in their two-dash form, as `--root`, after
//! its name and before its first argument: every word after that is an
//! argument. A long flag given with one dash, as `-root`, is an unknown
//! flag, a usage error, and so is a flag before the command's name, but for
//! help's. `--help`, `-h` or the help command writes a command's help on
//! stdout. Among a command's flags, `--help` or `-h` writes its help
//! whatever arguments follow, as long as every flag parses; after a flag
//! that takes a value, as in `--format --help`, it is that value. The help
//! command refuses a topic that names no command, or has words after the
//! command's name, `--help` among them, a usage error. With no command,
//! hypercase writes its usage on stderr and exits 2. The [`cobra`] module
//! reads the command line, and writes the help, the usage and the usage
//! errors, as the Go implementation's cobra and pflag do.
//!
//! # find
//!
//! find answers whether a corpus root already knows about a failure. It reads
//! the working tree as view does without `--rev`, through the same loader, runs
//! no test, and lists two kinds of item that match what it is asked. A gap is
//! listed by the address it marks: a known gap, where the run runs the hypercase and
//! judges it failed; a closed gap, where its test passed, which the run fails
//! until the gap is removed; a misplaced gap, where the test ran nothing, which
//! the run refuses; a gap the run fails, where the hypercase was skipped under a
//! test with no probe, which the run runs; or a gap on a hypercase with no outcome.
//! find gives the hypercase's address and outcome, the gap's text, named the base's
//! `variant/*` line where that line marks the hypercase, and each issue the text
//! links to through the project's issue link patterns, by the link's text and
//! URL. A gap that marks a perturbation's variant itself is listed by the
//! variant, with its address, and no outcome, whether it is a known gap, a
//! closed gap, where the variant is the same as the other languages' that no
//! gap marks, which a normal run fails until the gap is removed, or a gap on a
//! variant the archive doesn't record. An input is an archive's base or one of
//! its variants. find gives its name, the first sentence of its description,
//! each issue the description links to, the flaws it states, and, where
//! `--test` or `--code` is given, each of its hypercases that matches them, with its
//! outcome. A perturbation's variant's description is its perturbation's, where
//! a registry lists the perturbation. The gaps come first, then the inputs,
//! each in the order of view's matrix: by corpus, then by input, then by test.
//! The problems view shows come last, whatever find is asked, since a gap the
//! loader can't place, such as one that names a test no package claims, is
//! among them.
//!
//! A hypercase matches `--test` where its test is one of those given, each written
//! `<name>/<lang>`, and `--code` where its outcome records one of the codes
//! given. An input's texts are its name, its description and the names of the
//! flaws it states. A gap matches where its hypercase matches `--test` and `--code`,
//! its text names one of the issues `--issue` gives, and every word is in the
//! hypercase's address or outcome, the gap's text, or one of its input's texts. A
//! gap that marks a variant matches where neither `--test` nor `--code` is
//! given, its text names one of the `--issue` issues, and every word is in the
//! variant's address, the gap's text, or one of the variant's texts. An input
//! matches where one of its hypercases matches `--test` and `--code`, its
//! description names one of the `--issue` issues, and every word is in one of
//! its texts. A text names an issue where one of its links has the issue as its
//! text or its URL, or where the text has the issue with no letter or digit
//! beside it: `--issue sheets#3` finds a text that says "Waits on sheets#3.",
//! and not one that says only sheets#31. So an error code given as a word finds
//! the gaps whose outcome records it, and only `--code` finds the inputs whose
//! hypercases record it. A code, an issue and a word each match whatever the case of
//! their letters, and a word matches with each run of white space, in it and in
//! the text, read as one space. A filter that isn't given asks for nothing, and
//! one given more than once asks for any of its values. find reads flags only
//! before its first word, and a word that starts with a dash follows `--`,
//! which comes before the first word, as in `hypercase find -- -3`.
//!
//! find writes plain text: the heading gaps, then the heading inputs, each
//! followed by its items, or by none, indented, where it has none, then, where
//! there are any, the heading problems, followed by its problems. A gap is a
//! line of its hypercase's address and outcome, or no outcome, which says where it
//! is a closed or a misplaced gap or one the run fails, or, for a gap that
//! marks a variant, of the variant's address and the words the variant; then a
//! line of its text and a line for each issue. An input is a line of its name
//! and the first sentence of its description, then a line for each issue, a
//! line of its flaws, where it states any, and a line for each hypercase it matched.
//! The first sentence is the description up to the first full stop, question
//! mark or exclamation mark, with the closing quotes and brackets that follow
//! it, that ends the description or that white space follows, an abbreviation's
//! among them, on one line. A problem is a line of where it is and what it is.
//! With `--json`, find writes the same items and problems as JSON, for a tool
//! to read, with each item's archive, each hypercase's codes, each gap's state, and
//! an input's kind and whole description.
//!
//! find exits 0 when it writes what it found, whether or not anything
//! matched, and whether or not view shows problems. It exits 2 for a usage
//! error: an unknown flag, a flag without its value, `--root` or `--json`
//! given twice, an empty `--root`, a `--code`, `--issue` or `--test` that
//! is empty or has white space around it, a `--test` not written
//! `<name>/<lang>`, a word that is empty or only white space, a word that
//! starts with a dash where `--` doesn't come before the first word, or no
//! `--code`, `--issue`, `--test` or word at all. It exits 1, with the cause
//! on stderr, where it can't build view's model, as view without `--rev`
//! can't, saying so as view does, and where it can't write what it found.
//! Its `--root` names the corpus root as view's does.
//!
//! # report
//!
//! report compares two git revisions of a corpus root, read from the
//! repository's object store, never the working tree. A hypercase exists at a
//! revision when its outcome file does. The report writes one HTML page on
//! stdout, which runs no script and loads nothing: the problems it found and
//! doesn't pick between, a gap where the test ran nothing, which the run
//! refuses, among them; the corpus checks whose findings changed; the
//! perturbations' variants whose own gap changed, each labelled a known, a
//! closed or an unrecorded gap; the hypercases that changed, ranked, with changed
//! outcomes first, then hypercases that disappeared, then files that changed under
//! the same outcome, then inputs files that alone changed, then hypercases that
//! appeared, each file with its line diff, what changed in its reverse map and
//! the input lines it comes from, and each hypercase with the gap that marks it,
//! named the base's `variant/*` line where that line marks a hand-written
//! variant's hypercase, as the matrix names it too, and labelled a closed gap where
//! its test passed, which the run fails until the gap is removed, and a
//! misplaced gap where the test ran nothing, which the run refuses, or, where
//! the change closed a known gap, the gap that marked the hypercase at `<a>`, named
//! the same way: no gap marks it at `<b>`, and its outcome there says passed;
//! the matrix of each corpus at `<b>`, each perturbation's variant with the gap
//! that marks it, labelled the same way, and each hypercase marked where the run
//! fails it or it is a known gap; and the descriptions of what the registries
//! and archives declare, from `<b>`, or from `<a>` for what `<b>` lacks. With
//! `--format text` it writes the problems, the changed findings, the changed
//! gaps of variants and the ranked changes as plain text instead.
//!
//! With `--format markdown`, report writes the report as Markdown instead, for
//! a comment on a pull or merge request, which the caller posts. It opens with
//! the state, on one line: how many hypercases the run fails at `<b>`, as its test
//! failed or panicked on one that no gap marks, or a probe skipped one under a
//! test with none, or a gap marks one whose test passed, a gap that is closed;
//! how many of the hypercases at `<a>` changed; and, where there are any, how many
//! hypercases appeared, how many known gaps the change closed, how many
//! perturbations' variants' own gaps changed, how many corpus checks' findings
//! changed, how many problems the report found at `<b>`, and how many at `<a>`,
//! named for it. A link to `--view-url` follows, where it is given: the address
//! of a page of hypercase view of the same change, an absolute http or https
//! URL. Then come the revisions. With `--view-url`, the report ends there,
//! since the view shows the details. Without it, the details follow, each
//! section folded in a details element, which GitHub and GitLab render: the
//! hypercases the run fails at `<b>`, a gap on one whose test passed labelled a
//! closed gap, the known gaps closed, the variants' changed gaps, the changed
//! findings, the problems at `<b>`, then those at `<a>`, the ranked changes to
//! the hypercases at `<a>`, each hypercase a list item with its gap, labelled as the HTML
//! labels it, and the paths of its files that changed, each with how it
//! changed, how many lines it adds and removes, and whether its reverse map
//! changed too, and last the hypercases that appeared, a line for each input naming
//! the tests of its hypercases that no gap marks, each with its outcome's state
//! where that isn't passed, and a line for each hypercase a gap marks, with its
//! outcome and its gap. It shows no line of a hypercase's files or of their reverse
//! maps, since the change commits them, and leaves out the flaws and the files
//! of the hypercases that appeared, the input lines, the matrices and the
//! descriptions, which the page and the view show. `--max-bytes` caps the
//! length of a report without `--view-url`, at 60000 bytes unless given, which
//! fits a GitHub comment, of at most 65536 characters, with room for lines the
//! caller adds. Past the cap, the details stop before the first hypercase, input's
//! hypercases that appeared, problem, check's findings, known gap or variant's gap
//! that doesn't fit, and a line says so, and that hypercase report writes the
//! whole report as an HTML page. report fails, writing nothing, where the state
//! and that line alone pass the cap. The [`url`] module says how `--view-url`
//! is checked.
//!
//! report exits 2 for a usage error: an unknown flag, a flag without its value,
//! or a value its type refuses; `--format` other than html, text or markdown;
//! `--view-url` or `--max-bytes` without `--format markdown`; `--view-url` with
//! `--max-bytes`; `--max-bytes` below 1; `--view-url` that is no absolute http
//! or https URL, or has a space; or a number of revisions other than two. It
//! exits 1, with the cause on stderr, where it can't build the report or write
//! it.
//!
//! It reads every registry in the repository's `testdata/hypercase/`, whatever
//! corpus root it names, of each format from the oldest this hypercase reads to
//! its own, and refuses another at `<b>`: an older one giving its format and
//! the oldest this hypercase reads, and a newer one naming the hypercase that
//! reads it. It refuses at `<b>`, too, a registry none of whose test file
//! patterns matches a file in its package's directory, as the one a package
//! leaves where it moves to another directory, since no test compares it with
//! what the package registers. At `<a>`, a registry it refuses, for its format
//! or for any other reason, such as a file in `testdata/hypercase/` that is no
//! registry, leaves the whole of `<a>` unread past its registries, and report
//! says so in every format, in the changes' place, saying why of each: it shows
//! no change, only the corpus at `<b>`, and exits 0. So a change that moves the
//! hypercase a project requires to one that no longer reads the base's format,
//! or back to one that doesn't read it yet, gets a report, not a failure.
//!
//! Registries of the corpus root that disagree, as a run fails on them,
//! fail the report at `<b>`: updates of one language that run in one
//! directory with two commands, two entries of one flaw, property, corpus
//! type or morphism that differ, a test more than one package claims, a
//! perturbation no package owns or more than one does, a test that is a
//! suite in one language and a morphism in another, a test declared otherwise
//! in different languages, a suite that runs over the raw input views of
//! different corpora in different languages, a perturbation declared otherwise
//! in different languages, a type one language spells two ways, or names the
//! project gives that relate two types of one language, as a corpus directory
//! and a test's name can. report says each disagreement, then how to end it. At
//! `<a>`, which can't be changed, they leave the whole of `<a>` unread past its
//! registries, and report says so in every format, in the changes' place,
//! saying each disagreement: it shows no change, only the corpus at `<b>`, and
//! exits 0.
//!
//! report reads the archives of each corpus the registries declare as a run
//! lists the corpus's directory. It passes over an entry whose name the Go
//! toolchain ignores, one starting with `.` or `_`, but a temp file a write
//! left, and every other entry must be an archive: a regular file
//! `<name>.txtar`, whose name follows the naming rule. Any other entry fails
//! the report at `<b>`, saying what the entry is, then the fix. At `<a>`,
//! which can't be changed, such an entry leaves the rest of `<a>` unread,
//! and report says so in every format, in the changes' place, saying what
//! the entry is: it shows no change, only the corpus at `<b>`, and exits 0.
//!
//! report's `--root` names the corpus root, relative to the current directory
//! and inside the repository; it refuses an absolute path. Without `--root`,
//! the corpus root is the nearest directory, from the current one upward, that
//! a registry at `<b>` names as its corpus root, or one at `<a>` where none at
//! `<b>` does; it refuses a directory on the way, below the repository's top,
//! with a `testdata/hypercase/` of its own, the top of another repository or of
//! a copy of one, as each of hypercase's fixtures is. A package's registry is
//! in the repository's `testdata/hypercase/`, in a directory for each language,
//! named by the package's path from the repository's top, each `/` written `~`,
//! and records the package's corpus root. The corpus root's registries are
//! those that name it.
//!
//! # sections
//!
//! sections writes the sections of one archive, read from the working tree,
//! merged with the members of its packed files: the archive the run's
//! root-package check, its corpus checks and the report read, with each
//! section an update writes, a hypercase's out/ and via/ files and a
//! perturbation's variant's in/, delete and declined, in its place, from the
//! harness directory of each package whose update writes it, by the
//! registries, in every language. An archive has only what people write, so
//! a tool that reads a hypercase's committed files reads them through sections,
//! or, in Go, through snapshot.ReadMerged, and in Rust, through
//! snapshot::read_merged. Its argument is the archive's path, relative to
//! the current directory or absolute: `testdata/<corpus>/<name>.txtar` under
//! its corpus root, which is the directory its `testdata/` is in. sections
//! reads the registries from the top of the corpus root's git repository, then
//! the archive's corpus directory, the archive and its packed files, all under
//! the corpus root's lock, `testdata/.hypercase.lock`, shared, as a run takes
//! it to read them, so it waits for an update that writes them. It checks the
//! corpus root's `testdata/`, and reads the registries, once before it takes
//! the lock too, so that a directory whose `testdata/` is a symbolic link or
//! no directory, or that the registries refuse, or don't name as a corpus
//! root, or whose registries don't declare the archive's corpus, gets no lock
//! file, and so that a corpus root with no `testdata/` fails as an archive
//! that doesn't exist does. An update writes its package's registry before it
//! takes the lock, by a temp file it then renames, so sections, run while an
//! update runs, can fail on that temp file, or on members that update is about
//! to remove.
//!
//! sections writes the sections' names, a line each, in the merged archive's
//! order. With `--json`, it writes them as JSON, for a tool to read: an
//! object whose `comment` is the archive's comment, which describes its base
//! input, and whose `sections` are each section, in the same order, with its
//! `name` and its `data`, as view `--json` writes an archive's sections.
//! `data` is the section's bytes, exactly as a person or an update wrote
//! them, where they are UTF-8; where they aren't, which a JSON string can't
//! carry, `data` is their base64, in the standard alphabet with padding, and
//! `base64` is true. The comment is written by the same rule, and
//! `commentBase64` is true where it is base64. A section may have no final
//! newline, or lines shaped like txtar's markers, which only the JSON gives
//! as they are.
//!
//! sections exits 0 when it writes the sections. It exits 1, with the cause
//! on stderr and nothing on stdout, where a run would fail on what it reads,
//! saying so as the run does: a registry of the repository the run refuses,
//! registries that disagree, a language none of whose registries records the
//! root-package check, a symbolic link in place of the corpus root's
//! `testdata/` or of the archive's corpus directory, or anywhere in that
//! directory, the archive among them, an entry of the directory the run refuses
//! as no archive, as where the archive is no regular file, a packed file it
//! can't read, one with git's conflict markers among them, or a symbolic link
//! in a harness directory. It exits 1 too where a run fails on what it reads in
//! another way: a member of a packed file no update writes, by the registries,
//! and an archive that, merged with its packed files, has problems of form, as
//! where one member's file is another's directory. And it exits 1 where no
//! update writes the archive's files: a path that is no archive of a corpus
//! root, a corpus root in no git repository or that no registry names, a corpus
//! no registry declares, and an archive with problems of form; and where it
//! can't read the archive. It exits 1 on a corpus root's `testdata/`, or a
//! corpus's directory, that is no directory, with a message of its own, which
//! the run, whose message there is the error alone, doesn't give:
//! hypercase#323. It checks in this order, and fails on the first check that
//! fails: the path's name, by the rule of an archive's path; the corpus root's
//! git repository; its `testdata/`, which is no symbolic link, exists, and is a
//! directory; the registries, which name the corpus root, record the
//! root-package check, and declare the corpus; then, under the lock, the
//! registries again; the corpus's directory, which is no symbolic link, has
//! none in it, and, where it exists, is a directory of entries a run reads; and
//! the archive, which exists, then its form and its packed files. So a corpus
//! no registry declares fails as one, whatever its directory and the archive
//! are, and a corpus root with no `testdata/` fails as a missing archive,
//! whatever the registries say, as in snapshot.ReadMerged and
//! snapshot::read_merged. Its messages name the corpus root by its path from
//! the top of its git repository, the same from every directory, or, in no
//! repository, by its path on disk; and each other path relative to the current
//! directory, but a packed file it can't read, by its path from the
//! repository's top. It exits 2 for a usage error: an unknown flag, `--json`
//! given twice, no archive or more than one, or an empty path.
//!
//! # strip
//!
//! strip removes the files updates wrote for a corpus root: those of the
//! harness directory of each package whose registry names the corpus root, in
//! every language. It never changes an archive, which has only what people
//! write. A person runs it, never an update; the updates that follow write the
//! files again from the inputs and the code. With no flags it removes every
//! file of each such harness directory, a stale or unknown entry, a temp file
//! and the findings under `checks/` among them, but the files of a hypercase a gap
//! marks, and the in/, delete and declined files of a perturbation's variant a
//! gap marks; `--gaps` removes those too. It reads the gap marks from each
//! archive merged with the members of its packed files, as the report reads
//! them, so a file no update writes, by the registries, is part of no hypercase,
//! and strip removes it. It leaves the files of an archive it can't read, or
//! one with problems of form, as they are, as no update writes them. Each
//! registry, `registry.json`, goes last: strip keeps every registry while it
//! leaves any other file in a harness directory of the corpus root, so that
//! strip run again reads the registries as this run did, and keeps a registry
//! that records a language's root-package check while it keeps another
//! registry of the language, so that strip run again finds the check. It
//! removes each directory it empties.
//!
//! `--test` limits it to a test's out/ and via/ files, at every input level,
//! in the harness directory of the package that owns the test, and
//! `--perturbation` to the files under a perturbation's variant,
//! `perturbation/<name>/`, in every harness directory of its language; given
//! together, they limit it to the test's files under that variant. Either
//! leaves the registries and the findings as they are. It prints a line for
//! each harness directory it removed files from, with how many, each hypercase and
//! variant a gap marks that it left, and each file it left with a problem,
//! then the update to run. The line it prints for each such hypercase gives the
//! command that strips it: `--test` with its test, `--perturbation` for a hypercase
//! of a perturbation's variant, and `--gaps`; and for each such variant,
//! `--perturbation` with the variant, and `--gaps`. No flag limits strip to one
//! archive or to a hand-written variant, so that command strips the test's
//! other marked hypercases too, and the variant's strips every other file under the
//! variant. A line that says to run strip again gives the command, with
//! `--root` unless strip, run again from the same directory without it, finds
//! the same corpus root, as it does unless `--root` named another: a line says
//! to run strip again only where strip left files in place, and so kept the
//! registries that name the corpus root. A command quotes the root's path
//! where a shell would read it as other than itself. strip takes the corpus
//! root's lock, `testdata/.hypercase.lock`, as an update does around what it
//! writes in its harness directory: shared while it reads each archive's
//! packed files, and exclusively while it removes files and registries, so it
//! waits for an update that writes them, and a run that reads them waits for
//! it.
//!
//! strip exits 1 having removed nothing when it can't find the corpus root, or
//! the corpus root has no `testdata/`; when reading the repository's registries
//! fails, or a registry of the repository can't be read, as report refuses one
//! at `<b>`, or the corpus root's registries disagree, or none of a language's
//! registries records the root-package check, as report says they do; when
//! listing a corpus's directory fails, or it has an entry that is no archive;
//! when reading a harness directory fails, or anything in it, or the corpus
//! root's `testdata/`, is a symbolic link; when no package over the corpus
//! root owns the test `--test` names; and when no harness directory has a file
//! `--test` or `--perturbation` selects, counting the files of a hypercase or a
//! variant a gap marks, which it leaves. It exits 1 too when it left a file in
//! place for a problem, a failed removal included. It exits 2 for a usage
//! error: a flag given twice, an unknown flag, a flag without its value, a
//! value its type refuses, an argument, an empty `--root`, or an empty or
//! ill-formed `--test` or `--perturbation`.
//!
//! strip's `--root` names the corpus root, relative to the current directory,
//! or by an absolute path. Without `--root`, the corpus root is the nearest
//! directory, from the current one upward, that a registry of the repository
//! names as its corpus root; with none, strip asks for `--root`. It refuses a
//! directory on the way, below the repository's top, with a
//! `testdata/hypercase/` of its own, the top of another repository or of a copy
//! of one, and removes nothing. The repository is the one the corpus root is
//! in, whose top is the nearest directory, from it upward, with a `.git`, a
//! directory or a file, as git finds the top of a working tree. strip reads the
//! repository's registries through no symbolic link: a `testdata/` or
//! `testdata/hypercase/` at the top that is one fails it.
//!
//! # view
//!
//! view writes one HTML page on stdout of what changed in a corpus root from
//! one revision to another: from `--base`, the commit a revision names, to the
//! working tree, as it is on disk, committed or not, or, with `--rev`, to the
//! commit `--rev` names, each commit read from the repository's object store.
//! It reads the working tree as it reads a commit, following no symbolic link.
//! It reads what report reads at each revision, through the same loader, and
//! takes what changed from what report compares: the hypercases report ranks, with
//! their files' diffs and the input lines they come from, and the corpus
//! checks' findings that changed. Without `--base`, the page shows the one
//! revision as it is. The page carries its model as JSON, the files of its
//! hypercases highlighted, and its script, style sheet and icon inline, and
//! loads nothing. It draws hypercase's own words as plain text, the project's
//! names in monospace and its prose in a serif, and whatever a click acts on in
//! one color, which nothing else takes. Its header has hypercase's mark, then
//! names the view in words. Without `--base`, that is the current state, of the
//! files on disk, which the header never names, or, with `--rev`, the state at
//! `--rev`, by the name it was given, a hash by its first 12 digits, with its
//! title giving the name, unless that is a hash, its commit's subject and its
//! hash's first 12 digits; then how many base cases it has, every input against
//! every test, whether or not the test reaches the input, and how many
//! hypercases, each a test's result in one language on one of an input's
//! variants, its base or another; and the problems hypercase found with the
//! corpus, where there are any. It opens on its matrix, and a switch shows
//! lists of what a person has to do instead, below, which the page's address
//! then names. Its matrix has a row for each input, an archive's base, grouped
//! by its corpus's type, and runs across the tests, every morphism and suite,
//! grouped by the type each consumes, both in morphism order, so each chain of
//! morphisms stays together. A test of one name is one test of the matrix,
//! whichever languages run it. Where the matrix's tests are in more than one
//! language, each test's header names its languages. Where a test's languages'
//! hypercases of an input agree, the input's entry shows them once, and a click
//! on it opens the first language's hypercase; where they don't, as where some
//! file differs, some language has no hypercase, a gap leaves one out of the
//! built-in cross-check, below, or the cross-checks each language registers
//! mark them otherwise, the entry shows each language's hypercase on a line of
//! its own, led by the language, which opens that language's hypercase. Only
//! the tests of a perturbation's language run on its variant, so under a test
//! none of a row's languages runs, the row's entry says the test has none in
//! them. A type shows as its language spells it, or, where names the project
//! gives relate types of more than one language as one, as each language's
//! spelling with the language, and pointing at it shows each language's full
//! path of it. Where an input meets a test is a base case, whether or not the
//! test reaches the input. A base case has no result: its hypercases do, each
//! the test in one language on one of the input's variants, its base, its
//! hand-written variants and its perturbations' variants. Where the test
//! reaches the input, the base case's entry shows how many hypercases it has,
//! marked failed where the run fails one: its test failed or panicked on it,
//! and no gap marks it; its outcome says a probe skipped it under a test with
//! none, as a morphism, whether or not a gap marks it; or a gap marks it and
//! its test passed, a gap that is closed; else gap where one is a known gap,
//! else passed; variants the test's probe skipped are counted apart, as n/a. An
//! input's variants and its paths expand into rows below it, and a test's
//! variants beside it, each axis of more than one member showing how many it
//! has, and the input's and the test's totals stay; an axis of one member, as
//! each test's variants and an input's paths to a test its type has one path
//! to, doesn't expand. The variants a perturbation of one name makes in each
//! language that lists it share a row, named by the perturbation's name, whose
//! entry under a test shows each language's hypercase of its own variant, once
//! or each on a line of its own, as an input's entry does; a perturbation only
//! one language lists has a row of its own variant, named with its language. A
//! variant with no hypercase in a base case says why: the input stopped at a
//! morphism on the test's path, which points to the morphism's entry in its
//! row; skipped by the probe; no outcome, with the known gap that marks it, if
//! one does; or a perturbation's that made no variant: one that
//! declined the base, with the reason the archive records, or, with neither a
//! variant nor a declined section, missing where a package owns the
//! perturbation, and with no variant where none does, as no archive then
//! records a decline. Under a test that doesn't run over an input's corpus, a
//! hypercase or a gap in the input's archive reaches it alone. Entries next to each
//! other that have no hypercase for the same reason show as one, but for those
//! the page opens, below, which show apart: among an input's variants and
//! paths, and, under tests its corpus doesn't reach, across a corpus's inputs,
//! and, where no chain of morphisms goes to the tests, across a type's corpora.
//! A switch picks what a click on a base case does: expand its axes of more than one
//! member, or list each of its variants, as a hypercase or with why it is none.
//! A click expands its base case alone: each other base case the rows or tests it opens
//! cross shows as one entry over them. Under the first, a base case with no
//! such axis opens its one variant's hypercase, where the page opens it, and
//! under the second, one of whose variants the page opens one alone, whether
//! its test ran on it or the probe skipped it, and whose other variants are
//! each one where the input stopped or a perturbation's that made no variant,
//! opens that hypercase, unless the base case has a change since `--base`, where either
//! lists its variants with their changes. Another switch shows one row of
//! variants, such as a perturbation's, in every input that has it. Selecting a
//! hypercase opens it in a modal, which shows its known gap and, with `--base`,
//! how its gap changed, each named the base's `variant/*` line where that line
//! marks it, and its stages, on a rail: its input, its variant's, each
//! morphism's hypercase on its test's path, the first where it has more than
//! one, and its test's outputs. A file morphism's stage shows its product and
//! the outputs its hypercase wrote, from its one run, and a value morphism's
//! shows the files its hypercase wrote, as its product is a Rust value. Two
//! panes show the files of the two stages the rail's handles are at, the left
//! one's before the right one's; a handle moves by a click on its track or on a
//! stage, by a drag, or, focused, by the arrow keys, Home and End. Each file is
//! highlighted, a `.txt` file or one without an extension by a plaintext lexer
//! and a `.csv` file by a CSV lexer, as the Go implementation highlights them,
//! or else is plain text, marked so, with why: it has another extension, or its
//! lexer fails on it or gives tokens without end; where a lexer is stuck on a
//! file for ten seconds, the command fails and writes no page. Under a file's
//! name is the description of the output declaration of its test, or of its
//! morphism's product, that its path matches, where one alone does. A file on
//! the right is marked by the files and lines on the left it comes from, as the
//! inputs files map them, composed through the stages between: pointing at the
//! file marks them, and a click on a line on the left marks the files on the
//! right that come from it, until a second click. With `--base`, each file can
//! show its diff since the base, and each stage the files it lost; two stages
//! whose files are laid out alike, or two file morphisms' stages whose
//! products' files are, can also diff file by file, each file of either. The
//! panes show the diff the reader picked where their two stages offer it, and
//! else the first they offer. The four nearest hypercases are buttons in the
//! modal's corner, which the arrow keys outside the panes press too, but for a
//! hypercase of the lists below while the page shows them, and the page's
//! address names the hypercase and its handles' stages. With `--base`, they are
//! the four nearest hypercases that changed, from any hypercase, and there are
//! none where no hypercase changed. Selecting a variant the probe skipped, or
//! one where the input stopped that a gap marks under the test or that has
//! files there, opens in the modal too, though the test ran nothing on it: it
//! shows the variant's input, the gap, and the files an earlier run left beside
//! it, an inputs file among them, each of which the run fails, but for the
//! product of a file morphism where the input stopped, which it keeps where a
//! gap marks the variant under the test. Selecting a variant's name shows its
//! input; an input's name, its archive, its corpus and its variants, with each
//! perturbation's description and what it gives and keeps; a test's name, what
//! each of its languages' registries declares of it: its description, its
//! owner, a morphism's users and the type it makes, the type it consumes, its
//! paths, its probe and the reasons it gave, a suite's classifier, the tests
//! whose input a morphism makes, its variants, its outputs, and a file
//! morphism's product; and the problems hypercase found with the corpus as it
//! read it, each revision's named for the revision, of which the page shows
//! what it can.
//!
//! Under a test's name is a line for each cross-check that names it: each
//! cross-check a project registers, and, for a test whose name more than one
//! language runs, the one hypercase has built in, which compares the test's
//! hypercases in each language as a normal run's root-package check does. The
//! line counts the cross-check's inputs that agree, differ and are unpaired.
//! Each hypercase a cross-check compares carries a sign in its entry, a glyph:
//! a cross-check a project registers gives = where the tests' hypercases commit
//! the same files, ≠ where some file differs, and ? where only some of the
//! tests have a hypercase, and the built-in one gives only ≠ and ?, as an entry
//! that shows its languages' hypercases once says they agree; an entry over
//! several base cases, as one merged across tests, carries a sign for each
//! cross-check name and standing its base cases have, and an entry that shows each
//! language's hypercase on a line of its own carries the sign of a cross-check
//! that names one language's test on that language's line. The built-in
//! cross-check compares the hypercases a language's update has written: an
//! input whose hypercases differ differs, though some test has no hypercase,
//! and is unpaired where they agree and some test has none. It leaves out each
//! hypercase a gap marks, or that is on a perturbation's variant a gap marks,
//! which says its files are wrong, and gives its entry no sign, and the
//! hypercase's line, in an entry that shows each language's hypercase apart,
//! the words not compared, and compares the other languages' hypercases of the
//! input with each other; an input where gaps leave fewer than two hypercases
//! to compare it calls exempt, and gives no sign. It compares each language's
//! hypercase of its own perturbation's variant with the other languages'
//! hypercases of theirs, so the row of a perturbation's variants carries its
//! sign as an input's row does. Pointing at an entry outlines the entries of
//! the hypercases each cross-check whose sign it carries compares it with,
//! wherever they show, each cross-check's in a line style of its own, and
//! pointing at a cross-check's line outlines the entries that carry its sign.
//! Selecting a cross-check's name shows its description and its owner, or, for
//! the built-in one, that hypercase has it, then its tests, the files it
//! compares and how many inputs have each standing, then the inputs that
//! differ, with their files, the tests that have no hypercase and their
//! hypercases, those that are unpaired, with the tests that have no hypercase,
//! and those gaps exempt; beside each input are the tests whose hypercase it
//! leaves out, each with the gap that marks it, the hypercase's own or its
//! variant's. A hypercase's modal has a line for each cross-check that covers
//! its input, which says that its files are the same as the other tests'
//! hypercases, which files differ from them, or which tests have no hypercase,
//! or, for a hypercase the built-in cross-check leaves out, or of an input it
//! exempts, not compared, and names the tests whose hypercase a gap marks, each
//! other hypercase a link to it. The header of the row of the variants a
//! perturbation of one name makes in more than one language names each
//! language, which opens its variant's input where it made one, followed by the
//! gap that marks its variant, if one does, and carries, once, the sign of the
//! variants themselves, as the root-package check compares them too: = where
//! each language's is alike, in its in/ tree and its delete and declined
//! sections, ≠ where some section differs among those written, and ? where some
//! language's isn't written and those written are alike. Its title names the
//! variants, the sections that differ and those not written. A variant a gap
//! marks is left out, as the root-package check leaves it out, and the others
//! are compared with each other, the title naming the variants the gaps mark;
//! where gaps leave fewer than two variants to compare, none is compared, and
//! the header has the words not compared in place of a sign.
//!
//! With `--base`, the page starts from what changed. A base case has a change where
//! one of its variants changed, and each variant's change has kinds and a mark. Its
//! kinds are first the rank report gives its hypercase: its outcome changed, it
//! disappeared, its files' bytes changed, its inputs file alone changed, or it
//! appeared; then what report ranks no hypercase on: its gap was added, removed or
//! reworded, a perturbation's declined section changed, or its standing changed
//! where no hypercase records it, as a perturbation's that is added or removed where
//! it makes no variant, a perturbation that made no variant at either revision
//! counting as unchanged where either couldn't record whether it declined the
//! base, and one in a base case only one revision has, of an input the other
//! doesn't have or under a test the other doesn't have or doesn't reach the
//! input from, as no change. Its mark is failed where the run fails its
//! hypercase at `--rev`, or in the working tree without it, gap where a known
//! gap opened or moved, or a gap was removed, and passed otherwise. Each kind
//! is a glyph and each mark a dot, and a base case shows its most significant
//! variant's mark and how many of its variants have each kind. The matrix keeps
//! only the inputs and the tests with a change, in any of a test's languages,
//! and those only one revision has, in any of a test's languages,
//! and within an input, its rows of variants with a variant that changed; each
//! comes in order of its most significant change, by mark, failed, gap, then
//! passed, then by kind, in the order above, ties in the matrix's order, and an
//! input or a test only one revision has with no change after those with one.
//! The inputs at both revisions with no change fold into one row, the tests
//! with none into one fold after the tests that changed, and an input's rows of
//! variants with none, those only `--base` has among them, into one row below
//! the ones that changed, each closed until its handle opens it, and in a row
//! it shows, what didn't change reads muted. Each fold counts what it folds, an
//! input's rows of variants by their variants, and counts apart, as unreached,
//! what the change doesn't reach, and the rest as unchanged: a test reaches an
//! input at a revision where their base case is reached, and an input is
//! unreached where no test with a change reaches it at either revision, a test
//! where it reaches no input with a change at either revision, and a variant
//! where no test with a change reaches its input at a revision that has the
//! variant; where no base case has a change, nothing is unreached. What only one
//! revision has is marked: an input, a test or a variant only `--base` has, and
//! an input or a test `--base` doesn't have, each language of a test only one
//! revision has in its header, and that language's line in the test's entries,
//! with its change. A base case only `--base` reaches stays where it was. A changed
//! hypercase shows each file that changed as its diff from `--base`, with
//! the input lines it comes from, or that only its inputs file changed, and its
//! other files closed. A switch shows instead the whole matrix: every input and
//! every test either revision has, in the same order, each fold open and each
//! change marked. The page's header names the changes since `--base`, or, with
//! `--rev`, from `--base` to `--rev`, each revision by the name it was given, a
//! hash by its first 12 digits, then counts the base cases with a change by mark, an
//! input's and a test's once, whichever of the test's languages changed, and
//! the variants that changed by kind, each once, counts the inputs and the
//! tests with no change, which the changes fold, and opens the corpus checks
//! whose findings changed, the changed hypercases report ranks that the matrix
//! doesn't show, and the problems with the corpus at `--base` and at the other
//! revision.
//!
//! The lists the switch shows are of what a person has to do about the
//! revision, or, with `--base`, about the change, each list only where it has
//! an item, in this order. With `--base`, first come the hypercases to approve:
//! those that changed, but those a list after it takes, grouped by their most
//! significant kind, those that appeared first, then those whose outcome,
//! files' bytes or inputs file alone changed, those that disappeared, and those
//! whose gap, declined section or standing changed, a perturbation's change
//! where it made no variant at either revision showing once, with the tests it
//! changed under. Then, with `--base`, the changed hypercases report ranks that
//! the matrix doesn't show, each with its files, which open nothing, and the
//! corpus checks whose findings changed. Then, at `--rev`, or in the working
//! tree without it, the hypercases the run fails that no gap marks, grouped by
//! their outcome's state; the gaps that mark a hypercase whose test passed, or
//! a perturbation's variant the same as the other languages', each a gap that
//! is closed; the gaps that mark a variant under a test that ran nothing on it,
//! which the run refuses, each with where it is; the variants with no outcome
//! under a test their corpus reaches, then the perturbations whose variant is
//! missing, each taking every change of its variant; the problems with the
//! corpus, but those gaps; and last, the known gaps no list before takes, those
//! that mark a perturbation's variant itself among them, grouped by the issue
//! each gap first links, in the order of the links' text, numbers by value.
//! Nothing is in more than one list. Each item is one line of its state, with
//! its prose behind a disclosure, and selecting one opens its hypercase with
//! the rail's handles at its test's immediate input, the stage just before its
//! test's on its first path, and at its output, its test's stage. While the
//! page shows the lists, the modal of a hypercase of theirs has two buttons in
//! its corner, the hypercases before and after it in the lists,
//! which the up and down arrow keys outside the panes press too.
//!
//! With `--json`, view writes the model instead, the page's whole input but the
//! files' highlighting, which the page derives from the model's sections, for a
//! tool to read.
//!
//! view's `--root` names the corpus root as report's does, at each revision
//! view reads. view exits 0 when it writes the page or the model, 2 for a usage
//! error: an unknown flag, a flag without its value, a value its type refuses,
//! or an argument; and 1, with the cause on stderr, when it can't build the
//! model: when it runs outside a git repository, `--rev` or `--base` names no
//! commit, no registry names a directory, from the current one upward, as its
//! corpus root, or no registry names the corpus root, at `--rev`, or in the
//! working tree without `--rev`, a registry of the repository there can't be
//! read, as report refuses one at `<b>`, the corpus root's registries there
//! disagree, as report says they do, a corpus's directory there has an entry
//! that is no archive, as report refuses it, or a file it reads can't be read
//! or parsed, as an archive whose outcome file has no outcome can't. A registry
//! at `--base` that view refuses, for its format or for any other reason, fails
//! nothing: view reads nothing else at `--base` and shows the revision alone,
//! with a problem that says so, as report does. So do registries at `--base`
//! that disagree, and an entry of a corpus's directory at `--base` that is no
//! archive. view exits 1 too where it can't write the page or the model.
//!
//! # Exit codes
//!
//! Each command exits 0 on success, 1 for a failure and 2 for a usage
//! error; asked for its help, it writes it on stdout and exits 0. A write
//! to stdout or stderr that finds the pipe's reader gone ends `hypercase`
//! by SIGPIPE, whatever the command, as it ends Go's, so that `hypercase
//! report ... | head` stops quietly once head has exited.

mod cobra;
mod find;
mod sections;
mod stdio;
mod strip;
mod url;

use std::io::Write;

use hypercase::internal::report::{self, DEFAULT_MAX_BYTES, MarkdownOptions, Options, ViewOptions};
use hypercase::internal::view::page;
use jenny::fs::OsError;
use jenny::quote::quote;

use crate::cobra::{Cmd, Command, Executed, Flag, Kind, Parsed, Refusal, Root, Tree};
use crate::stdio::Stream;

fn main() {
    // Go reads os.Args[1:]; an argument that isn't UTF-8 is read lossily.
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let code = run(".", None, &args, &mut Stream::Stdout, &mut Stream::Stderr);
    std::process::exit(code);
}

/// What a command runs with: the directory it runs in, git's environment,
/// or this process's where it is `None`, and where it writes.
pub(crate) struct Context<'a> {
    pub(crate) dir: &'a str,
    pub(crate) env: Option<&'a [String]>,
    pub(crate) stdout: &'a mut dyn Write,
    pub(crate) stderr: &'a mut dyn Write,
}

/// Runs a command, named by its path, with its flags and arguments. Go: a
/// command's RunE.
pub(crate) type Runner = fn(&mut Context<'_>, &str, &Parsed) -> Result<(), Failure>;

/// Why a command failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// The command line is a usage error.
    Refused(Refusal),
    /// The command failed for the cause given. Go: ran.
    Ran(String),
    /// The command failed, and has written everything about it. Go:
    /// silent.
    Silent,
}

/// The root command.
const ROOT: Root = Root {
    use_line: "hypercase <command>",
    short: "Report and view what changed in a corpus root, find its gaps and inputs, write an archive's sections, and remove what its updates wrote",
};

/// The report's formats, which `--format` names.
const FORMAT_HTML: &str = "html";
const FORMAT_TEXT: &str = "text";
const FORMAT_MARKDOWN: &str = "markdown";

/// The report command. Go: reportCommand.
const REPORT: Command<Runner> = Command {
    use_line: "report [--root dir] [--format text | --format markdown [--view-url url | --max-bytes n]] <a> <b>",
    short: "Report what changed in a corpus root from one git revision to another",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory",
            kind: Kind::String(""),
        },
        Flag {
            name: "format",
            usage: "write the report in `format`: html, the page; text, the problems, the changed findings, the changed gaps of variants and the ranked changes as plain text; or markdown, for a comment on a pull or merge request",
            kind: Kind::String(FORMAT_HTML),
        },
        Flag {
            name: "view-url",
            usage: "with --format markdown, write the report's head alone, which links to `url`, a page of hypercase view of the same change",
            kind: Kind::String(""),
        },
        Flag {
            name: "max-bytes",
            usage: "with --format markdown and no --view-url, stop the report's details past `n` bytes",
            kind: Kind::Int(DEFAULT_MAX_BYTES),
        },
    ],
    args: report_args,
    run: run_report,
};

/// The view command. Go: viewCommand.
const VIEW: Command<Runner> = Command {
    use_line: "view [--root dir] [--base rev] [--rev rev] [--json]",
    short: "Write a page of what changed in a corpus root, or of one revision of it",
    flags: &[
        Flag {
            name: "root",
            usage: "the corpus root, at `dir` relative to the current directory",
            kind: Kind::String(""),
        },
        Flag {
            name: "base",
            usage: "show what changed since revision `rev`; without --base, the page shows one revision as it is",
            kind: Kind::String(""),
        },
        Flag {
            name: "rev",
            usage: "compare --base with revision `rev`, or show it, instead of the working tree",
            kind: Kind::String(""),
        },
        Flag {
            name: "json",
            usage: "write the page's model as JSON instead of the page",
            kind: Kind::Bool,
        },
    ],
    args: view_args,
    run: run_view,
};

/// The tree of commands, each run in the directory and with the
/// environment its [`Context`] gives. Go: newCommands.
pub(crate) fn commands() -> Tree<Runner> {
    Tree::new(
        ROOT,
        &[find::FIND, REPORT, sections::SECTIONS, strip::STRIP, VIEW],
        help_args,
    )
}

/// Runs the command in `dir`, with git's environment `env`, or this
/// process's when `env` is `None`, and returns its exit code: 2 for a usage
/// error, 1 for a failure. With no command, it writes the usage on stderr,
/// and exits 2.
fn run(
    dir: &str,
    env: Option<&[String]>,
    args: &[String],
    stdout: &mut dyn Write,
    stderr: &mut dyn Write,
) -> i32 {
    let tree = commands();
    // cobra hands a flag given before the command's name to the command.
    // The root takes no flag but help, so such a flag is refused as the
    // root's.
    let root = match tree.parse_flags(Cmd::ROOT, args) {
        Ok(p) => p,
        Err(r) => return exit(&tree, Cmd::ROOT, Failure::Refused(r), stderr),
    };
    // A word that names no command is refused here, as Go's run refuses it
    // before cobra executes the line. A line that reaches the root without
    // asking for help, as one that is empty or starts with --, names no
    // command, where cobra would write the root's help and succeed.
    let (cmd, _, found) = tree.find(args);
    if let Err(r) = found {
        return exit(&tree, cmd, Failure::Refused(r), stderr);
    }
    if cmd == Cmd::ROOT && !root.bool("help") {
        // Go's Fprint drops the writer's error, as this does.
        let _ = write!(stderr, "{}", tree.usage(Cmd::ROOT));
        return 2;
    }
    match tree.execute(args) {
        Executed::Help(cmd) => {
            let _ = write!(stdout, "{}", tree.help(cmd));
            0
        }
        Executed::Refused(cmd, r) => exit(&tree, cmd, Failure::Refused(r), stderr),
        Executed::Run(cmd, runner, parsed) => {
            let ran = {
                let mut ctx = Context {
                    dir,
                    env,
                    stdout,
                    stderr: &mut *stderr,
                };
                runner(&mut ctx, &tree.path(cmd), &parsed)
            };
            match ran {
                Ok(()) => 0,
                Err(failure) => exit(&tree, cmd, failure, stderr),
            }
        }
    }
}

/// Writes `failure`, what running `cmd` came to, on stderr, and returns the
/// exit code. A usage error exits 2: one a command's own check finds, with
/// the command's use line, or one cobra finds, an unknown flag, a flag
/// without its value or a flag's value its type refuses, with its usage.
/// Any other failure exits 1. Go: exit.
fn exit(tree: &Tree<Runner>, cmd: Cmd, failure: Failure, stderr: &mut dyn Write) -> i32 {
    // Go's Fprintf drops the writer's error, as these do.
    match failure {
        Failure::Refused(Refusal::Usage(msg)) => {
            let _ = write!(stderr, "{msg}\nusage: {}\n", tree.use_line(cmd));
            2
        }
        Failure::Refused(Refusal::Error(msg)) => {
            let _ = write!(stderr, "{}: {msg}\n{}", tree.path(cmd), tree.usage(cmd));
            2
        }
        Failure::Silent => 1,
        Failure::Ran(msg) => {
            let _ = writeln!(stderr, "{}: {msg}", tree.path(cmd));
            1
        }
    }
}

/// A usage error of the command `path`, said by it. Go: usagef.
pub(crate) fn usagef(path: &str, msg: &str) -> Failure {
    Failure::Refused(Refusal::Usage(format!("{path}: {msg}")))
}

/// Checks the help command's topic: the name of a command, and nothing
/// after it. cobra's help command takes a topic that names no command as
/// success; this refuses it, as a command line that names no command is
/// refused. Go: the Args newCommands gives the help command.
fn help_args(tree: &Tree<Runner>, _: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    let (cmd, rest, found) = tree.find(&parsed.args);
    found?;
    match rest.first() {
        Some(word) => Err(Refusal::Error(format!(
            "a topic is a command's name alone, and {} follows {}",
            quote(word),
            quote(&tree.path(cmd))
        ))),
        None => Ok(()),
    }
}

/// Checks report's command line, its flags' values first, then its number
/// of revisions. Go: reportCommand.args.
fn report_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    let path = tree.path(cmd);
    let format = parsed.string("format");
    let (max_bytes, view_url) = (parsed.int("max-bytes"), parsed.string("view-url"));
    let usage = |msg: String| Err(Refusal::Usage(format!("{path}: {msg}")));
    if ![FORMAT_HTML, FORMAT_TEXT, FORMAT_MARKDOWN].contains(&format.as_str()) {
        return usage(format!(
            "--format is html, text or markdown, not {}.",
            quote(&format)
        ));
    }
    if format != FORMAT_MARKDOWN && (parsed.changed("view-url") || parsed.changed("max-bytes")) {
        return usage(
            "--view-url and --max-bytes shape the Markdown report, and are given only with --format markdown.".to_owned(),
        );
    }
    if parsed.changed("view-url") && parsed.changed("max-bytes") {
        return usage(
            "--view-url leaves the details out of the Markdown report, and --max-bytes caps them, so the two are not given together.".to_owned(),
        );
    }
    if max_bytes <= 0 {
        return usage(format!(
            "--max-bytes is a number of bytes above 0, not {max_bytes}."
        ));
    }
    if parsed.changed("view-url") && !url::absolute(&view_url) {
        return usage(format!(
            "--view-url {} is not an absolute http or https URL.",
            quote(&view_url)
        ));
    }
    if parsed.args.len() != 2 {
        return Err(Refusal::Usage(format!(
            "{path} takes two revisions, and was given {}.",
            parsed.args.len()
        )));
    }
    Ok(())
}

/// Runs `hypercase report`. Go: reportCommand.run.
fn run_report(ctx: &mut Context<'_>, _: &str, parsed: &Parsed) -> Result<(), Failure> {
    let format = parsed.string("format");
    let opts = Options {
        dir: ctx.dir.to_owned(),
        env: ctx.env.map(<[String]>::to_vec),
        root: parsed.string("root"),
        a: parsed.args[0].clone(),
        b: parsed.args[1].clone(),
    };
    let r = report::build(&opts).map_err(|err| Failure::Ran(err.to_string()))?;
    let written = match format.as_str() {
        FORMAT_TEXT => r.write_text(ctx.stdout),
        FORMAT_MARKDOWN => r.write_markdown(
            ctx.stdout,
            &MarkdownOptions {
                view_url: parsed.string("view-url"),
                max_bytes: parsed.int("max-bytes"),
            },
        ),
        _ => r.write_html(ctx.stdout),
    };
    // Go's error names the file it wrote, as "write /dev/stdout: bad file
    // descriptor"; this one is the errno's text alone. The Markdown
    // report's own error, that its cap is too small, is its text, as Go's
    // is.
    written.map_err(|err| Failure::Ran(format!("writing the report: {}", OsError(err))))
}

/// Checks view's command line: it takes no arguments. Go:
/// viewCommand.args.
fn view_args(tree: &Tree<Runner>, cmd: Cmd, parsed: &Parsed) -> Result<(), Refusal> {
    if parsed.args.is_empty() {
        return Ok(());
    }
    Err(Refusal::Usage(format!(
        "{} takes no arguments, and was given {}; name the revision to compare with --base, or the one to show with --rev.",
        tree.path(cmd),
        parsed.args.len()
    )))
}

/// Runs `hypercase view`. Go: viewCommand.run.
fn run_view(ctx: &mut Context<'_>, _: &str, parsed: &Parsed) -> Result<(), Failure> {
    let opts = ViewOptions {
        dir: ctx.dir.to_owned(),
        env: ctx.env.map(<[String]>::to_vec),
        root: parsed.string("root"),
        rev: parsed.string("rev"),
        base: parsed.string("base"),
    };
    let m = report::build_view(&opts).map_err(|err| Failure::Ran(err.to_string()))?;
    let written = if parsed.bool("json") {
        ctx.stdout
            .write_all(&m.json())
            .map_err(|err| jenny::Error::from(OsError(err)))
    } else {
        page::write(ctx.stdout, &m)
    };
    // As the report's, a failed write's error is the errno's text alone,
    // where Go's names the file it wrote.
    written.map_err(|err| Failure::Ran(format!("writing the view: {err}")))
}

#[cfg(test)]
mod bounds_test;
#[cfg(test)]
mod find_test;
#[cfg(test)]
mod findings_test;
#[cfg(test)]
mod fixture_test;
#[cfg(test)]
mod inputs_test;
#[cfg(test)]
mod main_test;
#[cfg(test)]
mod model_test;
#[cfg(test)]
mod page_test;
#[cfg(test)]
mod ranges_test;
#[cfg(test)]
mod ranks_test;
#[cfg(test)]
mod revisions_test;
#[cfg(test)]
mod sections_test;
#[cfg(test)]
mod statements_test;
#[cfg(test)]
mod strip_test;
#[cfg(test)]
mod usage_test;
#[cfg(test)]
mod view_test;
#[cfg(test)]
mod viewdiff_test;
