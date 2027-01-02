package hypercase_test

import (
	"bufio"
	"bytes"
	"encoding/json"
	"errors"
	"fmt"
	"go/ast"
	"go/importer"
	"go/parser"
	"go/token"
	"go/types"
	"io"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"reflect"
	"runtime"
	"slices"
	"strconv"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/revmap"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// TestClosings: every closing a run gives says what the update then does.
// Each grid takes a fixture whose archive one update has written, and runs
// scenarios on it: an edit of what a morphism or the hypercase makes now (the
// code's side, F) crossed with an edit of what the archive commits for a
// file morphism, a perturbation's variant or a hypercase (the committed side,
// C). The hand-picked grids, closingGrids, each take one fixture's chain of
// morphisms and its packages. The topology grids, topologyGrids, take
// every chain of up to maxChain morphisms, file morphisms or stages, with
// each assignment of its morphisms and its suite to two packages that
// topologies keeps, and every way the hand-picked grids make one morphism
// on the chain fail, crossed with each edit of what the archive commits
// that they make; and, in perturbationGrid, one chain with a perturbation's
// variant, on which the perturbation makes the stage before the file
// morphism fail. Each scenario runs a normal run, then an update, of each
// of the grid's packages, as go test ./... runs them, in children that
// record each hypercase's fate and files and whether its test failed, each run
// of a morphism's function, and each note's closing and what it claims, in
// both runs. A packed grid's scenarios, every topology grid's but
// perturbationGrid's, are variants of one archive, which each run reads at
// once. Where a note is of a known gap with hypercases past it, or its closing
// claims what normal runs after the update do, the scenario runs one. Then
// every note's closing must hold:
//
//   - In a normal run, a default closing, the note's own, only where the
//     update does with the hypercase what the normal run does: its fate, its
//     files and its product are the normal run's, and it writes them or
//     doesn't alike.
//   - In a normal run, a staged closing, which says what the update does,
//     only where the update does otherwise, with the fate the update then
//     has, in words that name it: it runs the hypercase, on another value than
//     the normal run's or not, stops the input before it at the morphism
//     that fails, writes nothing for it past a morphism whose hypercase it
//     writes nothing for, skips it for the probe's reason, or fails it with
//     the probe's fault.
//   - In a normal run, a closing that says the package can't tell only in a
//     package that doesn't own a file morphism on the hypercase's path, where
//     every closing of such a hypercase says so.
//   - Each of its claims, which give every sentence it says of the update,
//     holds of what the update did (claimChecks): the outcome it writes, a
//     file it writes, removes or leaves in place, nothing for the hypercase, the
//     morphism it reruns, the hypercases past a known gap's morphism that then
//     fail, a variant's inputs it writes, rewrites or removes. An update's
//     own notes close on their defaults, and each claim one of them makes
//     is checked as a normal run's is.
//   - A note of a variant about no one hypercase closes on its default.
//   - No note's body mentions the update, which is its closing's to name:
//     not the update command, its variable, or the word "update", in any
//     case. This reads only the bodies the grids' fixtures give, which are
//     made for the grids, and it would fail a body that quotes what a
//     corpus holds where that holds the word: TestOneClosing checks the
//     constants that make every body.
//
// In each run, a hypercase's test fails just where the run gives notes of the
// hypercase. What each update record says it wrote is checked against the
// archive after the update, and what it didn't write is unchanged. The
// grids together must reach every pair of a note's kind and the form of its
// closing that a note can give (closingPairs), every field of a closing's
// claims, set in some note and unset in another, and a closing in which the
// update stages a perturbation's variant on what the perturbation makes and
// the input stops at a morphism before every file morphism on the hypercase's
// path, where the closing names no file morphism.
func TestClosings(t *testing.T) {
	t.Parallel()
	kinds := hypercase.NoteKinds(t)
	pairs := closingPairs(t, kinds)
	fields := claimFields()
	var mu sync.Mutex
	reached := map[closingPair]string{} // each pair, and the scenario first by name that reached it
	count := map[closingPair]int{}      // how many notes give each pair
	set, unset := map[string]string{}, map[string]string{}
	var restaged string // the scenario first by name whose notes reach restaged
	total, ran := 0, 0
	first := func(m map[string]string, k, name string) {
		if was, ok := m[k]; !ok || name < was {
			m[k] = name
		}
	}
	record := func(name string, got reach) {
		mu.Lock()
		defer mu.Unlock()
		ran++
		for _, p := range got.pairs {
			count[p]++
			if first, ok := reached[p]; !ok || name < first {
				reached[p] = name
			}
		}
		for f := range got.set {
			first(set, f, name)
		}
		for f := range got.unset {
			first(unset, f, name)
		}
		if got.restaged && (restaged == "" || name < restaged) {
			restaged = name
		}
	}
	t.Run("grid", func(t *testing.T) {
		for _, g := range slices.Concat(closingGrids(), topologyGrids()) {
			total += len(g.scenarios)
			t.Run(g.name, func(t *testing.T) {
				t.Parallel()
				s := g.clean(t)
				if g.packed {
					for name, got := range g.runPacked(t, s, kinds) {
						record(g.name+"/"+name, got)
					}
					return
				}
				clean := s.snapshot()
				for _, sc := range g.scenarios {
					t.Run(sc.name, func(t *testing.T) {
						t.Parallel()
						record(g.name+"/"+sc.name, g.run(t, clean, sc, kinds))
					})
				}
			})
		}
	})
	var b strings.Builder
	for _, p := range slices.SortedFunc(maps.Keys(count), comparePairs) {
		fmt.Fprintf(&b, "\n%s %s: %d, first in %s", p.kind, p.form, count[p], reached[p])
	}
	t.Logf("the notes the %d scenarios give, by kind and closing:%s", ran, b.String())
	b.Reset()
	for _, f := range fields {
		fmt.Fprintf(&b, "\n%s: first set in %s", f, set[f])
	}
	t.Logf("the fields of the claims their closings make:%s", b.String())
	if ran < total {
		t.Logf("%d of the grids' %d scenarios ran, so the pairs and the claims they reach aren't checked.", ran, total)
		return
	}
	for _, p := range pairs {
		if _, ok := reached[p]; !ok {
			t.Errorf("no scenario gives a note of kind %s a closing of the form %s.\nAdd a scenario that does to a grid in closingGrids, or, if no note can, exclude the pair in closingPairs, saying why.", p.kind, p.form)
		}
	}
	for _, p := range slices.SortedFunc(maps.Keys(reached), comparePairs) {
		if !slices.Contains(pairs, p) {
			t.Errorf("%s gives a note of kind %s a closing of the form %s, which closingPairs says no note can.", reached[p], p.kind, p.form)
		}
	}
	for _, f := range fields {
		if _, ok := set[f]; !ok {
			t.Errorf("no scenario gives a note whose closing claims %s, so no check of it runs.\nAdd a scenario that does to a grid in closingGrids.", f)
		}
		if _, ok := unset[f]; !ok {
			t.Errorf("every note the scenarios give claims %s, so none shows a closing without it.\nAdd a scenario whose note doesn't to a grid in closingGrids.", f)
		}
	}
	if restaged == "" {
		t.Errorf("no scenario gives a closing in which the update stages a perturbation's variant on what the perturbation makes, and the input stops at a morphism before every file morphism on the hypercase's path.\nAdd a scenario that does to perturbationGrid.")
	} else {
		t.Logf("the update stages a perturbation's variant, and the input stops at a morphism before every file morphism on a hypercase's path, first in %s", restaged)
	}
}

// claimFields are the names of the fields of a closing's claims.
func claimFields() []string {
	var out []string
	for f := range reflect.TypeFor[hypercase.Claims]().Fields() {
		out = append(out, f.Name)
	}
	return out
}

// A closingPair is a note's kind, and the form of its closing: default,
// cantTell, or, for a staged closing, the first word of the update's fate,
// as fateWords words it, and runs-another for a fate of runs on another
// value than the normal run's, which ran the hypercase on one.
type closingPair struct{ kind, form string }

func comparePairs(a, b closingPair) int {
	return strings.Compare(a.kind+" "+a.form, b.kind+" "+b.form)
}

// closingPairs are the pairs a note can give: each kind the package
// declares, as NoteKinds names them, with each form, but those an
// exclusion takes out, each saying why no note gives them. The staged
// forms are the words fateWords begins a fate with, which the type checker
// finds. It fails on an exclusion of a kind or a form that is none.
func closingPairs(t *testing.T, kinds map[int]string) []closingPair {
	t.Helper()
	verbs := hypercase.FateVerbs(t)
	forms := slices.Concat([]string{"default", "cantTell", "runs-another"}, verbs)
	var staged []string
	for _, f := range forms {
		if f != "default" {
			staged = append(staged, f)
		}
	}
	exclusions := []struct {
		kind  string
		forms []string
		why   string
	}{
		{"fault", []string{"runs"}, "a fault is of a hypercase the normal run ran on a value, which the update doesn't run as a hypercase that ran nothing"},
		{"file", []string{"runs"}, "a file is one the normal run's run of the hypercase made, so the hypercase ran on a value"},
		{"knownGap", []string{"runs"}, "a known gap's note is of its run on a value, or its committed files, which a hypercase that ran nothing has none of"},
		{"closed", []string{"runs"}, "a closed gap's note is of a hypercase whose test ran on a value and passed, which the update doesn't run as a hypercase that ran nothing"},
		{"gap", []string{"runs-another"}, "a gap's note is of a hypercase that ran nothing, which the update never runs on another value"},
		{"probeFault", []string{"runs-another"}, "a probe's fault is of a hypercase that ran nothing, which the update never runs on another value"},
		{"productOrphan", []string{"skipped", "panicked", "fault"}, "a file morphism's product is a morphism's, which has no probe to skip it or fail it"},
		{"inputs", staged, "a note of a variant's inputs is about no one hypercase, so it closes on its default"},
		{"variantsGap", staged, "a variant/* line that marks no hypercase is about no one hypercase, so it closes on its default"},
	}
	names := slices.Sorted(maps.Values(kinds))
	out := map[string][]string{}
	for _, e := range exclusions {
		if !slices.Contains(names, e.kind) {
			t.Errorf("closingPairs excludes forms of the kind %s, which is no kind of note's: %v", e.kind, names)
		}
		for _, f := range e.forms {
			if !slices.Contains(forms, f) {
				t.Errorf("closingPairs excludes the form %s of %s notes, which is no form of a closing's: %v", f, e.kind, forms)
			}
		}
		if strings.TrimSpace(e.why) == "" {
			t.Errorf("closingPairs excludes %v of %s notes, and says no reason", e.forms, e.kind)
		}
		out[e.kind] = append(out[e.kind], e.forms...)
	}
	var ps []closingPair
	for _, kind := range names {
		for _, form := range forms {
			if !slices.Contains(out[kind], form) {
				ps = append(ps, closingPair{kind, form})
			}
		}
	}
	return ps
}

// A gridEdit is one side of a scenario: an edit of the grid's archive.
type gridEdit struct {
	name string
	fn   func(a *archive.Archive)
}

// A gridScenario is an edit of the archive, made of edits of each side.
type gridScenario struct {
	name  string
	edits []gridEdit
}

// cross is every scenario of one edit from each list, in order.
func cross(lists ...[]gridEdit) []gridScenario {
	scs := []gridScenario{{}}
	for _, l := range lists {
		var next []gridScenario
		for _, sc := range scs {
			for _, e := range l {
				next = append(next, gridScenario{
					name:  strings.TrimPrefix(sc.name+" + "+e.name, " + "),
					edits: append(slices.Clone(sc.edits), e),
				})
			}
		}
		scs = next
	}
	return scs
}

// editsOf returns the edits of a list whose names start with each prefix and
// a space, in the order given.
func editsOf(l []gridEdit, prefixes ...string) []gridEdit {
	var out []gridEdit
	for _, p := range prefixes {
		i := slices.IndexFunc(l, func(e gridEdit) bool { return strings.HasPrefix(e.name, p+" ") })
		if i < 0 {
			panic("no edit " + p)
		}
		out = append(out, l[i])
	}
	return out
}

func seq(fns ...func(a *archive.Archive)) func(a *archive.Archive) {
	return func(a *archive.Archive) {
		for _, f := range fns {
			f(a)
		}
	}
}

// A gap marks a test's hypercase of a grid's base in the
// grid's prep, before the first update, which writes the hypercase, a known
// gap: its test fails on the base, through the fail-on instruction at the
// section at, whose text a file the test reads contains. The instruction
// goes before the first section whose name starts with before. A variant
// that changes what the text is found in passes the test.
type gap struct{ test, at, text, before string }

// prep returns the grid's prep that marks the hypercase, in archive, after
// first, if it isn't nil.
func (gp gap) prep(archive string, first func(*sandbox)) func(*sandbox) {
	return func(s *sandbox) {
		if first != nil {
			first(s)
		}
		s.edit(archive, "mark "+gp.test+"'s hypercase, whose test fails on the base", seq(
			insert("gaps", fmt.Sprintf("%s The importer reads quoted fields. Waits on sheets#9.\n", goTest(gp.test)), "in/"),
			insert(gp.at, gp.text+"\n", gp.before)))
	}
}

// A closingGrid is a fixture, the packages that run over it, and the
// scenarios run on its archive. A packed grid's scenarios are hand-written
// variants of its archive, which its prep writes and the first update
// writes the hypercases of, each named for its scenario and then edited by it,
// so that each run reads them all at once, and each update writes the
// archive once: an update's every write of an archive syncs it to disk.
type closingGrid struct {
	name, fixture string
	remove        []string          // the fixture's archives left out
	prep          func(s *sandbox)  // what is done before the first update
	archive       string            // the archive the scenarios edit
	pkgs          []childRun        // the packages, as go test ./... runs them
	unowned       map[string]string // in a package that doesn't own a file morphism: each test past it, "<pkg> <test>", and the morphism
	scenarios     []gridScenario
	packed        bool
}

// clean is the fixture, written by one update, in a sandbox of its own.
func (g closingGrid) clean(t *testing.T) *sandbox {
	s := newSandbox(t, g.fixture)
	for _, p := range g.remove {
		s.remove(p, "leave the grid's archive")
	}
	if g.prep != nil {
		g.prep(s)
	}
	for i, r := range g.runAll(s, true, "") {
		if !r.ok() {
			t.Fatalf("the first update of %s failed:\n%s", g.pkgs[i].pkg, s.shown(r))
		}
	}
	return s
}

// runAll runs each package at once, as go test ./... runs them, each
// recording what it observes to observe, then its index, if observe isn't
// "". What each child wrote is left as it wrote it, for the caller to
// show on a failure: the grids read the records, and a packed grid's
// children write a line for each of its scenarios' hypercases.
func (g closingGrid) runAll(s *sandbox, update bool, observe string) []rawResult {
	results := make([]rawResult, len(g.pkgs))
	var wg sync.WaitGroup
	for i, c := range g.pkgs {
		wg.Add(1)
		go func() {
			defer wg.Done()
			c.update = update
			env := c.env()
			if observe != "" {
				env = append(env, fmt.Sprintf("%s=%s-%d.jsonl", observeEnv, observe, i))
			}
			results[i] = s.execRaw(c.pkg, c.registration, env)
		}()
	}
	wg.Wait()
	return results
}

// What a scenario's notes reach: the pairs of a normal run's notes, and the
// fields of the claims some note sets, and some note leaves unset, and
// whether a normal run's closing says the update stages a perturbation's
// variant on what the perturbation makes and the input stops at a
// morphism before every file morphism on the hypercase's path, where it names
// no file morphism: restaged.
type reach struct {
	pairs      []closingPair
	set, unset map[string]bool
	restaged   bool
}

// run runs one scenario, and the runs after it that its closings' claims
// need, judges it, and returns what its notes reach.
func (g closingGrid) run(t *testing.T, clean map[string][]byte, sc gridScenario, kinds map[int]string) reach {
	s := newSandbox(t, "empty")
	for _, p := range slices.Sorted(maps.Keys(clean)) {
		s.write(p, clean[p], "the clean fixture")
	}
	for _, e := range sc.edits {
		s.edit(g.archive, e.name, e.fn)
	}
	before := index(s.merged(g.archive))
	dir := t.TempDir()
	var logs childLogs
	runs := func(name string, update bool) []hypercase.Observed {
		rs := g.runAll(s, update, filepath.Join(dir, name))
		var obs []hypercase.Observed
		for i, r := range rs {
			logs = append(logs, childLog{name, g.pkgs[i].registration, r})
			obs = append(obs, readObserved(t, filepath.Join(dir, fmt.Sprintf("%s-%d.jsonl", name, i)))...)
		}
		return obs
	}
	j := &judge{g: g, t: t, kinds: kinds, before: before}
	j.normal = runs("normal", false)
	j.update = runs("update", true)
	j.u = &updated{after: index(s.merged(g.archive)), hypercases: hypercases(j.update), morphisms: morphismRuns(j.update, false), owners: g.owners(t, s), normal: hypercases(j.normal), normalMorphisms: morphismRuns(j.normal, true)}
	if j.needsPost() {
		j.u.post = hypercases(runs("post", false))
	}
	j.judge()
	if t.Failed() {
		logs.log(t, s)
	}
	return j.reach
}

// childLogs are a scenario's runs of its children, which its test logs
// when it fails: each run, the registration it ran, and what it left.
type childLogs []childLog

type childLog struct {
	run, registration string
	r                 rawResult
}

// log logs each run, with what its child wrote, normalized.
func (ls childLogs) log(t *testing.T, s *sandbox) {
	t.Helper()
	for _, l := range ls {
		t.Logf("the %s run of %s:\n%s", l.run, l.registration, s.shown(l.r))
	}
}

// runPacked runs a packed grid's scenarios, and the runs after them that
// their closings' claims need, judges each scenario on the records of its
// variant, as run judges its one, and returns what the notes of each that
// ran reach, by its name. It runs them in s, the clean fixture's sandbox,
// which no other scenario uses: a packed grid's archive has a file in its
// harness directories for each hypercase of every scenario, thousands in the
// largest grids, so the grid runs where its first update wrote them,
// rather than in a copy.
func (g closingGrid) runPacked(t *testing.T, s *sandbox, kinds map[int]string) map[string]reach {
	s.edit(g.archive, "the scenarios", func(a *archive.Archive) {
		// Each scenario edits its variant's sections alone, so its edits
		// read those, and not every section of the archive.
		var order []string
		of := map[string][]archive.Section{}
		for _, sec := range a.Sections {
			id, _ := archive.SplitInput(sec.Name)
			prefix := id.Prefix()
			if _, ok := of[prefix]; !ok {
				order = append(order, prefix)
			}
			of[prefix] = append(of[prefix], sec)
		}
		for _, sc := range g.scenarios {
			prefix := packedPrefix(sc.name) + "/"
			v := &archive.Archive{Sections: of[prefix]}
			for _, e := range sc.edits {
				e.fn(v)
			}
			for _, sec := range v.Sections {
				if !strings.HasPrefix(sec.Name, prefix) {
					t.Fatalf("the scenario %s edits %s, which is no section of its variant's", sc.name, sec.Name)
				}
			}
			if _, ok := of[prefix]; !ok {
				order = append(order, prefix)
			}
			of[prefix] = v.Sections
		}
		a.Sections = nil
		for _, prefix := range order {
			a.Sections = append(a.Sections, of[prefix]...)
		}
		*a = *a.Place()
		if ps := a.CheckWithWritten(); len(ps) > 0 {
			t.Fatalf("the scenarios make an archive with problems of form: %v", ps)
		}
	})
	before := index(s.merged(g.archive))
	dir := t.TempDir()
	var logs childLogs
	runs := func(name string, update bool) map[string][]hypercase.Observed {
		var obs []hypercase.Observed
		for i, r := range g.runAll(s, update, filepath.Join(dir, name)) {
			logs = append(logs, childLog{name, g.pkgs[i].registration, r})
			got := readObserved(t, filepath.Join(dir, fmt.Sprintf("%s-%d.jsonl", name, i)))
			if len(got) == 0 {
				t.Fatalf("the %s run of %s recorded nothing:\n%s", name, g.pkgs[i].registration, s.shown(r))
			}
			obs = append(obs, got...)
		}
		return byInput(obs)
	}
	normal, update := runs("normal", false), runs("update", true)
	u := updated{after: index(s.merged(g.archive)), owners: g.owners(t, s)}
	// The inputs judged: the base, and each scenario's variant. Every record
	// is of one of them.
	base := strings.TrimSuffix(strings.TrimPrefix(g.archive, "testdata/"), ".txtar")
	inputNames := []string{base}
	for _, sc := range g.scenarios {
		inputNames = append(inputNames, base+"/"+packedPrefix(sc.name))
	}
	judged := map[string]bool{}
	for _, c := range inputNames {
		judged[c] = true
	}
	for _, run := range []map[string][]hypercase.Observed{normal, update} {
		for _, c := range slices.Sorted(maps.Keys(run)) {
			if !judged[c] {
				t.Errorf("the runs record the input %s, which no judge reads: %+v", c, run[c][0])
			}
		}
	}
	judges := make([]*judge, len(inputNames))
	post := false
	for i, c := range inputNames {
		j := &judge{g: g, kinds: kinds, before: before, normal: normal[c], update: update[c]}
		ju := u
		ju.hypercases, ju.morphisms = hypercases(j.update), morphismRuns(j.update, false)
		ju.normal, ju.normalMorphisms = hypercases(j.normal), morphismRuns(j.normal, true)
		j.u = &ju
		post = post || j.needsPost()
		judges[i] = j
	}
	if post {
		obs := runs("post", false)
		for i, c := range inputNames {
			judges[i].u.post = hypercases(obs[c])
		}
	}
	// The base is judged as each scenario is, and what its notes reach is
	// no scenario's.
	t.Run("base", func(t *testing.T) {
		judges[0].t = t
		judges[0].judge()
	})
	out := map[string]reach{}
	for i, sc := range g.scenarios {
		t.Run(sc.name, func(t *testing.T) {
			j := judges[i+1]
			j.t = t
			j.judge()
			out[sc.name] = j.reach
		})
	}
	if t.Failed() {
		logs.log(t, s)
	}
	return out
}

// packedPrefix names the variant that holds a packed grid's scenario.
func packedPrefix(scenario string) string { return "variant/" + scenario }

// goRegistry is the path, from the module root, of the Go registry of the
// package in dir, a path from the module root, where the module root is
// the top of the repository.
func goRegistry(t *testing.T, dir string) string {
	t.Helper()
	pkg, err := introot.ParsePackage(path.Clean("./" + filepath.ToSlash(dir)))
	if err != nil {
		t.Fatal(err)
	}
	return registry.PathOf(lang.Go, pkg)
}

// byInput returns records by their input.
func byInput(obs []hypercase.Observed) map[string][]hypercase.Observed {
	out := map[string][]hypercase.Observed{}
	for _, o := range obs {
		out[o.Input] = append(out[o.Input], o)
	}
	return out
}

// owners are the perturbations that some package's registry, after the
// update, records it owns.
func (g closingGrid) owners(t *testing.T, s *sandbox) map[string]bool {
	t.Helper()
	out := map[string]bool{}
	for _, c := range g.pkgs {
		reg, err := registry.Parse(s.read(goRegistry(t, c.pkg)))
		if err != nil {
			t.Fatalf("reading %s's registry: %v", c.registration, err)
		}
		for _, typ := range reg.Formats {
			for _, tr := range typ.Perturbations {
				if tr.Owned {
					out[tr.Name] = true
				}
			}
		}
	}
	return out
}

// marked reports whether a gap marks a hypercase, by its input's prefix
// and its test, as the judge reads the gaps itself, apart from the
// archive package: the base's gaps marks the base's hypercases and, with lines
// that start with perturbation/<name>/<lang>, a perturbation's variant's, and a
// hand-written variant's own gaps mark its hypercases.
func marked(x *indexed, prefix, test string) bool {
	section, lead := "gaps", fmt.Sprintf("%s ", goTest(test))
	switch id := inputAt(prefix); id.Kind() {
	case archive.Perturbation:
		lead = fmt.Sprintf("%s %s", id, lead)
	case archive.Variant:
		section = id.Section(archive.Gaps).String()
	}
	data := x.byName[section]
	for _, l := range strings.Split(data, "\n") {
		if strings.HasPrefix(l, lead) {
			return true
		}
	}
	return false
}

func readObserved(t *testing.T, path string) []hypercase.Observed {
	t.Helper()
	data, err := os.ReadFile(path)
	if os.IsNotExist(err) {
		return nil
	}
	if err != nil {
		t.Fatal(err)
	}
	var out []hypercase.Observed
	sc := bufio.NewScanner(bytes.NewReader(data))
	sc.Buffer(nil, 1<<24)
	for sc.Scan() {
		var o hypercase.Observed
		if err := json.Unmarshal(sc.Bytes(), &o); err != nil {
			t.Fatal(err)
		}
		out = append(out, o)
	}
	return out
}

// A judge checks one scenario's records.
type judge struct {
	g              closingGrid
	t              *testing.T
	kinds          map[int]string
	before         *indexed
	normal, update []hypercase.Observed
	u              *updated
	reach          reach
}

// updated is what the runs did, which a claim's check observes: every
// hypercase's record in the update, and the note's hypercase's, the archive after it,
// the morphisms whose functions it ran, the perturbations the registries
// it wrote record a package owns, and each hypercase's record in the normal run
// after it, where the scenario runs one; and of the normal run before it,
// each hypercase's record and the morphisms whose functions it ran, in its
// staging of an input as its update stages it too.
type updated struct {
	hc              hypercase.Observed
	hypercases      map[hypercaseKey]hypercase.Observed
	after           *indexed
	morphisms       map[morphismKey]bool
	owners          map[string]bool
	post            map[hypercaseKey]hypercase.Observed
	normal          map[hypercaseKey]hypercase.Observed
	normalMorphisms map[morphismKey]bool
}

type hypercaseKey struct{ pkg, c, prefix, test string }

func hypercases(obs []hypercase.Observed) map[hypercaseKey]hypercase.Observed {
	m := map[hypercaseKey]hypercase.Observed{}
	for _, o := range obs {
		if o.Record == "hypercase" {
			m[hypercaseKey{o.Pkg, o.Input, o.Prefix, o.Test}] = o
		}
	}
	return m
}

// A morphismKey is a morphism whose function ran on an input, in a
// package.
type morphismKey struct{ pkg, c, morphism string }

// morphismRuns are the morphisms whose functions a run ran, on each
// input, in each package, but, where asUpdate is false, in a normal run's
// staging of an input as its update stages it.
func morphismRuns(obs []hypercase.Observed, asUpdate bool) map[morphismKey]bool {
	m := map[morphismKey]bool{}
	for _, o := range obs {
		if o.Record == "morphism" && (asUpdate || !o.AsUpdate) {
			m[morphismKey{o.Pkg, o.Input, o.Morphism}] = true
		}
	}
	return m
}

// needsPost reports whether the scenario's claims need a normal run after
// the update: for a known gap's note of a hypercase with hypercases past it, whose
// closing says whether they fail in normal runs, or a note that claims
// they do.
func (j *judge) needsPost() bool {
	for _, n := range slices.Concat(j.normal, j.update) {
		if n.Record == "note" && (n.Claims.PastFresh || j.kinds[n.Kind] == "knownGap" && len(past(j.u.hypercases, n)) > 0) {
			return true
		}
	}
	return false
}

// past returns the hypercases past a note's hypercase, in its package and input, by
// the update's records: those whose path holds the hypercase's test.
func past(hypercases map[hypercaseKey]hypercase.Observed, n hypercase.Observed) []hypercaseKey {
	var out []hypercaseKey
	for _, k := range slices.SortedFunc(maps.Keys(hypercases), compareHypercases) {
		if n.Test != "" && k.pkg == n.Pkg && k.c == n.Input && slices.Contains(hypercases[k].Path, n.Test) {
			out = append(out, k)
		}
	}
	return out
}

func (j *judge) judge() {
	t := j.t
	t.Helper()
	nc := hypercases(j.normal)
	fields := claimFields()
	j.reach.set, j.reach.unset = map[string]bool{}, map[string]bool{}
	for _, n := range slices.Concat(j.normal, j.update) {
		if n.Record != "note" {
			continue
		}
		key := hypercaseKey{n.Pkg, n.Input, n.Prefix, n.Test}
		u := *j.u
		c := &noteCheck{g: j.g, n: n, cl: inMergedNames(*n.Claims), kind: j.kinds[n.Kind], before: j.before}
		var nr hypercase.Observed
		bad := func(format string, args ...any) {
			t.Errorf("%s, %s, in %s, in the %s: %s\nthe note: %s\n%s\nits claims: %+v\nthe normal run's hypercase: %+v\nthe update's: %+v", n.Input, n.Test, n.Pkg, runName(n.Update), fmt.Sprintf(format, args...), n.Body, n.Closing, *n.Claims, nr, u.hc)
		}
		if n.Test != "" {
			// A normal run's note is of a hypercase both runs record, and an
			// update's of one the update records: a normal run that finds a
			// variant's inputs invalid runs none of its hypercases.
			var nok, uok bool
			nr, nok = nc[key]
			u.hc, uok = j.u.hypercases[key]
			if !uok || !nok && !n.Update {
				bad("the normal run recorded the hypercase: %v, the update: %v", nok, uok)
				continue
			}
			c.hc, c.this = true, map[bool]hypercase.Observed{false: nr, true: u.hc}[n.Update]
			if c.this.Fate != n.This {
				bad("the note's staging has this run's fate as %q, and the hypercase's is %q", n.This, c.this.Fate)
			}
		}
		if how := updateInBody(n.Body); how != "" {
			bad("the note's body mentions the update, by %s, which is its closing's to name", how)
		}
		cl := reflect.ValueOf(c.cl)
		for _, f := range fields {
			if cl.FieldByName(f).IsZero() {
				j.reach.unset[f] = true
			} else {
				j.reach.set[f] = true
			}
		}
		form := n.Form
		switch form {
		case "default":
			if n.Closing != n.Default {
				bad("the closing is the default, and differs from it")
			}
		case "staged":
			verb, _, _ := strings.Cut(c.cl.Does, " ")
			form = verb
			if c.cl.Another {
				form += "-another"
			}
		case "cantTell":
		default:
			bad("the note's form is %q", form)
		}
		for _, name := range checkNames {
			if msg := claimChecks[name].check(c, &u); msg != "" {
				bad("%s: %s", name, msg)
			}
		}
		if n.Update {
			// An update tells nothing of itself: each note closes on its
			// default, whose claims hold of the update, as checked.
			if form != "default" {
				bad("an update's note has a %s closing", form)
			}
			continue
		}
		if n.Test == "" && form != "default" {
			bad("a variant's note about no one hypercase has a %s closing", form)
		}
		if c.cl.Variant != "" && strings.HasPrefix(c.cl.Does, "stopped ") && c.cl.Reruns == "" && len(u.hc.Path) > 0 {
			j.reach.restaged = true
		}
		if n.Declined {
			// The update declines the variant too.
			for k := range j.u.hypercases {
				if k.pkg == n.Pkg && k.c == n.Input {
					bad("the update runs %s's hypercase of the variant the normal run finds declined", k.test)
				}
			}
		}
		kind, ok := j.kinds[n.Kind]
		if !ok {
			bad("the note's kind is %d, which no noteKind is", n.Kind)
		}
		j.reach.pairs = append(j.reach.pairs, closingPair{kind, form})
	}
	j.written()
	j.failedWithNotes()
}

// updateInBody says how a note's body mentions the update, which is its
// closing's to name, or "": by the update command, its variable, or the
// word "update", in any case.
func updateInBody(body string) string {
	cmd := fixtureUpdate + "=1 go test ./..."
	switch {
	case strings.Contains(body, cmd):
		return fmt.Sprintf("the update command, %s", cmd)
	case strings.Contains(body, fixtureUpdate):
		return fmt.Sprintf("the update variable, %s", fixtureUpdate)
	case strings.Contains(strings.ToLower(body), "update"):
		return `the word "update"`
	}
	return ""
}

// failedWithNotes checks that, in each run, a hypercase's test fails where the
// run gives notes of the hypercase, which report closes, and only there.
func (j *judge) failedWithNotes() {
	for _, run := range [][]hypercase.Observed{j.normal, j.update} {
		noted := map[hypercaseKey]bool{}
		for _, o := range run {
			if o.Record == "note" && o.Test != "" {
				noted[hypercaseKey{o.Pkg, o.Input, o.Prefix, o.Test}] = true
			}
		}
		for _, o := range run {
			if o.Record != "hypercase" {
				continue
			}
			switch k := (hypercaseKey{o.Pkg, o.Input, o.Prefix, o.Test}); {
			case o.Failed && !noted[k]:
				j.t.Errorf("%s, %s, in %s: the hypercase's test fails in the %s with no note of the hypercase: %+v", o.Input, o.Test, o.Pkg, runName(o.Update), o)
			case !o.Failed && noted[k]:
				j.t.Errorf("%s, %s, in %s: the %s gives notes of the hypercase, and its test passes: %+v", o.Input, o.Test, o.Pkg, runName(o.Update), o)
			}
		}
	}
}

func runName(update bool) string {
	if update {
		return "update"
	}
	return "normal run"
}

// A noteCheck is what a claim's check reads of the run that gave the
// note: the note, what its closing claims, the note's kind, as NoteKinds
// names it, the archive before the runs, and, for a note of a hypercase, this
// run's record of the hypercase: the normal run's, or, for an update's note, the
// update's.
// What the runs did, the update and the normal run's records of the hypercases
// and morphisms, is the check's other argument, so a check that observes
// nothing of them names no such argument.
type noteCheck struct {
	g      closingGrid
	n      hypercase.Observed
	cl     hypercase.Claims
	kind   string
	hc     bool
	this   hypercase.Observed
	before *indexed
}

// staged reports whether the closing says what the update does, or that
// the package can't tell.
func (c *noteCheck) staged() bool { return c.cl.Does != "" || c.cl.CantTell != "" }

// inMergedNames returns cl, what a closing says, with each file it says
// the update writes, adds, leaves or removes named as an archive merged
// with the members of packed files names it, as the judge reads
// archives: a closing names a file by its member's name in the archive's
// packed file in the Go harness directory. MayWrite stays as the note names
// its file.
func inMergedNames(cl hypercase.Claims) hypercase.Claims {
	merged := func(p string) string {
		if m, err := archive.ParseHarnessPath(lang.Go, p); err == nil {
			return m.String()
		}
		return p
	}
	cl.Writes, cl.Leaves, cl.Removes = merged(cl.Writes), merged(cl.Leaves), merged(cl.Removes)
	cl.OnlyAdds = slices.Clone(cl.OnlyAdds)
	for i, p := range cl.OnlyAdds {
		cl.OnlyAdds[i] = merged(p)
	}
	return cl
}

// section returns a section of an archive, and whether it has it.
func section(x *indexed, name string) (string, bool) {
	data, ok := x.byName[name]
	return data, ok
}

// goTest is the test of the name that the Go hypercase runs, which runs
// every hypercase of the closings' fixtures.
func goTest(name string) archive.TestID { return archive.NewTestID(name, lang.Go) }

// inputAt is the input whose sections' names start with prefix, as the
// update's records give it.
func inputAt(prefix string) archive.InputID {
	id, _ := archive.SplitInput(prefix)
	return id
}

// out names a file of the note's hypercase, by its path under out/<test>/<lang>/.
func (c *noteCheck) out(p string) string {
	return inputAt(c.n.Prefix).Out(goTest(c.n.Test), p).String()
}

// A claimCheck checks one field of a closing's claims against what the
// runs did, u, and returns what is wrong, or "". unobserved says why
// the check observes nothing the runs did, where it doesn't, and only
// there: TestClaimChecks requires it of a check that never observes u.
type claimCheck struct {
	check      func(c *noteCheck, u *updated) string
	unobserved string
}

// checkNames are claimChecks' fields, sorted, in the order the judge runs
// their checks.
var checkNames = slices.Sorted(maps.Keys(claimChecks))

// claimChecks check each field of a closing's claims. TestClaimChecks
// fails on a field of the claims with no check here, so no closing claims
// what TestClosings doesn't check.
var claimChecks = map[string]claimCheck{
	"Does": {check: func(c *noteCheck, u *updated) string {
		switch {
		case !c.hc && c.cl.Does != "":
			return "a variant's note about no one hypercase says what the update does with a hypercase"
		case c.n.Update && c.cl.Does != "":
			return "an update's note says what the update does otherwise than itself"
		case !c.hc || c.n.Update:
		case c.cl.Does != "" && c.cl.Does != u.hc.Fate:
			return fmt.Sprintf("the closing says the update's fate is %q, and it is %q", c.cl.Does, u.hc.Fate)
		case c.cl.Does != "" && sameHypercase(c.this, u.hc):
			return "the closing says the update does otherwise with the hypercase than the normal run, and it does the same"
		case !c.staged() && !sameHypercase(c.this, u.hc):
			return "the closing is the note's default, and the update does otherwise with the hypercase"
		}
		return ""
	}},
	"Another": {check: func(c *noteCheck, u *updated) string {
		want := c.hc && c.cl.Does == "runs" && c.this.OnValue
		switch {
		case c.cl.Another != want:
			return fmt.Sprintf("the closing says the update runs the hypercase on another value: %v, and the update runs a hypercase the normal run ran on a value: %v", c.cl.Another, want)
		case c.cl.Another && maps.Equal(c.this.View, u.hc.View):
			return "the closing says the update runs the hypercase on another value, and it ran the hypercase on the input view the normal run did"
		}
		return ""
	}},
	"Variant": {check: func(c *noteCheck, u *updated) string {
		differs := c.hc && !maps.Equal(c.this.Root, u.hc.Root)
		switch {
		case !c.staged() && c.cl.Variant != "":
			return "the note's default says the update stages the variant otherwise"
		case !c.staged():
		case (c.cl.Variant != "") != differs:
			return fmt.Sprintf("the closing says the update stages the variant on what %q makes, and the update's input view of the hypercase differs from the normal run's: %v", c.cl.Variant, differs)
		case c.cl.Variant != "" && inputAt(c.n.Prefix) != archive.PerturbationID(c.cl.Variant, lang.Go):
			return fmt.Sprintf("the closing names the perturbation %s, and the input is %s", c.cl.Variant, c.n.Input)
		}
		return ""
	}},
	// The morphism a closing says the update reruns is the last file
	// morphism on the hypercase's path whose function the package's update ran
	// on the input, as its records of each run of a morphism show, and
	// none where the closing says nothing of what the update does with the
	// hypercase: in its default, and where the package can't tell.
	"Reruns": {check: func(c *noteCheck, u *updated) string {
		var want string
		if c.cl.Does != "" {
			for _, l := range u.hc.Path {
				if u.morphisms[morphismKey{c.n.Pkg, c.n.Input, l}] {
					want = l
					break
				}
			}
		}
		if c.cl.Reruns != want {
			return fmt.Sprintf("the closing says the update reruns %q, and the last file morphism on the hypercase's path, %v, whose function the update ran on the input is %q", c.cl.Reruns, u.hc.Path, want)
		}
		return ""
	}},
	// Where the closing says what the update does with the hypercase, and the
	// update stages no variant and runs no file morphism on the hypercase's
	// path, as its records of each run of a morphism show, the closing
	// names the last of them, and this run's hypercase took what the archive
	// commits for it. At an outcome other than passed or failed, or beside
	// a committed error.txt, the input stops before the hypercase, at the
	// morphism a stopped outcome names, or at the morphism itself. A
	// passed or failed one gives its product, which is the hypercase's input
	// view, or which a morphism past it fails on: one that isn't a file
	// morphism, and isn't the morphism the update fails before them.
	"Reads": {check: func(c *noteCheck, u *updated) string {
		var want string
		reached := slices.ContainsFunc(u.hc.Path, func(l string) bool { return u.morphisms[morphismKey{c.n.Pkg, c.n.Input, l}] })
		if c.cl.Does != "" && c.cl.Variant == "" && len(u.hc.Path) > 0 && !reached {
			want = u.hc.Path[0]
		}
		switch {
		case c.cl.Reads != want:
			return fmt.Sprintf("the closing says a normal run reads %q's outcome and product, where the update reaches no file morphism on the hypercase's path, and the last of %v, which the update reaches none of: %v, is %q", c.cl.Reads, u.hc.Path, !reached, want)
		case want == "":
			return ""
		}
		return readsCommitted(c.before, c.n.Prefix, want, c.this, u.hc.Path, c.cl.Does)
	}},
	// Where the update writes nothing for a hypercase past a file morphism
	// whose hypercase it writes nothing for, its fate there, a closing that says
	// what the update does with the hypercase names the morphism, as does the
	// update's own note of the hypercase. The update wrote neither hypercase, as each
	// of its records of them, in every package, says, and the archive holds
	// both as they were.
	"Unwritten": {check: func(c *noteCheck, u *updated) string {
		var want string
		if l, ok := strings.CutPrefix(u.hc.Fate, "broken "); ok && c.hc && (c.n.Update || c.cl.Does != "") {
			want = l
		}
		switch {
		case c.cl.Unwritten != want:
			return fmt.Sprintf("the closing says the update writes nothing for the hypercase of the morphism %q, and the morphism whose hypercase the update's fate of the hypercase, %q, says it writes nothing for is %q", c.cl.Unwritten, u.hc.Fate, want)
		case want == "":
			return ""
		}
		var recs []hypercaseKey
		for _, k := range slices.SortedFunc(maps.Keys(u.hypercases), compareHypercases) {
			if k.c == c.n.Input && k.prefix == c.n.Prefix && (k.test == want || k.test == c.n.Test && k.pkg == c.n.Pkg) {
				recs = append(recs, k)
			}
		}
		var morphism bool
		for _, k := range recs {
			morphism = morphism || k.test == want
			if o := u.hypercases[k]; o.Ran && o.Writable {
				return fmt.Sprintf("the closing says the update writes nothing for the hypercase of the morphism %s, nor for %s, and the update of %s wrote %s's", want, c.n.Test, k.pkg, k.test)
			}
		}
		for _, test := range []string{want, c.n.Test} {
			if !maps.Equal(hypercaseSections(c.before, c.n.Prefix, test), hypercaseSections(u.after, c.n.Prefix, test)) {
				return fmt.Sprintf("the closing says the update writes nothing for the hypercase of the morphism %s, nor for %s, and %s's changed", want, c.n.Test, test)
			}
		}
		if !morphism {
			return fmt.Sprintf("the closing says the update writes nothing for the hypercase of the morphism %s, and no package's update records the hypercase", want)
		}
		return ""
	}},
	// The file morphism a closing says the package can't tell past is the
	// last on the hypercase's path that the package doesn't own, as the grid's
	// registrations say. Only its owner runs it in a normal run: this
	// package's normal run ran its function on the input nowhere, in its
	// staging as the update stages it neither, and took what the archive
	// commits for it, as its record of the hypercase past the morphism, the
	// next file morphism on the path or the hypercase itself, shows.
	"CantTell": {check: func(c *noteCheck, u *updated) string {
		var want string
		if c.hc && !c.n.Update {
			want = c.g.unowned[c.n.Pkg+" "+c.n.Test]
		}
		switch {
		case c.cl.CantTell != want:
			return fmt.Sprintf("the closing says the package can't tell, as it doesn't own %q, and the file morphism on the hypercase's path it doesn't own is %q", c.cl.CantTell, want)
		case want == "":
			return ""
		case u.normalMorphisms[morphismKey{c.n.Pkg, c.n.Input, want}]:
			return fmt.Sprintf("the closing says only the package that owns %s runs it in a normal run, and this package's normal run ran it on the input", want)
		}
		i := slices.Index(u.hc.Path, want)
		if i < 0 {
			return fmt.Sprintf("the closing names %s, which no file morphism on the hypercase's path, %v, is", want, u.hc.Path)
		}
		test := c.n.Test
		if i > 0 {
			test = u.hc.Path[i-1]
		}
		r, ok := u.normal[hypercaseKey{c.n.Pkg, c.n.Input, c.n.Prefix, test}]
		if !ok {
			return fmt.Sprintf("the closing says a normal run reads %s's outcome and product, and the normal run recorded no hypercase of %s, past it", want, test)
		}
		return readsCommitted(c.before, c.n.Prefix, want, r, u.hc.Path, "")
	}},
	// The hypercases past a morphism whose hypercase is a known gap fail in normal
	// runs when the update writes them from what the morphism makes now,
	// and a normal run reads the known gap's committed outcome and product,
	// which the update leaves in place: a normal run after the update fails
	// such a hypercase, and gives it another fate, other files or another
	// product than the update wrote. A known gap's note of a hypercase with
	// hypercases past it, closing on its default, says so just where they do. A
	// staged closing says what the update does with the hypercase, and to run it
	// and fix what it reports: the update's own note of the hypercase closes on
	// its default, and says it.
	"PastFresh": {check: func(c *noteCheck, u *updated) string {
		switch {
		case !c.hc && c.cl.PastFresh:
			return "a variant's note about no one hypercase says the hypercases past it fail"
		case !c.hc, !c.cl.PastFresh && (c.kind != "knownGap" || c.staged()):
			return ""
		case c.cl.PastFresh && !maps.Equal(hypercaseSections(c.before, c.n.Prefix, c.n.Test), hypercaseSections(u.after, c.n.Prefix, c.n.Test)):
			return "the closing says the update leaves the hypercase's committed outcome and product in place, and they changed"
		}
		var parted []string
		for _, k := range slices.SortedFunc(maps.Keys(u.hypercases), compareHypercases) {
			uk := u.hypercases[k]
			if k.pkg != c.n.Pkg || k.c != c.n.Input || !slices.Contains(uk.Path, c.n.Test) || !uk.Ran || !uk.Writable {
				continue
			}
			pk, ok := u.post[k]
			if !ok {
				return fmt.Sprintf("the normal run after the update recorded no hypercase of %s", k.test)
			}
			if pk.Failed && (pk.Fate != uk.Fate || !maps.Equal(pk.Files, uk.Files) || !maps.Equal(pk.Product, uk.Product)) {
				parted = append(parted, k.test)
			}
		}
		switch {
		case c.cl.PastFresh && len(parted) == 0:
			return fmt.Sprintf("the closing says the hypercases past %s fail in normal runs, and a normal run after the update fails none the update wrote, giving it other than the update wrote", c.n.Test)
		case !c.cl.PastFresh && len(parted) > 0:
			return fmt.Sprintf("the closing doesn't say the hypercases past %s fail in normal runs, and a normal run after the update fails %v, giving them other than the update wrote", c.n.Test, parted)
		}
		return ""
	}},
	"RunWrites": {check: func(c *noteCheck, u *updated) string {
		if c.cl.RunWrites && (u.hc.Fate != "runs" || !u.hc.OnValue) {
			return "the closing says what the update writes for the hypercase is its run's, and the update didn't run it"
		}
		return ""
	}},
	// That the update's run may still write the file rests on the update
	// running the hypercase on another value than this run, which the check
	// observes, so no update's note claims it. That it may is all the
	// claim says: whether the run writes the file or not, no observation
	// refutes it.
	"MayWrite": {check: func(c *noteCheck, u *updated) string {
		switch {
		case c.cl.MayWrite == "":
		case c.cl.MayWrite != c.n.File:
			return fmt.Sprintf("the closing says the update's run may still write %s, and the note is about %s", c.cl.MayWrite, c.n.File)
		case u.hc.Fate != "runs" || !u.hc.OnValue || maps.Equal(c.this.View, u.hc.View):
			return fmt.Sprintf("the closing says the update's run of the hypercase may still write the file, and the update didn't run the hypercase on another value than this run: its fate is %q, on a value: %v, on this run's view: %v", u.hc.Fate, u.hc.OnValue, maps.Equal(c.this.View, u.hc.View))
		}
		return ""
	}},
	"Outcome": {check: func(c *noteCheck, u *updated) string {
		if c.cl.Outcome == "" {
			return ""
		}
		if got, _ := section(u.after, c.out("outcome")); got != c.cl.Outcome+"\n" {
			return fmt.Sprintf("the closing says the update writes the outcome %q, and the archive has %q", c.cl.Outcome, got)
		}
		return ""
	}},
	"Differs": {check: func(c *noteCheck, u *updated) string {
		// What the closing says the update writes, if it says.
		var writes string
		switch {
		case c.cl.Outcome != "":
			writes = c.cl.Outcome + "\n"
		case c.cl.RunWrites && u.hc.Ran && u.hc.Writable:
			writes = u.hc.Files["outcome"]
		}
		this, ok := c.this.Files["outcome"]
		switch {
		case c.cl.Differs && writes != "" && (!ok || this == writes):
			return fmt.Sprintf("the closing says the outcome the update writes, %q, isn't this run's, which is %q", writes, this)
		case !c.cl.Differs && c.cl.Outcome != "" && ok && this != writes:
			return fmt.Sprintf("the closing doesn't say the outcome the update writes, %q, isn't this run's, which is %q", writes, this)
		}
		return ""
	}},
	"Panic": {check: func(c *noteCheck, u *updated) string {
		if !c.cl.Panic {
			return ""
		}
		_, v, ok := strings.Cut(u.hc.Fate, "'s probe panics: ")
		got, _ := section(u.after, c.out("error.txt"))
		// The panic's value, then the function it came from: the probe's.
		site := runtime.FuncForPC(reflect.ValueOf(steeredProbe).Pointer()).Name()
		switch {
		case c.cl.Outcome != "panicked":
			return fmt.Sprintf("the closing says the update writes a panic, and the outcome %q", c.cl.Outcome)
		case !ok:
			return fmt.Sprintf("the closing says the update writes the probe's panic, and its fate is %q", u.hc.Fate)
		case got != v+"\nin "+site+"\n":
			return fmt.Sprintf("the closing says the update writes the panic %q, from %s, in error.txt, and the archive has %q", v, site, got)
		}
		return ""
	}},
	"Nothing": {check: func(c *noteCheck, u *updated) string {
		switch {
		case !c.cl.Nothing:
		case !c.hc:
			return "a variant's note about no one hypercase says the update writes nothing for a hypercase"
		case u.hc.Ran && u.hc.Writable:
			return "the closing says the update writes nothing for the hypercase, and it records that it wrote it"
		case !maps.Equal(hypercaseSections(c.before, c.n.Prefix, c.n.Test), hypercaseSections(u.after, c.n.Prefix, c.n.Test)):
			return "the closing says the update writes nothing for the hypercase, and it changed"
		}
		return ""
	}},
	// A hypercase a gap marks, as the judge reads the gaps itself, that
	// has committed files: the update leaves each of them as it was.
	"MarkedWithFiles": {check: func(c *noteCheck, u *updated) string {
		if !c.cl.MarkedWithFiles {
			return ""
		}
		was := hypercaseSections(c.before, c.n.Prefix, c.n.Test)
		switch {
		case !c.hc:
			return "a variant's note about no one hypercase says a gap marks a hypercase"
		case !marked(c.before, c.n.Prefix, c.n.Test):
			return "the closing says a gap marks the hypercase, and none marks it"
		case len(was) == 0:
			return "the closing says a gap marks the hypercase, which has committed files, and it has none"
		case !maps.Equal(was, hypercaseSections(u.after, c.n.Prefix, c.n.Test)):
			return "the closing says a gap marks the hypercase, which has committed files, and the update changed them"
		}
		return ""
	}},
	"Writes": {check: func(c *noteCheck, u *updated) string {
		if c.cl.Writes == "" {
			return ""
		}
		got, ok := section(u.after, c.cl.Writes)
		// Why the perturbation declines the base, as the note gives it: one
		// line a declined section holds, where the update ran none of the
		// variant's hypercases.
		if c.n.Prefix != "" && c.cl.Writes == c.n.Prefix+archive.Declined {
			_, why, found := strings.Cut(c.n.Body, " declines the base: ")
			if !ok || !found || got != why+"\n" || archive.CheckDeclined(why) != nil {
				return fmt.Sprintf("the closing says the update writes %s, with the reason the note gives, %q, and the archive has %q", c.cl.Writes, why, got)
			}
			var ran []string
			for k, o := range u.hypercases {
				if k.pkg == c.n.Pkg && k.c == c.n.Input && k.prefix == c.n.Prefix && o.Ran {
					ran = append(ran, k.test)
				}
			}
			if len(ran) > 0 {
				slices.Sort(ran)
				return fmt.Sprintf("the closing says the update writes %s, and the update ran the variant's hypercases of %v", c.cl.Writes, ran)
			}
			return ""
		}
		// A file of the hypercase's, or of its file morphism's product.
		want, made := "", false
		if rel, ok := strings.CutPrefix(c.cl.Writes, inputAt(c.n.Prefix).OutDir(goTest(c.n.Test))); ok {
			want, made = u.hc.Files[rel]
		} else if rel, ok := strings.CutPrefix(c.cl.Writes, inputAt(c.n.Prefix).ViaDir(goTest(c.n.Test))); ok && u.hc.Via {
			want, made = u.hc.Product[rel]
		}
		if !ok || !made || !u.hc.Ran || !u.hc.Writable || got != want {
			return fmt.Sprintf("the closing says the update writes %s, and the archive has %q", c.cl.Writes, got)
		}
		return ""
	}},
	"OnlyAdds": {check: func(c *noteCheck, u *updated) string {
		if len(c.cl.OnlyAdds) == 0 {
			return ""
		}
		was, is := hypercaseSections(c.before, c.n.Prefix, c.n.Test), hypercaseSections(u.after, c.n.Prefix, c.n.Test)
		for _, s := range c.cl.OnlyAdds {
			rel, ok := strings.CutPrefix(s, c.out(""))
			_, had := was[s]
			if !ok || had || !slices.Contains(upgraded, rel) {
				return fmt.Sprintf("the closing says the update adds %v and changes nothing else of the hypercase, and %s is no framework file of the hypercase's that the upgrade adds, or the hypercase had it: %v", c.cl.OnlyAdds, s, had)
			}
			was[s] = u.hc.Files[rel]
		}
		if !maps.Equal(was, is) {
			return fmt.Sprintf("the closing says the update adds %v and changes nothing else of the hypercase, and the hypercase is %v", c.cl.OnlyAdds, is)
		}
		return ""
	}},
	"Leaves": {check: func(c *noteCheck, u *updated) string {
		if c.cl.Leaves == "" {
			return ""
		}
		was, ok := section(c.before, c.cl.Leaves)
		is, still := section(u.after, c.cl.Leaves)
		if !ok || !still || was != is {
			return fmt.Sprintf("the closing says the update leaves %s in place, and the archive had it: %v, and has it as it was: %v", c.cl.Leaves, ok, still && was == is)
		}
		return ""
	}},
	"Removes": {check: func(c *noteCheck, u *updated) string {
		if c.cl.Removes == "" {
			return ""
		}
		_, ok := section(c.before, c.cl.Removes)
		if _, still := section(u.after, c.cl.Removes); !ok || still {
			return fmt.Sprintf("the closing says the update removes %s, and the archive had it: %v, and still has it: %v", c.cl.Removes, ok, still)
		}
		return ""
	}},
	"RemovesInputs": {check: func(c *noteCheck, u *updated) string {
		if c.cl.RemovesInputs == "" {
			return ""
		}
		if was, is := inputs(c.before, c.cl.RemovesInputs), inputs(u.after, c.cl.RemovesInputs); len(was) == 0 || len(is) > 0 {
			return fmt.Sprintf("the closing says the update removes %s's inputs, and the archive had %v, and has %v", c.cl.RemovesInputs, slices.Sorted(maps.Keys(was)), slices.Sorted(maps.Keys(is)))
		}
		return ""
	}},
	"WritesInputs": {check: func(c *noteCheck, u *updated) string {
		if c.cl.WritesInputs == "" {
			return ""
		}
		if was := inputs(c.before, c.cl.WritesInputs); len(was) > 0 {
			return fmt.Sprintf("the closing says the update writes %s's inputs, which the archive lacks, and it had %v", c.cl.WritesInputs, slices.Sorted(maps.Keys(was)))
		}
		return inputsMade(c, u, c.cl.WritesInputs)
	}},
	// The package that owns the perturbation rewrites its variant's inputs,
	// and its registry, after the update, records that it owns it.
	"RewritesInputs": {check: func(c *noteCheck, u *updated) string {
		tr := c.cl.RewritesInputs
		switch {
		case tr == "":
			return ""
		case !u.owners[tr]:
			return fmt.Sprintf("the closing says this package's update rewrites %s's inputs, and no registry records a package owns it", tr)
		case maps.Equal(inputs(c.before, tr), inputs(u.after, tr)):
			return fmt.Sprintf("the closing says this package's update rewrites %s's inputs, and they are as they were", tr)
		}
		return inputsMade(c, u, tr)
	}},
	// In a package that doesn't own the perturbation, the closing says the
	// owner's update rewrites the inputs, and, if no package owns it, that
	// no update rewrites them: which holds is what the registries the
	// update wrote record.
	"OwnerRewritesInputs": {check: func(c *noteCheck, u *updated) string {
		tr := c.cl.OwnerRewritesInputs
		if tr == "" {
			return ""
		}
		same := maps.Equal(inputs(c.before, tr), inputs(u.after, tr))
		switch {
		case u.owners[tr] && same:
			return fmt.Sprintf("the closing says the update of the package that owns %s rewrites its inputs, and they are as they were", tr)
		case u.owners[tr]:
			return inputsMade(c, u, tr)
		case !same:
			return fmt.Sprintf("the closing says that if no package owns %s, no update rewrites its inputs, and no registry records a package owns it, and the update changed them", tr)
		}
		return ""
	}},
}

// inputsMade checks that, after the update, the inputs the archive holds
// for the note's variant, of the perturbation tr, give the input view the
// update ran the variant's hypercases on: what the perturbation makes.
func inputsMade(c *noteCheck, u *updated, tr string) string {
	if c.n.Prefix != archive.PerturbationID(tr, lang.Go).Prefix() {
		return fmt.Sprintf("the closing names %s's inputs, and the note is of %s", tr, c.n.Input)
	}
	var vc *archive.VariantInput
	for _, v := range u.after.a.Variants() {
		if v.ID == archive.PerturbationID(tr, lang.Go) {
			vc = &v
		}
	}
	if vc == nil || !vc.Inputs {
		return fmt.Sprintf("the closing says the update writes %s's inputs, and the archive holds none", tr)
	}
	view, ps := u.after.a.Base().InputView(*vc)
	if len(ps) > 0 {
		return fmt.Sprintf("the closing says the update writes %s's inputs, and those the archive holds are invalid: %v", tr, ps)
	}
	files, err := viewFiles(view)
	if err != nil {
		return err.Error()
	}
	ran := false
	for _, k := range slices.SortedFunc(maps.Keys(u.hypercases), compareHypercases) {
		if uk := u.hypercases[k]; k.c == c.n.Input && uk.OnValue {
			ran = true
			if !maps.Equal(uk.Root, files) {
				return fmt.Sprintf("the closing says the update writes %s's inputs, which give %v, and it ran %s, in %s, on %v", tr, files, k.test, k.pkg, uk.Root)
			}
		}
	}
	if !ran {
		return fmt.Sprintf("the closing says the update writes %s's inputs, and it ran no hypercase of the variant on a value", tr)
	}
	return ""
}

// readsCommitted checks that r, a normal run's record of a hypercase with no
// file morphism between it and the file morphism l on its path, took what
// the archive before the runs commits for l. At an outcome other than
// passed or failed, or one with an error.txt, the input stops before the
// hypercase, at the morphism a stopped one names, or at l itself. Any other
// gives its product, which is the hypercase's input view, or which a morphism
// past l fails on: one that isn't a file morphism on path, and whose stop
// isn't the fate notFate. It returns what is wrong, or "".
func readsCommitted(before *indexed, prefix, l string, r hypercase.Observed, path []string, notFate string) string {
	data, _ := section(before, inputAt(prefix).Out(goTest(l), archive.OutcomeFile).String())
	o, err := archive.ParseOutcome([]byte(data))
	_, erred := section(before, inputAt(prefix).Out(goTest(l), "error.txt").String())
	gives := err == nil && (o.State == archive.Passed || o.State == archive.Failed) && !erred
	wantFate := "stopped " + l
	if err == nil && o.State == archive.Stopped {
		wantFate = "stopped " + o.Detail
	}
	stoppedAt, stopped := strings.CutPrefix(r.Fate, "stopped ")
	switch {
	case !gives && r.Fate != wantFate:
		return fmt.Sprintf("the closing says a normal run reads %s's outcome, which the archive commits as %q, and the normal run's fate of %s is %q", l, data, r.Test, r.Fate)
	case !gives:
	case !stopped && !maps.Equal(r.View, product(before, prefix, l)):
		return fmt.Sprintf("the closing says a normal run reads %s's product, whose committed outcome gives it, and the normal run's input view of %s isn't the committed product: %v", l, r.Test, r.View)
	case stopped && (slices.Contains(path, stoppedAt) || r.Fate == notFate):
		return fmt.Sprintf("the closing says a normal run reads %s's product, whose committed outcome gives it, and the input stops before %s in the normal run at %s, a file morphism on its path or the morphism the update fails", l, r.Test, stoppedAt)
	}
	return ""
}

// viewFiles returns an input view's files, by path.
func viewFiles(view fs.FS) (map[string]string, error) {
	paths, err := archive.Paths(view)
	if err != nil {
		return nil, err
	}
	out := map[string]string{}
	for _, p := range paths {
		data, err := fs.ReadFile(view, p)
		if err != nil {
			return nil, err
		}
		out[p] = string(data)
	}
	return out, nil
}

// TestClaimChecks: claimChecks checks each field of a closing's claims,
// and names no other. A check observes what the runs did through its
// second argument alone, so one that names it _, or never observes it, as
// an observer tells, observes nothing the runs did: it, and only it,
// says why in unobserved. The type checker reads the checks' source in
// this file.
func TestClaimChecks(t *testing.T) {
	var fields []string
	for f := range reflect.TypeFor[hypercase.Claims]().Fields() {
		fields = append(fields, f.Name)
		if _, ok := claimChecks[f.Name]; !ok {
			t.Errorf("a closing's claims hold %s, and claimChecks has no check of it.\nGive claimChecks a check of %s against what the update does, so that TestClosings checks every claim a closing makes.", f.Name, f.Name)
		}
	}
	for _, name := range slices.Sorted(maps.Keys(claimChecks)) {
		if !slices.Contains(fields, name) {
			t.Errorf("claimChecks checks %s, which no field of a closing's claims is", name)
		}
	}
	observes := checksObserving(t)
	for _, name := range slices.Sorted(maps.Keys(claimChecks)) {
		o, ok := observes[name]
		unobserved := strings.TrimSpace(claimChecks[name].unobserved)
		switch {
		case !ok:
			t.Errorf("claimChecks' check of %s is no func literal in claimChecks' source, so TestClaimChecks can't tell what it observes", name)
		case !o && unobserved == "":
			t.Errorf("claimChecks' check of %s observes nothing the runs did: it takes no selector, index or method call on its second argument, or on an alias of it, and passes it to no function that does.\nCheck the claim against what the runs did, or say in unobserved why no observation of the runs can check it.", name)
		case o && unobserved != "":
			t.Errorf("claimChecks' check of %s says it observes nothing the runs did, and observes its second argument", name)
		}
	}
}

// checksObserving reports, for each check of claimChecks, by its field,
// whether its func literal observes its second parameter, what the update
// did, as an observer tells, in claimChecks' source in this file, which
// the type checker reads with the rest of this package.
func checksObserving(t *testing.T) map[string]bool {
	t.Helper()
	tf := xtestTypes(t)
	out := map[string]bool{}
	for _, f := range tf.files {
		if filepath.Base(tf.fset.Position(f.Pos()).Filename) != "closings_test.go" {
			continue
		}
		for _, d := range f.Decls {
			gd, ok := d.(*ast.GenDecl)
			if !ok || gd.Tok != token.VAR {
				continue
			}
			for _, sp := range gd.Specs {
				vs := sp.(*ast.ValueSpec)
				if len(vs.Names) != 1 || vs.Names[0].Name != "claimChecks" || len(vs.Values) != 1 {
					continue
				}
				for _, el := range vs.Values[0].(*ast.CompositeLit).Elts {
					kv := el.(*ast.KeyValueExpr)
					name, err := strconv.Unquote(kv.Key.(*ast.BasicLit).Value)
					if err != nil {
						t.Fatal(err)
					}
					for _, fel := range kv.Value.(*ast.CompositeLit).Elts {
						fkv, ok := fel.(*ast.KeyValueExpr)
						if !ok || fkv.Key.(*ast.Ident).Name != "check" {
							continue
						}
						if lit, ok := fkv.Value.(*ast.FuncLit); ok {
							out[name] = readsParam(tf.info, tf.files, lit, 1)
						}
					}
				}
			}
		}
	}
	return out
}

// readsParam reports whether a func literal's body observes its parameter
// i, as an observer of the files tells. A parameter with no name, or named
// _, is observed nowhere.
func readsParam(info *types.Info, files []*ast.File, lit *ast.FuncLit, i int) bool {
	return newObserver(info, files).observesParam(lit.Type, lit.Body, i)
}

// An observer tells whether code observes an object, in the files the
// type checker read: the package's functions, by their objects, are what
// it follows a passed object into, and busy holds the parameters whose
// functions it is following, so a function that passes a parameter back
// to itself observes it only by what else it does with it.
type observer struct {
	info  *types.Info
	funcs map[types.Object]*ast.FuncDecl
	busy  map[types.Object]bool
}

func newObserver(info *types.Info, files []*ast.File) *observer {
	o := &observer{info: info, funcs: map[types.Object]*ast.FuncDecl{}, busy: map[types.Object]bool{}}
	for _, f := range files {
		for _, d := range f.Decls {
			if fd, ok := d.(*ast.FuncDecl); ok && fd.Body != nil {
				o.funcs[info.Defs[fd.Name]] = fd
			}
		}
	}
	return o
}

// observesParam reports whether body observes the parameter i of the
// function type ft. A variadic parameter takes every argument from its
// index on.
func (o *observer) observesParam(ft *ast.FuncType, body *ast.BlockStmt, i int) bool {
	var params []*ast.Ident
	for _, p := range ft.Params.List {
		params = append(params, p.Names...)
	}
	if n := len(ft.Params.List); n > 0 && len(params) > 0 && i >= len(params) {
		if _, ok := ft.Params.List[n-1].Type.(*ast.Ellipsis); ok {
			i = len(params) - 1
		}
	}
	if i >= len(params) || params[i].Name == "_" || body == nil {
		return false
	}
	v := o.info.Defs[params[i]]
	if o.busy[v] {
		return false
	}
	o.busy[v] = true
	defer delete(o.busy, v)
	return o.observes(body, v)
}

// observes reports whether body observes the object v, as the type
// checker resolves each name in it, so a name that shadows v is another
// object. An observation is a selector, an index or a method call on v or
// an alias of it, through parentheses and pointers, or passing either to a
// func literal, or a function of the package called by its name, that
// observes the parameter it takes it as. Neither is one where it is what
// an assignment assigns to, or reaches through, or is in what an
// assignment to blank identifiers alone assigns, which keeps nothing it
// reads. Anything else that names v observes nothing of it: an alias, a
// comparison of it, as with nil, returning it, or passing it to a
// builtin, a conversion, a function value, or a function this package
// doesn't declare.
func (o *observer) observes(body ast.Node, v types.Object) bool {
	aliases := o.aliases(body, v)
	seen := false
	var stack []ast.Node
	ast.Inspect(body, func(n ast.Node) bool {
		if n == nil {
			stack = stack[:len(stack)-1]
			return true
		}
		if id, ok := n.(*ast.Ident); ok && !seen && aliases[o.info.Uses[id]] {
			seen = o.observation(stack, id) && !discarded(stack, id)
		}
		stack = append(stack, n)
		return true
	})
	return seen
}

// observation reports whether an identifier, under the nodes of stack,
// outermost first, is what a selector, an index or a call's argument
// observes, through parentheses and pointers.
func (o *observer) observation(stack []ast.Node, id *ast.Ident) bool {
	var child ast.Node = id
	for i := len(stack) - 1; i >= 0; i-- {
		switch p := stack[i].(type) {
		case *ast.ParenExpr:
		case *ast.StarExpr:
		case *ast.SelectorExpr:
			return p.X == child
		case *ast.IndexExpr:
			return p.X == child
		case *ast.IndexListExpr:
			return p.X == child
		case *ast.CallExpr:
			arg := slices.Index(p.Args, child.(ast.Expr))
			return arg >= 0 && o.observesArg(p, arg)
		default:
			return false
		}
		child = stack[i]
	}
	return false
}

// observesArg reports whether the function a call calls observes its
// argument i: a func literal, or a function or method of the package.
func (o *observer) observesArg(call *ast.CallExpr, i int) bool {
	var id *ast.Ident
	switch fun := ast.Unparen(call.Fun).(type) {
	case *ast.FuncLit:
		return o.observesParam(fun.Type, fun.Body, i)
	case *ast.Ident:
		id = fun
	case *ast.SelectorExpr:
		id = fun.Sel
	case *ast.IndexExpr:
		id, _ = ast.Unparen(fun.X).(*ast.Ident)
	case *ast.IndexListExpr:
		id, _ = ast.Unparen(fun.X).(*ast.Ident)
	}
	if id == nil {
		return false
	}
	f, ok := o.info.Uses[id].(*types.Func)
	if !ok {
		return false
	}
	fd, ok := o.funcs[f.Origin()]
	if !ok {
		return false
	}
	return o.observesParam(fd.Type, fd.Body, i)
}

// aliases returns v and the variables body assigns it to, or an alias of
// it, through parentheses and pointers, each named in an assignment or a
// declaration.
func (o *observer) aliases(body ast.Node, v types.Object) map[types.Object]bool {
	set := map[types.Object]bool{v: true}
	of := func(e ast.Expr) bool {
		for {
			switch x := e.(type) {
			case *ast.ParenExpr:
				e = x.X
			case *ast.StarExpr:
				e = x.X
			case *ast.Ident:
				return set[o.info.Uses[x]]
			default:
				return false
			}
		}
	}
	for grew := true; grew; {
		grew = false
		add := func(l *ast.Ident, r ast.Expr) {
			obj := o.info.Defs[l]
			if obj == nil {
				obj = o.info.Uses[l]
			}
			if obj != nil && !set[obj] && of(r) {
				set[obj], grew = true, true
			}
		}
		ast.Inspect(body, func(n ast.Node) bool {
			switch s := n.(type) {
			case *ast.AssignStmt:
				if len(s.Lhs) == len(s.Rhs) {
					for i, l := range s.Lhs {
						if id, ok := ast.Unparen(l).(*ast.Ident); ok {
							add(id, s.Rhs[i])
						}
					}
				}
			case *ast.ValueSpec:
				if len(s.Names) == len(s.Values) {
					for i, l := range s.Names {
						add(l, s.Values[i])
					}
				}
			}
			return true
		})
	}
	return set
}

// discarded reports whether an identifier, under the nodes of stack,
// outermost first, is what an assignment assigns to, or what it reaches
// through, or is in what an assignment to blank identifiers alone
// assigns.
func discarded(stack []ast.Node, id *ast.Ident) bool {
	var child ast.Node = id
	target := true // child is id, or what id reaches into
	for i := len(stack) - 1; i >= 0; i-- {
		switch p := stack[i].(type) {
		case *ast.AssignStmt:
			if target && slices.Contains(p.Lhs, child.(ast.Expr)) {
				return true
			}
			return slices.IndexFunc(p.Lhs, func(e ast.Expr) bool { return !isBlank(e) }) < 0 && slices.Contains(p.Rhs, child.(ast.Expr))
		case *ast.IncDecStmt:
			return target
		case *ast.ValueSpec:
			return slices.IndexFunc(p.Names, func(n *ast.Ident) bool { return n.Name != "_" }) < 0
		case *ast.SelectorExpr:
			target = target && p.X == child
		case *ast.IndexExpr:
			target = target && p.X == child
		case *ast.StarExpr, *ast.ParenExpr:
		default:
			target = false
		}
		child = stack[i]
	}
	return false
}

func isBlank(e ast.Expr) bool {
	id, ok := ast.Unparen(e).(*ast.Ident)
	return ok && id.Name == "_"
}

// TestReads: whether a claim's check observes what the runs did is
// whether its func literal observes its second parameter, which an
// observer tells: a selector, an index or a method call on it or an alias
// of it, or passing either to a function that observes it. A name that
// shadows the parameter is another object, an assignment to it, or to
// blank identifiers alone, keeps nothing it reads, and an alias, a
// comparison with nil, or a builtin's argument observes nothing.
func TestReads(t *testing.T) {
	t.Parallel()
	const src = `package p

type updated struct{ n int }

func (u *updated) m() int { return u.n }

func get(w *updated) int { return w.n }

func ignore(w *updated) int { return 0 }

func named(_ *updated) int { return 0 }

func loop(w *updated) int { return loop(w) }

func forward(w *updated) int { return get(w) }

func same(w *updated) *updated { return w }

func nilOnly(w *updated) bool { return w == nil }

func anyOf(c int, ws ...*updated) int { return ws[c].n }

type holder struct{}

func (holder) get(w *updated) int { return w.n }

func pick[T any](v T, w *updated) int { return w.n }

var sink int

var checks = map[string]func(c int, u *updated) string{
	"a field":          func(c int, u *updated) string { sink = u.n; return "" },
	"an index":         func(c int, u *updated) string { var m map[int]int; m[u.n] = c; return "" },
	"a target's":       func(c int, u *updated) string { var m map[int]int; m[c] = u.n; return "" },
	"a method":         func(c int, u *updated) string { sink = u.m(); return "" },
	"a pointer's":      func(c int, u *updated) string { sink = (*u).n; return "" },
	"an alias's":       func(c int, u *updated) string { w := u; sink = w.n; return "" },
	"an alias's alias": func(c int, u *updated) string { var w *updated; w = u; x := (w); sink = x.n; return "" },
	"a copy's":         func(c int, u *updated) string { v := *u; sink = v.n; return "" },
	"captured":         func(c int, u *updated) string { f := func() int { return u.n }; sink = f(); return "" },
	"passed":           func(c int, u *updated) string { sink = get(u); return "" },
	"passed on":        func(c int, u *updated) string { sink = forward(u); return "" },
	"an alias passed":  func(c int, u *updated) string { w := u; sink = get(w); return "" },
	"passed variadic":  func(c int, u *updated) string { sink = anyOf(c, u, nil); return "" },
	"passed a method":  func(c int, u *updated) string { sink = holder{}.get(u); return "" },
	"passed generic":   func(c int, u *updated) string { sink = pick(c, u); return "" },
	"passed explicit":  func(c int, u *updated) string { sink = pick[int](c, u); return "" },
	"passed a literal": func(c int, u *updated) string { return func(w *updated) string { sink = w.n; return "" }(u) },
	"nothing":          func(c int, u *updated) string { return "" },
	"blank":            func(c int, u *updated) string { _ = u; return "" },
	"blank field":      func(c int, u *updated) string { _, _ = u.n, c; return "" },
	"blank var":        func(c int, u *updated) string { var _ = u.n; return "" },
	"blank passed":     func(c int, u *updated) string { _ = get(u); return "" },
	"shadowed":         func(c int, u *updated) string { if c > 0 { u := &updated{}; sink = u.n }; return "" },
	"a literal's":      func(c int, u *updated) string { return func(u *updated) string { sink = u.n; return "" }(nil) },
	"assigned":         func(c int, u *updated) string { u = nil; return "" },
	"field assigned":   func(c int, u *updated) string { u.n = c; return "" },
	"incremented":      func(c int, u *updated) string { u.n++; return "" },
	"an alias":         func(c int, u *updated) string { w := u; _ = w; return "" },
	"an alias kept":    func(c int, u *updated) string { w := u; if w != nil { sink = c }; return "" },
	"an alias's field assigned": func(c int, u *updated) string { w := u; w.n = c; return "" },
	"nil":              func(c int, u *updated) string { if u == nil { return "nil" }; return "" },
	"compared":         func(c int, u *updated) string { if u == (&updated{}) { sink = c }; return "" },
	"returned":         func(c int, u *updated) string { x := same(u); _ = x; return "" },
	"a builtin's":      func(c int, u *updated) string { println(u); return "" },
	"passed, ignored":  func(c int, u *updated) string { sink = ignore(u); return "" },
	"passed, unnamed":  func(c int, u *updated) string { sink = named(u); return "" },
	"passed in a loop": func(c int, u *updated) string { sink = loop(u); return "" },
	"passed, compared": func(c int, u *updated) string { if nilOnly(u) { sink = c }; return "" },
	"passed generic, not w": func(c int, u *updated) string { sink = pick(u, nil); return "" },
	"passed as a value": func(c int, u *updated) string { var f func(*updated) int = get; sink = f(u); return "" },
}

`
	fset := token.NewFileSet()
	f, err := parser.ParseFile(fset, "p.go", src, 0)
	if err != nil {
		t.Fatal(err)
	}
	info := &types.Info{Defs: map[*ast.Ident]types.Object{}, Uses: map[*ast.Ident]types.Object{}}
	if _, err := (&types.Config{}).Check("p", fset, []*ast.File{f}, info); err != nil {
		t.Fatal(err)
	}
	want := map[string]bool{
		"a field": true, "an index": true, "a target's": true, "a method": true,
		"a pointer's": true, "an alias's": true, "an alias's alias": true, "a copy's": true,
		"captured": true, "passed": true, "passed on": true, "an alias passed": true,
		"passed variadic": true, "passed a method": true, "passed generic": true,
		"passed explicit": true, "passed a literal": true,
	}
	got := map[string]bool{}
	var cases []string
	ast.Inspect(f, func(n ast.Node) bool {
		if kv, ok := n.(*ast.KeyValueExpr); ok {
			name, _ := strconv.Unquote(kv.Key.(*ast.BasicLit).Value)
			cases = append(cases, name)
			if readsParam(info, []*ast.File{f}, kv.Value.(*ast.FuncLit), 1) {
				got[name] = true
			}
		}
		return true
	})
	for name := range want {
		if !slices.Contains(cases, name) {
			t.Errorf("the case %q is no check of the source", name)
		}
	}
	if !maps.Equal(got, want) {
		t.Errorf("the checks that observe u are %v, want %v", slices.Sorted(maps.Keys(got)), slices.Sorted(maps.Keys(want)))
	}
}

// typedFiles are a package's files, as the type checker reads them.
type typedFiles struct {
	fset  *token.FileSet
	files []*ast.File
	info  *types.Info
}

// xtestTypes type-checks this package, the external tests, against its
// imports' export data, which go list builds, the package's own test
// build among them, as the package's tests type-check its source.
func xtestTypes(t *testing.T) typedFiles {
	t.Helper()
	cmd := exec.Command("go", "list", "-test", "-export", "-deps", "-json=ImportPath,Name,Dir,GoFiles,Export,ImportMap,ForTest", ".")
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("go list: %v\n%s", err, stderr.Bytes())
	}
	type listed struct {
		ImportPath, Name, Dir, Export, ForTest string
		GoFiles                                []string
		ImportMap                              map[string]string
	}
	exports := map[string]string{}
	var self *listed
	dec := json.NewDecoder(bytes.NewReader(out))
	for {
		var p listed
		if err := dec.Decode(&p); errors.Is(err, io.EOF) {
			break
		} else if err != nil {
			t.Fatal(err)
		}
		exports[p.ImportPath] = p.Export
		if p.Name == "hypercase_test" && p.ForTest != "" {
			self = &p
		}
	}
	if self == nil {
		t.Fatal("go list gave no external test package")
	}
	tf := typedFiles{fset: token.NewFileSet(), info: &types.Info{Defs: map[*ast.Ident]types.Object{}, Uses: map[*ast.Ident]types.Object{}}}
	for _, name := range self.GoFiles {
		f, err := parser.ParseFile(tf.fset, filepath.Join(self.Dir, name), nil, parser.SkipObjectResolution)
		if err != nil {
			t.Fatal(err)
		}
		tf.files = append(tf.files, f)
	}
	imp := importer.ForCompiler(tf.fset, "gc", func(path string) (io.ReadCloser, error) {
		if m, ok := self.ImportMap[path]; ok {
			path = m
		}
		if exports[path] == "" {
			return nil, fmt.Errorf("go list gave no export data for %s", path)
		}
		return os.Open(exports[path])
	})
	if _, err := (&types.Config{Importer: imp}).Check(self.ImportPath, tf.fset, tf.files, tf.info); err != nil {
		t.Fatalf("type-checking the external tests: %v", err)
	}
	return tf
}

