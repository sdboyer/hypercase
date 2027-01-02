package report

import (
	"encoding/json"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"reflect"
	"slices"
	"strings"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/view"
)

// atModuleRoot is the corpus root at the top of the repository, which the
// tests that load a snapshot load.
var atModuleRoot = locate(introot.TopDir())

// atRoot returns reg with the corpus root, the test file pattern and the
// update the registry of a Go package at the top of the repository
// records, whose corpus root and module root are the top.
func atRoot(reg registry.Registry) registry.Registry {
	reg.CorpusRoot, reg.TestFiles = introot.TopDir(), []string{introot.TestFiles}
	reg.Update = registry.Update{Dir: introot.TopDir(), Command: "M_UPDATE_GOLDEN=1 go test ./..."}
	return reg
}

// rootRegistry is the path of the registry of a Go package at the top of
// the repository.
var rootRegistry = registry.PathOf(lang.Go, introot.TopDir())

// rawInput is the raw input view as a Go suite's input records it.
var rawInput = registry.TypeName{Spelling: registry.RawInput, Path: "io/fs.FS"}

// declare merges the Go registries of packages, each by its directory
// under the corpus root at the top of the repository, as registry.Declare
// does, in the order of their directories.
func declare(t testing.TB, regs map[string]*registry.Registry) *registry.Declared {
	t.Helper()
	var gs []registry.Reg
	for _, dir := range slices.Sorted(maps.Keys(regs)) {
		gs = append(gs, regAt(t, lang.Go, dir, regs[dir]))
	}
	return declareRegs(t, gs...)
}

// regAt is the registry reg of the package of the language l in dir,
// under the corpus root at the top of the repository.
func regAt(t testing.TB, l, dir string, reg *registry.Registry) registry.Reg {
	t.Helper()
	pkg, err := introot.ParsePackage(dir)
	if err != nil {
		t.Fatal(err)
	}
	return registry.Reg{Lang: l, Dir: pkg, Package: introot.HarnessOf(introot.TopDir(), pkg), Registry: reg}
}

// declareRegs merges regs, in their order, as registry.Declare does.
func declareRegs(t testing.TB, regs ...registry.Reg) *registry.Declared {
	t.Helper()
	d, err := registry.Declare(&registry.Set{Regs: regs})
	if err != nil {
		t.Fatal(err)
	}
	return d
}

// loadHarnessed loads tree as load does, once harnessed moves each file
// an update writes out of the archives that have it.
func loadHarnessed(t testing.TB, cmd string, compares bool, rev Rev, tree fstest.MapFS, loc located, d *registry.Declared) (*snapshot, error) {
	t.Helper()
	return load(cmd, compares, rev, harnessed(t, tree, d), loc, d)
}

// harnessed returns tree, a corpus root at the top of the repository, with
// each update-written section of each archive of a corpus's directory
// moved to the member an update writes of it, in the archive's packed file
// in the harness directory of the package that d says writes it: the
// package that owns the test, for a hypercase's file, and the one that owns the
// perturbation, for a perturbation's variant's in/, delete and declined. A
// section of a test or perturbation no package owns goes to the harness
// directory of the first registry of its language, where no update writes
// it.
func harnessed(t testing.TB, tree fstest.MapFS, d *registry.Declared) fstest.MapFS {
	t.Helper()
	out := fstest.MapFS{}
	members := map[string]map[string][]byte{} // by packed file
	for p, f := range tree {
		rest, under := strings.CutPrefix(p, "testdata/")
		corpus, file, inCorpus := strings.Cut(rest, "/")
		name, isArchive := strings.CutSuffix(file, ".txtar")
		if !under || !inCorpus || !isArchive || strings.Contains(name, "/") || !strings.HasSuffix(string(f.Data), "\n") {
			out[p] = f
			continue
		}
		a := archive.Parse(f.Data)
		hand := &archive.Archive{Comment: a.Comment}
		for _, sec := range a.Sections {
			m, err := archive.ParseMember(sec.Name)
			if err != nil || m.HandWritten() {
				hand.Sections = append(hand.Sections, sec)
				continue
			}
			g := writerOf(t, d, corpus, m)
			file := registry.DirOf(g.Lang, g.Dir) + "/" + subtree.PackedFile(corpus, name)
			if members[file] == nil {
				members[file] = map[string][]byte{}
			}
			members[file][m.HarnessPath()] = sec.Data
		}
		out[p] = &fstest.MapFile{Data: hand.Format()}
	}
	for file, ms := range members {
		data, err := subtree.Pack(ms)
		if err != nil {
			t.Fatal(err)
		}
		out[file] = &fstest.MapFile{Data: data}
	}
	return out
}

// writerOf returns the registry, of d, of the package whose update writes
// the file of the member m of an archive of the corpus, as harnessed
// says.
func writerOf(t testing.TB, d *registry.Declared, corpus string, m archive.Member) registry.Reg {
	t.Helper()
	in, l := m.Input(), m.Test().Lang()
	if top := m.Top(); in.Kind() == archive.Perturbation && (top == archive.In || top == archive.Delete || top == archive.Declined) {
		l = in.Lang()
		if c := d.Corpus(corpus); c != nil {
			for _, cp := range c.Perturbations {
				if cp.ID == in {
					return cp.Owner
				}
			}
		}
	} else if test := d.Test(m.Test()); test != nil && test.Owner != nil {
		return *test.Owner
	}
	for _, g := range d.Regs {
		if g.Lang == l {
			return g
		}
	}
	t.Fatalf("no %s registry for the harness directory of %s", l, m)
	return registry.Reg{}
}

// endStateTests are tests of each kind a model holds: declared, as a suite
// or a morphism, with or without error.txt among its outputs, with paths
// that have morphisms, paths that have none, or none recorded, and, for a
// suite, with a probe or without one; and named only by hypercases.
func endStateTests() []view.Test {
	var tests []view.Test
	for _, kind := range []string{view.Suite, view.Morphism, ""} {
		for _, outputs := range [][]view.Output{nil, {{Pattern: "error.txt"}}, {{Pattern: "*.txt"}}, {{Pattern: "values.txt"}}} {
			for _, paths := range [][]view.Path{nil, {{Corpus: "a", Morphisms: []string{}}}, {{Corpus: "a", Morphisms: []string{"r/go", "q/go", "p/go"}}, {Corpus: "b", Morphisms: []string{"p/go"}}}} {
				probes := []*bool{nil}
				if kind == view.Suite {
					probes = []*bool{new(true), new(false)}
				}
				for _, probe := range probes {
					tests = append(tests, view.Test{Name: "c/go", ID: archive.NewTestID("c", lang.Go), Kind: kind, Outputs: outputs, Paths: paths, Probe: probe})
				}
			}
		}
	}
	return tests
}

// endStateHypercases are one hypercase of each outcome a test's hypercases take, each of
// endStateTests' test: each state, passed and failed with no code, one and
// two, stopped at a morphism on a path and by one on none, and passed with
// no code and with one twice over.
var endStateHypercases = func() []view.Hypercase {
	hypercases := []view.Hypercase{
		{State: archive.Passed},
		{State: archive.Passed},
		{State: archive.Passed, Codes: []string{"S1"}},
		{State: archive.Passed, Codes: []string{"S1"}},
		{State: archive.Failed, Codes: []string{"S1", "S2"}},
		{State: archive.Failed, Codes: []string{}},
		{State: archive.Stopped, Codes: []string{}, Detail: "p"},
		{State: archive.Stopped, Codes: []string{}, Detail: "z"},
		{State: archive.Skipped, Codes: []string{}, Detail: "no formulas"},
		{State: archive.Panicked, Codes: []string{}},
	}
	for i := range hypercases {
		hypercases[i].Test, hypercases[i].TestID = "c/go", archive.NewTestID("c", lang.Go)
	}
	return hypercases
}()

// TestEndStatesGenerated: over each test of endStateTests, whether its
// project supplies codes or not, and each subset of endStateHypercases, every
// hypercase reaches exactly one end state, which counts exactly the hypercases that
// reach it, and no two end states are one; the states come in the order
// archive.States gives; every state the test's declaration predicts is
// listed, reached or not, on the basis the declaration gives it; and every
// state a hypercase reaches that it doesn't is unpredicted, or, for a test no
// registry declares, reached.
func TestEndStatesGenerated(t *testing.T) {
	t.Parallel()
	order := archive.States
	key := func(es view.EndState) string {
		return fmt.Sprintf("%s %q %s", es.State, es.Codes, es.Morphism)
	}
	reaches := func(es view.EndState, hc view.Hypercase) bool {
		return es.State == hc.State &&
			strings.Join(es.Codes, " ") == strings.Join(hc.Codes, " ") &&
			(hc.State != archive.Stopped || es.Morphism == archive.NewTestID(hc.Detail, lang.Go).String())
	}
	for _, c := range endStateTests() {
		declared := c.Kind != ""
		declaresError := slices.ContainsFunc(c.Outputs, func(o view.Output) bool { return o.Pattern == "error.txt" || o.Pattern == "*.txt" })
		var onPaths []string
		for _, p := range c.Paths {
			onPaths = append(onPaths, p.Morphisms...)
		}
		// predicted is the basis the declaration gives each state it
		// predicts, by key, whether a hypercase reaches it or not.
		predicted := func(codes bool) map[string]string {
			m := map[string]string{}
			if !declared {
				return m
			}
			m[key(view.EndState{State: archive.Passed})] = view.Possible
			m[key(view.EndState{State: archive.Failed})] = view.Possible
			m[key(view.EndState{State: archive.Panicked})] = view.Possible
			for _, l := range onPaths {
				m[key(view.EndState{State: archive.Stopped, Morphism: l})] = view.Possible
			}
			if c.Kind == view.Suite && *c.Probe {
				m[key(view.EndState{State: archive.Skipped})] = view.Possible
			}
			return m
		}
		// basis is the basis of a state some hypercase reaches that the
		// declaration doesn't list whatever the hypercases.
		basis := func(es view.EndState, codes bool) string {
			switch {
			case !declared:
				return view.Reached
			case (es.State == archive.Passed || es.State == archive.Failed) && len(es.Codes) > 0 && declaresError && codes:
				return view.Reached // a set of codes, which no registry lists
			}
			return view.Unpredicted
		}
		for _, codes := range []bool{false, true} {
			for subset := range 1 << len(endStateHypercases) {
				var hypercases []view.Hypercase
				for i, hc := range endStateHypercases {
					if subset&(1<<i) != 0 {
						hypercases = append(hypercases, hc)
					}
				}
				name := fmt.Sprintf("test %+v, codes %v, hypercases %v", c, codes, hypercases)
				got := endStates(&c, hypercases, codes)
				for _, hc := range hypercases {
					if n := len(slices.DeleteFunc(slices.Clone(got), func(es view.EndState) bool { return !reaches(es, hc) })); n != 1 {
						t.Fatalf("%s: the hypercase %+v reaches %d end states of %+v", name, hc, n, got)
					}
				}
				want := predicted(codes)
				seen := map[string]bool{}
				for i, es := range got {
					k := key(es)
					if seen[k] {
						t.Fatalf("%s: %s is listed twice: %+v", name, k, got)
					}
					seen[k] = true
					n := 0
					for _, hc := range hypercases {
						if reaches(es, hc) {
							n++
						}
					}
					if es.Hypercases != n {
						t.Fatalf("%s: %s counts %d hypercases, and %d reach it", name, k, es.Hypercases, n)
					}
					if i > 0 && slices.Index(order, es.State) < slices.Index(order, got[i-1].State) {
						t.Fatalf("%s: %s comes after %s", name, es.State, got[i-1].State)
					}
					b, ok := want[k]
					if !ok {
						b = basis(es, codes)
						if n == 0 {
							t.Fatalf("%s: %s, which the test doesn't predict, is listed with no hypercase", name, k)
						}
					}
					if es.Basis != b {
						t.Fatalf("%s: %s's basis is %s, want %s", name, k, es.Basis, b)
					}
				}
				for k := range want {
					if !seen[k] {
						t.Fatalf("%s: %s, which the test predicts, isn't listed: %+v", name, k, got)
					}
				}
			}
		}
	}
}

