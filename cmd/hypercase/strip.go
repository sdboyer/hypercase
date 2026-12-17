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
		Use:   "strip [--root dir] [--test name] [--perturbation name] [--gaps]",
		Short: "Remove update-written sections from a corpus root's archives",
		Args:  sc.args,
		RunE:  sc.run,
	}
	parent.AddCommand(cmd)
	cmd.Flags().Var(&sc.root, "root", "the corpus root, at `dir` relative to the current directory, or absolute")
	cmd.Flags().Var(&sc.test, "test", "strip only the sections of test `name`, at every level")
	cmd.Flags().Var(&sc.perturbation, "perturbation", "strip only the sections under the variant of perturbation `name`")
	cmd.Flags().VarPF(&sc.gaps, "gaps", "", "strip the sections of cases a gap marks too").NoOptDefVal = "true"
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
		switch {
		case f.o.set && f.o.value == "":
			return usagef(cmd, "--%s names %s, and was given an empty name.", f.name, f.what)
		case f.name != "root" && f.o.value != "" && !archive.ValidName(f.o.value):
			return usagef(cmd, "--%s %s is no %s's name, which is %s.", f.name, f.o.value, f.name, archive.NameRule)
		}
	}
	sel := strip.Selection{Test: sc.test.value, Perturbation: sc.perturbation.value, Gaps: sc.gaps.on()}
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