// sameHypercase reports whether the update did with a hypercase what the normal run
// did: the same fate, files and product, written alike, and where both ran
// it, on the same input view. A probe that fails the hypercase in both, alike,
// fails it alike on any value. An update writes a known gap only to add
// framework files it lacks, upgraded, which the normal run says, as the
// normal run made them.
func sameHypercase(n, u hypercase.Observed) bool {
	if n.Fate != u.Fate || n.MarkedWithFiles != u.MarkedWithFiles || !maps.Equal(n.Product, u.Product) || n.Via != u.Via || n.Ran != u.Ran {
		return false
	}
	if n.Fate == "runs" && n.OnValue && u.OnValue && !maps.Equal(n.View, u.View) {
		return false
	}
	if u.MarkedWithFiles && u.Writable {
		for p, data := range u.Files {
			if made, ok := n.Files[p]; !ok || made != data || !slices.Contains(upgraded, p) {
				return false
			}
		}
		return len(u.Files) > 0
	}
	return n.Writable == u.Writable && maps.Equal(n.Files, u.Files)
}

// upgraded are the framework's files the upgrade adds to a known gap that
// lacks them, by path under its test's directory.
var upgraded = []string{"outcome", "inputs"}

func compareHypercases(a, b hypercaseKey) int {
	return strings.Compare(a.pkg+" "+a.c+" "+a.test, b.pkg+" "+b.c+" "+b.test)
}

