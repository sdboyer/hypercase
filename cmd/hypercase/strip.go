package main

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"github.com/spf13/cobra"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/rootlock"
	"github.com/sdboyer/hypercase/internal/shell"
	"github.com/sdboyer/hypercase/internal/strip"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/walk"
)

// once is a flag that may be given once.
type once struct {
	value string
	set   bool
}

func (o *once) String() string { return o.value }
func (o *once) Type() string   { return "string" }

// errGivenTwice is the refusal of a once flag given a second time, which
// exit words with the flag's name.
var errGivenTwice = errors.New("is given twice, and each flag may be given once")

func (o *once) Set(v string) error {
	if o.set {
		return errGivenTwice
	}
	o.value, o.set = v, true
	return nil
}

// onceBool is a boolean flag that may be given once.
type onceBool struct{ once }

func (o *onceBool) Type() string { return "bool" }

func (o *onceBool) Set(v string) error {
	if _, err := strconv.ParseBool(v); err != nil {
		return err
	}
	return o.once.Set(v)
}

func (o *onceBool) on() bool {
	b, _ := strconv.ParseBool(o.value)
	return b
}

type stripCommand struct {
	dir                      string
	root, test, perturbation once
	gaps                     onceBool
}

func (sc *stripCommand) setup(parent *cobra.Command) {
	cmd := &cobra.Command{
		Use:   "strip [--root dir] [--test name/lang] [--perturbation name/lang] [--gaps]",
		Short: "Remove the files updates wrote for a corpus root",
		Args:  sc.args,
		RunE:  sc.run,
	}
	parent.AddCommand(cmd)
	cmd.Flags().Var(&sc.root, "root", "the corpus root, at `dir` relative to the current directory, or absolute")
	cmd.Flags().Var(&sc.test, "test", "remove only the files of the test `name/lang`, by its name and the language of the hypercase that ran it, at every level, in the harness directory of the package that owns it")
	cmd.Flags().Var(&sc.perturbation, "perturbation", "remove only the files under the variant of the perturbation `name/lang`, by its name and the language of the hypercase that made it, in every harness directory of that language")
	cmd.Flags().VarPF(&sc.gaps, "gaps", "", "remove the files of hypercases and variants a gap marks too").NoOptDefVal = "true"
}

func (sc *stripCommand) args(cmd *cobra.Command, args []string) error {
	if len(args) > 0 {
		return usageError(fmt.Sprintf("%s takes no arguments, and was given %d: %s.", cmd.CommandPath(), len(args), strings.Join(args, " ")))
	}
	return nil
}

func (sc *stripCommand) run(cmd *cobra.Command, _ []string) error {
	for _, f := range []struct {
		name, what string
		o          once
	}{{"root", "the corpus root", sc.root}, {"test", "a test", sc.test}, {"perturbation", "a perturbation", sc.perturbation}} {
		if f.o.set && f.o.value == "" {
			return usagef(cmd, "--%s names %s, and was given an empty name.", f.name, f.what)
		}
	}
	sel := strip.Selection{Gaps: sc.gaps.on()}
	if v := sc.test.value; v != "" {
		test, err := archive.ParseTestID(v)
		if err != nil {
			return usagef(cmd, "--test %v.", err)
		}
		sel.Test = test
	}
	if v := sc.perturbation.value; v != "" {
		in, err := archive.ParsePerturbationID(v)
		if err != nil {
			return usagef(cmd, "--perturbation %v.", err)
		}
		sel.Perturbation = in
	}
	if stripRoot(sc.dir, sc.root.value, sel, cmd.OutOrStdout(), cmd.ErrOrStderr()) != 0 {
		return silent{}
	}
	return nil
}

// A stripped is what strip did to one file or directory: a line of its
// output, which names it by its path relative to the corpus root.
type stripped struct {
	path, text string
	problem    bool
}

// A leftArchive is an archive whose files strip leaves as they are, in
// every harness directory, since it can't tell which of them a gap marks,
// and why.
type leftArchive struct {
	path, why string // its path on disk, and why, ending in its fix
}