// TestViewMisplacedGaps: a gap that marks a hypercase that ran nothing, one the
// probe skipped or one where the input stopped, is misplaced, not a known
// gap: its hypercase is misplaced and no known gap, and the model has a problem
// of it, at the gap, saying why the test ran nothing, which names the hypercase
// by its address. One that marks a hypercase its test failed on makes it a known
// gap.
func TestViewMisplacedGaps(t *testing.T) {
	sheet := []string{"sheet"}
	suite := func(name string, morphisms ...string) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet", Morphisms: morphisms}}, Probe: new(true)}
	}
	reg := &registry.Registry{
		Version:   registry.Version,
		Formats:   []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Morphisms: []registry.Morphism{{Name: "parse", Description: "Parses.", Input: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Product: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Owned: true, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}}},
		Suites:    []registry.Suite{suite("calc", "parse"), suite("print", "parse"), suite("evaluate", "parse")},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	const x = "A sheet.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\ncalc/go calc should take a sheet with no formulas\nprint/go print should run where parse fails\nevaluate/go evaluate is wrong\n" +
		"-- out/calc/go/outcome --\nskipped no formulas\n" +
		"-- out/evaluate/go/failure --\nwrong\n-- out/evaluate/go/inputs --\n-- out/evaluate/go/outcome --\nfailed\n" +
		"-- out/print/go/outcome --\nstopped parse\n"
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	want := map[string][2]bool{"calc/go": {true, false}, "print/go": {true, false}, "evaluate/go": {false, true}} // misplaced, known gap
	for _, c := range m.Corpora[0].Rows[0].Hypercases {
		if w := want[c.Test]; c.Misplaced != w[0] || c.KnownGap != w[1] {
			t.Errorf("%s: misplaced %v, known gap %v; want %v, %v", c.Test, c.Misplaced, c.KnownGap, w[0], w[1])
		}
	}
	for _, p := range []view.Problem{
		{Where: "testdata/sheet/x.txtar, gaps, line 1", Msg: "the line marks sheet/x under calc/go, and the test's probe skipped it: no formulas, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.", Hypercase: "sheet/x#calc/go"},
		{Where: "testdata/sheet/x.txtar, gaps, line 2", Msg: "the line marks sheet/x under print/go, and the input stopped at parse, so the test ran nothing on it. A gap marks a hypercase whose test fails, so the run refuses this one.", Hypercase: "sheet/x#print/go"},
	} {
		if !slices.Contains(m.Problems, p) {
			t.Errorf("no problem %+v among %+v", p, m.Problems)
		}
	}
	for _, p := range m.Problems {
		if strings.Contains(p.Where, "line 3") {
			t.Errorf("a problem of the line on a hypercase that ran: %+v", p)
		}
	}
}

// TestMisplacedSharedGapsOrder: a variant/* line that marks the hypercases of
// many hand-written variants, each where the input stopped, gives a
// problem of each hypercase at the one line, and the problems come by the hypercase's
// address, whatever order the archive holds the variants in.
func TestMisplacedSharedGapsOrder(t *testing.T) {
	sheet := []string{"sheet"}
	reg := &registry.Registry{
		Version:   registry.Version,
		Formats:   []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Morphisms: []registry.Morphism{{Name: "parse", Description: "Parses.", Input: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Product: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Owned: true, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}}},
		Suites:    []registry.Suite{{Name: "print", Description: "Formats.", Consumes: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{"parse"}}}, Probe: new(true)}},
	}
	x := "A sheet.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\nprint/go print should take a sheet of one cell\nvariant/* print/go print should take a sheet of one cell\n" +
		"-- out/print/go/failure --\nwrong\n-- out/print/go/inputs --\n-- out/print/go/outcome --\nfailed\n"
	var want []string
	for i := 20; i >= 1; i-- {
		v := fmt.Sprintf("v%02d", i)
		x += "-- variant/" + v + "/about --\nA1 is another number.\n-- variant/" + v + "/in/sheet/A1 --\n2\n" +
			"-- variant/" + v + "/out/print/go/failure --\nwrong\n-- variant/" + v + "/out/print/go/outcome --\nstopped parse\n"
		want = append(want, "sheet/x/variant/"+v+"#print/go")
	}
	slices.Sort(want)
	regs := declare(t, map[string]*registry.Registry{".": reg})
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, p := range misplacedGaps(s) {
		if p.Where != "testdata/sheet/x.txtar, gaps, line 2" {
			t.Errorf("a problem at %s, not at the variant/* line: %+v", p.Where, p)
		}
		got = append(got, p.Hypercase)
	}
	if !slices.Equal(got, want) {
		t.Errorf("the problems are of\n\t%v\nwant\n\t%v", got, want)
	}
}

// TestMisplacedGapsLineOrder: the problems of an archive's misplaced gaps
// come in the text order of where each gap is, so line 10 comes before
// line 2. That is wrong: they should come by line number, which waits
// on #181. The test records today's order.
func TestMisplacedGapsLineOrder(t *testing.T) {
	sheet := []string{"sheet"}
	reg := &registry.Registry{
		Version:   registry.Version,
		Formats:   []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Morphisms: []registry.Morphism{{Name: "parse", Description: "Parses.", Input: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Product: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Owned: true, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}}},
	}
	x := "A sheet.\n-- in/sheet/A1 --\n1\n"
	gaps, outs := "", ""
	for i := 1; i <= 10; i++ {
		name := fmt.Sprintf("print%d", i)
		reg.Suites = append(reg.Suites, registry.Suite{Name: name, Description: "Formats.", Consumes: registry.TypeName{Spelling: "a.Parsed", Path: "a.Parsed"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{"parse"}}}, Probe: new(true)})
		gaps += fmt.Sprintf("%s %s should run where parse fails\n", archive.NewTestID(name, lang.Go), name)
		outs += fmt.Sprintf("-- %s --\nstopped parse\n", archive.InputID{}.Out(archive.NewTestID(name, lang.Go), archive.OutcomeFile))
	}
	x += "-- gaps --\n" + gaps + outs
	regs := declare(t, map[string]*registry.Registry{".": reg})
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, p := range misplacedGaps(s) {
		got = append(got, p.Where)
	}
	var want []string
	for _, n := range []int{1, 10, 2, 3, 4, 5, 6, 7, 8, 9} {
		want = append(want, fmt.Sprintf("testdata/sheet/x.txtar, gaps, line %d", n))
	}
	if !slices.Equal(got, want) {
		t.Errorf("the problems are at\n\t%q\nwant\n\t%q", got, want)
	}
}