// An indexed is an archive whose sections are indexed once: by name, by
// the hypercase whose files or product each is, and by the perturbation whose
// variant's inputs each is. A packed grid's judges read its one archive
// for each of its scenarios, so a scan of every section at each look
// would be quadratic in the grid.
type indexed struct {
	a      *archive.Archive
	byName map[string]string
	// hypercases holds each hypercase's out/<test>/<lang>/ and via/<test>/<lang>/ sections, by
	// name, under its input's prefix and its test, and products its
	// via/<test>/<lang>/ files, by their paths below it.
	hypercases, products map[hypercaseAt]map[string]string
	// inputs holds each perturbation's variant's in/ and delete sections, by
	// name, under the perturbation's name.
	inputs map[string]map[string]string
}

// A hypercaseAt is a hypercase of an archive: its input's prefix, and its test.
type hypercaseAt struct{ prefix, test string }

// index indexes an archive's sections.
func index(a *archive.Archive) *indexed {
	x := &indexed{a: a, byName: map[string]string{}, hypercases: map[hypercaseAt]map[string]string{}, products: map[hypercaseAt]map[string]string{}, inputs: map[string]map[string]string{}}
	add := func(m map[hypercaseAt]map[string]string, k hypercaseAt, name, data string) {
		if m[k] == nil {
			m[k] = map[string]string{}
		}
		m[k][name] = data
	}
	for _, s := range a.Sections {
		data := string(s.Data)
		x.byName[s.Name] = data
		m, err := archive.ParseMember(s.Name)
		if err != nil {
			continue
		}
		id, top := m.Input(), m.Top()
		switch {
		case (top == archive.Out || top == archive.Via) && m.Test().Lang() == lang.Go:
			k := hypercaseAt{id.Prefix(), m.Test().Name()}
			add(x.hypercases, k, s.Name, data)
			if top == archive.Via {
				add(x.products, k, m.Path(), data)
			}
		case id.Kind() == archive.Perturbation && (top == archive.In || top == archive.Delete):
			if x.inputs[id.Name()] == nil {
				x.inputs[id.Name()] = map[string]string{}
			}
			x.inputs[id.Name()][s.Name] = data
		}
	}
	return x
}

