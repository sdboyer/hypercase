package main

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"github.com/spf13/cobra"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/shell"
	"github.com/sdboyer/hypercase/internal/walk"
	"github.com/sdboyer/hypercase/strip"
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
		Short: "Remove update-written sections from a corpus root's archives",
		Args:  sc.args,
		RunE:  sc.run,
	}
	parent.AddCommand(cmd)
	cmd.Flags().Var(&sc.root, "root", "the corpus root, at `dir` relative to the current directory, or absolute")
	cmd.Flags().Var(&sc.test, "test", "strip only the sections of the test `name/lang`, by its name and the language of the hypercase that ran it, at every level")
	cmd.Flags().Var(&sc.perturbation, "perturbation", "strip only the sections under the variant of the perturbation `name/lang`, by its name and the language of the hypercase that made it")
	cmd.Flags().VarPF(&sc.gaps, "gaps", "", "strip the sections of cases and variants a gap marks too").NoOptDefVal = "true"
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

// A stripped is what strip did to one file: a line of its output, which
// names the file by its path relative to the corpus root.
type stripped struct {
	path, text string
	problem    bool
}

// ownRegistry is a registry of the corpus root being stripped, in the
// repository's testdata/hypercase/, and its package's findings directory.
type ownRegistry struct {
	path, findings string
	lang           string // the registry's language
	checked        bool   // whether it records the root-package check
}

// stripRoot strips the corpus root given, relative to dir, or else the one
// found from dir, and returns the exit code.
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
	// Strip leaves the registries where it leaves anything else as it was,
	// so strip run again after a failure finds the same root as this run.
	// A strip of every section removes the registries, so the commands it
	// prints for marked cases, run after it, name the root.
	bare, err := findCorpusRoot(dir, "", "")
	named := err != nil || bare != corpusRoot
	again := rerun(dir, corpusRoot, named, sel)
	removesRegistries := sel.Test.IsZero() && sel.Perturbation.IsBase()
	if tdInfo.Mode()&fs.ModeSymlink != 0 {
		reason, it := walk.LinkReason(td, []string{td}, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}

	// The corpus root's registries, read and merged before anything is
	// removed, from the top of the git repository the corpus root is in,
	// as a reader of the repository's tree reads them. A file the set
	// can't take fails strip, since strip can't tell which of the tests it
	// registers are file converters, and so do registries that disagree,
	// and a language none of whose registries records the root-package
	// check, as every other reader of the corpus root's registries but an
	// update refuses them.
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
	onDisk := func(p string) string { return filepath.Join(corpusRoot, filepath.FromSlash(p)) }
	// The registries that record no root-package check, then those that
	// do, as their removal below goes.
	var own, checked []ownRegistry
	for _, g := range d.Regs {
		r := ownRegistry{path: filepath.Join(top, filepath.FromSlash(g.Path())), findings: filepath.Join(top, filepath.FromSlash(registry.FindingsOf(g.Lang, g.Dir))), lang: g.Lang, checked: g.Registry.RootPackage}
		if r.checked {
			checked = append(checked, r)
		} else {
			own = append(own, r)
		}
	}
	own = append(own, checked...)

	// The archives: the inputs of each corpus the registries declare, as
	// walk.Inputs lists them, and every other *.txtar under the root's
	// testdata/, as the root-package check walks it, past the registries,
	// other corpus roots and other repositories' tops, in the walk's
	// order. A symbolic link under testdata/ fails strip, and so does an
	// entry of a corpus's directory that is no input.
	declared := map[string]bool{}
	for _, c := range d.Corpora {
		declared[c.Dir] = true
	}
	paths, links, err := walk.ArchivesOutside(td, walk.Others(top, at, d.Roots), declared)
	if err != nil {
		return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(td), err, again)
	}
	if len(links) > 0 {
		reason, it := walk.LinkReason(td, links, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}
	for _, corpus := range slices.Sorted(maps.Keys(declared)) {
		dir := root.Corpus(corpus)
		inputs, err := walk.Inputs(os.DirFS(corpusRoot), dir, false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e):
			return fail("%s. Nothing was removed.\n%s, then run %s again.", e.What(e.Path), e.Fix, again)
		case err != nil:
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", dir, err, again)
		}
		for _, in := range inputs {
			paths = append(paths, onDisk(in.Path))
		}
	}
	slices.SortFunc(paths, func(a, b string) int {
		return slices.Compare(strings.Split(a, string(filepath.Separator)), strings.Split(b, string(filepath.Separator)))
	})
	if !sel.Test.IsZero() || !sel.Perturbation.IsBase() {
		if ok, left := matches(corpusRoot, paths, sel); !ok && len(left) == 0 {
			return fail("%s matches no section under %s: no archive holds %s.\nName a test or perturbation whose sections an archive holds.", flags(sel), rootName, what(sel))
		} else if !ok {
			var each []string
			for _, l := range left {
				each = append(each, l.path+": "+l.text)
			}
			return fail("%s matches no section that strip removes under %s. Only archives that it leaves as they are hold %s, or can't be read:\n%s\nFix them, then run %s again.", flags(sel), rootName, what(sel), strings.Join(each, "\n"), again)
		}
	}

	var lines []stripped
	add := func(p, text string, problem bool) {
		lines = append(lines, stripped{path: rel(p), text: text, problem: problem})
	}
	// Whether a *.txtar file was left as it was, so that strip must run
	// again: one that Archive refuses, as no archive of the corpus root by
	// its path or for problems of form, or one whose write failed.
	leftArchive := false
	for _, p := range paths {
		// What the registries say of the file converters over the corpus.
		each := sel
		corpus, _, _ := strings.Cut(root.Rel(td, p), "/")
		each.FileConverters = d.FileConverters(corpus)
		r, err := strip.Archive(corpusRoot, p, each)
		if err != nil {
			add(p, fmt.Sprintf("left as it was: %v, then run %s again.", err, again), true)
			leftArchive = true
			continue
		}
		if n := len(r.Removed); n == 1 {
			add(p, "removed 1 section", false)
		} else if n > 1 {
			add(p, fmt.Sprintf("removed %d sections", n), false)
		}
		for _, g := range r.Gaps {
			if g.Test.IsZero() {
				// A perturbation's variant a gap marks: the command that
				// strips it strips every section under it, in every
				// archive, the variants a gap marks among them.
				gapSel := strip.Selection{Perturbation: g.Input, Gaps: true}
				add(p, fmt.Sprintf("left the variant %s, which the gap on line %d of %s marks; %s strips it, with every other section under %s, and %s's variants of the other archives under the corpus root, those a gap marks among them", g.Input, g.Line, g.Gaps, rerun(dir, corpusRoot, named || removesRegistries, gapSel), g.Input.Prefix(), g.Input.NameAndLang()), false)
				continue
			}
			// The command that strips the case: its test's sections,
			// under its perturbation for a perturbation's variant's case.
			// No flag limits strip to one archive or to a hand-written
			// variant, so it strips the test's other marked cases too.
			name := g.Input.Prefix() + g.Test.String()
			gapSel := strip.Selection{Test: g.Test, Gaps: true}
			reach := g.Test.String() + "'s other marked cases"
			if g.Input.Kind() == archive.Perturbation {
				gapSel.Perturbation = g.Input
				reach += " under " + g.Input.Prefix()
			}
			add(p, fmt.Sprintf("left the case %s, which the gap on line %d of %s marks; %s strips it, and %s", name, g.Line, g.Gaps, rerun(dir, corpusRoot, named || removesRegistries, gapSel), reach), false)
		}
	}
	if removesRegistries {
		// A registry goes only once its package's findings files have, so
		// that a strip run again finds those left, and only once no
		// *.txtar file is left as it was, so that a strip run again, once
		// it is fixed, moved into a corpus's directory or deleted, reads
		// the registries as this one did. One that records the
		// root-package check goes only once each registry of its language
		// that records none has, so that a strip run again, which refuses
		// a language none of whose registries records the check, finds the
		// check this one records.
		lock := root.LockIn(corpusRoot)
		leftIn := map[string]bool{} // language → whether this run left a registry of it
		for _, g := range own {
			left := false
			ps, err := findings(g.findings)
			if err != nil {
				add(g.findings, fmt.Sprintf("left as it was: reading it failed: %v. Fix what failed, then run %s again.", err, again), true)
				left = true
			}
			for _, p := range ps {
				if err := archive.RemoveFile(lock, p); err != nil {
					add(p, fmt.Sprintf("left in place: removing it failed: %v. Fix what failed, then run %s again.", err, again), true)
					left = true
				}
			}
			switch {
			case left:
				add(g.path, "left in place, so that strip run again finds the findings files of its package that this run left.", false)
				leftIn[g.lang] = true
				continue
			case leftArchive:
				add(g.path, "left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.", false)
				leftIn[g.lang] = true
				continue
			case g.checked && leftIn[g.lang]:
				add(g.path, fmt.Sprintf("left in place, since this run left another %s registry, so that strip run again finds the root-package check this one records.", g.lang), false)
				continue
			}
			if err := archive.RemoveFile(lock, g.path); err != nil {
				add(g.path, fmt.Sprintf("left in place: removing it failed: %v. Fix what failed, then run %s again.", err, again), true)
				leftIn[g.lang] = true
			}
		}
	}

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

