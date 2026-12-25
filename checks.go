package hypercase

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	casemarks "github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/walk"
)

// A Check is a corpus check: an assertion about a group of cases, read
// from their committed files. It never runs a suite, a converter or a
// perturbation. The package that registers it, with [Register] or [Own],
// owns it, and [Test] runs it as the subtest checks/<Name>, once the
// package's cases have run.
//
// Its findings are a golden, testdata/checks/<Name>.txt in the package's
// directory: one finding per line, sorted byte by byte, each once. A
// normal run compares them, and an update writes them.
type Check struct {
	// Name names the check, and its findings' file, under the naming rule.
	// Names are unique per package.
	Name string
	// Description says what the check asserts. It is required.
	Description string
	// Run reads every case over the corpus root, known gaps included,
	// and returns the check's findings, each one line, not empty. An error
	// is a requirement the cases violate: it fails every run, updates
	// included, and an update then writes no findings. So does a panic.
	Run func(cases []Case) ([]string, error)
	// hypothesis is the hypothesis a check of the framework's evaluates,
	// whose findings it computes in place of Run.
	hypothesis *hypothesis
	// crossCheck is the cross-check a check of the framework's evaluates, whose
	// findings it computes in place of Run.
	crossCheck *crossCheck
}

// kind says what the check is, in a message: a corpus check, a hypothesis
// or a cross-check.
func (c Check) kind() string {
	switch {
	case c.hypothesis != nil:
		return "hypothesis"
	case c.crossCheck != nil:
		return "cross-check"
	}
	return "corpus check"
}

// what names the check in a message: the corpus check, the hypothesis or
// the cross-check, and its name.
func (c Check) what() string {
	return "the " + c.kind() + " " + c.Name
}

// A Case is a case as a corpus check sees it, one input through one test:
// what the archives and the registries under the corpus root commit, read
// from disk.
type Case struct {
	// Type names the input's corpus by its directory, testdata/<Type>/
	// under the corpus root.
	Type string
	// Archive is the archive's name, less .txtar.
	Archive string
	// Input names the input within the archive: its base, or one of its
	// variants.
	Input archive.InputID
	// Test is the case's test: its name, and the language of the
	// hypercase that ran it, which wrote the registry that records it. A
	// test of one name in two languages has a case in each.
	Test archive.TestID
	// Outcome is the case's committed outcome. It is the zero Outcome
	// when the case has no outcome file.
	Outcome archive.Outcome
	// Entry is the case's test, as its package's registry records it.
	Entry Entry
	// Path names the converters the test's input passes through from the
	// input's corpus type, nearest the test first, as the registry of the
	// test's package records them: resolve, then parse, for evaluate's case
	// of a sheet, and past a file converter, resolve, parse, then import,
	// for its case of a CSV that import makes a sheet of. Each is a
	// converter's test, in the test's language. Where the root-package check passes, each
	// converter's case of the input is the one the case is built through: a
	// package that uses a converter reaches it from each corpus by the path
	// the converter's owner records. Path is empty for a test that consumes
	// its corpus type, and for a suite that runs over its Corpus's raw
	// input views.
	Path []archive.TestID
	// Flaws are what the input states: the base's flaws, a
	// hand-written variant's own, or what a perturbation gives and each
	// flaw it keeps that the base states.
	Flaws []string
	// Files are the case's committed files, the outcome among them, by
	// their paths under out/<test>/<lang>/.
	Files map[string][]byte
	// Product is a file converter's committed product, by its files' paths
	// under via/<test>/<lang>/, and empty when the input commits none. It is
	// nil for every other test.
	Product map[string][]byte
	// Gap is the text of the gap that marks the case, which no
	// update writes while it has committed files: what is right, and the
	// issue it waits on. It is "" when no gap marks the case. A
	// hand-written variant's gaps are its own, and the base's
	// variant/* gaps where its committed failure is the base's; a
	// perturbation's variant's are the base's that start
	// perturbation/<name>/<lang>. The framework
	// exempts no known gap from a check: each check decides whether a
	// known gap excuses a case.
	Gap string
	// VariantGap is, for a case on a perturbation's variant, the text of
	// the gap that marks the variant itself, a line of the base's that
	// starts perturbation/<name>/<lang> *, which says the variant is wrong,
	// and with it what each of its cases commits. It is "" where no gap
	// marks the variant. A check decides whether it excuses the case, as
	// for Gap.
	VariantGap string
	// stated is what the input states of properties, which hypotheses
	// read, and no corpus check.
	stated []archive.Statement
}