// hypercaseSections returns a hypercase's files and product in an archive, by
// section.
func hypercaseSections(x *indexed, prefix, test string) map[string]string {
	return maps.Clone(x.hypercases[hypercaseAt{prefix, test}])
}

// product returns a file morphism's hypercase's product in an archive, by its
// files' paths below via/<test>/<lang>/.
func product(x *indexed, prefix, test string) map[string]string {
	return maps.Clone(x.products[hypercaseAt{prefix, test}])
}

// inputs returns a perturbation's variant's committed inputs in an archive,
// by section.
func inputs(x *indexed, tr string) map[string]string {
	return maps.Clone(x.inputs[tr])
}

// written checks each hypercase the update records against the archive after it:
// a hypercase it wrote holds its files, and a file morphism's its product, and
// a hypercase it didn't write is as it was. Each range of an inputs file it
// wrote names a section of the hypercase's view's directories, which holds the
// bytes the view had at the range's path, and lines of them (inputsHeld).
func (j *judge) written() {
	t := j.t
	t.Helper()
	for _, k := range slices.SortedFunc(maps.Keys(j.u.hypercases), func(a, b hypercaseKey) int { return strings.Compare(a.c+" "+a.test, b.c+" "+b.test) }) {
		ur := j.u.hypercases[k]
		prefix := ur.Prefix
		if !ur.Ran || !ur.Writable {
			if !maps.Equal(hypercaseSections(j.before, prefix, k.test), hypercaseSections(j.u.after, prefix, k.test)) {
				t.Errorf("%s, %s, in %s: the update records it wrote nothing for the hypercase, and the hypercase changed: %+v", k.c, k.test, k.pkg, ur)
			}
			continue
		}
		if msg := hypercaseWritten(j.u.after, ur); msg != "" {
			t.Errorf("%s, %s, in %s: %s", k.c, k.test, k.pkg, msg)
		}
		if _, ok := ur.Files["inputs"]; ok {
			if msg := inputsHeld(j.u.after, ur, j.gapOnPath(ur), j.unowned(ur)); msg != "" {
				t.Errorf("%s, %s, in %s: %s", k.c, k.test, k.pkg, msg)
			}
		}
	}
}