// stripRoot strips the corpus root given, relative to dir, or else the one
// found from dir, and returns the exit code.
//
// It takes the corpus root's lock, as an update does around its writes of
// harness directories: shared around each archive's read of them, as it
// decides what to remove, so it reads an archive's files as one update
// left them, and exclusively around its removals, so a run that reads an
// archive's files reads them before strip removes any or after it removed
// them all. It never takes the lock while it has it.
func stripRoot(dir, given string, sel strip.Selection, stdout, stderr io.Writer) int {
	fail := func(format string, args ...any) int {
		fmt.Fprintf(stderr, "hypercase strip: "+format+"\n", args...)
		return 1
	}
	dir, err := filepath.Abs(dir)
	if err != nil {
		return fail("finding the current directory failed: %v.\nRun strip from a directory that exists.", err)
	}
	corpusRoot, err := findCorpusRoot(dir, given, rerun(dir, "", false, sel))
	if err != nil {
		return fail("%v", err)
	}
	// A symbolic link in place of the corpus root's testdata/ is refused
	// below.
	td := root.TestdataIn(corpusRoot)
	tdInfo, err := os.Lstat(td)
	if err != nil || !tdInfo.IsDir() && tdInfo.Mode()&fs.ModeSymlink == 0 {
		return fail("%s holds no testdata/ directory, so it is no corpus root.\nName the corpus root with --root, relative to the current directory or by an absolute path.", corpusRoot)
	}
	rootName := "the corpus root " + root.Rel(dir, corpusRoot)
	rel := func(p string) string { return root.Rel(corpusRoot, p) }
	// A line that says to run strip again names the root with --root,
	// unless strip run again from dir with no --root finds the same root.
	// Strip leaves every registry of the root while it leaves anything else
	// in the root's harness directories, so strip run again after a run
	// that left anything finds the same root as this run.
	bare, err := findCorpusRoot(dir, "", "")
	named := err != nil || bare != corpusRoot
	again := rerun(dir, corpusRoot, named, sel)
	every := sel.Test.IsZero() && sel.Perturbation.IsBase()
	if tdInfo.Mode()&fs.ModeSymlink != 0 {
		reason, it := walk.LinkReason(td, []string{td}, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}

	// The corpus root's registries, read and merged before anything is
	// removed, from the top of the git repository the corpus root is in,
	// as a reader of the repository's tree reads them. A file the set
	// can't take fails strip, since strip can't tell which package's
	// update writes which files, and so do registries that disagree, and a
	// language none of whose registries records the root-package check, as
	// every other reader of the corpus root's registries but an update
	// refuses them.
	top, at, err := repoOf(corpusRoot)
	if err != nil {
		return fail("finding the corpus root %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", corpusRoot, err, again)
	}
	d, err := registry.ReadDeclared(os.DirFS(top), at, false)
	var refused registry.SetErrors
	var disagree registry.Disagreements
	switch {
	case errors.As(err, &refused):
		return fail("%s Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run %s again.", refusedLines(refused), again)
	case errors.As(err, &disagree):
		return fail("the registries of %s disagree: %v\nNothing was removed. End each disagreement as it says, then run %s again.", rootName, disagree, again)
	case err != nil:
		return fail("reading the registries of %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rootName, err, again)
	}
	if u := d.Unchecked(); len(u) > 0 {
		var each []string
		for _, e := range u {
			each = append(each, fmt.Sprintf("for %s, %v.\n%s", rootName, e, e.Fix()))
		}
		return fail("%s\nNothing was removed. Register each check as it says, then run %s again.", strings.Join(each, "\n"), again)
	}
	onTop := func(p string) string { return filepath.Join(top, filepath.FromSlash(p)) }

	// Symbolic links, refused before anything else is read: under the
	// corpus root's testdata/, as the root-package check walks it, passing
	// over the repository's testdata/hypercase/, other corpus roots and
	// nested repositories, so strip refuses each link the check refuses,
	// with its reason; and in each harness directory, as every reader of
	// one refuses a link, since a revision's tree has no files under one.
	links, err := walk.Testdata(td, walk.Others(top, at, d.Roots), func(string, fs.DirEntry) {})
	if err != nil {
		return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(td), err, again)
	}
	for _, g := range d.Regs {
		err := filepath.WalkDir(onTop(registry.DirOf(g.Lang, g.Dir)), func(p string, e fs.DirEntry, err error) error {
			if err == nil && e.Type()&fs.ModeSymlink != 0 {
				links = append(links, p)
			}
			return err
		})
		if err != nil {
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(registry.DirOf(g.Lang, g.Dir))), err, again)
		}
	}
	if len(links) > 0 {
		reason, it := walk.LinkReason(td, links, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}

	// The archives: the inputs of each corpus the registries declare, as
	// walk.Inputs lists them. An entry of a corpus's directory that is no
	// input fails strip, as it fails every reader of the corpus.
	inputs := map[string]map[string]string{} // by corpus, then archive: the archive's path on disk
	for _, c := range d.Corpora {
		dir := root.Corpus(c.Dir)
		ins, err := walk.Inputs(os.DirFS(corpusRoot), dir, false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e):
			return fail("%s. Nothing was removed.\n%s, then run %s again.", e.What(e.Path), e.Fix, again)
		case err != nil:
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", dir, err, again)
		}
		inputs[c.Dir] = map[string]string{}
		for _, in := range ins {
			inputs[c.Dir][in.Name] = filepath.Join(corpusRoot, filepath.FromSlash(in.Path))
		}
	}

	// What to remove, as slash paths from the top: with no flag, every
	// file of a harness directory that is no archive's packed file, and of
	// each archive's packed file, the members no hypercase a gap marks keeps,
	// each by its packed file's path, a slash and its name, which members
	// says is a member.
	var remove []string
	members := map[string]member{}             // by path: each of remove that is a member
	archives := map[[2]string][]registry.Reg{} // by corpus and archive: the registries whose harness directories have its packed file
	for _, g := range d.Regs {
		hd := registry.DirOf(g.Lang, g.Dir)
		entries, err := os.ReadDir(onTop(hd))
		if err != nil {
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(hd)), err, again)
		}
		for _, e := range entries {
			name := e.Name()
			if name == root.RegistryFile {
				continue
			}
			if name == subtree.ChecksDir || !e.IsDir() || !archive.ValidCorpusDir(name) {
				if every {
					ps, err := filesUnder(top, hd+"/"+name)
					if err != nil {
						return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(hd+"/"+name)), err, again)
					}
					remove = append(remove, ps...)
				}
				continue
			}
			archs, err := os.ReadDir(onTop(hd + "/" + name))
			if err != nil {
				return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(hd+"/"+name)), err, again)
			}
			for _, a := range archs {
				p := hd + "/" + name + "/" + a.Name()
				if an, ok := subtree.ArchiveOf(a.Name()); ok && a.Type().IsRegular() {
					k := [2]string{name, an}
					archives[k] = append(archives[k], g)
					continue
				}
				if every {
					ps, err := filesUnder(top, p)
					if err != nil {
						return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(p)), err, again)
					}
					remove = append(remove, ps...)
				}
			}
		}
	}
	// --test limits strip to the harness directory of the package that
	// owns the test.
	var owner *registry.Reg
	if !sel.Test.IsZero() {
		if t := d.Test(sel.Test); t != nil {
			owner = t.Owner
		}
		if owner == nil {
			return fail("%s matches no file under %s: no registry of it lists %s as its package's own, so no harness directory has its files.\nName a test a package over the corpus root owns.", flags(sel), rootName, sel.Test)
		}
	}
	var lines []stripped
	add := func(p, text string, problem bool) {
		lines = append(lines, stripped{path: rel(p), text: text, problem: problem})
	}
	var left []leftArchive
	matched := len(remove) > 0
	lock := root.LockIn(corpusRoot)
	for _, k := range slices.SortedFunc(maps.Keys(archives), func(a, b [2]string) int { return slices.Compare(a[:], b[:]) }) {
		corpus, name := k[0], k[1]
		// The archive's files are read under the lock, shared, released
		// on each way out of the read.
		release, err := rootlock.Shared(lock)
		if err != nil {
			return fail("taking the lock %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(lock), err, again)
		}
		var files []strip.File
		var others []string // the members the layout has no place for
		for _, g := range archives[k] {
			if owner != nil && (g.Lang != owner.Lang || g.Dir != owner.Dir) {
				continue
			}
			hd := registry.DirOf(g.Lang, g.Dir)
			pf := hd + "/" + subtree.PackedFile(corpus, name)
			f, err := subtree.Read(os.DirFS(top), hd, g.Lang, corpus, name)
			if err != nil {
				release()
				return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onTop(pf)), err, again)
			}
			for _, s := range f.Sections {
				m, _ := archive.ParseMember(s.Name)
				if !sel.Selects(m) {
					continue
				}
				p := pf + "/" + m.HarnessPath()
				files = append(files, strip.File{Path: p, Member: m})
				members[p] = member{pf, m.HarnessPath()}
			}
			if every {
				for _, u := range f.Unknown {
					others = append(others, pf+"/"+u)
					members[pf+"/"+u] = member{pf, u}
				}
			}
		}
		if len(files)+len(others) == 0 {
			release()
			continue
		}
		matched = true
		// The archive merged with the files its readers read, whose gaps
		// say which hypercases a gap marks, or, for an archive that's gone or
		// of a corpus no registry declares, none.
		merged, read := &archive.Archive{}, map[string]bool{}
		if ap, ok := inputs[corpus][name]; ok {
			a, why := readHandWritten(ap)
			if why == "" {
				var leftOut []string
				var err error
				if merged, leftOut, err = subtree.ReadDeclared(os.DirFS(top), d, corpus, name, a); err != nil {
					why = fmt.Sprintf("reading its files in the harness directories failed: %v. Fix what failed", err)
				} else {
					for _, f := range files {
						read[f.Path] = true
					}
					for _, p := range leftOut {
						delete(read, p)
					}
				}
			}
			if why != "" {
				release()
				left = append(left, leftArchive{ap, why})
				continue
			}
		}
		release()
		for i := range files {
			files[i].Read = read[files[i].Path]
		}
		r := strip.Plan(merged, files, sel)
		remove = append(remove, r.Removed...)
		remove = append(remove, others...)
		for _, g := range r.Gaps {
			p := inputs[corpus][name]
			if g.Test.IsZero() {
				// A perturbation's variant a gap marks: the command that
				// strips it strips every file under it, in every
				// archive's packed file, the variants a gap marks among
				// them.
				gapSel := strip.Selection{Perturbation: g.Input, Gaps: true}
				add(p, fmt.Sprintf("left the variant %s, which the gap on line %d of %s marks; %s strips it, with every other file under %s, and %s's variants of the other archives under the corpus root, those a gap marks among them", g.Input, g.Line, g.Gaps, rerun(dir, corpusRoot, named, gapSel), g.Input.HarnessPrefix(), g.Input.NameAndLang()), false)
				continue
			}
			// The command that strips the hypercase: its test's files, under
			// its perturbation for a perturbation's variant's hypercase. No
			// flag limits strip to one archive or to a hand-written
			// variant, so it strips the test's other marked hypercases too.
			hypercaseName := g.Input.Prefix() + g.Test.String()
			gapSel := strip.Selection{Test: g.Test, Gaps: true}
			reach := g.Test.String() + "'s other marked hypercases"
			if g.Input.Kind() == archive.Perturbation {
				gapSel.Perturbation = g.Input
				reach += " under " + g.Input.Prefix()
			}
			add(p, fmt.Sprintf("left the hypercase %s, which the gap on line %d of %s marks; %s strips it, and %s", hypercaseName, g.Line, g.Gaps, rerun(dir, corpusRoot, named, gapSel), reach), false)
		}
	}
	if !every && !matched {
		return fail("%s matches no file under %s: no harness directory of it has %s.\nName a test or perturbation whose files a harness directory has.", flags(sel), rootName, what(sel))
	}
	for _, l := range left {
		add(l.path, fmt.Sprintf("left its files in the harness directories as they are: %s, then run %s again.", l.why, again), true)
	}

	// The removal, and each directory it empties, below each harness
	// directory: with no flag, each directory below one that is empty
	// once the removal is done. A member goes as its packed file is
	// rewritten without it, and a packed file left with no member goes
	// with it. It goes under the lock, exclusive, to the last registry
	// strip removes.
	release, err := rootlock.Exclusive(lock)
	if err != nil {
		return fail("taking the lock %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(lock), err, again)
	}
	removed := map[string]int{}             // by harness directory: how many files and members went
	emptied := map[string]map[string]bool{} // by harness directory: the directories below it to remove where empty
	for _, g := range d.Regs {
		emptied[registry.DirOf(g.Lang, g.Dir)] = map[string]bool{}
	}
	gone := map[string][]string{} // by packed file: the names of the members to remove
	for _, p := range remove {
		if m, ok := members[p]; ok {
			gone[m.file] = append(gone[m.file], m.name)
			continue
		}
		hd, rest := harnessOf(d.Regs, p)
		if err := os.Remove(onTop(p)); err != nil {
			add(onTop(p), fmt.Sprintf("left in place: removing it failed: %v. Fix what failed, then run %s again.", err, again), true)
			continue
		}
		removed[hd]++
		for dir := path.Dir(rest); dir != "."; dir = path.Dir(dir) {
			emptied[hd][dir] = true
		}
	}
	for _, pf := range slices.Sorted(maps.Keys(gone)) {
		hd, rest := harnessOf(d.Regs, pf)
		err := subtree.Rewrite(onTop(pf), func(m map[string][]byte) {
			for _, n := range gone[pf] {
				delete(m, n)
			}
		})
		if err != nil {
			add(onTop(pf), fmt.Sprintf("left its members in place: rewriting it without those to remove failed: %v. Fix what failed, then run %s again.", err, again), true)
			continue
		}
		removed[hd] += len(gone[pf])
		emptied[hd][path.Dir(rest)] = true
	}
	for _, g := range d.Regs {
		hd := registry.DirOf(g.Lang, g.Dir)
		if every {
			err := filepath.WalkDir(onTop(hd), func(p string, e fs.DirEntry, err error) error {
				if err == nil && e.IsDir() && p != onTop(hd) {
					emptied[hd][root.Rel(onTop(hd), p)] = true
				}
				return err
			})
			if err != nil {
				add(onTop(hd), fmt.Sprintf("left the directories below it as they are: reading them failed: %v. Fix what failed, then run %s again.", err, again), true)
				continue
			}
		}
		if err := subtree.Prune(onTop(hd), emptied[hd]); err != nil {
			add(onTop(hd), fmt.Sprintf("left the directories below it that this run emptied: removing them failed: %v. Fix what failed, then run %s again.", err, again), true)
		}
		// A member of a packed file is a file of a hypercase, and goes in the
		// count as a file does.
		if n := removed[hd]; n == 1 {
			lines = append(lines, stripped{path: rel(onTop(hd)) + "/", text: "removed 1 file"})
		} else if n > 1 {
			lines = append(lines, stripped{path: rel(onTop(hd)) + "/", text: fmt.Sprintf("removed %d files", n)})
		}
	}

	if every {
		// The registries go last, and only once nothing else is left in
		// any harness directory of the corpus root, so that strip run
		// again, as a line says, reads the registries as this run did.
		// Those that record no root-package check go first, then those
		// that do, and one that does goes only once each registry of its
		// language that records none has, so that a strip run again,
		// which refuses a language none of whose registries records the
		// check, finds the check this one records.
		var kept []string
		for _, g := range d.Regs {
			entries, err := os.ReadDir(onTop(registry.DirOf(g.Lang, g.Dir)))
			if err != nil || slices.ContainsFunc(entries, func(e fs.DirEntry) bool { return e.Name() != root.RegistryFile }) {
				kept = append(kept, rel(onTop(registry.DirOf(g.Lang, g.Dir)))+"/")
			}
		}
		regs := slices.Clone(d.Regs)
		slices.SortStableFunc(regs, func(a, b registry.Reg) int {
			return cmpBool(a.Registry.RootPackage, b.Registry.RootPackage)
		})
		leftIn := map[string]bool{} // language → whether this run left a registry of it
		for _, g := range regs {
			p := onTop(g.Path())
			switch {
			case len(kept) > 0:
				add(p, fmt.Sprintf("left in place, since this run left files in %s, so that strip run again reads the registries as this run did.", andList(kept)), false)
				continue
			case g.Registry.RootPackage && leftIn[g.Lang]:
				add(p, fmt.Sprintf("left in place, since this run left another %s registry, so that strip run again finds the root-package check this one records.", g.Lang), false)
				continue
			}
			if err := os.Remove(p); err != nil {
				add(p, fmt.Sprintf("left in place: removing it failed: %v. Fix what failed, then run %s again.", err, again), true)
				leftIn[g.Lang] = true
				continue
			}
			if err := subtree.Prune(onTop(registry.DirOf(g.Lang, g.Dir)), map[string]bool{".": true}); err != nil {
				add(onTop(registry.DirOf(g.Lang, g.Dir)), fmt.Sprintf("left in place, once empty: removing it failed: %v.", err), true)
			}
		}
	}

	release()

	slices.SortStableFunc(lines, func(a, b stripped) int { return strings.Compare(a.path, b.path) })
	code := 0
	for _, l := range lines {
		fmt.Fprintf(stdout, "%s: %s\n", l.path, l.text)
		if l.problem {
			code = 1
		}
	}
	if len(d.Regs) > 0 {
		fmt.Fprintf(stdout, "Next, %s, and again until nothing changes.\n", registry.RunUpdates(registry.Updates(d.Regs)))
	} else {
		fmt.Fprintf(stdout, "Next, run the update of each package whose tests run over %s, and again until nothing changes: no registry names %s, so strip can't name the updates.\n", rootName, rootName)
	}
	return code
}

