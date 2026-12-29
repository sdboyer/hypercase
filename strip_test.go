package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// Strip's tests run hypercase strip as a person does, from the command
// built from ./cmd/hypercase, over the fixture strip: a module of two
// packages over one corpus root. The root package owns import, parse and
// resolve, and the check cases; ./b uses them, and owns evaluate, list,
// the perturbation louder and the check products. Its archives hold only
// hand-written sections: an export, prices, with the hand-written variant
// doubled, which import makes a script of, and a script, plain, with the
// hand-written variant more.

var stripRegistrations = map[string]func(){
	"strip-a": func() { chain(project, exportType, own(importConverter, parse, resolve, casesCheck)) },
	"strip-b": func() { stripB(exportType, own(evaluate, list, louder, exportCheck)) },
	// louder dropped from the export type, as both packages register it.
	"strip-a-plain": func() { chain(project, plainExportType, own(importConverter, parse, resolve, casesCheck)) },
	"strip-b-plain": func() { stripB(plainExportType, own(evaluate, list, exportCheck)) },
	// A corpus root inside the module-root corpus's testdata/, with its own
	// root-package check.
	"strip-inner": func() {
		hypercase.Register(project, hypercase.Root("testdata/inner"), rootPkg, scriptType, own(echo))
	},
}

func stripB(export decl.Type[Export], owned hypercase.Option) {
	hypercase.Register(append([]any{project, scriptType, export, hypercase.Use(importConverter, parse, resolve), owned}, chainFlaws...)...)
}

// stripModule is the update over the whole fixture strip, as go test ./...
// runs it: both packages at once.
var stripModule = []childRun{{"", "strip-a", true}, {"b", "strip-b", true}}

// hypercaseCmd is the hypercase command, built once for the tests that run
// it, in a temp dir TestMain removes.
var hypercaseCmd struct {
	once      sync.Once
	dir, path string
	err       error
}

func TestMain(m *testing.M) {
	code := m.Run()
	if hypercaseCmd.dir != "" {
		os.RemoveAll(hypercaseCmd.dir)
	}
	os.Exit(code)
}

func hypercaseBinary(t *testing.T) string {
	t.Helper()
	hypercaseCmd.once.Do(func() {
		dir, err := os.MkdirTemp("", "hypercase-cmd-")
		if err != nil {
			hypercaseCmd.err = err
			return
		}
		hypercaseCmd.dir, hypercaseCmd.path = dir, filepath.Join(dir, "hypercase")
		if out, err := exec.Command("go", "build", "-o", hypercaseCmd.path, "./cmd/hypercase").CombinedOutput(); err != nil {
			hypercaseCmd.err = fmt.Errorf("go build ./cmd/hypercase: %v\n%s", err, out)
		}
	})
	if hypercaseCmd.err != nil {
		t.Fatal(hypercaseCmd.err)
	}
	return hypercaseCmd.path
}

// strip runs hypercase strip at the sandbox's module root, as a person
// does, and records it.
func (s *sandbox) strip(args ...string) result {
	s.t.Helper()
	cmd := exec.Command(hypercaseBinary(s.t), append([]string{"strip"}, args...)...)
	cmd.Dir = s.dir
	out, err := cmd.CombinedOutput()
	r := result{out: s.normalize(out)}
	var exit *exec.ExitError
	if errors.As(err, &exit) {
		r.code = exit.ExitCode()
	} else if err != nil {
		s.t.Fatalf("running hypercase strip: %v", err)
	}
	fmt.Fprintf(&s.transcript, "$ %s\n%s", strings.Join(append([]string{"hypercase", "strip"}, args...), " "), r.out)
	if r.code != 0 {
		fmt.Fprintf(&s.transcript, "[exit %d]\n", r.code)
	}
	return r
}

// settle runs the update, its packages at once, until a pass changes
// nothing, and returns that pass's results. How many passes write depends
// on how the packages' runs interleave, so only the last pass, which
// changes nothing, is recorded.
func (s *sandbox) settle(runs ...childRun) []result {
	s.t.Helper()
	for pass := 1; ; pass++ {
		before := s.snapshot()
		rs := s.execParallel(runs...)
		if maps.EqualFunc(before, s.snapshot(), bytes.Equal) {
			s.note("the update, run until a pass changes nothing; that pass:")
			s.recordAll(runs, rs)
			return rs
		}
		if pass == 5 {
			s.t.Fatalf("the update still changes files after %d passes", pass)
		}
	}
}

// staleFiles are files stale leaves that an update deletes, since they are
// stale entries: a removed test's outcome, in the base and in a
// hand-written variant, a dropped perturbation's input, a dropped file
// converter's product and a corpus check's findings.
var staleFiles = map[string]string{
	"testdata/hypercase/go/b/export/prices/out/nutrition/outcome":                    "passed\n",
	"testdata/hypercase/go/b/export/prices/variant/doubled/out/nutrition/outcome":    "passed\n",
	"testdata/hypercase/go/b/export/prices/perturbation/gone/in/import/out/quote/A1": "3\n",
	"testdata/hypercase/go/~/export/prices/via/gone/quote/A1":                        "3\n",
	"testdata/hypercase/go/b/checks/old.txt":                                         "export/prices old\n",
}