// TestViewCrossChecks: the model has each cross-check a registry lists, with its
// tests in the order declared, by name or by pattern, the files it
// compares, and the groups of tests it pairs: one, for a cross-check that
// names its tests, and one for each test the first pattern matches, for a
// cross-check by pattern. Each group has the standing of each input that
// some test of the group has a hypercase of, from the committed files: agrees
// where the hypercases commit the same files, the outcome and the inputs file
// among them; differs, with the files that differ; and unpaired, with the
// tests that have no hypercase. A cross-check that lists files compares those
// alone. An input no test of a group has a hypercase of is none of the group's.
func TestViewCrossChecks(t *testing.T) {
	sheet := []string{"sheet"}
	suite := func(name string) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}
	}
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Suites:  []registry.Suite{suite("evaluate"), suite("evaluate-iterative"), suite("print"), suite("print-iterative")},
		Checks: []registry.Check{
			{Name: "same-values", Description: "The evaluators print the same values.", CrossCheck: &registry.CrossCheck{Tests: []string{"evaluate", "evaluate-iterative"}, Files: []string{"values.txt"}}},
			{Name: "same-files", Description: "The evaluators commit the same files.", CrossCheck: &registry.CrossCheck{Tests: []string{"evaluate-iterative", "evaluate"}, Files: []string{}}},
			{Name: "twins", Description: "Each iterative test commits its twin's files.", CrossCheck: &registry.CrossCheck{Tests: []string{"*-iterative", "*"}, Files: []string{}}},
			{Name: "failed", Description: "Lists the failed hypercases."},
		},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	hc := func(prefix, test, outcome, values string) string {
		in, _ := archive.SplitInput(prefix)
		id := archive.NewTestID(test, lang.Go)
		return fmt.Sprintf("-- %s --\n%s\n-- %s --\n%s\n", in.Out(id, archive.OutcomeFile), outcome, in.Out(id, "values.txt"), values)
	}
	files := fstest.MapFS{
		// The base's hypercases commit the same files. The variant's differ in
		// values.txt alone.
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" +
			hc("", "evaluate", "passed", "A1 1") + hc("", "evaluate-iterative", "passed", "A1 1") +
			"-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n" +
			hc("variant/two/", "evaluate", "passed", "A1 2") + hc("variant/two/", "evaluate-iterative", "passed", "A1 3"))},
		// The hypercases print the same values, and their outcomes differ.
		"testdata/sheet/b.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" +
			hc("", "evaluate", "passed", "A1 1") + hc("", "evaluate-iterative", "passed\ncodes S1", "A1 1"))},
		// Only evaluate has a hypercase.
		"testdata/sheet/c.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc("", "evaluate", "passed", "A1 1"))},
		// Only print and print-iterative have hypercases, which no cross-check
		// names, and twins pairs.
		"testdata/sheet/d.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc("", "print", "passed", "A1 1") + hc("", "print-iterative", "passed", "A1 1"))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	evaluators := []view.CrossCheckInput{
		{Inputs: []string{"sheet/a", "sheet/a"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
		{Inputs: []string{"sheet/a/variant/two", "sheet/a/variant/two"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
		{Inputs: []string{"sheet/b", "sheet/b"}, Standing: "differs", Detail: []string{"outcome"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
		{Inputs: []string{"sheet/c", "sheet/c"}, Standing: "unpaired", Detail: []string{"evaluate-iterative/go"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
	}
	want := []view.CrossCheck{
		{Name: "same-files", Description: view.Text{{Text: "The evaluators commit the same files."}}, Package: ".", Tests: []string{"evaluate-iterative", "evaluate"}, Files: []string{}, Groups: []view.CrossCheckGroup{
			{Tests: []string{"evaluate-iterative/go", "evaluate/go"}, Inputs: evaluators},
		}},
		{Name: "same-values", Description: view.Text{{Text: "The evaluators print the same values."}}, Package: ".", Tests: []string{"evaluate", "evaluate-iterative"}, Files: []string{"values.txt"}, Groups: []view.CrossCheckGroup{
			{Tests: []string{"evaluate/go", "evaluate-iterative/go"}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/a", "sheet/a"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/a/variant/two", "sheet/a/variant/two"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/b", "sheet/b"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
				{Inputs: []string{"sheet/c", "sheet/c"}, Standing: "unpaired", Detail: []string{"evaluate-iterative/go"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}},
		}},
		{Name: "twins", Description: view.Text{{Text: "Each iterative test commits its twin's files."}}, Package: ".", Tests: []string{"*-iterative", "*"}, Files: []string{}, Groups: []view.CrossCheckGroup{
			{Tests: []string{"evaluate-iterative/go", "evaluate/go"}, Inputs: evaluators},
			{Tests: []string{"print-iterative/go", "print/go"}, Inputs: []view.CrossCheckInput{
				{Inputs: []string{"sheet/d", "sheet/d"}, Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			}},
		}},
	}
	if !reflect.DeepEqual(m.CrossChecks, want) {
		t.Errorf("the model's cross-checks\n got %+v\nwant %+v", m.CrossChecks, want)
	}
	// Each input a cross-check names is a row of the model, by the same name.
	rows := map[string]bool{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			rows[r.Input] = true
		}
	}
	for _, in := range m.CrossChecks[0].Groups[0].Inputs {
		for _, name := range in.Inputs {
			if !rows[name] {
				t.Errorf("the cross-check's input %s is no row of the model", name)
			}
		}
	}
	// A cross-check moves no test of the matrix: its tests stand where they
	// would with no cross-check, by their names here, which is not the order
	// the first cross-check names them in.
	if got, want := m.Matrix.Tests, []string{"evaluate/go", "evaluate-iterative/go", "print/go", "print-iterative/go"}; !slices.Equal(got, want) {
		t.Errorf("the matrix's tests are %q, want %q", got, want)
	}
}

// TestViewCrossCheckTestsInMatrix: each test of a group of a cross-check is
// a test of the matrix, as the view's page finds each by the matrix: a
// group pairs the tests that have hypercases, a hypercase is read only for a test
// a package owns over a corpus a registry declares, and each test with a
// hypercase in a corpus is the corpus's, which the matrix has. Here the
// cross-check twins pairs print-iterative with print, and
// evaluate-iterative with evaluate. A file of a test that no registry
// lists, stray-iterative, or that the registry lists over no corpus,
// lone-iterative, is no hypercase, so no group pairs its test.
func TestViewCrossCheckTestsInMatrix(t *testing.T) {
	suite := func(name string, corpora ...string) registry.Suite {
		ps := []registry.Path{}
		for _, c := range corpora {
			ps = append(ps, registry.Path{Corpus: c})
		}
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Corpora: append([]string{}, corpora...), Paths: ps, Probe: new(false)}
	}
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Suites:  []registry.Suite{suite("evaluate", "sheet"), suite("evaluate-iterative", "sheet"), suite("print", "sheet"), suite("print-iterative", "sheet"), suite("lone-iterative")},
		Checks: []registry.Check{
			{Name: "twins", Description: "Each iterative test commits its twin's files.", CrossCheck: &registry.CrossCheck{Tests: []string{"*-iterative", "*"}, Files: []string{}}},
		},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	hc := func(test string) string {
		return fmt.Sprintf("-- %s --\npassed\n", archive.InputID{}.Out(archive.NewTestID(test, lang.Go), archive.OutcomeFile))
	}
	files := fstest.MapFS{
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc("evaluate") + hc("evaluate-iterative") + hc("print") + hc("print-iterative") + hc("lone-iterative") + hc("stray-iterative"))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	var groups [][]string
	for _, cl := range m.CrossChecks {
		for _, g := range cl.Groups {
			groups = append(groups, g.Tests)
		}
	}
	if want := [][]string{{"evaluate-iterative/go", "evaluate/go"}, {"print-iterative/go", "print/go"}}; !reflect.DeepEqual(groups, want) {
		t.Fatalf("the cross-check's groups are %q, want %q", groups, want)
	}
	for _, g := range groups {
		for _, test := range g {
			if !slices.Contains(m.Matrix.Tests, test) {
				t.Errorf("the cross-check's test %s is no test of the matrix, whose tests are %q", test, m.Matrix.Tests)
			}
		}
	}
}

// TestViewCrossChecksByLanguage: a cross-check compares the hypercases of the
// tests in the language of its registry. Where the registries of two
// languages list the same cross-checks over tests of the same names, each
// pairs its own language's hypercases: here the Go hypercases agree, and the Rust
// ones differ. A cross-check by pattern pairs the tests of its own
// language alone: Rust's print and print-iterative, which only Rust
// has, make a group of Rust's twins, and none of Go's. After them come the
// cross-checks hypercase has built in, one for each test name both
// languages run, of the two languages' hypercases: evaluate's agree, and
// evaluate-iterative's differ. Only Rust runs print and
// print-iterative, so neither has one.
func TestViewCrossChecksByLanguage(t *testing.T) {
	sheet := []string{"sheet"}
	reg := func(tests ...string) *registry.Registry {
		var suites []registry.Suite
		for _, name := range tests {
			suites = append(suites, registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)})
		}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
			Suites:  suites,
			Checks: []registry.Check{
				{Name: "same-values", Description: "The evaluators print the same values.", CrossCheck: &registry.CrossCheck{Tests: []string{"evaluate", "evaluate-iterative"}, Files: []string{"values.txt"}}},
				{Name: "twins", Description: "Each iterative test commits its twin's files.", CrossCheck: &registry.CrossCheck{Tests: []string{"*-iterative", "*"}, Files: []string{}}},
			},
		}
	}
	const rust = "rust"
	regs := declareRegs(t,
		regAt(t, lang.Go, ".", reg("evaluate", "evaluate-iterative")),
		regAt(t, rust, "sheets", reg("evaluate", "evaluate-iterative", "print", "print-iterative")),
	)
	hc := func(l, test, values string) string {
		id := archive.NewTestID(test, l)
		in := archive.InputID{}
		return fmt.Sprintf("-- %s --\npassed\n-- %s --\n%s\n", in.Out(id, archive.OutcomeFile), in.Out(id, "values.txt"), values)
	}
	files := fstest.MapFS{
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" +
			hc(lang.Go, "evaluate", "A1 1") + hc(lang.Go, "evaluate-iterative", "A1 1") +
			hc(rust, "evaluate", "A1 1") + hc(rust, "evaluate-iterative", "A1 2") +
			hc(rust, "print", "A1 1") + hc(rust, "print-iterative", "A1 1"))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	group := func(l, standing string, detail []string, tests ...string) view.CrossCheckGroup {
		ids := make([]string, len(tests))
		for i, test := range tests {
			ids[i] = archive.NewTestID(test, l).String()
		}
		return view.CrossCheckGroup{Tests: ids, Inputs: []view.CrossCheckInput{{Inputs: []string{"sheet/a", "sheet/a"}, Standing: standing, Detail: detail, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}}}}
	}
	sameValues := func(pkg string, g view.CrossCheckGroup) view.CrossCheck {
		return view.CrossCheck{Name: "same-values", Description: view.Text{{Text: "The evaluators print the same values."}}, Package: pkg, Tests: []string{"evaluate", "evaluate-iterative"}, Files: []string{"values.txt"}, Groups: []view.CrossCheckGroup{g}}
	}
	builtIn := func(name, standing string, detail []string) view.CrossCheck {
		tests := []string{archive.NewTestID(name, lang.Go).String(), archive.NewTestID(name, rust).String()}
		return view.CrossCheck{Name: name, BuiltIn: true, Tests: tests, Files: []string{}, Groups: []view.CrossCheckGroup{
			{Tests: tests, Inputs: []view.CrossCheckInput{{Inputs: []string{"sheet/a", "sheet/a"}, Standing: standing, Detail: detail, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}}}},
		}}
	}
	twins := func(pkg string, gs ...view.CrossCheckGroup) view.CrossCheck {
		return view.CrossCheck{Name: "twins", Description: view.Text{{Text: "Each iterative test commits its twin's files."}}, Package: pkg, Tests: []string{"*-iterative", "*"}, Files: []string{}, Groups: gs}
	}
	want := []view.CrossCheck{
		sameValues(".", group(lang.Go, "agrees", []string{}, "evaluate", "evaluate-iterative")),
		twins(".", group(lang.Go, "agrees", []string{}, "evaluate-iterative", "evaluate")),
		sameValues("sheets", group(rust, "differs", []string{"values.txt"}, "evaluate", "evaluate-iterative")),
		twins("sheets",
			group(rust, "differs", []string{"values.txt"}, "evaluate-iterative", "evaluate"),
			group(rust, "agrees", []string{}, "print-iterative", "print")),
		builtIn("evaluate", "agrees", []string{}),
		builtIn("evaluate-iterative", "differs", []string{"values.txt"}),
	}
	if !reflect.DeepEqual(m.CrossChecks, want) {
		t.Errorf("the model's cross-checks\n got %+v\nwant %+v", m.CrossChecks, want)
	}
}

// TestViewLangChecks: for each test name that two languages run over a
// corpus, the model has a cross-check hypercase has built in, named for the
// test, after the registered ones, whose one group is the two languages'
// tests, in the order of their owners' registries, and which compares their
// hypercases as the root-package check does. evaluate's hypercases agree on a's base,
// and differ on its variant two in values.txt; on the variants each
// language's looped makes of a, each test's input is its own language's
// variant, and they differ. On b, only Go's hypercase is written, so b is
// unpaired, with Rust's test, which has no hypercase. On c, a gap marks Rust's
// hypercase, so c is exempt, with Rust's test, whose gap exempts it, though the
// hypercases differ. import, a file morphism, commits products that differ in
// sheet/A1, which the input names as a product's file, apart from the
// hypercase's files under out/. Only Go runs print, so it has none. The sheet
// corpus has a variant pair for each archive whose variants of looped some
// language's update wrote: a's agree; Go's looped made a variant of b,
// where Rust's declined b, so b's differ in their declined sections and
// their in/ trees; and only Go's of d is written, so d's are unpaired, with
// Rust's variant, which isn't.
func TestViewLangChecks(t *testing.T) {
	const rust = "rust"
	reg := func(spell func(string) registry.TypeName) *registry.Registry {
		sheet, csv := spell("Sheet"), spell("CSV")
		suite := func(name string) registry.Suite {
			return registry.Suite{Name: name, Description: "Runs.", Consumes: sheet, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{}}}, Probe: new(false), Outputs: []registry.Output{}}
		}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{
				{Dir: "csv", Description: "A CSV.", Type: csv, Perturbations: []registry.Perturbation{}},
				{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{
					{Name: "looped", Description: "Puts A1 on a cycle.", Gives: []string{}, Keeps: []string{}, Owned: true},
				}},
			},
			Morphisms: []registry.Morphism{{Name: "import", Description: "Imports a CSV.", Input: csv, Product: sheet, Owned: true, File: true,
				Corpora: []string{"csv"}, Paths: []registry.Path{{Corpus: "csv", Morphisms: []string{}}}, Outputs: []registry.Output{},
				ProductFiles: []registry.Output{{Pattern: "sheet/*", Description: "A cell.", Inputs: registry.InputsAll}}}},
			Suites: []registry.Suite{suite("evaluate")},
		}
	}
	goReg := reg(func(t string) registry.TypeName { return registry.TypeName{Spelling: "a." + t, Path: "a." + t} })
	goReg.Suites = append(goReg.Suites, registry.Suite{Name: "print", Description: "Runs.", Consumes: goReg.Suites[0].Consumes, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{}}}, Probe: new(false), Outputs: []registry.Output{}})
	regs := declareRegs(t,
		regAt(t, lang.Go, ".", goReg),
		regAt(t, rust, "sheets", reg(func(t string) registry.TypeName { return registry.TypeName{Spelling: "a::" + t, Path: "a::" + t} })),
	)
	hc := func(in archive.InputID, l, test, values string) string {
		id := archive.NewTestID(test, l)
		return fmt.Sprintf("-- %s --\npassed\n-- %s --\n%s\n", in.Out(id, archive.OutcomeFile), in.Out(id, "values.txt"), values)
	}
	base, two := archive.InputID{}, archive.VariantID("two")
	loopedGo, loopedRust := archive.PerturbationID("looped", lang.Go), archive.PerturbationID("looped", rust)
	importGo, importRust := archive.NewTestID("import", lang.Go), archive.NewTestID("import", rust)
	files := fstest.MapFS{
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" +
			hc(base, lang.Go, "evaluate", "A1 1") + hc(base, rust, "evaluate", "A1 1") + hc(base, lang.Go, "print", "A1 1") +
			"-- variant/two/about --\nA1 is 2.\n-- variant/two/in/sheet/A1 --\n2\n" +
			hc(two, lang.Go, "evaluate", "A1 2") + hc(two, rust, "evaluate", "A1 3") +
			fmt.Sprintf("-- %s --\n=A1\n", loopedGo.In("sheet/A1")) + hc(loopedGo, lang.Go, "evaluate", "A1 cycle") +
			fmt.Sprintf("-- %s --\n=A1\n", loopedRust.In("sheet/A1")) + hc(loopedRust, rust, "evaluate", "A1 loop"))},
		"testdata/sheet/b.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc(base, lang.Go, "evaluate", "A1 1") +
			fmt.Sprintf("-- %s --\n=A1\n-- %s --\nA1 is no number.\n", loopedGo.In("sheet/A1"), loopedRust.Section(archive.Declined)))},
		"testdata/sheet/c.txtar": {Data: []byte("A sheet.\n-- gaps --\nevaluate/rust A1 is 1. Waits on sheets#1.\n-- in/sheet/A1 --\n1\n" +
			hc(base, lang.Go, "evaluate", "A1 1") + hc(base, rust, "evaluate", "A1 9"))},
		"testdata/sheet/d.txtar": {Data: []byte(fmt.Sprintf("A sheet.\n-- in/sheet/A1 --\n1\n-- %s --\n=A1\n", loopedGo.In("sheet/A1")))},
		"testdata/csv/p.txtar": {Data: []byte(fmt.Sprintf("A CSV.\n-- in/csv/data --\na\n-- %s --\npassed\n-- %s --\na\n-- %s --\npassed\n-- %s --\nb\n",
			base.Out(importGo, archive.OutcomeFile), base.Via(importGo, "sheet/A1"), base.Out(importRust, archive.OutcomeFile), base.Via(importRust, "sheet/A1")))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	builtIn := func(name string, inputs ...view.CrossCheckInput) view.CrossCheck {
		tests := []string{archive.NewTestID(name, lang.Go).String(), archive.NewTestID(name, rust).String()}
		return view.CrossCheck{Name: name, BuiltIn: true, Tests: tests, Files: []string{}, Groups: []view.CrossCheckGroup{{Tests: tests, Inputs: inputs}}}
	}
	both := func(in string) []string { return []string{in, in} }
	want := []view.CrossCheck{
		builtIn("evaluate",
			view.CrossCheckInput{Inputs: both("sheet/a"), Standing: "agrees", Detail: []string{}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			view.CrossCheckInput{Inputs: both("sheet/a/variant/two"), Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			view.CrossCheckInput{Inputs: []string{"sheet/a/perturbation/looped/go", "sheet/a/perturbation/looped/rust"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			view.CrossCheckInput{Inputs: both("sheet/b"), Standing: "unpaired", Detail: []string{"evaluate/rust"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
			view.CrossCheckInput{Inputs: both("sheet/c"), Standing: "exempt", Detail: []string{"evaluate/rust"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
		),
		builtIn("import",
			view.CrossCheckInput{Inputs: both("csv/p"), Standing: "differs", Detail: []string{}, Product: []string{"sheet/A1"}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
		),
	}
	if !reflect.DeepEqual(m.CrossChecks, want) {
		t.Errorf("the model's cross-checks\n got %+v\nwant %+v", m.CrossChecks, want)
	}
	looped := func(archive string) []string {
		return []string{"sheet/" + archive + "/perturbation/looped/go", "sheet/" + archive + "/perturbation/looped/rust"}
	}
	wantPairs := map[string][]view.VariantPair{
		"csv": {},
		"sheet": {
			{Inputs: looped("a"), Standing: "agrees", Detail: []string{}, Unwritten: []string{}, Marked: []string{}},
			{Inputs: looped("b"), Standing: "differs", Detail: []string{"declined", "in/sheet/A1"}, Unwritten: []string{}, Marked: []string{}},
			{Inputs: looped("d"), Standing: "unpaired", Detail: []string{"sheet/d/perturbation/looped/rust"}, Unwritten: []string{}, Marked: []string{}},
		},
	}
	for _, c := range m.Corpora {
		if !reflect.DeepEqual(c.VariantPairs, wantPairs[c.Name]) {
			t.Errorf("the corpus %s's variant pairs\n got %+v\nwant %+v", c.Name, c.VariantPairs, wantPairs[c.Name])
		}
	}
	// Each input a built-in cross-check names is a row of the model, by
	// the same name.
	rows := map[string]bool{}
	for _, c := range m.Corpora {
		for _, r := range c.Rows {
			rows[r.Input] = true
		}
	}
	for _, cl := range m.CrossChecks {
		for _, in := range cl.Groups[0].Inputs {
			for _, name := range in.Inputs {
				if !rows[name] {
					t.Errorf("the cross-check %s's input %s is no row of the model", cl.Name, name)
				}
			}
		}
	}
	// Each test of the model has its language.
	for _, c := range m.Tests {
		if c.Lang != c.ID.Lang() {
			t.Errorf("the test %s has the language %q, want %q", c.Name, c.Lang, c.ID.Lang())
		}
	}
}

// TestViewLangChecksUnwritten: where a third language registers a test of
// the name two others run, and a perturbation of the name they list, as a
// language's directory of registries can, and its update hasn't written its
// hypercases or its variants, the built-in cross-check still compares the other
// two, as the root-package check does. Where their hypercases differ, as on a,
// the input differs, with the third language's test, which has no hypercase;
// where they agree, as on b, the input is unpaired. Where the variants of
// looped the two others made differ, as of a, the pair differs, with the
// third language's variant, which isn't written; where they agree, as of
// b, the pair is unpaired.
func TestViewLangChecksUnwritten(t *testing.T) {
	const rust, zig = "rust", "zig"
	reg := func(l string) *registry.Registry {
		sheet := registry.TypeName{Spelling: l + ".Sheet", Path: l + ".Sheet"}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{
				{Name: "looped", Description: "Puts A1 on a cycle.", Gives: []string{}, Keeps: []string{}, Owned: true},
			}}},
			Suites: []registry.Suite{{Name: "evaluate", Description: "Runs.", Consumes: sheet, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{}}}, Probe: new(false), Outputs: []registry.Output{}}},
		}
	}
	regs := declareRegs(t, regAt(t, lang.Go, ".", reg(lang.Go)), regAt(t, rust, "sheets", reg(rust)), regAt(t, zig, "zig", reg(zig)))
	hc := func(l, values string) string {
		id := archive.NewTestID("evaluate", l)
		return fmt.Sprintf("-- %s --\npassed\n-- %s --\n%s\n", archive.InputID{}.Out(id, archive.OutcomeFile), archive.InputID{}.Out(id, "values.txt"), values)
	}
	variant := func(l, formula string) string {
		return fmt.Sprintf("-- %s --\n%s\n", archive.PerturbationID("looped", l).In("sheet/A1"), formula)
	}
	files := fstest.MapFS{
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc(lang.Go, "A1 1") + hc(rust, "A1 2") + variant(lang.Go, "=A1") + variant(rust, "=B1"))},
		"testdata/sheet/b.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + hc(lang.Go, "A1 1") + hc(rust, "A1 1") + variant(lang.Go, "=A1") + variant(rust, "=A1"))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	tests := []string{"evaluate/go", "evaluate/rust", "evaluate/zig"}
	want := []view.CrossCheck{{Name: "evaluate", BuiltIn: true, Tests: tests, Files: []string{}, Groups: []view.CrossCheckGroup{{Tests: tests, Inputs: []view.CrossCheckInput{
		{Inputs: []string{"sheet/a", "sheet/a", "sheet/a"}, Standing: "differs", Detail: []string{"values.txt"}, Product: []string{}, Unwritten: []string{"evaluate/zig"}, Marked: []string{}, ByVariant: []string{}},
		{Inputs: []string{"sheet/b", "sheet/b", "sheet/b"}, Standing: "unpaired", Detail: []string{"evaluate/zig"}, Product: []string{}, Unwritten: []string{}, Marked: []string{}, ByVariant: []string{}},
	}}}}}
	if !reflect.DeepEqual(m.CrossChecks, want) {
		t.Errorf("the model's cross-checks\n got %+v\nwant %+v", m.CrossChecks, want)
	}
	looped := func(archive string) []string {
		var out []string
		for _, l := range []string{lang.Go, rust, zig} {
			out = append(out, "sheet/"+archive+"/perturbation/looped/"+l)
		}
		return out
	}
	wantPairs := []view.VariantPair{
		{Inputs: looped("a"), Standing: "differs", Detail: []string{"in/sheet/A1"}, Unwritten: []string{"sheet/a/perturbation/looped/zig"}, Marked: []string{}},
		{Inputs: looped("b"), Standing: "unpaired", Detail: []string{"sheet/b/perturbation/looped/zig"}, Unwritten: []string{}, Marked: []string{}},
	}
	if len(m.Corpora) != 1 || !reflect.DeepEqual(m.Corpora[0].VariantPairs, wantPairs) {
		t.Errorf("the model's corpora %+v, want one, sheet, whose variant pairs are\n%+v", m.Corpora, wantPairs)
	}
}

// TestViewLangChecksMarked: where three languages run a test of one name, and
// list a perturbation of one name, a gap that marks one language's hypercase, or its
// variant, leaves that side out, and the built-in cross-check compares the
// other two, as the root-package check does. Where a gap marks Go's hypercase and
// the other two differ, as on a, the input differs, with Go's test among those
// a gap marks; where they agree, as on b, it agrees; and where the third
// language has no hypercase, as on c, too few are left to compare, so the input is
// exempt. Where a gap marks Go's variant of looped, each pair of looped's
// variants leaves Go's out in the same way, and Go's hypercase on its variant is
// marked by its variant's gap.
func TestViewLangChecksMarked(t *testing.T) {
	const rust, zig = "rust", "zig"
	reg := func(l string) *registry.Registry {
		sheet := registry.TypeName{Spelling: l + ".Sheet", Path: l + ".Sheet"}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{
				{Name: "looped", Description: "Puts A1 on a cycle.", Gives: []string{}, Keeps: []string{}, Owned: true},
			}}},
			Suites: []registry.Suite{{Name: "evaluate", Description: "Runs.", Consumes: sheet, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{}}}, Probe: new(false), Outputs: []registry.Output{}}},
		}
	}
	regs := declareRegs(t, regAt(t, lang.Go, ".", reg(lang.Go)), regAt(t, rust, "sheets", reg(rust)), regAt(t, zig, "zig", reg(zig)))
	// hc is the hypercase of l's evaluate on in that prints values, and
	// variant l's looped's variant, whose A1 is formula, with its hypercase.
	hc := func(in archive.InputID, l, values string) string {
		id := archive.NewTestID("evaluate", l)
		return fmt.Sprintf("-- %s --\npassed\n-- %s --\n%s\n", in.Out(id, archive.OutcomeFile), in.Out(id, "values.txt"), values)
	}
	variant := func(l, formula string) string {
		in := archive.PerturbationID("looped", l)
		return fmt.Sprintf("-- %s --\n%s\n", in.In("sheet/A1"), formula) + hc(in, l, "A1 cycle")
	}
	const gaps = "-- gaps --\nevaluate/go Go's evaluate prints A1 0. Waits on sheets#1.\nperturbation/looped/go * Go's looped makes =A2. Waits on sheets#2.\n"
	base := archive.InputID{}
	files := fstest.MapFS{
		"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + gaps + hc(base, lang.Go, "A1 0") + hc(base, rust, "A1 1") + hc(base, zig, "A1 2") + variant(lang.Go, "=A2") + variant(rust, "=A1") + variant(zig, "=B1"))},
		"testdata/sheet/b.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + gaps + hc(base, lang.Go, "A1 0") + hc(base, rust, "A1 1") + hc(base, zig, "A1 1") + variant(lang.Go, "=A2") + variant(rust, "=A1") + variant(zig, "=A1"))},
		"testdata/sheet/c.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n" + gaps + hc(base, lang.Go, "A1 0") + hc(base, rust, "A1 1") + variant(lang.Go, "=A2") + variant(rust, "=A1"))},
	}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	looped := func(archive string) []string {
		var out []string
		for _, l := range []string{lang.Go, rust, zig} {
			out = append(out, "sheet/"+archive+"/perturbation/looped/"+l)
		}
		return out
	}
	three := func(in string) []string { return []string{in, in, in} }
	tests := []string{"evaluate/go", "evaluate/rust", "evaluate/zig"}
	none, goTest := []string{}, []string{"evaluate/go"}
	want := []view.CrossCheck{{Name: "evaluate", BuiltIn: true, Tests: tests, Files: []string{}, Groups: []view.CrossCheckGroup{{Tests: tests, Inputs: []view.CrossCheckInput{
		{Inputs: three("sheet/a"), Standing: "differs", Detail: []string{"values.txt"}, Product: none, Unwritten: none, Marked: goTest, ByVariant: none},
		{Inputs: looped("a"), Standing: "agrees", Detail: none, Product: none, Unwritten: none, Marked: goTest, ByVariant: goTest},
		{Inputs: three("sheet/b"), Standing: "agrees", Detail: none, Product: none, Unwritten: none, Marked: goTest, ByVariant: none},
		{Inputs: looped("b"), Standing: "agrees", Detail: none, Product: none, Unwritten: none, Marked: goTest, ByVariant: goTest},
		{Inputs: three("sheet/c"), Standing: "exempt", Detail: goTest, Product: none, Unwritten: none, Marked: none, ByVariant: none},
		{Inputs: looped("c"), Standing: "exempt", Detail: goTest, Product: none, Unwritten: none, Marked: none, ByVariant: goTest},
	}}}}}
	if !reflect.DeepEqual(m.CrossChecks, want) {
		t.Errorf("the model's cross-checks\n got %+v\nwant %+v", m.CrossChecks, want)
	}
	goLooped := func(archive string) []string { return looped(archive)[:1] }
	wantPairs := []view.VariantPair{
		{Inputs: looped("a"), Standing: "differs", Detail: []string{"in/sheet/A1"}, Unwritten: none, Marked: goLooped("a")},
		{Inputs: looped("b"), Standing: "agrees", Detail: none, Unwritten: none, Marked: goLooped("b")},
		{Inputs: looped("c"), Standing: "exempt", Detail: goLooped("c"), Unwritten: none, Marked: none},
	}
	if len(m.Corpora) != 1 || !reflect.DeepEqual(m.Corpora[0].VariantPairs, wantPairs) {
		t.Errorf("the model's corpora %+v, want one, sheet, whose variant pairs are\n%+v", m.Corpora, wantPairs)
	}
}