// readHandWritten reads the archive at path, and returns it, or why strip
// can't read which of its hypercases a gap marks, ending in the fix: it can't
// be read, or it has problems of form, so that no update writes its files.
func readHandWritten(path string) (*archive.Archive, string) {
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, fmt.Sprintf("reading the archive failed: %v. Fix what failed", err)
	}
	a := archive.Parse(data)
	ps := a.Check()
	if len(ps) == 0 {
		return a, ""
	}
	var each []string
	for _, p := range ps {
		each = append(each, p.String())
	}
	return nil, fmt.Sprintf("the archive has problems of form, so no update writes its files: %s. Fix the archive by hand", strings.Join(each, "; "))
}

// A member is a member of a packed file that strip removes: the packed
// file's slash path from the top, and the member's name.
type member struct{ file, name string }

// harnessOf returns the harness directory of a registry of regs that has
// the file at p, both slash paths from the top, and p's path below it.
func harnessOf(regs []registry.Reg, p string) (string, string) {
	for _, g := range regs {
		hd := registry.DirOf(g.Lang, g.Dir)
		if rest, ok := strings.CutPrefix(p, hd+"/"); ok {
			return hd, rest
		}
	}
	panic("strip: " + p + " is in no registry's harness directory")
}

// filesUnder returns the files at p, a slash path from top, a file or a
// directory on disk, by their slash paths from top: p's for a file, and
// every file below it for a directory, in lexical order.
func filesUnder(top, p string) ([]string, error) {
	var ps []string
	err := filepath.WalkDir(filepath.Join(top, filepath.FromSlash(p)), func(f string, e fs.DirEntry, err error) error {
		if err != nil || e.IsDir() {
			return err
		}
		ps = append(ps, filepath.ToSlash(root.Rel(top, f)))
		return nil
	})
	return ps, err
}