// unowned reports whether a hypercase is of a perturbation's variant that no
// package owns: no update rewrites the variant's inputs, so its own
// sections keep the bytes they had, and the update ran the hypercase on what
// the perturbation makes.
func (j *judge) unowned(ur hypercase.Observed) bool {
	id, _ := archive.SplitInput(ur.Prefix)
	return id.Kind() == archive.Perturbation && !j.u.owners[id.Name()]
}

// gapOnPath reports whether the last file morphism on a hypercase's path, the
// one whose product the hypercase's ranges name, has a hypercase that a gap marks and
// that has committed files in the update, in any package: the archive then
// keeps the morphism's committed product, and the hypercase's view is what the
// morphism made.
func (j *judge) gapOnPath(ur hypercase.Observed) bool {
	if len(ur.Path) == 0 {
		return false
	}
	for k, o := range j.u.hypercases {
		if k.c == ur.Input && k.prefix == ur.Prefix && k.test == ur.Path[0] && o.MarkedWithFiles {
			return true
		}
	}
	return false
}

// inputsHeld says how the inputs file an update wrote for a hypercase doesn't
// map it into the hypercase's view, or "". Each range names, as revmap's
// File.Resolve resolves it in the hypercase's language, a section under the
// directory that commits the view's files: past a file morphism, the last
// one's product's, <prefix>via/<morphism>/<lang>/; otherwise in/, or the input's
// own <prefix>in/. The section holds the bytes the view had at its path,
// and the range's lines are lines of them, unless the update left the
// section as it was: past a file morphism whose hypercase a gap marks while it
// has committed files, gapPast, or in the own in/ of a perturbation's
// variant no package owns, unowned.
func inputsHeld(x *indexed, ur hypercase.Observed, gapPast, unowned bool) string {
	files, err := revmap.Parse([]byte(ur.Files["inputs"]))
	if err != nil {
		return fmt.Sprintf("the update wrote an inputs file that doesn't parse: %v", err)
	}
	dirs := []string{ur.Prefix + "in/", "in/"}
	if len(ur.Path) > 0 {
		dirs = []string{inputAt(ur.Prefix).ViaDir(goTest(ur.Path[0]))}
	}
	for _, f := range files {
		f = f.Resolve(goTest(ur.Test), false) // only its ranges are read
		for _, r := range f.Ranges {
			var p string
			ok := false
			for _, d := range dirs {
				if p, ok = strings.CutPrefix(r.Section, d); ok {
					break
				}
			}
			if !ok {
				return fmt.Sprintf("the inputs file maps %s to the section %s, under none of %q, which commit the files of the hypercase's view", f.Path, r.Section, dirs)
			}
			if gapPast || unowned && ur.Prefix != "" && strings.HasPrefix(r.Section, ur.Prefix+"in/") {
				continue
			}
			view, inView := ur.View[p]
			got, held := section(x, r.Section)
			lines := strings.Count(view, "\n")
			if view != "" && !strings.HasSuffix(view, "\n") {
				lines++
			}
			switch {
			case !inView:
				return fmt.Sprintf("the inputs file maps %s to the section %s, and the hypercase's view has no file %s", f.Path, r.Section, p)
			case !held || got != view:
				return fmt.Sprintf("the inputs file maps %s to the section %s, which holds %q, and the hypercase's view had %q at %s", f.Path, r.Section, got, view, p)
			case r.End > lines:
				return fmt.Sprintf("the inputs file maps %s to lines %d to %d of the section %s, which has %d", f.Path, r.Start, r.End, r.Section, lines)
			}
		}
	}
	return ""
}