// ID is the case's address, as a page's link names it:
// <Type>/<Archive>, then /<Input> for a variant, then #<test>/<lang>.
func (c Case) ID() archive.CaseID { return archive.NewCaseID(c.Type, c.Archive, c.Input, c.Test) }

// inputName names the case's input, as its subtest does:
// <Type>/<Archive>, then /<Input> for a variant.
func (c Case) inputName() string {
	return archive.NewCaseID(c.Type, c.Archive, c.Input, archive.TestID{}).String()
}

// An Entry is a test as its package's registry records it.
type Entry struct {
	// Kind is "suite" or "converter".
	Kind        string
	Name        string
	Description string
	// Package is the package that owns the test, by its directory
	// relative to the module root, as go test names it: ., ./format.
	Package string
	// Classifier names a suite's classifier, or is "" for none.
	Classifier string
}

// addCheck registers a check the package owns.
func (r *registrations) addCheck(c Check) {
	switch {
	case !validName(c.Name):
		refuse(fmt.Sprintf("the corpus check name %q breaks the naming rule: %s. Rename the check.", c.Name, nameRule))
	case c.Run == nil:
		refuse(fmt.Sprintf("the corpus check %s has no Run. Give it the function that reads the cases and gives its findings.", c.Name))
	}
	r.checkCheckName(c.Name, "corpus check")
	r.checks = append(r.checks, c)
}

// checkCheckName refuses a second corpus check, hypothesis or cross-check of
// one name in the package, whose findings share testdata/checks/: kind
// says which the new one is, as Check.kind does.
func (r *registrations) checkCheckName(name, kind string) {
	for _, o := range r.checks {
		if o.Name != name {
			continue
		}
		was := o.kind()
		switch {
		case was == kind && kind == "corpus check":
			refuse(fmt.Sprintf("two corpus checks are named %s. Check names are unique per package; rename one.", name))
		case was == kind && kind == "hypothesis":
			refuse(fmt.Sprintf("two hypotheses are named %s. Hypothesis names are unique per package; rename one.", name))
		case was == kind:
			refuse(fmt.Sprintf("two cross-checks are named %s. Cross-check names are unique per package; rename one.", name))
		case was != "cross-check" && kind != "cross-check":
			refuse(fmt.Sprintf("a corpus check and a hypothesis are named %s. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one.", name))
		default:
			other := was
			if was == "cross-check" {
				other = kind
			}
			refuse(fmt.Sprintf("a %s and a cross-check are named %s. Their findings share testdata/checks/, so a name is unique among a package's corpus checks, hypotheses and cross-checks; rename one.", other, name))
		}
	}
}

// findingsDir is the directory of the package's findings.
func (r *runner) findingsDir() string {
	return r.abs(r.pkg.Findings())
}