// TestViewPerturbationsByLanguage: where the registries of two languages
// list a perturbation of one name, alike but for its owner, the model has
// the perturbation of each, and writes each with its language and owner,
// so a page finds the perturbation of a variant by its name and language. Each variant of the input that a perturbation of the name
// made, the Go one here, or would make, the Rust one, has its
// perturbation's language.
func TestViewPerturbationsByLanguage(t *testing.T) {
	reg := func(description string) *registry.Registry {
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Perturbations: []registry.Perturbation{
				{Name: "looped", Description: description, Gives: []string{}, Keeps: []string{}, Owned: true},
			}}},
		}
	}
	const rust = "rust"
	regs := declareRegs(t,
		regAt(t, lang.Go, ".", reg("Puts A1 on a cycle.")),
		regAt(t, rust, "sheets", reg("Puts A1 on a cycle.")),
	)
	looped := archive.PerturbationID("looped", lang.Go)
	files := fstest.MapFS{"testdata/sheet/a.txtar": {Data: []byte(fmt.Sprintf("A sheet.\n-- in/sheet/A1 --\n1\n-- %s --\n=A1\n", looped.In("sheet/A1")))}}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	if len(m.Corpora) != 1 {
		t.Fatalf("the model has %d corpora, want 1", len(m.Corpora))
	}
	got, err := json.Marshal(m.Corpora[0].Perturbations)
	if err != nil {
		t.Fatal(err)
	}
	one := `{"name":"looped","lang":%q,"description":[{"text":%q}],"gives":[],"keeps":[],"probe":false,"owner":%q}`
	if want := "[" + fmt.Sprintf(one, lang.Go, "Puts A1 on a cycle.", ".") + "," + fmt.Sprintf(one, rust, "Puts A1 on a cycle.", "sheets") + "]"; string(got) != want {
		t.Errorf("the model writes the perturbations as\n%s\nwant\n%s", got, want)
	}
	var variants []string
	for _, g := range m.Matrix.Rows {
		for _, in := range g.Inputs {
			for _, v := range in.Variants {
				variants = append(variants, fmt.Sprintf("%s %s %q %q, made %t", v.Kind, v.ID, v.Name, v.Lang, !v.Missing))
			}
		}
	}
	if want := []string{
		`base  "" "", made true`,
		`perturbation perturbation/looped/go "looped" "go", made true`,
		`perturbation perturbation/looped/rust "looped" "rust", made false`,
	}; !slices.Equal(variants, want) {
		t.Errorf("the input's variants are\n%s\nwant\n%s", strings.Join(variants, "\n"), strings.Join(want, "\n"))
	}
}