// cmpBool orders false before true.
func cmpBool(a, b bool) int {
	switch {
	case a == b:
		return 0
	case a:
		return 1
	}
	return -1
}

// andList joins names into a list, the last after "and".
func andList(names []string) string {
	if len(names) < 2 {
		return strings.Join(names, "")
	}
	return strings.Join(names[:len(names)-1], ", ") + " and " + names[len(names)-1]
}

// rerun returns the command that strips sel from the corpus root again,
// run from dir, naming the root with --root when named says to. It quotes
// the root's path for a shell where the path needs it.
func rerun(dir, corpusRoot string, named bool, sel strip.Selection) string {
	cmd := []string{"hypercase", "strip"}
	if named {
		cmd = append(cmd, "--root", shell.Quote(root.Rel(dir, corpusRoot)))
	}
	if f := flags(sel); f != "" {
		cmd = append(cmd, f)
	}
	if sel.Gaps {
		cmd = append(cmd, "--gaps")
	}
	return strings.Join(cmd, " ")
}

// findCorpusRoot returns the corpus root, from dir, an absolute path:
// given, relative to dir; or else the nearest directory, from dir upward,
// that a registry of dir's repository names as its corpus root, as every
// command finds it, refusing a directory on the way, below the top, that is
// another repository's top. again is the command that runs strip again, as
// an error that fixes what failed says to.
func findCorpusRoot(dir, given, again string) (string, error) {
	if given != "" {
		p := given
		if !filepath.IsAbs(p) {
			p = filepath.Join(dir, p)
		}
		if fi, err := os.Stat(p); err != nil || !fi.IsDir() {
			return "", fmt.Errorf("--root %s names no directory.\nName the corpus root relative to the current directory or by an absolute path.", given)
		}
		return p, nil
	}
	const name = "Name the corpus root with --root, relative to the current directory or by an absolute path."
	top, at, err := repoOf(dir)
	if err != nil {
		return "", fmt.Errorf("finding the corpus root failed: %v.\n%s", err, name)
	}
	roots, err := registry.ReadRoots(os.DirFS(top))
	var refused registry.SetErrors
	switch {
	case errors.As(err, &refused):
		return "", fmt.Errorf("%s Nothing was removed.\nFix each registry, by the update that writes it, or delete it, then run %s again.", refusedLines(refused), again)
	case err != nil:
		return "", fmt.Errorf("reading the repository's registries failed: %v. Nothing was removed.\nFix what failed, then run %s again.", err, again)
	}
	c, ok, err := root.NearestRoot(os.DirFS(top), roots, at)
	if err != nil {
		return "", fmt.Errorf("finding the corpus root failed: %v. Nothing was removed.\nRun strip in that repository, or name a corpus root of this one with --root, relative to the current directory or by an absolute path.", err)
	}
	if !ok {
		return "", fmt.Errorf("no registry in %s/, at the top of the repository, names a directory from the current one upward as its corpus root.\nRun strip inside a corpus root, or name one with --root, relative to the current directory or by an absolute path.", root.Registries)
	}
	return filepath.Join(top, filepath.FromSlash(c.Dir())), nil
}