// runChecks runs the package's corpus checks, each the subtest
// checks/<name>, over the cases as the files on disk commit them, and
// fails each findings file no check of the package owns.
func (r *runner) runChecks(t *testing.T, d *registry.Declared, regErr error) {
	t.Helper()
	r.orphanFindings(t)
	if len(r.checks) == 0 {
		return
	}
	var cases []Case
	err := regErr
	if d != nil {
		cases, err = r.readCases(d)
	}
	t.Run(archive.ChecksDir, func(t *testing.T) {
		for _, c := range r.checks {
			t.Run(c.Name, func(t *testing.T) {
				var regs registry.SetErrors
				var ds registry.Disagreements
				var entry *walk.EntryError
				switch {
				case errors.As(err, &regs) && r.update:
					t.Skipf("%s can't read its cases yet: the run refuses registries of %s, and says why of each.\nThe module's update runs packages at once, so other packages' updates may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them.", c.what(), r.rootName())
				case errors.As(err, &regs):
					t.Errorf("%s can't read its cases: the run refuses registries of %s, and says why of each. No check runs, and an update writes no findings.", c.what(), r.rootName())
					return
				case errors.As(err, &ds) && r.update:
					t.Skipf("%s can't read its cases yet: the registries of %s disagree, and the run says how.\nThe module's update runs packages at once, so other packages' updates may yet write some of them, and this update writes no findings for the check. An update runs it once the registries agree, and until then a normal run fails on them.", c.what(), r.rootName())
				case errors.As(err, &ds):
					t.Errorf("%s can't read its cases: the registries of %s disagree, and the run says how. No check runs, and an update writes no findings.", c.what(), r.rootName())
					return
				case errors.As(err, &entry):
					t.Errorf("%s can't read its cases: %s. No check runs, and an update writes no findings.\n%s.", c.what(), entry.What(entry.Path), entry.Fix)
					return
				case err != nil:
					t.Errorf("%s can't read its cases: %v\nFix what the message names. No check runs, and an update writes no findings.", c.what(), err)
					return
				}
				if h := c.hypothesis; h != nil {
					own := ownCases(cases)
					if missing := r.unrunInputs(h, own); len(missing) > 0 {
						t.Skipf("the hypothesis %s classifies inputs by its predicate, and the cases of %s didn't run, so the predicate didn't classify them. A run that runs every case evaluates it.", h.name, andList(missing))
					}
					var findings []string
					var err error
					uncovered := func(property string) ([]string, []uncoveredInput, error) {
						return r.uncoveredCorpora(own, property)
					}
					p := call(func(*called) { findings, err = r.evaluateHypothesis(h, cloneCases(own), uncovered) })
					// The module's update runs packages at once, so another
					// package may write a registry this one has read after
					// it reads it.
					var unsettled *unsettledError
					if r.update && errors.As(err, &unsettled) {
						t.Skipf("the hypothesis %s can't be evaluated yet: %v.\nThe module's update runs packages at once, so another package's update may yet write the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.", h.name, unsettled)
					}
					r.judgeCheck(t, c, p, findings, err)
					return
				}
				if cl := c.crossCheck; cl != nil {
					var own []string
					for _, t := range r.tests {
						own = append(own, t.name)
					}
					var findings []string
					var err error
					p := call(func(*called) { findings, err = evaluateCrossCheck(cl, ownCases(cases), own) })
					// The module's update runs packages at once, so another
					// package may write the files the cross-check compares
					// after this one reads them.
					var unsettled *unsettledError
					if r.update && errors.As(err, &unsettled) {
						t.Skipf("the cross-check %s can't be checked yet: %v\nThe module's update runs packages at once, so another package's update may yet write the files it compares, and this update writes no findings for the cross-check. An update checks it once those files settle, and until then a normal run fails on it.", c.Name, unsettled)
					}
					r.judgeCheck(t, c, p, findings, err)
					return
				}
				var findings []string
				var err error
				cases := cloneCases(cases)
				p := call(func(*called) { findings, err = c.Run(cases) })
				r.judgeCheck(t, c, p, findings, err)
			})
		}
	})
}