// TestViewVariantGap: a gap that names a perturbation's variant, and no
// test, marks the variant's row with its text, a known gap, as its JSON
// writes it, and no other row; a row no gap marks writes no gap. The row
// is there where the archive has no section of the variant, and a line
// that names a perturbation no registry lists is a problem.
func TestViewVariantGap(t *testing.T) {
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Perturbations: []registry.Perturbation{
			{Name: "looped", Description: "Puts A1 on a cycle.", Gives: []string{}, Keeps: []string{}, Owned: true},
			{Name: "renamed", Description: "Renames A1.", Gives: []string{}, Keeps: []string{}, Owned: true},
		}}},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	const x = "A sheet.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\nperturbation/looped/go * looped declines a sheet of one formula. Waits on sheets#11.\nperturbation/renamed/go * renamed keeps A1. Waits on sheets#12.\nperturbation/spill/go * spill is no perturbation. Waits on sheets#13.\n" +
		"-- perturbation/looped/go/declined --\nthe sheet has one formula\n"
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	var rows []string
	for _, r := range m.Corpora[0].Rows {
		data, err := json.Marshal(r.Gap)
		if err != nil {
			t.Fatal(err)
		}
		rows = append(rows, fmt.Sprintf("%s %s", r.Input, data))
	}
	if want := []string{
		"sheet/x null",
		`sheet/x/perturbation/looped/go [{"text":"looped declines a sheet of one formula. Waits on sheets#11."}]`,
		`sheet/x/perturbation/renamed/go [{"text":"renamed keeps A1. Waits on sheets#12."}]`,
		`sheet/x/perturbation/spill/go [{"text":"spill is no perturbation. Waits on sheets#13."}]`,
	}; !slices.Equal(rows, want) {
		t.Errorf("the rows' gaps are\n%s\nwant\n%s", strings.Join(rows, "\n"), strings.Join(want, "\n"))
	}
	data, err := json.Marshal(m.Corpora[0].Rows[0])
	if err != nil {
		t.Fatal(err)
	}
	if strings.Contains(string(data), `"gap"`) {
		t.Errorf("the base's row writes a gap: %s", data)
	}
	var problems []string
	for _, p := range m.Problems {
		problems = append(problems, p.Where+": "+p.Msg)
	}
	if want := []string{"testdata/sheet/x.txtar, gaps, line 3: the line names perturbation/spill/go, and no format of testdata/sheet/ in a go registry lists a perturbation named spill."}; !slices.Equal(problems, want) {
		t.Errorf("the problems are\n%s\nwant\n%s", strings.Join(problems, "\n"), strings.Join(want, "\n"))
	}
}