// leftFiles are files stale leaves that no update deletes, and what the
// normal run of the package whose harness directory has each says of it:
// an output list no longer produces, and three files the layout of a
// harness directory has no place for, one of them a .DS_Store, which a
// file manager leaves in a directory it shows. A harness directory skips
// no name that starts with a dot, since a case's output may have one.
var leftFiles = map[string]struct{ data, says string }{
	"testdata/hypercase/go/b/export/prices/out/list/old.txt": {"stale\n", "out/list/old.txt is an output the run no longer produces"},
	"testdata/hypercase/go/b/export/prices/notes.txt":        {"Notes on prices.\n", "testdata/hypercase/go/b/export/prices/notes.txt is a file a harness directory has no place for"},
	"testdata/hypercase/go/~/export/prices/.DS_Store":        {"Bud1\n", "testdata/hypercase/go/~/export/prices/.DS_Store is a file a harness directory has no place for"},
	"testdata/hypercase/go/~/notes.txt":                      {"Notes.\n", "testdata/hypercase/go/~/notes.txt is a file a harness directory has no place for"},
}

// stale leaves the files of staleFiles and leftFiles.
func (s *sandbox) stale() {
	s.t.Helper()
	for _, p := range slices.Sorted(maps.Keys(staleFiles)) {
		s.write(p, []byte(staleFiles[p]), "a file a person left")
	}
	for _, p := range slices.Sorted(maps.Keys(leftFiles)) {
		s.write(p, []byte(leftFiles[p].data), "a file a person left")
	}
}

// TestStripRegenerates: strip, then the module's update until it changes
// nothing, reaches what the update reaches from the archives alone, the
// fixture as committed: every file is byte for byte the same. The update
// alone deletes the stale entries a person left, but leaves an output no
// test produces and the files a harness directory has no place for, on
// which the normal runs fail, until strip, or a person, removes them.
func TestStripRegenerates(t *testing.T) {
	t.Parallel()
	fresh := newSandbox(t, "strip")
	for _, r := range fresh.settle(stripModule...) {
		fresh.passes(r)
	}
	want := fresh.snapshot()

	alone := newSandbox(t, "strip")
	alone.settle(stripModule...)
	alone.stale()
	alone.settle(stripModule...)
	for _, p := range slices.Sorted(maps.Keys(staleFiles)) {
		if alone.exists(p) {
			t.Errorf("the update left %s", p)
		}
	}
	runs := map[string]result{"testdata/hypercase/go/~/": alone.normal("strip-a"), "testdata/hypercase/go/b/": alone.run("b", "strip-b", false)}
	for _, p := range slices.Sorted(maps.Keys(leftFiles)) {
		if !alone.exists(p) {
			t.Errorf("the update removed %s", p)
		}
		for dir, r := range runs {
			if strings.HasPrefix(p, dir) {
				alone.fails(r, leftFiles[p].says)
			}
		}
	}

	s := newSandbox(t, "strip")
	s.note("two other copies of the fixture: one updated as it is committed, the fresh copy, and one left stale like this one and updated alone, which keeps the files no update deletes")
	s.settle(stripModule...)
	s.stale()
	s.passes(s.strip())
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.unchanged(want)
	s.done()
}

// TestStripGaps: list's test fails on prices, where a gap marks its
// case, which the update writes as a known gap. A known gap whose
// committed files differ from what the code now produces keeps them
// through strip and the update, and fails as a known gap. With --gaps,
// strip removes them, and the update writes what the code produces, as in
// the fresh copy. The gap stays, and the case it still marks, whose
// test still fails, is a known gap again, with files that match.
func TestStripGaps(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.edit(prices, "a known gap marks list's case, whose test fails on prices, and only on prices", func(a *archive.Archive) {
		insert("gaps", "list/go Lists one file too few. Waits on sheets#1.\n", "variant/")(a)
		// list fails where another file of its view contains a1 3, as
		// evaluate/out/values.txt does in prices and in doubled, which
		// deletes the instruction, and not in louder's variant, which
		// uppercases it.
		insert("in/import/out/list/fail-on", "a1 3\n", "in/import/out/quote/")(a)
		insert("variant/doubled/delete", "import/out/list/fail-on\n", "variant/doubled/in/")(a)
	})
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.hasSections(prices, map[string]string{"out/list/go/outcome": "failed\n", "out/list/go/failure": "evaluate/out/values.txt contains a1 3\n"})
	fresh := s.snapshot()
	s.edit(prices, "the committed files of list's known gap record an older behavior", set("out/list/go/files.txt", "2 files\n"))
	const known = "gaps, line 1, marks the case: \"list/go Lists one file too few. Waits on sheets#1.\""
	s.fails(s.run("b", "strip-b", false), known)

	r := s.strip()
	s.passes(r)
	s.contains(r, "testdata/export/prices.txtar: left the case list/go, which the gap on line 1 of gaps marks; hypercase strip --test list/go --gaps strips it, and list/go's other marked cases\n")
	s.settle(stripModule...)
	s.hasSections(prices, map[string]string{"out/list/go/files.txt": "2 files\n"})
	s.fails(s.run("b", "strip-b", false), known)

	s.passes(s.strip("--gaps"))
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.unchanged(fresh)
	s.done()
}