// hypercaseWritten says how an archive doesn't hold what an update records it
// wrote for a hypercase: its files, and a file morphism's product, or "".
func hypercaseWritten(x *indexed, ur hypercase.Observed) string {
	out := inputAt(ur.Prefix).OutDir(goTest(ur.Test))
	for _, p := range slices.Sorted(maps.Keys(ur.Files)) {
		data := ur.Files[p]
		if got, ok := section(x, out+p); !ok || got != data {
			return fmt.Sprintf("the update records it wrote %s as %q, and the archive has %q", p, data, got)
		}
	}
	if ur.Via {
		got := product(x, ur.Prefix, ur.Test)
		if got == nil {
			got = map[string]string{}
		}
		want := ur.Product
		if want == nil {
			want = map[string]string{}
		}
		if !maps.Equal(got, want) {
			return fmt.Sprintf("the update records it wrote the product %v, and the archive has %v", want, got)
		}
	}
	return ""
}

// The chain fixture's edits of what import makes now, each under
// in/import/, and of what prices commits.
var (
	chainF = []gridEdit{
		{"F0 none", func(*archive.Archive) {}},
		{"F1 probe r1", insert("in/import/out/evaluate/probe", "r1\n", "in/import/out/quote/")},
		{"F2 probe-panic", insert("in/import/out/evaluate/probe-panic", "pp\n", "in/import/out/quote/")},
		{"F3 probe empty", insert("in/import/out/evaluate/probe", "\n", "in/import/out/quote/")},
		{"F4 probe bad", insert("in/import/out/evaluate/probe", "one\ntwo\n", "in/import/out/quote/")},
		{"F5 resolve error", insert("in/import/out/resolve/error", "boom\n", "in/import/out/quote/")},
		{"F6 parse error", insert("in/import/out/parse/error", "bad\n", "in/import/out/quote/")},
		{"F7 import errs, stated", seq(insert("flaws", "unterminated\n", "in/"), insert("in/import/error", "line 1\n", "in/import/out/"))},
		{"F8 import fault", insert("in/import/fail", "gen\n", "in/import/out/")},
		{"F9 values change", set("in/import/out/evaluate/out/values.txt", "a1 4\nb1 8\n")},
		{"F10 evaluate error", insert("in/import/out/evaluate/error", "e\n", "in/import/out/quote/")},
		{"F11 evaluate panic", insert("in/import/out/evaluate/panic", "ep\n", "in/import/out/quote/")},
		{"F12 import errs", insert("in/import/error", "line 1\n", "in/import/out/")},
		{"F13 evaluate errorf", insert("in/import/out/evaluate/errorf", "e\n", "in/import/out/quote/")},
		{"F14 evaluate makes no output", drop("in/import/out/evaluate/out/values.txt")},
	}
	chainC = []gridEdit{
		{"C0 none", func(*archive.Archive) {}},
		{"C1 import error committed", insert("out/import/go/error.txt", "stale\n", "out/import/go/inputs")},
		{"C2 import outcome missing", drop("out/import/go/outcome")},
		{"C3 import outcome stopped foo", set("out/import/go/outcome", "stopped foo\n")},
		{"C4 via probe stale", insert("via/import/go/evaluate/probe", "stale\n", "via/import/go/quote/")},
		{"C5 via probe empty", insert("via/import/go/evaluate/probe", "\n", "via/import/go/quote/")},
		{"C6 via probe bad", insert("via/import/go/evaluate/probe", "one\ntwo\n", "via/import/go/quote/")},
		{"C7 via probe-panic", insert("via/import/go/evaluate/probe-panic", "sp\n", "via/import/go/quote/")},
		{"C8 via resolve error", insert("via/import/go/resolve/error", "stale\n", "via/import/go/quote/")},
		{"C9 via parse error", insert("via/import/go/parse/error", "stale\n", "via/import/go/quote/")},
		{"C10 via values", set("via/import/go/evaluate/out/values.txt", "a1 9\n")},
		{"C11 via extra Z9", insert("via/import/go/quote/Z9", "9\n", "out/")},
		{"C12 via drop A1", drop("via/import/go/quote/A1")},
		{"C13 out stray", insert("out/evaluate/go/stray.txt", "s\n", "out/evaluate/go/values.txt")},
		{"C14 out drop values", drop("out/evaluate/go/values.txt")},
		{"C15 via evaluate panic", insert("via/import/go/evaluate/panic", "sp\n", "via/import/go/quote/")},
		{"C16 via undeclared out", insert("via/import/go/evaluate/out/zz.json", "x\n", "via/import/go/evaluate/out/values.txt")},
		{"C17 via evaluate error", insert("via/import/go/evaluate/error", "stale\n", "via/import/go/quote/")},
		{"C18 evaluate outcome skipped", set("out/evaluate/go/outcome", "skipped x\n")},
		{"C19 via undeclared out and values", seq(insert("via/import/go/evaluate/out/zz.json", "x\n", "via/import/go/evaluate/out/values.txt"), set("via/import/go/evaluate/out/values.txt", "a1 9\n"))},
		{"C20 via evaluate errorf", insert("via/import/go/evaluate/errorf", "stale\n", "via/import/go/quote/")},
		{"C21 via evaluate fatal", insert("via/import/go/evaluate/fatal", "stale\n", "via/import/go/quote/")},
		{"C22 via values, b1 kept", set("via/import/go/evaluate/out/values.txt", "a1 9\nb1 6\n")},
		{"C23 evaluate's files deleted", drop("out/evaluate/go/")},
	}
	// louderC edits louder's variant of prices: its committed inputs, and
	// what its hypercases commit.
	louderC = []gridEdit{
		{"V0 none", func(*archive.Archive) {}},
		{"V1 inputs import/error", insert("perturbation/louder/go/in/import/error", "line 1\n", "perturbation/louder/go/in/import/out/")},
		{"V2 inputs values stale", set("perturbation/louder/go/in/import/out/evaluate/out/values.txt", "A1 9\n")},
		{"V3 via probe-panic", insert("perturbation/louder/go/via/import/go/evaluate/probe-panic", "x\n", "perturbation/louder/go/via/import/go/evaluate/out/")},
		{"V4 via probe stale", insert("perturbation/louder/go/via/import/go/evaluate/probe", "stale\n", "perturbation/louder/go/via/import/go/evaluate/out/")},
		{"V5 delete-only inputs, and a stray", seq(insert("perturbation/louder/go/delete", "nothing/here\n", "perturbation/louder/go/via/"), insert("perturbation/louder/go/out/evaluate/go/stray.txt", "s\n", "perturbation/louder/go/out/evaluate/go/values.txt"))},
		{"V6 inputs undeclared", insert("perturbation/louder/go/in/import/out/undeclared/x", "x\n", "perturbation/louder/go/in/import/out/evaluate/")},
		{"V7 inputs import/fail", insert("perturbation/louder/go/in/import/fail", "x\n", "perturbation/louder/go/in/import/out/")},
		{"V8 inputs import/panic", insert("perturbation/louder/go/in/import/panic", "x\n", "perturbation/louder/go/in/import/out/")},
		{"V9 inputs probe", insert("perturbation/louder/go/in/import/out/evaluate/probe", "r9\n", "perturbation/louder/go/in/import/out/evaluate/out/")},
		{"V10 inputs import/error, and via drops A1", seq(insert("perturbation/louder/go/in/import/error", "line 1\n", "perturbation/louder/go/in/import/out/"), drop("perturbation/louder/go/via/import/go/quote/A1"))},
		{"V11 no inputs", drop("perturbation/louder/go/in/")},
	}
)