// TestViewVariantGapStates: a gap that marks a perturbation's variant is judged
// as the run judges it. It is unrecorded where the archive has none of the
// variant's in/, delete and declined sections (renamed), even where it commits
// a hypercase of the variant (spare). It is closed where the other language's
// variant, which no gap marks, is the same (looped, declined alike by dropped),
// and a known gap where it differs (upper), where the other language commits no
// section of its variant (lone), or where a gap marks the other language's
// variant too, the same as it (both): another marked variant settles nothing.
// Each gap the archive records exempts its variants' pair, whose detail names
// the variants the gaps mark. A gap that marks a variant the archive doesn't
// record marks nothing, as the run judges it, so the pair compares the
// variants: renamed's is unpaired, as Go's variant isn't written, and spare's
// differs in in/sheet/A1, which only the other language's variant commits.
func TestViewVariantGapStates(t *testing.T) {
	reg := func() *registry.Registry {
		var ps []registry.Perturbation
		for _, n := range []string{"both", "dropped", "lone", "looped", "renamed", "spare", "upper"} {
			ps = append(ps, registry.Perturbation{Name: n, Description: "Changes A1.", Gives: []string{}, Keeps: []string{}, Owned: true})
		}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Perturbations: ps}},
		}
	}
	const rust = "rust"
	// calc, a Go suite, commits spare's hypercase.
	goReg := reg()
	goReg.Suites = []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}}
	regs := declareRegs(t, regAt(t, lang.Go, ".", goReg), regAt(t, rust, "sheets", reg()))
	var gaps, sections strings.Builder
	for _, n := range []string{"both", "dropped", "lone", "looped", "renamed", "spare", "upper"} {
		fmt.Fprintf(&gaps, "perturbation/%s/go * %s waits on sheets#11.\n", n, n)
	}
	gaps.WriteString("perturbation/both/rust * both waits on sheets#11.\n")
	for _, s := range [][2]string{
		{"perturbation/both/go/in/sheet/A1", "X\n"}, {"perturbation/both/rust/in/sheet/A1", "X\n"},
		{"perturbation/dropped/go/declined", "the sheet has one formula\n"}, {"perturbation/dropped/rust/declined", "the sheet has one formula\n"},
		{"perturbation/lone/go/in/sheet/A1", "Y\n"},
		{"perturbation/looped/go/in/sheet/A1", "=A1\n"}, {"perturbation/looped/go/delete", "sheet/B1\n"},
		{"perturbation/looped/rust/in/sheet/A1", "=A1\n"}, {"perturbation/looped/rust/delete", "sheet/B1\n"},
		{"perturbation/renamed/rust/in/sheet/A1", "Z\n"},
		{"perturbation/spare/go/out/calc/go/outcome", "passed\n"}, {"perturbation/spare/rust/in/sheet/A1", "W\n"},
		{"perturbation/upper/go/in/sheet/A1", "SIX\n"}, {"perturbation/upper/rust/in/sheet/A1", "SEVEN\n"},
	} {
		fmt.Fprintf(&sections, "-- %s --\n%s", s[0], s[1])
	}
	x := "A sheet.\n-- in/sheet/A1 --\n1\n-- in/sheet/B1 --\n2\n-- gaps --\n" + gaps.String() + sections.String()
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	var rows []string
	for _, r := range m.Corpora[0].Rows {
		if r.Gap != nil {
			rows = append(rows, fmt.Sprintf("%s closed %t, unrecorded %t", r.Input, r.GapClosed, r.GapUnrecorded))
		}
	}
	if want := []string{
		"sheet/x/perturbation/both/go closed false, unrecorded false",
		"sheet/x/perturbation/both/rust closed false, unrecorded false",
		"sheet/x/perturbation/dropped/go closed true, unrecorded false",
		"sheet/x/perturbation/lone/go closed false, unrecorded false",
		"sheet/x/perturbation/looped/go closed true, unrecorded false",
		"sheet/x/perturbation/renamed/go closed false, unrecorded true",
		"sheet/x/perturbation/spare/go closed false, unrecorded true",
		"sheet/x/perturbation/upper/go closed false, unrecorded false",
	}; !slices.Equal(rows, want) {
		t.Errorf("the rows' gaps are\n%s\nwant\n%s", strings.Join(rows, "\n"), strings.Join(want, "\n"))
	}
	var pairs []string
	for _, p := range m.Corpora[0].VariantPairs {
		pairs = append(pairs, p.Standing+" "+strings.Join(p.Detail, ", "))
	}
	if want := []string{
		"exempt sheet/x/perturbation/both/go, sheet/x/perturbation/both/rust",
		"exempt sheet/x/perturbation/dropped/go",
		"exempt sheet/x/perturbation/lone/go",
		"exempt sheet/x/perturbation/looped/go",
		"unpaired sheet/x/perturbation/renamed/go",
		"differs in/sheet/A1",
		"exempt sheet/x/perturbation/upper/go",
	}; !slices.Equal(pairs, want) {
		t.Errorf("the variant pairs are\n%s\nwant\n%s", strings.Join(pairs, "\n"), strings.Join(want, "\n"))
	}
	for _, r := range m.Corpora[0].Rows {
		data, err := json.Marshal(r)
		if err != nil {
			t.Fatal(err)
		}
		if got, want := strings.Contains(string(data), `"gapClosed":true`), r.GapClosed; got != want {
			t.Errorf("%s's JSON writes gapClosed %t, want %t: %s", r.Input, got, want, data)
		}
		if got, want := strings.Contains(string(data), `"gapUnrecorded":true`), r.GapUnrecorded; got != want {
			t.Errorf("%s's JSON writes gapUnrecorded %t, want %t: %s", r.Input, got, want, data)
		}
	}
}