// matches reports whether sel selects a section of an archive of the
// corpus root that strip strips. When it selects none, it also returns,
// with why, each archive that strip leaves as it is and that holds a
// section sel selects, or that it can't read.
func matches(corpusRoot string, paths []string, sel strip.Selection) (bool, []stripped) {
	var left []stripped
	for _, p := range paths {
		rel := root.Rel(corpusRoot, p)
		data, err := os.ReadFile(p)
		if err != nil {
			left = append(left, stripped{path: rel, text: fmt.Sprintf("reading it failed: %v.", err)})
			continue
		}
		a := archive.Parse(data)
		if !slices.ContainsFunc(a.Sections, func(s archive.Section) bool { return sel.Selects(s.Name) }) {
			continue
		}
		why := strip.CheckPath(corpusRoot, p)
		if why == nil {
			why = strip.CheckForm(a)
		}
		if why == nil {
			return true, nil
		}
		left = append(left, stripped{path: rel, text: why.Error() + "."})
	}
	return false, left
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

// what says which sections a limited selection selects.
func what(sel strip.Selection) string {
	in := sel.Perturbation
	switch {
	case in.IsBase():
		return fmt.Sprintf("%s… or %s…, at any level", in.OutDir(sel.Test), in.ViaDir(sel.Test))
	case sel.Test.IsZero():
		return in.Prefix() + "…"
	}
	return fmt.Sprintf("%s… or %s…", in.OutDir(sel.Test), in.ViaDir(sel.Test))
}

// findings returns the findings files in dir, a harness's findings
// directory, testdata/checks/: each regular file whose name is a check's,
// under the naming rule, then .txt. A harness with no testdata/checks/ has
// none.
func findings(dir string) ([]string, error) {
	entries, err := os.ReadDir(dir)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	var ps []string
	for _, e := range entries {
		if name, ok := strings.CutSuffix(e.Name(), ".txt"); ok && e.Type().IsRegular() && archive.ValidName(name) {
			ps = append(ps, filepath.Join(dir, e.Name()))
		}
	}
	return ps, err
}