// The chain-twice fixture's edits of what export makes now, under
// in/export/, and of what sheet commits.
var (
	twiceF = []gridEdit{
		{"T0 none", func(*archive.Archive) {}},
		{"T1 export errs, stated", seq(insert("flaws", "unterminated\n", "in/"), insert("in/export/error", "x\n", "in/export/out/"))},
		{"T2 export errs", insert("in/export/error", "x\n", "in/export/out/")},
		{"T3 export fault", insert("in/export/fail", "gen\n", "in/export/out/")},
		{"T4 export panic", insert("in/export/panic", "xp\n", "in/export/out/")},
		{"T5 export makes import/error", insert("in/export/out/import/error", "ie\n", "in/export/out/import/out/")},
		{"T6 export makes import/fail", insert("in/export/out/import/fail", "if\n", "in/export/out/import/out/")},
		{"T7 export's A1 changed", set("in/export/out/import/out/quote/A1", "4\n")},
		{"T8 export makes import/panic", insert("in/export/out/import/panic", "ip\n", "in/export/out/import/out/")},
		{"T9 export undeclared", set("in/export/out/zz", "z\n")},
		{"T10 import undeclared", set("in/export/out/import/out/undeclared/x", "x\n")},
	}
	twiceC = []gridEdit{
		{"D0 none", func(*archive.Archive) {}},
		{"D1 via export drops A1", drop("via/export/go/import/out/quote/A1")},
		{"D2 via export import/error", insert("via/export/go/import/error", "stale\n", "via/export/go/import/out/")},
		{"D3 via export import/fail", insert("via/export/go/import/fail", "stale\n", "via/export/go/import/out/")},
		{"D4 via export import/panic", insert("via/export/go/import/panic", "stale\n", "via/export/go/import/out/")},
		{"D5 export error committed", insert("out/export/go/error.txt", "stale\n", "out/export/go/inputs")},
		{"D6 export outcome missing", drop("out/export/go/outcome")},
		{"D7 via import Z9", insert("via/import/go/quote/Z9", "9\n", "out/")},
		{"D8 via import drops A1", drop("via/import/go/quote/A1")},
		{"D9 import error committed", insert("out/import/go/error.txt", "stale\n", "out/import/go/inputs")},
		{"D10 list files stale", set("out/list/go/files.txt", "0 files\n")},
		{"D11 via export A1 changed", set("via/export/go/import/out/quote/A1", "4\n")},
		{"D12 via export import undeclared", insert("via/export/go/import/out/undeclared/x", "x\n", "via/import/go/")},
		{"D13 export outcome stopped foo", set("out/export/go/outcome", "stopped foo\n")},
	}
)