// repoOf returns dir, on disk, as the top of its repository, on disk, and
// its path from there.
func repoOf(dir string) (string, root.RepoDir, error) {
	top, rel, err := root.RepoOnDisk(dir)
	if err != nil {
		return "", root.RepoDir{}, err
	}
	at, err := root.ParseRepoDir(rel)
	if err != nil {
		return "", root.RepoDir{}, err
	}
	return top, at, nil
}

// refusedLines says, a line for each, why strip can't read each file a
// set of registries refuses.
func refusedLines(refused registry.SetErrors) string {
	var lines []string
	for _, e := range refused {
		if errors.As(e.Err, new(*registry.StaleError)) {
			lines = append(lines, fmt.Sprintf("%s is a registry, and %v.", e.Path, e.Err))
			continue
		}
		lines = append(lines, fmt.Sprintf("%s can't be read as a registry: %v.", e.Path, e.Err))
	}
	return strings.Join(lines, "\n")
}

// flags gives a selection as the flags that limit it.
func flags(sel strip.Selection) string {
	var given []string
	if !sel.Test.IsZero() {
		given = append(given, "--test "+sel.Test.String())
	}
	if in := sel.Perturbation; !in.IsBase() {
		given = append(given, "--perturbation "+in.NameAndLang())
	}
	return strings.Join(given, " ")
}

// what says which members a limited selection selects in an archive's
// packed file in a harness directory.
func what(sel strip.Selection) string {
	in := sel.Perturbation
	switch {
	case in.IsBase():
		return fmt.Sprintf("%s%s/%s/… or %s%s/%s/…, at any level", in.HarnessPrefix(), archive.Out, sel.Test.Name(), in.HarnessPrefix(), archive.Via, sel.Test.Name())
	case sel.Test.IsZero():
		return in.HarnessPrefix() + "…"
	}
	return fmt.Sprintf("%s%s/%s/… or %s%s/%s/…", in.HarnessPrefix(), archive.Out, sel.Test.Name(), in.HarnessPrefix(), archive.Via, sel.Test.Name())
}