// TestStaleViaKnownGap: files under via/ no file converter makes in the
// root package's harness directory: via/nobody/…, of no test, and
// via/parse/…, of parse, a converter whose product is a stage, whose case
// a gap marks. Each is a stale entry, which a normal run fails on, naming
// the update, and which the update deletes. The gap keeps parse's case's
// files, its outcome among them, and not the via/, which is part of no
// case.
func TestStaleViaKnownGap(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.edit(prices, "a known gap in parse's case, whose test fails on prices and its louder variant", func(a *archive.Archive) { markParse(a, false) })
	s.settle(stripModule...)
	const dir = "testdata/hypercase/go/~/export/prices/"
	s.write(dir+"via/nobody/quote/A1", []byte("3\n"), "a product of no test")
	s.write(dir+"via/parse/quote/A1", []byte("3\n"), "a product parse, which is no file converter, doesn't make")
	s.write(dir+"variant/doubled/via/nobody/quote/A1", []byte("3\n"), "a product of no test, in the variant doubled")
	const update = " to delete it."
	s.fails(s.normal("strip-a"),
		dir+"via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file converter nobody over testdata/export/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..."+update,
		dir+"via/parse/ is left by an update, and no update of the package writes it any longer: the package owns no file converter parse over testdata/export/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..."+update,
		dir+"variant/doubled/via/nobody/ is left by an update, and no update of the package writes it any longer: the package owns no file converter nobody over testdata/export/.\nRun FIXTURE_UPDATE_GOLDEN=1 go test ./..."+update)
	s.settle(stripModule...)
	s.hasSections(prices, map[string]string{"gaps": viaGaps, "out/parse/go/outcome": "failed\n"}, "via/nobody/go/", "via/parse/go/", "variant/doubled/via/nobody/go/")
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// viaDisputed sets up TestStripDisagree and TestStripUntestedRegistry: a
// via/parse/… in the root package's harness directory, in parse's case,
// which a gap marks, as in TestStaleViaKnownGap, and a registry at reg, a
// copy of ./b's, the registry of the package its harness directory's name
// gives, that records parse, which ./b uses, as a file converter, where the
// root package, its owner, records none.
func viaDisputed(t *testing.T, reg string, variant bool) *sandbox {
	s := newSandbox(t, "strip")
	s.edit(prices, "a known gap in parse's case, whose test fails on prices and its louder variant", func(a *archive.Archive) { markParse(a, variant) })
	s.settle(stripModule...)
	const b = "testdata/hypercase/go/b/registry.json"
	g, err := registry.Parse(s.read(b))
	if err != nil {
		t.Fatal(err)
	}
	i := slices.IndexFunc(g.Converters, func(l registry.Converter) bool { return l.Name == "parse" })
	if i < 0 || g.Converters[i].Owned || g.Converters[i].File {
		t.Fatalf("%s records no parse that b uses and that is no file converter:\n%s", b, s.read(b))
	}
	g.Converters[i].File = true
	s.write(reg, g.Marshal(), "a copy of b's registry, recording parse as a file converter")
	s.write("testdata/hypercase/go/~/export/prices/via/parse/quote/A1", []byte("3\n"), "a product parse doesn't make, in parse's case, which a gap marks")
	return s
}

// markParse makes parse's test fail on prices and on louder's variant of
// it, through the parse/errorf of import's product, and marks both cases
// with a known gap. With variant, it marks the hand-written variant
// doubled's case too, which inherits the instruction; without, doubled
// deletes it.
func markParse(a *archive.Archive, variant bool) {
	insert("gaps", viaGaps, "variant/")(a)
	insert("in/import/out/parse/errorf", "parse misses a quote\n", "in/import/out/quote/")(a)
	if variant {
		insert("variant/doubled/gaps", viaGap, "variant/doubled/in/")(a)
	} else {
		insert("variant/doubled/delete", "import/out/parse/errorf\n", "variant/doubled/in/")(a)
	}
}

// viaGap is the gap that marks parse's case.
const viaGap = "parse/go Parses every quote. Waits on sheets#2.\n"

// viaGaps is the base's gaps section markParse writes: viaGap, and its
// line for louder's variant.
var viaGaps = fmt.Sprintf("%s%s %s", viaGap, archive.PerturbationID("louder", lang.Go), viaGap)

// printedStrip returns the arguments of the hypercase strip command that a
// root-package check's message in r says to run at the module root, for
// the sections the flag given selects, as a person pastes it. The tests
// that read it name roots no shell quotes.
func (s *sandbox) printedStrip(r result, flag ...string) []string {
	s.t.Helper()
	for _, m := range regexp.MustCompile(`run hypercase strip (-[^\n]*?) at the module root`).FindAllStringSubmatch(r.out, -1) {
		if args := strings.Fields(m[1]); slices.Equal(args[max(len(args)-len(flag), 0):], flag) {
			return args
		}
	}
	s.t.Fatalf("no message says to run hypercase strip %s at the module root:\n%s", strings.Join(flag, " "), r.out)
	return nil
}

// TestStripDisagree: ./b's registry records parse as a file converter
// (viaDisputed), and the root package's records it as none. The
// registries disagree, which fails the normal run, and the run says to run
// the update. Strip, run then, refuses the registries too, and removes
// nothing. The update ends the disagreement, and the root package's
// update deletes the via/parse/…, a stale entry, since the package owns
// no file converter parse, and leaves parse's known gap and its entry in
// gaps; the normal runs then pass.
func TestStripDisagree(t *testing.T) {
	t.Parallel()
	s := viaDisputed(t, "testdata/hypercase/go/b/registry.json", false)
	const disagree = "disagree: the registries that own or use the converter parse/go differ in file:\n  file:\n    .: false\n    ./b: true\n"
	s.fails(s.normal("strip-a"), "the registries of the module-root corpus "+disagree)
	before := s.snapshot()
	r := s.strip("--test", archive.NewTestID("parse", lang.Go).String())
	s.fails(r, "hypercase strip: the registries of the corpus root . "+disagree, "Nothing was removed. End each disagreement as it says, then run hypercase strip --test parse/go again.")
	s.unchanged(before)

	s.note("run the update, as the disagreement says")
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.hasSections(prices, map[string]string{"gaps": viaGaps, "out/parse/go/outcome": "failed\n"}, "via/parse/go/")
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestUpdateDisagreeingRegistries: the root package's registry gives the
// flaw circular another description than ./b's, so the registries
// disagree, and ./b's run finds no package that owns import, the file
// converter the root package owns, and reads its own harness directory
// alone. Its update passes, and says the disagreement, which another
// package's update may yet end. It runs import itself, as every update
// does, and writes no file of import's in its own directory, nor any
// other: it changes nothing. It skips the corpus check.
// The normal run fails on the disagreement, and once the root package's
// update writes its registry, both normal runs pass.
func TestUpdateDisagreeingRegistries(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const reg = "testdata/hypercase/go/~/registry.json"
	settled := s.read(reg)
	m := regexp.MustCompile(`"name": "circular",\s*"description": "([^"]*)"`).FindSubmatchIndex(settled)
	if m == nil {
		t.Fatalf("%s has no description of circular to change", reg)
	}
	was := string(settled[m[2]:m[3]])
	changed := slices.Concat(settled[:m[2]], []byte("A formula refers back to itself."), settled[m[3]:])
	s.write(reg, changed, "the root package's registry, with another description of circular")
	before := s.snapshot()
	r := s.run("b", "strip-b", true)
	s.passes(r)
	s.contains(r, "The update fails on none of the disagreements of the registries of the module-root corpus:\n      the flaw circular has two different entries:\n        . in go: \"A formula refers back to itself.\"\n        ./b in go: \""+was+"\"", "import ran", "--- SKIP: TestCorpus/checks/products")
	s.unchanged(before)
	s.fails(s.run("b", "strip-b", false), "the flaw circular has two different entries")
	s.passes(s.update("strip-a"))
	s.same(reg, settled)
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestStripUntestedRegistry: c, a package with no tests, has a harness
// directory whose registry records parse as a file converter
// (viaDisputed), and the hand-written variant doubled has a via/parse/…
// too, in its parse case, which its own gap marks. Every run refuses c's
// registry, saying to delete it, and strip, which reads every registry,
// refuses it too, and removes nothing. With c's harness directory deleted,
// the via/parse/… files are stale entries, which the normal run fails on
// and the update deletes, and the update leaves both known gaps and their
// entries in gaps.
func TestStripUntestedRegistry(t *testing.T) {
	t.Parallel()
	const c = "testdata/hypercase/go/c/registry.json"
	s := viaDisputed(t, c, true)
	const variant = "testdata/hypercase/go/~/export/prices/variant/doubled/via/parse/quote/A1"
	s.write(variant, []byte("6\n"), "a product parse doesn't make, in the variant's parse case, which its gap marks")
	s.fails(s.normal("strip-a"), untestedRefusal(c))
	before := s.snapshot()
	r := s.strip("--test", archive.NewTestID("parse", lang.Go).String())
	s.fails(r, c+" is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers. Nothing was removed.")
	s.unchanged(before)

	if err := os.RemoveAll(s.path(path.Dir(c))); err != nil {
		t.Fatal(err)
	}
	s.note("delete c's harness directory, with its registry, as its failure says")
	s.fails(s.normal("strip-a"),
		"testdata/hypercase/go/~/export/prices/via/parse/ is left by an update",
		"testdata/hypercase/go/~/export/prices/variant/doubled/via/parse/ is left by an update")
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.hasSections(prices, map[string]string{"gaps": viaGaps, "variant/doubled/gaps": viaGap}, "via/parse/go/", "variant/doubled/via/parse/go/")
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestStaleRefusedNames: files of tests whose names break the naming rule,
// out/Old/…, out/my test/… and a product, via/Old/…, and of tests with
// the reserved names, out/variant/… and a product, via/perturbation/…,
// in the root package's harness directory. No test can have such a name,
// so no update of the package writes them: each is a stale entry, which a
// normal run fails on and the update deletes. hypercase strip refuses each
// name as --test.
func TestStaleRefusedNames(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const dir = "testdata/hypercase/go/~/export/prices/"
	files := []string{"via/Old/quote/A1", "via/perturbation/quote/A1", "out/Old/outcome", "out/my test/outcome", "out/variant/outcome"}
	for _, f := range files {
		s.write(dir+f, []byte("3\n"), "a file of a test whose name breaks the naming rule, or is reserved")
	}
	var stale []string
	for _, f := range files {
		parts := strings.SplitN(f, "/", 3)
		stale = append(stale, dir+parts[0]+"/"+parts[1]+"/ is left by an update")
	}
	s.fails(s.normal("strip-a"), stale...)
	for _, name := range []string{"Old", "my test", archive.Variant, archive.Perturbation} {
		test := archive.NewTestID(name, lang.Go).String()
		if got := s.strip("--test", test); got.code != 2 {
			t.Errorf("hypercase strip --test %q exited %d, not 2, for a name no test can have:\n%s", test, got.code, got.out)
		}
	}
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	for _, f := range files {
		if s.exists(dir + f) {
			t.Errorf("the update left %s", dir+f)
		}
	}
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestUnportableHarnessFile: a file of the root package's harness
// directory, in import's product, whose name a checkout can't keep, which
// no update writes, fails the root package's runs, normal and update, on a
// problem that names it and says to delete it. No run reads it: not the
// root package's, and not b's, which reads import's product from the root
// package's harness directory. hypercase strip removes it.
func TestUnportableHarnessFile(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const p = "testdata/hypercase/go/~/export/prices/via/import/quote/con.txt"
	s.write(p, []byte("3\n"), "a file in import's product whose name Windows reserves")
	says := p + " is a file whose name a checkout can't keep, so no update wrote it, and no run reads it: a Go module can't have a file of that name: Windows reserves the name con.\nDelete it, or run hypercase strip, which removes it."
	r := s.normal("strip-a")
	s.fails(r, says)
	s.lacks(r, "con.txt is a file of import's committed product")
	s.passes(s.run("b", "strip-b", false))
	s.fails(s.update("strip-a"), says)
	if !s.exists(p) {
		t.Errorf("the update removed %s", p)
	}
	s.passes(s.strip())
	if s.exists(p) {
		t.Errorf("hypercase strip left %s", p)
	}
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	s.done()
}

// TestStripRefusedArchive: an archive whose name breaks the naming rule,
// Bad.txtar, fails the run before any case runs, and hypercase strip
// refuses it in the same words, and removes nothing. Renamed, it is an
// archive, whose cases the update writes.
func TestStripRefusedArchive(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const bad, renamed = "testdata/export/Bad.txtar", "testdata/export/copy.txtar"
	s.write(bad, s.read(prices), "a copy of prices, under a name that breaks the naming rule")
	const refused = `testdata/export/Bad.txtar is no archive a run reads: the archive's name, "Bad", breaks the naming rule: lowercase ASCII letters and digits, in words joined by single hyphens, starting with a letter`
	r := s.normal("strip-a")
	s.fails(r, refused+", so none of its cases run, and no update writes its files.\nRename the archive.")
	s.lacks(r, "hypercase strip")
	before := s.snapshot()
	r = s.strip()
	if r.code != 1 {
		t.Errorf("hypercase strip exited %d, not 1, where a corpus has an archive it refuses:\n%s", r.code, r.out)
	}
	s.contains(r, "hypercase strip: "+refused+", so none of its cases run, and no update writes its files. Nothing was removed.\nRename the archive, then run hypercase strip again.")
	s.unchanged(before)

	s.write(renamed, s.read(bad), "the archive renamed, as the message says")
	s.remove(bad, "")
	for _, r := range s.settle(stripModule...) {
		s.passes(r)
	}
	if !s.exists("testdata/hypercase/go/~/export/copy/out/parse/outcome") {
		t.Errorf("the update wrote no outcome of parse's case of %s", renamed)
	}
	s.passes(s.normal("strip-a"))
	s.done()
}

// TestStripFailingConverter: import's jenny now fails on prices, an error
// on an export that states no flaw import reads, so import's test fails the
// case, and the case still has the files it wrote when its test passed.
// No update writes a case whose test fails, so the update leaves them.
// hypercase strip --test import/go removes them, and the update then writes
// nothing for import's case: its outcome and product are gone. The cases
// past it, whose committed outcomes the strip left, fail: parse's in the
// update, which writes nothing for them either, and evaluate's and list's
// in ./b; a normal run finds no committed outcome of import's. This is
// regeneration as it should be, a case, not a known gap: what an update
// writes depends only on the inputs and the code, and the code fails.
func TestStripFailingConverter(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.edit(prices, "import's jenny now fails on the export, which states no flaw import reads", insert("in/import/fail", "the generator's error\n", "variant/"))
	stale := map[string]string{"out/import/go/outcome": "passed\n", "via/import/go/quote/A1": "3\n"}
	s.settle(stripModule...)
	s.hasSections(prices, stale)

	s.passes(s.strip("--test", archive.NewTestID("import", lang.Go).String()))
	rs := s.settle(stripModule...)
	a := s.merged(prices)
	for _, name := range []string{"out/import/go/outcome", "via/import/go/quote/A1"} {
		if _, ok := a.Section(name); ok {
			t.Errorf("the update wrote %s for import's failing case:\n%s", name, s.read(prices))
		}
	}
	s.fails(rs[0], "import failed:\n  an error, and the input states none of unterminated: import: the generator's error\n",
		"The case of the converter import, on parse's path, has a problem, which that case reports, in the package that owns it.")
	s.fails(rs[1], "The case of the converter import, on evaluate's path, has a problem", "The case of the converter import, on list's path, has a problem")
	s.fails(s.normal("strip-a"), "out/parse/outcome differs (-golden +got):\n- passed\n+ stopped import\n")
	s.fails(s.run("b", "strip-b", false),
		"out/evaluate/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
		"out/list/outcome differs (-golden +got):\n- passed\n+ stopped import\n",
		"converting stopped at import, on list's path, where the converter has no committed outcome, out/import/outcome, which a normal run reads.")
	s.done()
}

// link puts a symbolic link in place of rel, a file or directory it
// moves into shared/, as <name>.d, where no run reads it. The link names
// the moved rel, or, given one, target. unlink moves rel back.
func (s *sandbox) link(rel, target string) {
	s.t.Helper()
	p, moved := s.path(rel), s.path("shared/"+path.Base(rel)+".d")
	if err := os.MkdirAll(filepath.Dir(moved), 0o755); err != nil {
		s.t.Fatal(err)
	}
	if err := os.Rename(p, moved); err != nil {
		s.t.Fatal(err)
	}
	to := filepath.FromSlash(target)
	if target == "" {
		var err error
		if to, err = filepath.Rel(filepath.Dir(p), moved); err != nil {
			s.t.Fatal(err)
		}
	}
	if err := os.Symlink(to, p); err != nil {
		s.t.Skipf("making a symbolic link failed: %v", err)
	}
	s.note("%s moves to shared/, and a symbolic link to %s takes its place", rel, filepath.ToSlash(to))
}

func (s *sandbox) unlink(rel string) {
	s.t.Helper()
	p := s.path(rel)
	if err := os.Remove(p); err != nil {
		s.t.Fatal(err)
	}
	if err := os.Rename(s.path("shared/"+path.Base(rel)+".d"), p); err != nil {
		s.t.Fatal(err)
	}
	s.note("%s moves back, in place of the link", rel)
}

// TestRootCheckLinks: nothing under a corpus root's testdata/ is a
// symbolic link. A normal run reads archives through one, where hypercase
// strip and the root-package check follow none, and the report reads none
// from git. So the check fails on the links, naming each, whatever it
// names and wherever it sits: a corpus's directory, an archive, nothing,
// itself, or testdata/ itself, naming a directory, nothing, itself or a
// file. It fails once for several links, naming them all. Strip refuses to run, with the same reason, and
// removes nothing; where testdata/ itself is the link, the repository's
// registries are under it, which no reader reads through a link, so strip
// fails reading them. With the links replaced, the check passes.
func TestRootCheckLinks(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	type link struct{ rel, target string } // a target of "" names what the link replaces
	for _, tt := range []struct {
		links   []link
		why, it string // for more than one link: the reason, and the word for them
	}{
		{links: []link{{"testdata/export", ""}}},
		{links: []link{{prices, ""}}},
		{links: []link{{"testdata/script", "../shared/missing"}}},
		{links: []link{{"testdata/script", "script"}}},
		{links: []link{{"testdata", ""}}},
		{links: []link{{"testdata", "shared/missing"}}},
		{links: []link{{"testdata", "testdata"}}},
		{links: []link{{"testdata", "shared/testdata.d/hypercase.json"}}},
		{
			links: []link{{"testdata/export", ""}, {"testdata/script", ""}},
			why:   "testdata/ holds no symbolic links: testdata/export and testdata/script are links.",
			it:    "each",
		},
	} {
		if len(tt.links) == 1 {
			tt.why, tt.it = "testdata/ holds no symbolic links: "+tt.links[0].rel+" is one.", "it"
			if tt.links[0].rel == "testdata" {
				tt.why = "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none."
			}
		}
		fix := "Remove " + tt.it + ", or replace it with a copy of what it names, if it names anything"
		before := s.snapshot()
		for _, l := range tt.links {
			s.link(l.rel, l.target)
		}
		s.fails(s.normal("strip-a"), tt.why+"\n"+fix+".")
		r := s.strip()
		if r.code != 1 {
			t.Errorf("hypercase strip exited %d, not 1, with %v links:\n%s", r.code, tt.links, r.out)
		}
		if tt.links[0].rel == "testdata" {
			s.contains(r, "hypercase strip: reading the repository's registries failed: testdata is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find the repository's registries under it. Nothing was removed.\nFix what failed, then run hypercase strip again.")
		} else {
			s.contains(r, "hypercase strip: "+tt.why+" Nothing was removed.\n"+fix+", then run hypercase strip again.")
		}
		for _, l := range tt.links {
			s.unlink(l.rel)
		}
		s.unchanged(before)
		s.passes(s.normal("strip-a"))
	}
	s.done()
}

// TestUpdateLinks: an update writes nothing when its walk finds a
// symbolic link under the corpus root's testdata/, or in its package's
// harness directory, or in place of a directory on the way to it. The
// root-package check runs in normal runs alone, and a write in the harness
// directory would go through such a link, outside it or in the link's
// place. So the update refuses at its start, the root package's and
// another's alike, whatever the link names and whatever the update has to
// write: a case's file, the package's registry, or nothing. It fails with
// the check's reason, and leaves the tree and the link's target as they
// were. A link in another package's harness directory is in no place
// the update writes, but a run that reads that package's files refuses it
// there, as every reader does. With the link replaced, each update writes
// what it has to.
func TestUpdateLinks(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	const (
		reg     = "testdata/hypercase/go/~/registry.json"
		outcome = "testdata/hypercase/go/~/export/prices/out/parse/outcome"
		values  = "testdata/hypercase/go/b/export/prices/out/evaluate/values.txt"
	)
	settledReg, settledOutcome, settledValues := s.read(reg), s.read(outcome), s.read(values)
	type file struct {
		data []byte
		why  string
	}
	var (
		outcomeStale = file{[]byte("failed\n"), "parse's outcome, wrong, which the root package's update writes again"}
		outcomeOK    = file{settledOutcome, "parse's outcome as the root package's update leaves it"}
		valuesStale  = file{[]byte("a1 0\nb1 0\n"), "evaluate's values, wrong, which ./b's update writes again"}
		valuesOK     = file{settledValues, "evaluate's values as ./b's update leaves them"}
		regStale     = file{append(slices.Clone(settledReg), '\n'), "the root package's registry, with a blank line its update removes"}
		regOK        = file{settledReg, "the root package's registry as its update leaves it"}
		a, b         = childRun{"", "strip-a", true}, childRun{"b", "strip-b", true}
	)
	put := func(rel string, f file) {
		if !bytes.Equal(s.read(rel), f.data) {
			s.write(rel, f.data, f.why)
		}
	}
	const fix = ", so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again."
	for _, l := range []struct {
		rel, target string
		update      childRun
		outcome     file // parse's outcome, which the root package writes
		values      file // evaluate's values, which ./b writes
		registry    file // the root package's registry
		why         string
	}{
		{"testdata/export", "", a, outcomeStale, valuesOK, regOK, "testdata/ holds no symbolic links: testdata/export is one"},
		{prices, "", a, outcomeStale, valuesOK, regOK, "testdata/ holds no symbolic links: " + prices + " is one"},
		{"testdata", "", a, outcomeStale, valuesOK, regOK, "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none"},
		{"testdata/export", "", a, outcomeOK, valuesOK, regOK, "testdata/ holds no symbolic links: testdata/export is one"},
		{"testdata/export", "../shared/missing", a, outcomeStale, valuesOK, regOK, "testdata/ holds no symbolic links: testdata/export is one"},
		{"testdata", "", a, outcomeOK, valuesOK, regStale, "testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none"},
		{"testdata/hypercase", "", a, outcomeStale, valuesOK, regOK, "testdata/ holds no symbolic links: testdata/hypercase is one"},
		{"testdata/hypercase/go/~", "", a, outcomeStale, valuesOK, regOK, "testdata/ holds no symbolic links: testdata/hypercase/go/~ is one"},
		{outcome, "", a, outcomeOK, valuesOK, regStale, "testdata/ holds no symbolic links: " + outcome + " is one"},
		{"testdata/export", "", b, outcomeOK, valuesStale, regOK, "testdata/ holds no symbolic links: testdata/export is one"},
		{values, "", b, outcomeOK, valuesStale, regOK, "testdata/ holds no symbolic links: " + values + " is one"},
	} {
		put(outcome, l.outcome)
		put(values, l.values)
		put(reg, l.registry)
		before := s.snapshot()
		s.link(l.rel, l.target)
		s.fails(s.run(l.update.pkg, l.update.registration, true), l.why+fix)
		if fi, err := os.Lstat(s.path(l.rel)); err != nil || fi.Mode()&fs.ModeSymlink == 0 {
			t.Errorf("%s is no symbolic link after the update, which wrote in its place", l.rel)
		}
		s.unlink(l.rel)
		s.unchanged(before)
	}
	// A link in ./b's harness directory is in no place the root package's
	// update writes, so its walk passes over it, but the run reads ./b's
	// files of prices, and refuses the link there as every reader does,
	// since a revision's tree has no file under it.
	put(outcome, outcomeOK)
	put(values, valuesOK)
	put(reg, regOK)
	before := s.snapshot()
	s.link(values, "")
	s.fails(s.update("strip-a"), "reading the files of "+prices+": "+values+" is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to")
	s.unlink(values)
	s.unchanged(before)
	put(outcome, outcomeStale)
	put(reg, regStale)
	s.passes(s.update("strip-a"))
	s.same(outcome, settledOutcome)
	s.same(reg, settledReg)
	put(values, valuesStale)
	s.passes(s.run(b.pkg, b.registration, true))
	s.same(values, settledValues)
	s.passes(s.normal("strip-a"))
	s.done()
}

// TestUpdateLinkOtherRoot: testdata/export, a corpus's directory of the
// module-root corpus, is a corpus root too, with a testdata/hypercase/ of
// its own. The root-package check leaves that directory to that root's
// check, which no package runs, but a run refuses a symbolic link in a
// corpus's directory it reads, so a normal run fails on one in place of
// an archive there. The update's walk passes over no other corpus root,
// so the update refuses the link too, as the normal run does, and writes
// nothing, where it has parse's outcome to write.
func TestUpdateLinkOtherRoot(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.write("testdata/export/testdata/hypercase/go/~/registry.json", registry.Registry{CorpusRoot: introot.TopDir(), TestFiles: []string{introot.TestFiles}, Update: registry.Update{Dir: introot.TopDir(), Command: fixtureUpdate + "=1 go test ./..."}}.Marshal(), "a registry of the package at testdata/export, which has no tests, in testdata/export's own testdata/hypercase/, so testdata/export is the top of a repository's copy")
	s.write("testdata/hypercase/go/~/export/prices/out/parse/outcome", []byte("failed\n"), "parse's outcome, wrong, which the root package's update writes again")
	before := s.snapshot()
	s.link(prices, "")
	s.fails(s.normal("strip-a"), "testdata/ holds no symbolic links: "+prices+" is one.\nRemove it, or replace it with a copy of what it names, if it names anything.")
	s.fails(s.update("strip-a"), "testdata/ holds no symbolic links: "+prices+" is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again.")
	if fi, err := os.Lstat(s.path(prices)); err != nil || fi.Mode()&fs.ModeSymlink == 0 {
		t.Errorf("%s is no symbolic link after the update, which wrote in its place", prices)
	}
	s.unlink(prices)
	s.unchanged(before)
	s.done()
}

// TestUpdateLinkInnerRoot: the update's walk passes over no other corpus
// root, so it refuses a symbolic link inside a nested corpus root's
// directory, outside that root's own testdata/, where no normal run
// reports one: the module-root corpus's check leaves the directory to
// that root's check, which reads only its testdata/. That is strict on
// purpose. The walk doesn't tell a corpus root a package checks from a
// corpus's directory that is a corpus root too, where it would miss a
// link a write goes through (TestUpdateLinkOtherRoot), so it passes over
// neither. The nested root's own update walks only its testdata/, and
// passes.
func TestUpdateLinkInnerRoot(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	inner := childRun{"inner", "strip-inner", true}
	s.write("inner/corpus_test.go", []byte("package fixture\n"), "a package, inner, whose corpus root is testdata/inner")
	s.write("testdata/inner/testdata/script/twice.txtar", []byte("A1 is twice B1, which inner prints with echo.\n-- in/do/out/values.txt --\nA1 6\n"), "an archive of the corpus root testdata/inner")
	s.write("testdata/inner/README.txt", []byte("Notes on the corpus root testdata/inner.\n"), "a file in the corpus root testdata/inner, outside its testdata/")
	s.settle(append(slices.Clone(stripModule), inner)...)
	before := s.snapshot()
	s.link("testdata/inner/README.txt", "")
	const fix = "testdata/ holds no symbolic links: testdata/inner/README.txt is one, so the update wrote nothing.\nRemove it, or replace it with a copy of what it names, if it names anything, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again."
	s.fails(s.update("strip-a"), fix)
	s.fails(s.run("b", "strip-b", true), fix)
	s.passes(s.run(inner.pkg, inner.registration, true))
	s.passes(s.normal("strip-a"))
	s.passes(s.run("b", "strip-b", false))
	s.passes(s.run(inner.pkg, inner.registration, false))
	s.unlink("testdata/inner/README.txt")
	s.unchanged(before)
	s.done()
}

// TestReadLinkedHarnessDirs: ./b's normal run runs no root-package check,
// which reports any symbolic link under testdata/. So its reads of its
// harness directory refuse one: a link in place of prices's directory
// there, of its corpus's directory, or of the harness directory itself
// fails the run, naming the link, though what it links to is a copy of
// what it replaces. With the link replaced, the run passes.
func TestReadLinkedHarnessDirs(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	for _, rel := range []string{"testdata/hypercase/go/b/export/prices", "testdata/hypercase/go/b/export", "testdata/hypercase/go/b"} {
		before := s.snapshot()
		s.link(rel, "")
		s.fails(s.run("b", "strip-b", false), "reading the files of "+prices+": "+rel+" is a symbolic link, and a revision's tree has no files under a link, so only a reader of the files on disk would find what it links to")
		s.unlink(rel)
		s.unchanged(before)
	}
	s.passes(s.run("b", "strip-b", false))
	s.done()
}

// TestUpdateUnreadTestdata: when the walk for symbolic links can't read a
// directory under the corpus root's testdata/, the update can't tell
// whether a link is there, and writes nothing, as for a link.
func TestUpdateUnreadTestdata(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.write("testdata/hypercase/go/~/export/prices/out/parse/outcome", []byte("failed\n"), "parse's outcome, wrong, which the root package's update writes again")
	before := s.snapshot()
	locked := s.path("testdata/export/old")
	if err := os.Mkdir(locked, 0); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { os.Chmod(locked, 0o755) })
	if _, err := os.ReadDir(locked); err == nil {
		t.Skip("a directory with no permissions is still readable here")
	}
	s.note("testdata/export/old is a directory that can't be read")
	s.fails(s.update("strip-a"), "reading testdata: open $SANDBOX/testdata/export/old: permission denied, so the update wrote nothing.\nFix what failed, then run FIXTURE_UPDATE_GOLDEN=1 go test ./... again.")
	if err := os.Remove(locked); err != nil {
		t.Fatal(err)
	}
	s.unchanged(before)
	s.done()
}

// TestGoModInCorpusDir: a go.mod in a corpus's directory makes the
// directory a nested module's root to the walk the root-package check,
// hypercase strip and the update share, which skips it. It is no archive,
// so a run fails on it before any case runs, a normal run and an update,
// which writes nothing, and the check and strip refuse it as the run does.
func TestGoModInCorpusDir(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "strip")
	s.settle(stripModule...)
	s.write("testdata/export/go.mod", []byte("module example.com/nested\n\ngo 1.27\n"), "a go.mod in a corpus's directory")
	const want = "testdata/export/go.mod is no archive a run reads: an archive's file name ends in .txtar, and go.mod doesn't.\nIf it is an archive, give its name the extension .txtar. If not, move it out of the corpus's directory, or delete it."
	s.fails(s.normal("strip-a"), want)
	before := s.snapshot()
	s.fails(s.update("strip-a"), want)
	s.unchanged(before)
	r := s.strip()
	if r.code != 1 {
		t.Errorf("hypercase strip exited %d, not 1, with a go.mod in a corpus's directory:\n%s", r.code, r.out)
	}
	s.contains(r, "hypercase strip: testdata/export/go.mod is no archive a run reads: an archive's file name ends in .txtar, and go.mod doesn't. Nothing was removed.")
	s.unchanged(before)
	s.done()
}