// The perturbations fixture's edits of twice's base, and of what upper's
// variant commits, on a path with no file morphism.
var (
	perturbationsF = []gridEdit{
		{"B0 none", func(*archive.Archive) {}},
		{"B1 evaluate probe", insert("in/evaluate/probe", "r1\n", "in/evaluate/out/")},
		{"B2 resolve error", insert("in/resolve/error", "A1 -> A1: cycle\n", "in/evaluate/out/")},
		{"B3 values change", set("in/evaluate/out/values.txt", "a1 seven\n")},
		{"B4 evaluate probe-panic", insert("in/evaluate/probe-panic", "pp\n", "in/evaluate/out/")},
		{"B5 evaluate probe empty", insert("in/evaluate/probe", "\n", "in/evaluate/out/")},
		{"B6 evaluate error", insert("in/evaluate/error", "e\n", "in/evaluate/out/")},
	}
	perturbationsC = []gridEdit{
		{"U0 none", func(*archive.Archive) {}},
		{"U1 inputs resolve error", insert("perturbation/upper/go/in/resolve/error", "A1 -> A1: cycle\n", "perturbation/upper/go/out/")},
		{"U2 inputs evaluate probe", insert("perturbation/upper/go/in/evaluate/probe", "a stale reason\n", "perturbation/upper/go/out/")},
		{"U3 inputs delete values", insert("perturbation/upper/go/delete", "evaluate/out/values.txt\n", "perturbation/upper/go/out/")},
		{"U4 delete-only inputs, and a stray", seq(insert("perturbation/upper/go/delete", "nothing/here\n", "perturbation/upper/go/out/"), insert("perturbation/upper/go/out/evaluate/go/stray.txt", "a stray\n", "perturbation/upper/go/out/evaluate/go/values.txt"))},
		{"U5 inputs evaluate probe-panic", insert("perturbation/upper/go/in/evaluate/probe-panic", "sp\n", "perturbation/upper/go/out/")},
		{"U6 inputs evaluate probe empty", insert("perturbation/upper/go/in/evaluate/probe", "\n", "perturbation/upper/go/out/")},
		{"U7 inputs values stale", set("perturbation/upper/go/in/evaluate/out/values.txt", "A1 NINE\n")},
		{"U8 evaluate outcome stopped foo", set("perturbation/upper/go/out/evaluate/go/outcome", "stopped foo\n")},
		{"U9 inputs evaluate error", insert("perturbation/upper/go/in/evaluate/error", "stale\n", "perturbation/upper/go/out/")},
		{"U10 inputs delete resolve/error, and evaluate outcome stopped foo", seq(insert("perturbation/upper/go/delete", "resolve/error\n", "perturbation/upper/go/out/"), set("perturbation/upper/go/out/evaluate/go/outcome", "stopped foo\n"))},
		{"U11 inputs delete empty", insert("perturbation/upper/go/delete", "", "perturbation/upper/go/out/")},
	}
)

// closingGrids are the grids TestClosings runs.
func closingGrids() []closingGrid {
	const prices = "testdata/export/prices.txtar"
	const sheet = "testdata/grid/sheet.txtar"
	chainRemove := []string{"testdata/export/empty.txtar", "testdata/export/names.txtar", "testdata/export/looped.txtar", "testdata/script/plain.txtar"}
	chain := closingGrid{fixture: "chain", remove: chainRemove, archive: prices, pkgs: []childRun{{pkg: "", registration: "chain"}}}
	twice := closingGrid{fixture: "chain-twice", archive: sheet, pkgs: []childRun{{pkg: "", registration: "chain-twice"}}}
	writeB := func(s *sandbox) { s.write("b/corpus_test.go", []byte(packageTestFile), "./b is a package with tests") }

	var gs []closingGrid
	add := func(name string, g closingGrid, scs []gridScenario) {
		g.name, g.scenarios = name, scs
		gs = append(gs, g)
	}
	// chain: one package owns import, a file morphism, and the ladder and
	// suites past it.
	add("chain", chain, cross(chainF, chainC))
	// louder: the perturbation's variant past import, which it declines where
	// evaluate makes no output.
	add("louder", chain, cross(editsOf(chainF, "F0", "F1", "F5", "F9", "F12", "F14"), louderC))
	// gap-<test>: a gap marks a hypercase of import, or past it,
	// whose test fails on the base's b1, which the doubled variant and
	// louder's change.
	chainGaps := map[string]gap{
		"import":   {"import", "in/import/fail-on", "b1 6", "in/import/out/"},
		"evaluate": {"evaluate", "in/import/out/evaluate/fail-on", "b1 6", "in/import/out/evaluate/out/"},
		"list":     {"list", "in/import/out/list/fail-on", "b1 6", "in/import/out/quote/"},
	}
	for _, test := range []string{"import", "evaluate", "list"} {
		g := chain
		g.prep = chainGaps[test].prep(prices, nil)
		add("gap-"+test, g, cross(editsOf(chainF, "F0", "F1", "F2", "F3", "F5", "F8", "F9", "F12"), editsOf(chainC, "C0", "C1", "C4", "C5", "C8", "C10", "C11", "C22", "C23")))
	}
	// gap-outcome-<test>: a gap marks a hypercase that commits no
	// outcome.
	for _, test := range []string{"evaluate", "import"} {
		g := chain
		g.prep = chainGaps[test].prep(prices, nil)
		add("gap-outcome-"+test, g, cross([]gridEdit{{"no outcome", drop(archive.InputID{}.Out(goTest(test), archive.OutcomeFile).String())}}, editsOf(chainF, "F0", "F9")))
	}
	// variants-gap: a variant/* line for import, whose hypercase fails on the
	// base's b1, marks none: doubled's import passes, and unclosed's errs as
	// its flaw says.
	{
		g := chain
		g.prep = chainGaps["import"].prep(prices, nil)
		add("variants-gap", g, []gridScenario{{name: "variant/* import marks none", edits: []gridEdit{{"variant/* import", set("gaps", "import/go The importer reads quoted fields. Waits on sheets#9.\nvariant/* import/go The importer reads quoted fields. Waits on sheets#9.\n")}}}})
	}
	// chain-render: import errs on quoted, and the project's RenderError
	// panics on its error, so the update writes nothing for import's hypercase,
	// or for the hypercases past it.
	render := closingGrid{fixture: "chain-render", archive: "testdata/export/quoted.txtar", pkgs: []childRun{{pkg: "", registration: "chain-render"}}}
	add("chain-render", render, cross([]gridEdit{
		{"R0 none", func(*archive.Archive) {}},
		{"R1 import errs, and the renderer panics", seq(set("flaws", "circular\nunterminated\n"), insert("in/import/error", "line 1: unclosed quote\n", "in/quote/"), insert("in/render/panic", "the renderer panicked\n", "via/"))},
	}))
	// chain-twice: export, then import, two file morphisms in sequence.
	add("chain-twice", twice, cross(twiceF, twiceC))
	// chain-twice-gap-<test>: a gap marks a hypercase of export,
	// or past it, whose test fails on the grid's A1, which T7 changes.
	twiceGaps := map[string]gap{
		"export": {"export", "in/export/fail-on", "3", "in/export/out/"},
		"import": {"import", "in/export/out/import/fail-on", "3", "in/export/out/import/out/"},
		"list":   {"list", "in/export/out/import/out/list/fail-on", "3", "in/export/out/import/out/quote/"},
	}
	for _, test := range []string{"export", "import", "list"} {
		g := twice
		g.prep = twiceGaps[test].prep(sheet, nil)
		add("chain-twice-gap-"+test, g, cross(editsOf(twiceF, "T0", "T1", "T3", "T7"), editsOf(twiceC, "D0", "D1", "D2", "D5", "D7", "D11")))
	}
	// chain-twice-shared: ./b owns import and list, and only uses export.
	shared := twice
	shared.prep = writeB
	shared.pkgs = []childRun{{pkg: "", registration: "chain-twice-a"}, {pkg: "b", registration: "chain-twice-b"}}
	shared.unowned = map[string]string{"b import": "export", "b list": "export"}
	sharedC := editsOf(twiceC, "D0", "D1", "D2", "D5", "D7", "D8", "D10", "D11", "D12")
	add("chain-twice-shared", shared, cross(twiceF, sharedC))
	for _, test := range []string{"import", "list"} {
		g := shared
		g.prep = twiceGaps[test].prep(sheet, writeB)
		add("chain-twice-shared-gap-"+test, g, cross(sharedC))
	}
	// chain-shared: ./b owns evaluate, whose probe runs past import, which
	// it only uses, and louder, which the root package only uses.
	cs := closingGrid{
		fixture: "chain-shared", archive: prices,
		pkgs:    []childRun{{pkg: "", registration: "chain-a"}, {pkg: "b", registration: "chain-b"}},
		unowned: map[string]string{"b evaluate": "import", "b list": "import"},
	}
	csF, csC := editsOf(chainF, "F0", "F1", "F3", "F5", "F9", "F12"), slices.Concat(editsOf(chainC, "C0", "C1", "C4", "C5", "C10", "C13"), editsOf(louderC, "V1", "V5"))
	add("chain-shared", cs, cross(csF, csC))
	// chain-shared-gap-evaluate: a gap marks evaluate's hypercase,
	// whose test fails on the base's a1.
	csGap := cs
	csGap.prep = gap{"evaluate", "in/import/out/evaluate/fail-on", "a1 3", "in/import/out/evaluate/out/"}.prep(prices, nil)
	add("chain-shared-gap-evaluate", csGap, cross(csF, csC))
	// perturbations: upper's variant, with no file morphism on any path.
	tr := closingGrid{
		fixture: "perturbations", archive: "testdata/script/twice.txtar",
		remove: []string{"testdata/script/errs.txtar", "testdata/script/garbled.txtar"},
		prep: func(s *sandbox) {
			s.edit("testdata/script/twice.txtar", "evaluate writes a file", set("in/evaluate/out/values.txt", "a1 six\n"))
		},
		pkgs: []childRun{{pkg: "", registration: "tr-ladder-eval"}},
	}
	add("perturbations", tr, cross(perturbationsF, perturbationsC))
	// perturbations-unowned: no package owns upper, or looped. The root
	// package owned them for the first update, which wrote their variants'
	// inputs.
	unowned := closingGrid{
		fixture: "perturbations", archive: "testdata/script/twice.txtar",
		remove: []string{"testdata/script/errs.txtar", "testdata/script/garbled.txtar"},
		prep: func(s *sandbox) {
			writeB(s)
			s.passes(s.update("perturbations"))
		},
		pkgs: []childRun{{pkg: "", registration: "tr-unowned"}, {pkg: "b", registration: "tr-b"}},
	}
	inputsEdits := []gridEdit{
		{"W0 none", func(*archive.Archive) {}},
		{"W1 inputs values stale", set("perturbation/upper/go/in/do/out/values.txt", "A1 SEVEN\n")},
		{"W2 inputs delete empty", insert("perturbation/upper/go/delete", "", "perturbation/upper/go/out/")},
	}
	add("perturbations-unowned", unowned, cross(inputsEdits))
	// perturbations-unowned-noroot: perturbations-unowned, where no package
	// declares the root package, so no root-package check runs.
	noroot := unowned
	noroot.pkgs = []childRun{{pkg: "", registration: "tr-unowned-noroot"}, {pkg: "b", registration: "tr-b"}}
	add("perturbations-unowned-noroot", noroot, cross(inputsEdits))
	return gs
}