// TestViewTypesByLanguage: the model has one type node for each set of
// types that names the project gives relate, here the directory sheet and
// the morphism parse, which list each language's type as the language
// spells it, with its full path. Every test of the set, in either
// language, consumes or makes the node, and the corpus's type is the node
// of its type in every language.
func TestViewTypesByLanguage(t *testing.T) {
	const rust = "rust"
	reg := func(sheet, parsed registry.TypeName) *registry.Registry {
		sheets, paths := []string{"sheet"}, []registry.Path{{Corpus: "sheet", Morphisms: []string{}}}
		return &registry.Registry{
			Version: registry.Version,
			Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: sheet, Perturbations: []registry.Perturbation{}}},
			Morphisms: []registry.Morphism{{Name: "parse", Description: "Parses.", Input: sheet, Product: parsed, Owned: true,
				Corpora: sheets, Paths: paths, Outputs: []registry.Output{}, ProductFiles: []registry.Output{}}},
			Suites: []registry.Suite{{Name: "evaluate", Description: "Evaluates.", Consumes: parsed, Corpora: sheets,
				Paths: []registry.Path{{Corpus: "sheet", Morphisms: []string{"parse"}}}, Probe: new(false), Outputs: []registry.Output{}}},
		}
	}
	regs := declareRegs(t,
		regAt(t, lang.Go, ".", reg(
			registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"},
			registry.TypeName{Spelling: "*m.Parsed", Path: "*example.com/m.Parsed"})),
		regAt(t, rust, "sheets", reg(
			registry.TypeName{Spelling: "m::Sheet", Path: "m::Sheet"},
			registry.TypeName{Spelling: "Box<m::Parsed>", Path: "alloc::boxed::Box<m::Parsed>"})),
	)
	files := fstest.MapFS{"testdata/sheet/a.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n")}}
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, files, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	m := newModel(s, s.linker())
	got, err := json.Marshal(m.Types)
	if err != nil {
		t.Fatal(err)
	}
	const (
		sheet  = "go:example.com/m.Sheet"
		parsed = "go:*example.com/m.Parsed"
	)
	want := `[{"id":"` + sheet + `","types":[{"lang":"go","spelling":"m.Sheet","path":"example.com/m.Sheet"},{"lang":"rust","spelling":"m::Sheet","path":"m::Sheet"}],"corpus":"sheet","raw":false,"description":[{"text":"A sheet."}],"depth":0,"packages":[".","sheets"]},` +
		`{"id":"` + parsed + `","types":[{"lang":"go","spelling":"*m.Parsed","path":"*example.com/m.Parsed"},{"lang":"rust","spelling":"Box\u003cm::Parsed\u003e","path":"alloc::boxed::Box\u003cm::Parsed\u003e"}],"corpus":"","raw":false,"description":null,"depth":1,"packages":[]}]`
	if string(got) != want {
		t.Errorf("the model's types are\n%s\nwant\n%s", got, want)
	}
	var tests []string
	for _, c := range m.Tests {
		tests = append(tests, fmt.Sprintf("%s consumes %q, from %q to %q", c.Name, c.Consumes, c.From, c.To))
	}
	if want := []string{
		`evaluate/go consumes "` + parsed + `", from "" to ""`,
		`evaluate/rust consumes "` + parsed + `", from "" to ""`,
		`parse/go consumes "", from "` + sheet + `" to "` + parsed + `"`,
		`parse/rust consumes "", from "` + sheet + `" to "` + parsed + `"`,
	}; !slices.Equal(tests, want) {
		t.Errorf("the model's tests are\n%s\nwant\n%s", strings.Join(tests, "\n"), strings.Join(want, "\n"))
	}
	if len(m.Corpora) != 1 || m.Corpora[0].Type != sheet {
		t.Errorf("the model's corpora are %+v, want sheet, of the type %s", m.Corpora, sheet)
	}
}

// TestSnapshotNoProbe: a test skips nothing where a registry claims it
// with no probe, as a morphism or as a suite whose registry records none,
// or where it is a morphism no registry owns; not where the claim has a
// probe, or no registry declares it.
func TestSnapshotNoProbe(t *testing.T) {
	s := &snapshot{
		tests: map[archive.TestID]*aTest{
			archive.NewTestID("morphism", lang.Go): {noProbe: true},
			archive.NewTestID("probed", lang.Go):   {},
		},
		usedMorphisms: map[archive.TestID]bool{archive.NewTestID("used", lang.Go): true},
	}
	for name, want := range map[string]bool{"morphism": true, "probed": false, "used": true, "nobody": false} {
		if got := s.noProbe(archive.NewTestID(name, lang.Go)); got != want {
			t.Errorf("noProbe(%q) = %v, want %v", name, got, want)
		}
	}
	skipped := &hypercaseAt{known: true, outcome: archive.Outcome{State: archive.Skipped}}
	if !s.runs(hypercaseKey{test: archive.NewTestID("morphism", lang.Go)}, skipped) || s.runs(hypercaseKey{test: archive.NewTestID("probed", lang.Go)}, skipped) {
		t.Error("a skipped hypercase runs in a test that skips nothing alone")
	}
}

// TestNoProbeAgrees: the loader's rule of which tests skip nothing, which
// decides the files and inputs maps of a skipped hypercase, and the model's,
// Test.NoProbe, which decides whether the run fails it as a hypercase, agree on
// every test, over registries that declare it as an owned morphism, one
// another package uses too, a morphism packages only use, and a suite
// with a probe and one with none.
func TestNoProbeAgrees(t *testing.T) {
	sheet := []string{"sheet"}
	paths := []registry.Path{{Corpus: "sheet"}}
	morphism := func(name string, owned bool) registry.Morphism {
		return registry.Morphism{Name: name, Description: "Morphisms.", Input: registry.TypeName{Spelling: "a.In", Path: "a.In"}, Product: registry.TypeName{Spelling: "a.Out", Path: "a.Out"}, Owned: owned, Corpora: sheet, Paths: paths}
	}
	suite := func(name string, probe *bool) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.In", Path: "a.In"}, Corpora: sheet, Paths: paths, Probe: probe}
	}
	a := &registry.Registry{
		Version:   registry.Version,
		Formats:   []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.In", Path: "a.In"}}},
		Morphisms: []registry.Morphism{morphism("owned", true), morphism("used", false), morphism("ownedused", true), morphism("usedtwice", false)},
		Suites:    []registry.Suite{suite("probed", new(true)), suite("unprobed", new(false))},
	}
	b := &registry.Registry{
		Version:   registry.Version,
		Formats:   []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.In", Path: "a.In"}}},
		Morphisms: []registry.Morphism{morphism("ownedused", false), morphism("usedtwice", false)},
	}
	regs := declare(t, map[string]*registry.Registry{"a": a, "b": b})
	tree := fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte("A sheet.\n-- in/sheet/A1 --\n1\n")}}
	s, err := loadHarnessed(t, command, true, Rev{Name: "a"}, tree, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	tests, _ := viewTests(s, regs, func(string) view.Text { return nil })
	want := map[string]bool{
		"owned": true, "used": true, "ownedused": true, "usedtwice": true, "unprobed": true,
		"probed": false,
	}
	if len(tests) != len(want) {
		t.Fatalf("the tests are %v, want %v", slices.SortedFunc(maps.Keys(tests), archive.TestID.Compare), slices.Sorted(maps.Keys(want)))
	}
	for id, c := range tests {
		if id.Lang() != lang.Go {
			t.Errorf("%s: the test's language is %q, not that of the registries, %q", id, id.Lang(), lang.Go)
		}
		if c.NoProbe() != s.noProbe(id) || c.NoProbe() != want[id.Name()] {
			t.Errorf("%s: the model's NoProbe is %v and the loader's %v, want %v", id, c.NoProbe(), s.noProbe(id), want[id.Name()])
		}
	}
}