// ownRegistry is a registry that records the corpus root being stripped,
// and its package's findings directory.
type ownRegistry struct {
	path, findings string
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
	// The testdata/ strip reads first, --root's or else the current
	// directory's, where it finds the registry that records the corpus
	// root: a symbolic link there fails strip before it reads anything
	// through it. With --root, the current directory's is a package's
	// testdata/ like any other, which strip reads for its registry, through
	// a link too.
	first := dir
	if given != "" {
		first = given
		if !filepath.IsAbs(first) {
			first = filepath.Join(dir, first)
		}
	}
	link := root.TestdataIn(first)
	if fi, err := os.Lstat(link); err == nil && fi.Mode()&fs.ModeSymlink != 0 {
		reason, it := walk.LinkReason(link, []string{link}, func(p string) string { return root.Rel(first, p) })
		// Run again with no --root inside a module, away from its root,
		// strip finds the corpus root only by a registry in testdata/,
		// which the fix may leave out. Outside a module, a registry is no
		// help, and strip run again says what is.
		more := ""
		if given == "" {
			if mod, err := root.Module(dir); err == nil && mod != dir {
				more = " If the current directory then holds no registry, testdata/" + registry.Name + ", name the corpus root with --root, relative to the current directory or by an absolute path."
			}
		}
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.%s", reason, it, rerun(dir, first, given != "", sel), more)
	}
	corpusRoot, err := findCorpusRoot(dir, given)
	if err != nil {
		return fail("%v", err)
	}
	// A symbolic link in place of the corpus root's testdata/, which the
	// registry read first may name, is refused below, whatever it names.
	td := root.TestdataIn(corpusRoot)
	tdInfo, err := os.Lstat(td)
	if err != nil || !tdInfo.IsDir() && tdInfo.Mode()&fs.ModeSymlink == 0 {
		return fail("%s holds no testdata/ directory, so it is no corpus root.\nName the corpus root with --root, relative to the current directory or by an absolute path.", corpusRoot)
	}
	mod, err := root.Module(corpusRoot)
	if err != nil {
		return fail("finding the module root of %s failed: %v.\nName a corpus root inside a Go module with --root, relative to the current directory or by an absolute path.", corpusRoot, err)
	}
	// corpusRoot is below mod, which root.Module found from it, so its
	// path from there is a corpus root.
	rootRel, err := root.ParseCorpusRoot(root.Rel(mod, corpusRoot))
	if err != nil {
		return fail("%v", err)
	}
	rootName := "the corpus root " + rootRel.String()
	if rootRel == root.ModuleRoot() {
		rootName = "the module-root corpus"
	}
	rel := func(p string) string { return root.Rel(corpusRoot, p) }
	// A line that says to run strip again names the root with --root,
	// unless strip run again from dir with no --root finds the same root
	// whether or not this run removes the registry there: dir is the module
	// root, the corpus root the module-root corpus, and the registry there,
	// if any, records it.
	bare, err := findCorpusRoot(dir, "")
	named := dir != mod || corpusRoot != mod || err != nil || bare != corpusRoot
	again := rerun(dir, corpusRoot, named, sel)
	if tdInfo.Mode()&fs.ModeSymlink != 0 {
		reason, it := walk.LinkReason(td, []string{td}, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}

	// The registries, read before anything is removed: those that record
	// the corpus root, and the corpus roots the others record.
	found, err := registry.Find(mod)
	if err != nil {
		return fail("finding the module's registries failed: %v. Nothing was removed.\nFix what failed, then run %s again.", err, again)
	}
	var own []ownRegistry
	others := map[string]bool{}
	vars := map[string][]string{} // update variable → the registries that record it
	var regs []*registry.Registry // those that record the corpus root, read whole
	for _, f := range found {
		data, err := os.ReadFile(f.Path)
		if err != nil {
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(f.Path), err, again)
		}
		h, err := registry.Peek(data)
		if err != nil {
			return fail("%s can't be read as a registry: %v. So strip can't tell which corpus root it records, or the update to run. Nothing was removed.\nFix the file or delete it, then run %s again.", rel(f.Path), err, again)
		}
		if h.CorpusRoot != rootRel {
			others[filepath.Join(mod, filepath.FromSlash(h.CorpusRoot.String()))] = true
			continue
		}
		own = append(own, ownRegistry{path: f.Path, findings: filepath.Join(mod, filepath.FromSlash(f.Package.Findings()))})
		if h.UpdateVar != "" {
			vars[h.UpdateVar] = append(vars[h.UpdateVar], rel(f.Path))
		}
		// The tests it registers over each corpus, so that strip can tell a
		// file converter's via/ from a section of no case. A registry of
		// another format holds them in a form this strip doesn't read, and
		// tells it of no test.
		reg, err := registry.Parse(data)
		var format *registry.FormatError
		switch {
		case errors.As(err, &format):
			continue
		case err != nil:
			return fail("%s can't be read as a registry: %v. So strip can't tell which of the tests it registers are file converters. Nothing was removed.\nFix the file or delete it, then run %s again.", rel(f.Path), err, again)
		}
		regs = append(regs, reg)
	}
	converters := registry.FileConverters(regs) // corpus → test → whether it is a file converter
	if len(vars) > 1 {
		var each []string
		for _, v := range slices.Sorted(maps.Keys(vars)) {
			each = append(each, fmt.Sprintf("%s, in %s", v, strings.Join(vars[v], " and ")))
		}
		return fail("the registries that record %s record different update variables: %s. Nothing was removed.\nOne project's registries record its one update variable: give every package over the corpus root the same decl.Project, run its update, then run %s again.", rootName, strings.Join(each, "; "), again)
	}

	// The archives: the inputs of each corpus the registries declare, as
	// walk.Inputs lists them, and every other *.txtar under the root's
	// testdata/, as the root-package check walks it, past nested modules
	// and other corpus roots, in the walk's order. A symbolic link under
	// testdata/ fails strip, and so does an entry of a corpus's directory
	// that is no input.
	declared := map[string]bool{}
	for _, g := range regs {
		for _, d := range g.Declarations() {
			declared[d.Dir] = true
		}
	}
	var paths []string
	links, err := walk.Testdata(td, others, func(p string, d fs.DirEntry) {
		if corpus, _, _ := strings.Cut(root.Rel(td, p), "/"); strings.HasSuffix(d.Name(), ".txtar") && !declared[corpus] {
			paths = append(paths, p)
		}
	})
	if err != nil {
		return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(td), err, again)
	}
	if len(links) > 0 {
		reason, it := walk.LinkReason(td, links, rel)
		return fail("%s. Nothing was removed.\n"+walk.LinkFix+", then run %s again.", reason, it, again)
	}
	onDisk := func(p string) string { return filepath.Join(mod, filepath.FromSlash(p)) }
	for _, corpus := range slices.Sorted(maps.Keys(declared)) {
		dir := rootRel.Corpus(corpus)
		inputs, err := walk.Inputs(os.DirFS(mod), dir, false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e):
			return fail("%s. Nothing was removed.\n%s, then run %s again.", e.What(rel(onDisk(e.Path))), e.Fix, again)
		case err != nil:
			return fail("reading %s failed: %v. Nothing was removed.\nFix what failed, then run %s again.", rel(onDisk(dir)), err, again)
		}
		for _, in := range inputs {
			paths = append(paths, onDisk(in.Path))
		}
	}
	slices.SortFunc(paths, func(a, b string) int {
		return slices.Compare(strings.Split(a, string(filepath.Separator)), strings.Split(b, string(filepath.Separator)))
	})
	if sel.Test != "" || sel.Perturbation != "" {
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
		each.FileConverters = converters[corpus]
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
			// The command that strips the case: its test's sections,
			// under its perturbation for a perturbation's variant's case.
			// No flag limits strip to one archive or to a hand-written
			// variant, so it strips the test's other marked cases too.
			name := g.Input.Prefix() + g.Test
			gapSel := strip.Selection{Test: g.Test, Gaps: true}
			reach := g.Test + "'s other marked cases"
			if g.Input.Kind() == archive.Perturbation {
				gapSel.Perturbation = g.Input.Name()
				reach += " under " + g.Input.Prefix()
			}
			add(p, fmt.Sprintf("left the case %s, which the gap on line %d of %s marks; %s strips it, and %s", name, g.Line, g.Gaps, rerun(dir, corpusRoot, named, gapSel), reach), false)
		}
	}
	if sel.Test == "" && sel.Perturbation == "" {
		// A registry goes only once its package's findings files have, so
		// that a strip run again finds those left, and only once no
		// *.txtar file is left as it was, so that a strip run again, once
		// it is fixed, moved into a corpus's directory or deleted, reads
		// the registries as this one did.
		lock := root.LockIn(corpusRoot)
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
				continue
			case leftArchive:
				add(g.path, "left in place, since this run left a *.txtar file as it was, so that strip, run again as that file's line says, reads the registry as this run did.", false)
				continue
			}
			if err := archive.RemoveFile(lock, g.path); err != nil {
				add(g.path, fmt.Sprintf("left in place: removing it failed: %v. Fix what failed, then run %s again.", err, again), true)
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
	if len(vars) == 1 {
		for v := range vars {
			fmt.Fprintf(stdout, "Next, run %s=1 go test ./... at the module root, and again until it changes nothing.\n", v)
		}
	} else {
		fmt.Fprintf(stdout, "Next, run the project's update over the whole module, at its root, and again until it changes nothing: no registry records %s, so strip can't name its update variable.\n", rootName)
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
// given, relative to dir; or else the one that the registry of the package
// in dir records; or else, when dir is the module root, the module root.
// A directory go test ./... skips is no package's, and has no registry:
// strip says so of a registry file there. Anywhere else with no registry,
// strip can't tell the package's corpus root, and asks for --root. A
// registry's corpus root inside another module, one nested in the
// package's, is refused, by root.CorpusRoot.In: strip reads a corpus
// root's registries in its own module, and the package's is another.
func findCorpusRoot(dir, given string) (string, error) {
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
	mod, err := root.Module(dir)
	if err != nil {
		return "", fmt.Errorf("finding the module root failed: %v.\nRun strip inside a Go module, or name the corpus root with --root, relative to the current directory or by an absolute path.", err)
	}
	modFS := os.DirFS(mod)
	p, data := "", []byte(nil)
	err = fs.ErrNotExist
	pkg, perr := root.PackageOf(modFS, root.Rel(mod, dir))
	var skipped *root.SkippedError
	switch {
	case perr == nil:
		p = filepath.Join(mod, filepath.FromSlash(registry.PathOf(pkg)))
		data, err = os.ReadFile(p)
	case !errors.As(perr, &skipped):
		return "", perr
	default:
		stray, ok, serr := registry.Stray(modFS, skipped)
		switch {
		case serr != nil:
			return "", fmt.Errorf("reading %s failed: %v, so strip can't tell whether it is a registry.\nFix what failed, or name the corpus root with --root, relative to the current directory or by an absolute path.", root.Rel(dir, filepath.Join(mod, filepath.FromSlash(stray))), serr)
		case ok:
			return "", fmt.Errorf("%v, so the current directory is no package's, and testdata/%s in it is no registry a run writes or strip reads.\nName the corpus root with --root, relative to the current directory or by an absolute path, or run strip at the module root.", skipped, registry.Name)
		}
	}
	switch {
	case errors.Is(err, fs.ErrNotExist) && dir == mod:
		return mod, nil
	case errors.Is(err, fs.ErrNotExist):
		return "", fmt.Errorf("the current directory holds no registry, testdata/%s, to say which corpus root its package's tests read, and it isn't the module root, %s, where strip finds the module-root corpus.\nName the corpus root with --root, relative to the current directory or by an absolute path, or run strip at the module root.", registry.Name, root.Rel(dir, mod))
	case err != nil:
		return "", fmt.Errorf("reading %s failed: %v, so strip can't tell which corpus root it records.\nFix what failed, or name the corpus root with --root, relative to the current directory or by an absolute path.", root.Rel(dir, p), err)
	}
	h, err := registry.Peek(data)
	if err != nil {
		return "", fmt.Errorf("%s can't be read as a registry: %v, so strip can't tell which corpus root it records.\nName the corpus root with --root, relative to the current directory or by an absolute path.", root.Rel(dir, p), err)
	}
	var nested *root.NestedError
	if errors.As(h.CorpusRoot.In(modFS), &nested) {
		m := filepath.Join(mod, filepath.FromSlash(nested.Nested))
		return "", fmt.Errorf("%s records the corpus root %s, which lies inside the module at %s, and not in the module at %s, the package's.\nMove the corpus root out of the module at %s, or name it with --root, relative to the current directory or by an absolute path, to strip it as a corpus root of that module.", root.Rel(dir, p), h.CorpusRoot, root.Rel(dir, m), root.Rel(dir, mod), root.Rel(dir, m))
	}
	return filepath.Join(mod, filepath.FromSlash(h.CorpusRoot.String())), nil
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
	if sel.Test != "" {
		given = append(given, "--test "+sel.Test)
	}
	if sel.Perturbation != "" {
		given = append(given, "--perturbation "+sel.Perturbation)
	}
	return strings.Join(given, " ")
}

// what says which sections a limited selection selects.
func what(sel strip.Selection) string {
	in := archive.PerturbationID(sel.Perturbation)
	switch {
	case sel.Perturbation == "":
		in = archive.InputID{}
		return fmt.Sprintf("%s… or %s…, at any level", in.OutDir(sel.Test), in.ViaDir(sel.Test))
	case sel.Test == "":
		return in.Prefix() + "…"
	}
	return fmt.Sprintf("%s… or %s…", in.OutDir(sel.Test), in.ViaDir(sel.Test))
}

// findings returns the findings files in dir, a package's findings
// directory, testdata/checks/: each regular file whose name is a check's,
// under the naming rule, then .txt. A package with no testdata/checks/ has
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