// judgeCheck judges what one check gave, a corpus check's run or a
// hypothesis's or a cross-check's evaluation, as call recovered it: it fails on a panic or an
// error, and otherwise compares the findings with their golden, or writes
// them in an update.
func (r *runner) judgeCheck(t *testing.T, c Check, p *called, findings []string, err error) {
	var entry *walk.EntryError
	switch {
	case p.panicked:
		t.Errorf("%s panicked: %v\nFix the check. An update writes no findings.", c.what(), p.panicValue)
		return
	case errors.As(err, &entry) && c.hypothesis != nil:
		t.Errorf("%s can't read the inputs no %s test runs over: %s. An update writes no findings.\n%s.", c.what(), lang.Go, entry.What(entry.Path), entry.Fix)
		return
	case err != nil && c.hypothesis != nil:
		t.Errorf("%s fails: %v.\nAn update writes no findings.", c.what(), err)
		return
	case err != nil && c.crossCheck != nil:
		t.Errorf("%s fails: %v\nAn update writes no findings.", c.what(), err)
		return
	case err != nil:
		t.Errorf("the corpus check %s fails: %v\nThe cases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.", c.Name, err)
		return
	}
	for _, f := range findings {
		switch {
		case f == "":
			t.Errorf("%s gave an empty finding.\nFix the check: a finding says something, on one line. An update writes no findings.", c.what())
			return
		case strings.Contains(f, "\n"):
			t.Errorf("%s gave a finding that holds a newline: %q.\nFix the check: a finding is one line. An update writes no findings.", c.what(), f)
			return
		}
	}
	var data []byte
	for _, f := range slices.Compact(slices.Sorted(slices.Values(findings))) {
		data = append(data, f+"\n"...)
	}
	if data == nil {
		data = []byte{}
	}
	golden := filepath.Join(r.findingsDir(), c.Name+".txt")
	got, rerr := os.ReadFile(golden)
	if rerr != nil && !errors.Is(rerr, fs.ErrNotExist) {
		t.Errorf("reading %s: %v", r.rel(golden), rerr)
		return
	}
	if r.update {
		if rerr == nil && bytes.Equal(got, data) {
			return
		}
		if err := os.MkdirAll(r.findingsDir(), 0o755); err != nil {
			t.Errorf("writing %s: %v", r.rel(golden), err)
			return
		}
		if err := archive.WriteFile(golden, data); err != nil {
			t.Errorf("writing %s: %v", r.rel(golden), err)
		}
		return
	}
	switch {
	case rerr != nil:
		t.Errorf("%s, %s's findings, has no golden.\nRun %s to write it, and read it before committing.", r.rel(golden), c.what(), r.updateCmd())
	case !bytes.Equal(got, data):
		t.Errorf("%s, %s's findings, differs (-golden +got):\n%s\nIf the change is intended, run %s and read the diff before committing.", r.rel(golden), c.what(), strings.TrimSuffix(diff.Lines(got, data), "\n"), r.updateCmd())
	}
}

// orphanFindings fails each file under the package's testdata/checks/
// that is no check's findings, in a normal run. An update leaves it.
func (r *runner) orphanFindings(t *testing.T) {
	t.Helper()
	entries, err := os.ReadDir(r.findingsDir())
	if err != nil {
		if !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("reading %s: %v", r.rel(r.findingsDir()), err)
		}
		return
	}
	for _, e := range entries {
		p := filepath.Join(r.findingsDir(), e.Name())
		name, ok := strings.CutSuffix(e.Name(), ".txt")
		switch {
		case archive.IsTemp(e.Name()):
			t.Errorf("%s is a temp file left by a write that was cut short.\nDelete it.", r.rel(p))
		case r.update:
		case !ok || e.IsDir() || !slices.ContainsFunc(r.checks, func(c Check) bool { return c.Name == name }):
			t.Errorf("%s is the findings of no corpus check or hypothesis the package registers.\nIf a check should write it, register the check. If not, delete it by hand; %s leaves it in place.", r.rel(p), r.updateCmd())
		}
	}
}

// An uncoveredInput is an input no test of this language runs over: its
// corpus's directory under testdata/, and its name, as a case's name gives
// it.
type uncoveredInput struct{ dir, name string }

// uncoveredCorpora names the directories under the corpus root's
// testdata/ whose archives are inputs of none of cases, the cases of this
// language's tests, since no registry of the language has a test over
// their corpus, and the inputs there, as walk.Inputs lists them, that
// state property, P or anti-P, in their properties sections. An entry of
// such a directory that walk.Inputs refuses is a *walk.EntryError.
func (r *runner) uncoveredCorpora(cases []Case, property string) (dirs []string, stating []uncoveredInput, err error) {
	covered := map[string]bool{}
	for _, c := range cases {
		covered[c.Type] = true
	}
	td := r.abs(r.root.Testdata())
	found := map[string]bool{}
	outside, _, err := walk.ArchivesOutside(td, r.others, covered)
	if err != nil && !errors.Is(err, fs.ErrNotExist) {
		return nil, nil, err
	}
	for _, p := range outside {
		if dir := filepath.ToSlash(mustRel(td, filepath.Dir(p))); dir != "." {
			found[dir] = true
		}
	}
	states := func(stmts []archive.Statement) bool {
		return slices.ContainsFunc(stmts, func(st archive.Statement) bool { return st.Property == property })
	}
	dirs = slices.Sorted(maps.Keys(found))
	fsys := r.rootFS()
	for _, dir := range dirs {
		inputs, err := walk.Inputs(fsys, introot.Corpus(dir), r.update)
		if err != nil {
			return nil, nil, err
		}
		for _, in := range inputs {
			data, err := os.ReadFile(r.underRoot(in.Path))
			if err != nil {
				return nil, nil, fmt.Errorf("reading %s: %w", r.inRoot(in.Path), err)
			}
			a := archive.Parse(data)
			if states(a.Properties()) {
				stating = append(stating, uncoveredInput{dir, archive.NewCaseID(dir, in.Name, archive.InputID{}, archive.TestID{}).String()})
			}
			for _, v := range a.Variants() {
				if v.ID.Kind() == archive.Variant && states(v.Properties) {
					stating = append(stating, uncoveredInput{dir, archive.NewCaseID(dir, in.Name, v.ID, archive.TestID{}).String()})
				}
			}
		}
	}
	return dirs, stating, nil
}