// TestViewClosedGap: a gap on a hypercase whose test passed is closed,
// which the run fails until the gap is removed, so the hypercase
// is closed, fails and is no known gap, and its Case is marked failed; so does
// a hypercase that says skipped under a test with no probe,
// which the run runs, with a gap or without, though it isn't
// closed; a gap on a hypercase whose test failed makes it a known gap.
// The report's matrix has the same known gaps.
func TestViewClosedGap(t *testing.T) {
	sheet := []string{"sheet"}
	suite := func(name string) registry.Suite {
		return registry.Suite{Name: name, Description: "Runs.", Consumes: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Corpora: sheet, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(true)}
	}
	lint := suite("lint")
	lint.Probe = new(false)
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
		Suites:  []registry.Suite{suite("calc"), suite("evaluate"), lint},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	const x = "A sheet.\n-- in/sheet/A1 --\n1\n" +
		"-- gaps --\ncalc/go calc should fail here\nevaluate/go evaluate is wrong\nlint/go lint has no probe\n" +
		"-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n" +
		"-- out/evaluate/go/failure --\nwrong\n-- out/evaluate/go/inputs --\n-- out/evaluate/go/outcome --\nfailed\n" +
		"-- out/lint/go/outcome --\nskipped nothing to check\n"
	s, err := loadHarnessed(t, viewCommand, false, Rev{Name: "a"}, fstest.MapFS{"testdata/sheet/x.txtar": {Data: []byte(x)}}, atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	links := s.linker()
	m := newModel(s, links)
	want := map[string][3]bool{"calc/go": {true, false, true}, "evaluate/go": {false, true, false}, "lint/go": {true, false, false}} // fails, known gap, closed
	for _, c := range m.Corpora[0].Rows[0].Hypercases {
		if w := want[c.Test]; c.Fails != w[0] || c.KnownGap != w[1] || c.Closed != w[2] {
			t.Errorf("%s: fails %v, known gap %v, closed %v; want %v, %v, %v", c.Test, c.Fails, c.KnownGap, c.Closed, w[0], w[1], w[2])
		}
	}
	for _, c := range matrices(s, nil, s.flaws, links)[0].Rows[0].Hypercases {
		if c.KnownGap != want[c.Test][1] {
			t.Errorf("%s: the report's matrix has it a known gap %v, want %v", c.Test, c.KnownGap, want[c.Test][1])
		}
	}
	marks := map[string]string{}
	for _, g := range view.NewMatrix(m).Rows {
		for _, in := range g.Inputs {
			for _, h := range in.Cases {
				marks[h.Test] = h.Mark
			}
		}
	}
	if want := map[string]string{"calc/go": view.MarkFailed, "evaluate/go": view.MarkGap, "lint/go": view.MarkFailed}; !maps.Equal(marks, want) {
		t.Errorf("the hypercases' marks are %v, want %v", marks, want)
	}
}

// TestViewBaseLinks: given a base, the base's model links its text with
// the base's issue link patterns, not the head's, so a gap that
// changed links as each revision's patterns say; and a base's pattern
// that isn't a regular expression is a problem among the base's, which
// the head, without it, doesn't have. The description of a corpus check
// only the base has is linked by the head's patterns, which #123 records.
func TestViewBaseLinks(t *testing.T) {
	rev := func(links []registry.IssueLink, gap string, checks ...registry.Check) map[string]string {
		reg := registry.Registry{
			RootPackage: true, IssueLinks: links, Checks: checks,
			Suites: []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
		}
		harness := registry.DirOf(lang.Go, introot.TopDir())
		files := map[string]string{
			"go.mod":                              "module example.com/m\n\ngo 1.27\n",
			"m_test.go":                           "package m\n",
			rootRegistry:                          string(atRoot(reg).Marshal()),
			"testdata/sheet/x.txtar":              "A sheet.\n-- in/sheet/A1 --\n1\n-- gaps --\ncalc/go " + gap + "\n",
			harness + "/sheet/x/out/calc/failure": "wrong\n",
			harness + "/sheet/x/out/calc/inputs":  "",
			harness + "/sheet/x/out/calc/outcome": "failed\n",
		}
		for _, c := range checks {
			files[registry.FindingsOf(lang.Go, introot.TopDir())+"/"+c.Name+".txt"] = "x\n"
		}
		return files
	}
	g := gittest.New(t)
	g.Write(rev([]registry.IssueLink{{Pattern: `base#(\d+)`, URL: "https://example.com/base/$1"}, {Pattern: "(", URL: "https://example.com/bad"}}, "calc should pass, base#4",
		registry.Check{Name: "codes", Description: "Lists the codes, as base#3 asks."}))
	g.Commit("the base")
	g.Remove(registry.FindingsOf(lang.Go, introot.TopDir()))
	g.Write(rev([]registry.IssueLink{{Pattern: `head#(\d+)`, URL: "https://example.com/head/$1"}}, "calc should pass, head#5"))
	m, err := BuildView(ViewOptions{Dir: g.Dir, Env: gittest.Env(), Base: "HEAD"})
	if err != nil {
		t.Fatal(err)
	}
	var mc *view.MemberChange
	for _, h := range m.Changes.Cases {
		for i := range h.Members {
			if h.Test == "calc/go" {
				mc = &h.Members[i]
			}
		}
	}
	if mc == nil {
		t.Fatalf("x × calc has no change, and the test needs its gap's: %+v", m.Changes.Cases)
	}
	if want := (view.Text{{Text: "calc should pass, "}, {Text: "base#4", URL: "https://example.com/base/4"}}); !slices.Equal(mc.FromGap, want) {
		t.Errorf("the base's gap is %+v, want it linked by the base's pattern, %+v", mc.FromGap, want)
	}
	if want := (view.Text{{Text: "calc should pass, "}, {Text: "head#5", URL: "https://example.com/head/5"}}); !slices.Equal(mc.ToGap, want) {
		t.Errorf("the head's gap is %+v, want it linked by the head's pattern, %+v", mc.ToGap, want)
	}
	bad := func(ps []view.Problem) bool {
		return slices.ContainsFunc(ps, func(p view.Problem) bool {
			return strings.Contains(p.Msg, `the issue link pattern "(", which is not a regular expression`)
		})
	}
	if !bad(m.Changes.Problems) || bad(m.Problems) {
		t.Errorf("the base's problems are %+v, and the head's %+v; want the base's bad pattern among the base's alone", m.Changes.Problems, m.Problems)
	}
	// Today's: the base's check is described in plain text, where the
	// base's pattern would link base#3 (#123).
	if f := m.Changes.Findings; len(f) != 1 || !slices.Equal(f[0].Description, view.Text{{Text: "Lists the codes, as base#3 asks."}}) {
		t.Errorf("the findings changes are %+v, want today's one, of codes, its description in plain text", f)
	}
}

// TestUnreadableAdvice: a registry of a newer version than this hypercase
// reads, in the working tree, is read by the hypercase its module
// requires; at a commit, by the commit's. go run gives either, run as the
// command was, with no workspace's go.work to pick another.
func TestUnreadableAdvice(t *testing.T) {
	newer := &registry.VersionError{Version: registry.Version + 1}
	for _, tt := range []struct {
		rev  Rev
		want string
	}{
		{Rev{Name: WorkingTree}, "Run the view with the hypercase its module requires, which reads it: run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off."},
		{Rev{Name: "HEAD", Commit: "c0ffee"}, "Run the view from HEAD's hypercase, which reads it: in a checkout of HEAD, run the same command as go run github.com/sdboyer/hypercase/cmd/hypercase, with GOWORK=off."},
	} {
		err := unreadable(viewCommand, "step11/testdata/hypercase/go/..json", tt.rev, newer)
		if _, advice, _ := strings.Cut(err.Error(), "\n"); advice != tt.want {
			t.Errorf("at %s: the advice is %q, want %q", tt.rev.Name, advice, tt.want)
		}
	}
}

// TestViewWorkTreeLinks: without a revision, the view reads the working
// tree as it reads a commit's tree, following no symbolic link, so a clean
// checkout's links read as its commit's do (#123): a registry that is a
// link fails the view with the same error, and a corpus whose directory
// is a link has no archive.
func TestViewWorkTreeLinks(t *testing.T) {
	reg := registry.Registry{
		RootPackage: true,
		Suites:      []registry.Suite{{Name: "calc", Description: "Runs calc.", Consumes: rawInput, Corpora: []string{"sheet"}, Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false)}},
	}
	const x = "A sheet.\n-- in/sheet/A1 --\n1\n-- out/calc/go/inputs --\n-- out/calc/go/outcome --\npassed\n"
	const mod = "module example.com/m\n\ngo 1.27\n"
	for _, c := range []struct {
		name  string
		files map[string]string
		link  [2]string // the link, and its target
	}{
		{"registry", map[string]string{"go.mod": mod, "m_test.go": "package m\n", "shared/..json": string(atRoot(reg).Marshal()), "testdata/sheet/x.txtar": x},
			[2]string{rootRegistry, "../../../shared/..json"}},
		{"corpus", map[string]string{"go.mod": mod, "m_test.go": "package m\n", rootRegistry: string(atRoot(reg).Marshal()), "shared/x.txtar": x},
			[2]string{"testdata/sheet", "../shared"}},
	} {
		t.Run(c.name, func(t *testing.T) {
			g := gittest.New(t)
			g.Write(c.files)
			link := filepath.Join(g.Dir, filepath.FromSlash(c.link[0]))
			if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
				t.Fatal(err)
			}
			if err := os.Symlink(c.link[1], link); err != nil {
				t.Skipf("no symbolic links here: %v", err)
			}
			g.Commit("a link")
			// read gives the model's JSON, less its revision, or the error,
			// less the revision's name.
			read := func(rev, name string) string {
				m, err := BuildView(ViewOptions{Dir: g.Dir, Env: gittest.Env(), Rev: rev})
				if err != nil {
					return strings.ReplaceAll(err.Error(), name, "<rev>")
				}
				m.Rev = view.Rev{}
				data, err := json.Marshal(m)
				if err != nil {
					t.Fatal(err)
				}
				return string(data)
			}
			if work, head := read("", WorkingTree), read("HEAD", "HEAD"); work != head {
				t.Errorf("the working tree reads\n%s\nand HEAD\n%s", work, head)
			}
		})
	}
}

// TestViewUnreadableDir: the view of the working tree reads one directory
// of registries, the repository's testdata/hypercase/, and walks no tree,
// so an untracked directory it can't read, which a commit's tree doesn't
// have, fails it no more than it fails the view of the commit.
func TestViewUnreadableDir(t *testing.T) {
	reg := registry.Registry{RootPackage: true}
	g := gittest.New(t)
	g.Write(map[string]string{"go.mod": "module example.com/m\n\ngo 1.27\n", "m_test.go": "package m\n", rootRegistry: string(atRoot(reg).Marshal())})
	g.Commit("a module")
	locked := filepath.Join(g.Dir, "scratch")
	if err := os.Mkdir(locked, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(locked, 0o755) })
	if _, err := os.ReadDir(locked); err == nil {
		t.Skip("a directory with no permissions reads here, as it does for root, so no walk fails on it")
	}
	if _, err := BuildView(ViewOptions{Dir: g.Dir, Env: gittest.Env(), Rev: "HEAD"}); err != nil {
		t.Fatalf("the view of HEAD: %v", err)
	}
	if _, err := BuildView(ViewOptions{Dir: g.Dir, Env: gittest.Env()}); err != nil {
		t.Errorf("the view of the working tree: %v", err)
	}
}

// TestLoadCorpusFile: a file that isn't a directory where a corpus's
// directory would be, in a harness directory of the working tree the view
// reads, gives the archive no members, and the view lists it as a file a
// harness directory has no place for, though subtree.Read refuses it.
func TestLoadCorpusFile(t *testing.T) {
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}}},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	file := registry.DirOf(lang.Go, introot.TopDir()) + "/sheet"
	top := t.TempDir()
	for p, data := range map[string]string{
		"testdata/sheet/x.txtar": "A sheet.\n-- in/sheet/A1 --\n1\n",
		file:                     "passed\n",
	} {
		p = filepath.Join(top, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	s, err := load(viewCommand, false, Rev{Name: "a"}, gitfs.WorkTree(top), atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	var problems []string
	for _, p := range s.problems {
		problems = append(problems, p.Where+": "+p.Msg)
	}
	if want := []string{file + ": a harness directory has no place for it, so the view leaves it out. Delete it, or run hypercase strip, which removes it."}; !slices.Equal(problems, want) {
		t.Errorf("the problems are\n%s\nwant\n%s", strings.Join(problems, "\n"), strings.Join(want, "\n"))
	}
}

// TestLoadDeclinedNotUTF8: a perturbation's declined member whose bytes
// aren't UTF-8, in the packed file of the package that owns the
// perturbation, is a member the view leaves out, and it says why: a
// declined member says in text why the perturbation declines the base.
func TestLoadDeclinedNotUTF8(t *testing.T) {
	reg := &registry.Registry{
		Version: registry.Version,
		Formats: []registry.Format{{Dir: "sheet", Description: "A sheet.", Type: registry.TypeName{Spelling: "a.Sheet", Path: "a.Sheet"}, Perturbations: []registry.Perturbation{
			{Name: "looped", Description: "Makes A1 refer to itself.", Owned: true},
		}}},
	}
	regs := declare(t, map[string]*registry.Registry{".": reg})
	file := registry.DirOf(lang.Go, introot.TopDir()) + "/" + subtree.PackedFile("sheet", "x")
	packed, err := subtree.Pack(map[string][]byte{"perturbation/looped/declined": []byte("\xff\n")})
	if err != nil {
		t.Fatal(err)
	}
	top := t.TempDir()
	for p, data := range map[string]string{
		"testdata/sheet/x.txtar": "A sheet.\n-- in/sheet/A1 --\n1\n",
		file:                     string(packed),
	} {
		p = filepath.Join(top, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, []byte(data), 0o644); err != nil {
			t.Fatal(err)
		}
	}
	s, err := load(viewCommand, false, Rev{Name: "a"}, gitfs.WorkTree(top), atModuleRoot, regs)
	if err != nil {
		t.Fatal(err)
	}
	var problems []string
	for _, p := range s.problems {
		problems = append(problems, p.Where+": "+p.Msg)
	}
	if want := []string{file + "/perturbation/looped/declined: its bytes aren't UTF-8, and a perturbation's declined member says, in text, why the perturbation declines the base, so the view leaves it out. Delete it, or run hypercase strip, which removes it."}; !slices.Equal(problems, want) {
		t.Errorf("the problems are\n%s\nwant\n%s", strings.Join(problems, "\n"), strings.Join(want, "\n"))
	}
}