// readCases reads every case over the corpus root: each input of each
// archive in each corpus d, its registries merged, has tests packages own
// over, and each such test. They are sorted by corpus, then archive, then
// input, the base first, then its hand-written variants in the order
// written, then its perturbations' by name, then test. An archive that
// can't be read, or a case's outcome, is an error, and so is a
// perturbation's variant whose flaws can't be known: one no corpus type
// lists, or one its perturbation declines by the flaws the base states,
// unless the archive records the decline, with the variant's declined
// section and none of its inputs, or a gap marks the variant, whose
// committed inputs no update rewrites while the gap stands. A variant whose
// decline the archive records has no cases. An entry of a corpus's directory that walk.Inputs
// refuses is a *walk.EntryError.
func (r *runner) readCases(d *registry.Declared) ([]Case, error) {
	// A corpusTest is a test over one corpus, and its path from the corpus.
	type corpusTest struct {
		entry Entry
		id    archive.TestID
		path  []archive.TestID
	}
	byCorpus := map[string][]corpusTest{}                                   // corpus → its tests
	perturbations := map[string]map[archive.InputID]registry.Perturbation{} // corpus → perturbation's variant → its declaration
	for _, c := range d.Corpora {
		perturbations[c.Dir] = map[archive.InputID]registry.Perturbation{}
		for _, tr := range c.Perturbations {
			perturbations[c.Dir][tr.ID] = tr.Entry
		}
	}
	for _, test := range d.Tests {
		if test.Owner == nil {
			continue
		}
		e := Entry{Kind: test.Kind(), Name: test.ID.Name(), Package: r.pkgName(r.underRoot(test.Owner.Package.Dir()))}
		switch {
		case test.Suite != nil:
			e.Description = test.Suite.Description
			if cl := test.Suite.Classifier; cl != nil {
				e.Classifier = cl.Name
			}
		default:
			e.Description = test.Converter.Description
		}
		// Parse refuses paths that aren't one from each corpus, so each
		// corpus has its path at its index.
		paths := test.Paths()
		for i, corpus := range test.Corpora() {
			path := make([]archive.TestID, len(paths[i].Converters))
			for j, l := range paths[i].Converters {
				path[j] = archive.NewTestID(l, test.ID.Lang())
			}
			byCorpus[corpus] = append(byCorpus[corpus], corpusTest{e, test.ID, path})
		}
	}
	var cases []Case
	for _, corpus := range slices.Sorted(maps.Keys(byCorpus)) {
		tests := byCorpus[corpus]
		slices.SortStableFunc(tests, func(a, b corpusTest) int { return a.id.Compare(b.id) })
		inputs, err := walk.Inputs(r.rootFS(), introot.Corpus(corpus), r.update)
		if err != nil {
			return nil, err
		}
		for _, in := range inputs {
			name, p := in.Name, r.underRoot(in.Path)
			data, err := os.ReadFile(p)
			if err != nil {
				return nil, err
			}
			a := archive.Parse(data)
			if ps := a.Check(); len(ps) > 0 {
				return nil, fmt.Errorf("%s has problems of form:\n%s", r.rel(p), problemList(ps))
			}
			type checkedInput struct {
				id         archive.InputID
				flaws      []string
				properties []archive.Statement
				variantGap string // the text of the gap that marks a perturbation's variant
			}
			stated, marks := a.Flaws(), casemarks.Marks(a)
			inputs := []checkedInput{{flaws: stated, properties: a.Properties()}}
			for _, v := range a.Variants() {
				c := checkedInput{id: v.ID, flaws: v.Flaws, properties: v.Properties}
				if name := v.ID.Name(); v.ID.Kind() == archive.Perturbation {
					tr, ok := perturbations[corpus][v.ID]
					if !ok {
						return nil, fmt.Errorf("%s holds %s, and no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s", r.rel(p), v.ID, corpus, v.ID.Lang(), name)
					}
					_, declined := a.Section(v.ID.Section(archive.Declined).String())
					if declined && !v.Inputs {
						continue
					}
					// A gap that marks the variant the archive records
					// keeps its committed inputs, whatever the perturbation
					// makes now, and the run of the package that owns it
					// reports a decline.
					mark, marked := marks[casemarks.Case{Input: v.ID}]
					if marked = marked && (v.Inputs || declined); marked {
						c.variantGap = mark.Text
					}
					var neither []string
					if c.flaws, neither = registry.VariantFlaws(tr.Gives, tr.Keeps, stated); len(neither) > 0 && !marked {
						unrecorded := "The archive doesn't record the decline"
						if declined {
							unrecorded = "The archive's declined section sits beside the variant's inputs, so it records no decline"
						}
						return nil, fmt.Errorf("%s holds %s, and %s declines the base: the base states %s, which %s neither gives nor keeps. %s: the update of the package that owns %s records it", r.rel(p), v.ID, name, andList(neither), name, unrecorded, name)
					}
				}
				inputs = append(inputs, c)
			}
			for _, c := range inputs {
				for _, test := range tests {
					// A perturbation's variant is made, and its cases run,
					// by the hypercase of its language.
					if c.id.Kind() == archive.Perturbation && c.id.Lang() != test.id.Lang() {
						continue
					}
					e := test.entry
					kase := Case{Type: corpus, Archive: name, Input: c.id, Test: test.id, Entry: e, Path: test.path, Flaws: c.flaws, Gap: marks[casemarks.Case{Input: c.id, Test: test.id}].Text, VariantGap: c.variantGap, stated: c.properties}
					kase.Files = casemarks.Committed(a, c.id.OutDir(test.id))
					if l := d.Test(test.id); l.Converter != nil && l.Converter.File {
						kase.Product = casemarks.Committed(a, c.id.ViaDir(test.id))
					}
					if data, ok := kase.Files[archive.OutcomeFile]; ok {
						if kase.Outcome, err = archive.ParseOutcome(data); err != nil {
							return nil, fmt.Errorf("%s, %s: %v", r.rel(p), c.id.Out(test.id, archive.OutcomeFile), err)
						}
					}
					cases = append(cases, kase)
				}
			}
		}
	}
	return cases, nil
}

// ownCases returns the cases of this hypercase's tests: those whose test is
// in its language, which hypotheses and cross-checks compare.
func ownCases(cases []Case) []Case {
	var own []Case
	for _, c := range cases {
		if c.Test.Lang() == lang.Go {
			own = append(own, c)
		}
	}
	return own
}

// cloneCases copies cases deeply, so no check sees what another changed.
func cloneCases(cases []Case) []Case {
	out := make([]Case, len(cases))
	for i, c := range cases {
		c.Outcome.Codes = slices.Clone(c.Outcome.Codes)
		c.Outcome.Reads = slices.Clone(c.Outcome.Reads)
		c.Path = slices.Clone(c.Path)
		c.Flaws = slices.Clone(c.Flaws)
		c.stated = slices.Clone(c.stated)
		files := make(map[string][]byte, len(c.Files))
		for p, data := range c.Files {
			files[p] = bytes.Clone(data)
		}
		c.Files = files
		if c.Product != nil {
			product := make(map[string][]byte, len(c.Product))
			for p, data := range c.Product {
				product[p] = bytes.Clone(data)
			}
			c.Product = product
		}
		out[i] = c
	}
	return out
}
