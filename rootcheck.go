package hypercase

import (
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
	"github.com/sdboyer/hypercase/internal/cases"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/walk"
)

// rootCheck is the root-package check: it reads every registry over the
// corpus root and every archive in the directories they declare, and
// reports what no test owns, and the problems of an archive as a whole.
// It reads only files on disk and runs nothing, so its result doesn't
// depend on which packages ran, or in what order.
func (r *runner) rootCheck(t *testing.T, found []registry.Found) {
	t.Helper()
	type pkgReg struct {
		pkg string
		reg *registry.Registry
		// tested records that the package's directory holds a file whose
		// name ends in _test.go, and doesn't start with _ or ., which Go
		// ignores. Any such file counts, even one with no test that runs
		// what the registry records.
		tested bool
	}
	var regs []pkgReg
	otherRoots := map[string]bool{}
	for _, f := range found {
		rel := r.rel(f.Path)
		data, err := os.ReadFile(f.Path)
		if err != nil {
			t.Errorf("reading %s: %v", rel, err)
			continue
		}
		// Another corpus root's registry is left to that root's check,
		// whatever its format.
		if h, err := registry.Peek(data); err == nil && h.CorpusRoot != r.root {
			otherRoots[r.abs(h.CorpusRoot.String())] = true
			continue
		}
		g, err := registry.Parse(data)
		tested := registry.HasTestFile(f.Pkg)
		switch {
		case err != nil && tested:
			t.Errorf("%s can't be read: %v.\nRun %s to write it.", rel, err, r.updateCmd())
			continue
		case err != nil:
			t.Errorf("%s can't be read: %v, and %s holds no _test.go file, so no update writes it.\nDelete it.", rel, err, r.rel(f.Pkg))
			continue
		}
		regs = append(regs, pkgReg{pkg: r.pkgName(f.Pkg), reg: g, tested: tested})
		if !tested {
			t.Errorf("%s is a registry, and %s holds no _test.go file, so no test compares it, and it still claims sections.\nDelete it, or restore the package's tests.", rel, r.rel(f.Pkg))
		}
	}

	// Tests, converters, types, flaws and root-package checks, merged
	// across packages.
	suitePkgs := map[string][]string{}                // suite → the packages that own it
	converterPkgs := map[string][]string{}            // converter → the packages that own it
	untestedConverters := map[string][]string{}       // converter → the packages with no _test.go file whose registries own it
	claimed := map[string]map[string]bool{}           // corpus → the tests over it
	products := map[string]map[string]bool{}          // corpus → the file converters whose tests are over it
	usedPkgs := map[string][]string{}                 // converter → the packages that only use it
	declared := map[string]bool{}                     // the corpus types' directories, and the suites' Corpus
	typeEntries := map[string]map[string][]string{}   // directory → type entry → packages
	typeOrder := map[string][]string{}                // directory → type entries, in the order of the packages
	flawEntries := map[string]map[string][]string{}   // flaw → description → packages
	flawOrder := map[string][]string{}                // flaw → descriptions, in the order of the packages
	propEntries := map[string]map[string][]string{}   // property → description → packages
	propOrder := map[string][]string{}                // property → descriptions, in the order of the packages
	predicates := map[string][]string{}               // property → the hypotheses whose predicates classify it, each as "the hypothesis <name> in <package>"
	converterEntries := map[string][]converterEntry{} // converter → the entries of the registries with tests that own or use it, in the order of the packages
	perturbations := map[string]map[string]bool{}     // directory → the perturbations its corpus types list
	needOwner := map[string]map[string]bool{}         // directory → the perturbations its corpus types list in packages with tests
	trPkgs := map[trKey][]string{}                    // perturbation → the packages that own it
	untestedTrs := map[trKey][]string{}               // perturbation → the packages with no _test.go file whose registries own it
	var rootPkgs []string
	claim := func(name string, corpora []string) {
		for _, corpus := range corpora {
			if claimed[corpus] == nil {
				claimed[corpus] = map[string]bool{}
			}
			claimed[corpus][name] = true
		}
	}
	declare := func(dir, entry, pkg string) {
		declared[dir] = true
		if typeEntries[dir] == nil {
			typeEntries[dir] = map[string][]string{}
		}
		if typeEntries[dir][entry] == nil {
			typeOrder[dir] = append(typeOrder[dir], entry)
		}
		if pkgs := typeEntries[dir][entry]; len(pkgs) == 0 || pkgs[len(pkgs)-1] != pkg {
			typeEntries[dir][entry] = append(pkgs, pkg)
		}
	}
	for _, g := range regs {
		// A registry in a package with no _test.go file records what no
		// test runs, so its package owns and uses nothing: no test,
		// converter or perturbation. Nor does a perturbation it lists need
		// an owner, nor is its entry of a converter compared with the
		// others', which are compared for what each package's runs do with
		// the converter. Its sections stay claimed, since the registry's
		// own error reports them, and the converters and perturbations it
		// owns are kept apart, so a message that finds no owner names it.
		// What still counts where registries are compared is its
		// root-package check, its corpus types and its flaws, the stricter
		// choice: a second root-package check, or a corpus type or flaw
		// another package declares differently, still fails.
		if g.reg.RootPackage {
			rootPkgs = append(rootPkgs, g.pkg)
		}
		for _, d := range g.reg.Declarations() {
			entry := rawEntry
			if d.Type != nil {
				entry = typeEntry(*d.Type)
			}
			declare(d.Dir, entry, g.pkg)
		}
		for _, s := range g.reg.Suites {
			claim(s.Name, s.Corpora)
			if g.tested {
				suitePkgs[s.Name] = append(suitePkgs[s.Name], g.pkg)
			}
		}
		for _, l := range g.reg.Converters {
			if g.tested {
				converterEntries[l.Name] = append(converterEntries[l.Name], converterEntry{g.pkg, l})
			}
			if !l.Owned {
				if g.tested {
					usedPkgs[l.Name] = append(usedPkgs[l.Name], g.pkg)
				}
				continue
			}
			claim(l.Name, l.Corpora)
			if l.File {
				for _, corpus := range l.Corpora {
					if products[corpus] == nil {
						products[corpus] = map[string]bool{}
					}
					products[corpus][l.Name] = true
				}
			}
			if g.tested {
				converterPkgs[l.Name] = append(converterPkgs[l.Name], g.pkg)
			} else {
				untestedConverters[l.Name] = append(untestedConverters[l.Name], g.pkg)
			}
		}
		for _, ct := range g.reg.Types {
			if perturbations[ct.Dir] == nil {
				perturbations[ct.Dir] = map[string]bool{}
			}
			if g.tested && needOwner[ct.Dir] == nil {
				needOwner[ct.Dir] = map[string]bool{}
			}
			for _, tr := range ct.Perturbations {
				perturbations[ct.Dir][tr.Name] = true
				if g.tested {
					needOwner[ct.Dir][tr.Name] = true
				}
				if !tr.Owned {
					continue
				}
				k := trKey{ct.Dir, tr.Name}
				if g.tested {
					trPkgs[k] = append(trPkgs[k], g.pkg)
				} else {
					untestedTrs[k] = append(untestedTrs[k], g.pkg)
				}
			}
		}
		for _, p := range g.reg.Flaws {
			if flawEntries[p.Name] == nil {
				flawEntries[p.Name] = map[string][]string{}
			}
			if flawEntries[p.Name][p.Description] == nil {
				flawOrder[p.Name] = append(flawOrder[p.Name], p.Description)
			}
			flawEntries[p.Name][p.Description] = append(flawEntries[p.Name][p.Description], g.pkg)
		}
		for _, p := range g.reg.Properties {
			if propEntries[p.Name] == nil {
				propEntries[p.Name] = map[string][]string{}
			}
			if propEntries[p.Name][p.Description] == nil {
				propOrder[p.Name] = append(propOrder[p.Name], p.Description)
			}
			propEntries[p.Name][p.Description] = append(propEntries[p.Name][p.Description], g.pkg)
		}
		for _, c := range g.reg.Checks {
			if h := c.Hypothesis; h != nil && h.Predicate != nil {
				predicates[h.Property] = append(predicates[h.Property], fmt.Sprintf("the hypothesis %s in %s", c.Name, g.pkg))
			}
		}
	}
	if len(rootPkgs) > 1 {
		t.Errorf("%s register the root-package check for %s. It runs once per corpus root.\nRegister it in one package.", andList(rootPkgs), r.rootName())
	}
	// Converters and suites draw their names from one set, the test names,
	// so the duplicate-test check runs over both. A converter that no package
	// owns draws from it too, since a package that owned it would run it as a test.
	tests := map[string]bool{}
	for name := range suitePkgs {
		tests[name] = true
	}
	for name := range converterPkgs {
		tests[name] = true
	}
	for _, name := range slices.Sorted(maps.Keys(tests)) {
		if holders, why, fix := duplicateTest(suitePkgs[name], converterPkgs[name], usedPkgs[name]); holders != "" {
			t.Errorf("the test %s is %s. %s\n%s", name, holders, why, fix)
		}
	}
	for _, name := range slices.Sorted(maps.Keys(usedPkgs)) {
		if len(converterPkgs[name]) > 0 {
			continue
		}
		var untested string
		fix := "Own the converter in one of them: give it to hypercase.Own in place of hypercase.Use."
		if pkgs := untestedConverters[name]; len(pkgs) > 0 {
			why, restore := untestedOwners("converter", pkgs)
			untested = " " + why
			fix = restore + " own the converter in one of the packages that use it: give it to hypercase.Own in place of hypercase.Use."
		}
		// Owning the converter while a suite holds its name would make the
		// test owned twice, so the fix waits on the collision's, which
		// the duplicate-test check reports.
		if len(suitePkgs[name]) > 0 {
			fix = "Once no suite shares the converter's name, " + lowerFirst(fix)
		}
		t.Errorf("the converter %s is used by %s, and no package owns it, so its error is recorded nowhere.%s\n%s", name, andList(usedPkgs[name]), untested, fix)
	}
	// Registries that differ where the packages' code agrees are stale,
	// such as one edited by hand, so each comparison's fix says how the
	// update ends that.
	stale := fmt.Sprintf("If they register one declaration already, a registry is stale: run %s, which rewrites the registry of every package with tests.", r.updateCmd())
	for _, dir := range slices.Sorted(maps.Keys(typeEntries)) {
		entries := typeEntries[dir]
		if len(entries) < 2 {
			continue
		}
		var lines []string
		raw := false
		for _, e := range typeOrder[dir] {
			lines = append(lines, fmt.Sprintf("  %s: %s", andList(entries[e]), e))
			raw = raw || e == rawEntry
		}
		fix := "Declare the type once, in a package the others import, and register that declaration. " + stale
		if raw {
			fix = fmt.Sprintf("A suite that names the directory as its Corpus runs over its archives' raw input views, with no type. Make the suite consume the corpus type and remove its Corpus, or move one set of archives to another directory. If the code does one of these already, a registry is stale: run %s, which rewrites the registry of every package with tests.", r.updateCmd())
		}
		t.Errorf("the corpus directory %s has two different corpus types:\n%s\nAn archive's directory gives its type. %s", dir, strings.Join(lines, "\n"), fix)
	}
	for _, dir := range slices.Sorted(maps.Keys(needOwner)) {
		for _, name := range slices.Sorted(maps.Keys(needOwner[dir])) {
			switch pkgs := trPkgs[trKey{dir, name}]; {
			case len(pkgs) == 0:
				var untested string
				fix := "Give it to hypercase.Own in one package that registers its corpus type."
				if u := untestedTrs[trKey{dir, name}]; len(u) > 0 {
					why, restore := untestedOwners("perturbation", u)
					untested = " " + why
					fix = restore + " give the perturbation to hypercase.Own in another package that registers its corpus type."
				}
				t.Errorf("the perturbation %s, of testdata/%s/, is owned by no package, so nothing writes its variants' inputs, or judges them against what it makes.%s\n%s", name, dir, untested, fix)
			case len(pkgs) > 1:
				t.Errorf("the perturbation %s, of testdata/%s/, is owned by %s. One package owns each perturbation.\nOwn it in one of them.", name, dir, andList(pkgs))
			}
		}
	}
	for _, name := range slices.Sorted(maps.Keys(flawEntries)) {
		entries := flawEntries[name]
		if len(entries) < 2 {
			continue
		}
		var lines []string
		for _, d := range flawOrder[name] {
			lines = append(lines, fmt.Sprintf("  %s: %q", andList(entries[d]), d))
		}
		t.Errorf("the flaw %s has two different entries:\n%s\nDeclare the flaw once, in a package the others import, and register that declaration. %s", name, strings.Join(lines, "\n"), stale)
	}
	for _, name := range slices.Sorted(maps.Keys(propEntries)) {
		entries := propEntries[name]
		if len(entries) < 2 {
			continue
		}
		var lines []string
		for _, d := range propOrder[name] {
			lines = append(lines, fmt.Sprintf("  %s: %q", andList(entries[d]), d))
		}
		t.Errorf("the property %s has two different entries:\n%s\nDeclare the property once, in a package the others import, and register that declaration. %s", name, strings.Join(lines, "\n"), stale)
	}
	for _, name := range slices.Sorted(maps.Keys(predicates)) {
		if hs := predicates[name]; len(hs) > 1 {
			t.Errorf("%s each classify inputs by a predicate for the property %s. A corpus root has one predicate per property, so an input's polarity is one fact.\nGive the predicate to one hypothesis, and let the others classify by statements.", andList(hs), name)
		}
	}
	for _, name := range slices.Sorted(maps.Keys(converterEntries)) {
		var differ, blocks []string
		fileConverter := false
		for _, e := range converterEntries[name] {
			fileConverter = fileConverter || e.converter.File
		}
		for _, f := range converterFields {
			pkgs := map[string][]string{} // value → packages
			var order []string
			for _, e := range converterEntries[name] {
				v := f.value(e.converter)
				if pkgs[v] == nil {
					order = append(order, v)
				}
				pkgs[v] = append(pkgs[v], e.pkg)
			}
			if len(order) < 2 {
				continue
			}
			differ = append(differ, f.name)
			blocks = append(blocks, "  "+f.name+":")
			for _, v := range order {
				blocks = append(blocks, fmt.Sprintf("    %s: %s", andList(pkgs[v]), v))
			}
		}
		if len(differ) == 0 {
			continue
		}
		why := "a package that only uses a converter runs its own declaration of it to stage the cases past it, and the converter's case, which the package that owns it writes, records what the owner's declaration does"
		if fileConverter {
			why = "a package that only uses a file converter tells by its own declaration whether an update writes the converter's case, and so the cases past it"
		}
		t.Errorf("the registries that own or use the converter %s differ in %s:\n%s\nEvery package that owns or uses a converter registers one declaration of it: %s. Declare the converter once, in a package the others import, and register that declaration. %s", name, andList(differ), strings.Join(blocks, "\n"), why, stale)
	}
	r.usedPaths(t, converterEntries, converterPkgs)

	// The archives, as walk.Inputs lists each declared corpus's directory,
	// and the other directories with archives in them, as hypercase strip
	// walks them. A corpus root with no testdata/ has none. A symbolic
	// link under testdata/ fails the check, which lists no corpus's
	// directory while there is one, so as to read none through it.
	td := r.abs(r.root.Testdata())
	archives := map[string][]walk.Input{} // corpus → its inputs
	undeclared := map[string]bool{}       // directories, relative to td
	linked := false
	if _, err := os.Lstat(td); !errors.Is(err, fs.ErrNotExist) {
		links, err := walk.Testdata(td, otherRoots, func(p string, d fs.DirEntry) {
			dir := filepath.ToSlash(mustRel(td, filepath.Dir(p)))
			if corpus, _, _ := strings.Cut(dir, "/"); strings.HasSuffix(d.Name(), ".txtar") && !declared[corpus] {
				undeclared[dir] = true
			}
		})
		if err != nil {
			t.Errorf("reading %s: %v", r.rel(td), err)
		}
		if len(links) > 0 {
			reason, it := walk.LinkReason(td, links, r.rel)
			t.Errorf("%s.\n"+walk.LinkFix+".", reason, it)
			linked = true
		}
	}
	for _, corpus := range slices.Sorted(maps.Keys(declared)) {
		if linked {
			break
		}
		inputs, err := walk.Inputs(os.DirFS(r.moduleRoot), r.root.Corpus(corpus), false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e) && e.Reason == "":
			t.Errorf("%s is a temp file left by a write that was cut short.\n%s.", e.Path, e.Fix)
		case errors.As(err, &e):
			t.Errorf("%s is no archive a run reads: %s.\n%s.", e.Path, e.Reason, e.Fix)
		case err != nil:
			t.Errorf("reading %s: %v", r.root.Corpus(corpus), err)
		default:
			archives[corpus] = inputs
		}
	}
	for _, dir := range slices.Sorted(maps.Keys(undeclared)) {
		rel := r.rel(filepath.Join(td, filepath.FromSlash(dir))) + "/"
		if dir == "." {
			t.Errorf("%s holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/.\nMove the archives into one, or delete them.", rel)
			continue
		}
		t.Errorf("%s holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus.\nDeclare a decl.Type with that Dir, or move or delete the archives.", rel)
	}

	flaws := func(name string) bool { _, ok := flawEntries[name]; return ok }
	properties := func(name string) bool { _, ok := propEntries[name]; return ok }
	// What the registries say of the file converters over each corpus, read
	// as strip reads them, to say which gaps keep it from removing a
	// section. And the converters whose entries in them, owned or used, in
	// a package with tests or not, differ on whether the converter is a
	// file converter. The check fails on the registries that make them
	// differ, by the converter's entries, which it compares across the
	// packages with tests, or by a registry's own failure, in a package
	// with none. Their fix may change what strip reads, so the check's
	// advice on which gaps keep strip from a converter's via/ waits on them
	// agreeing.
	var parsed []*registry.Registry
	for _, g := range regs {
		parsed = append(parsed, g.reg)
	}
	fileConverters := registry.FileConverters(parsed)
	says := map[string]map[bool]bool{} // converter → what its entries say of whether it is a file converter
	for _, g := range parsed {
		for _, l := range g.Converters {
			if says[l.Name] == nil {
				says[l.Name] = map[bool]bool{}
			}
			says[l.Name][l.File] = true
		}
	}
	disputed := map[string]bool{}
	for name, s := range says {
		disputed[name] = len(s) > 1
	}
	for _, corpus := range slices.Sorted(maps.Keys(archives)) {
		tests := claimed[corpus]
		for _, in := range archives[corpus] {
			r.checkArchive(t, r.abs(in.Path), corpus, tests, products[corpus], fileConverters[corpus], disputed, perturbations[corpus], flaws, properties)
		}
	}
}

// duplicateTest words the failure of a name that two or more tests hold:
// who holds it, why that fails, and the fix, which rootCheck's message
// gives in turn. It returns "" for each when fewer hold it. suites are the
// packages that own the name as a suite, converters those that own it as a
// converter, and users those that use the converter. Each suite's owner
// counts as one test, and each converter's owner as one. When no package
// owns the converter, its users together count as one test, the one owning
// the converter would make; when one does, they count for nothing. The fix
// leaves one test of the name. Only a converter's owners are offered
// hypercase.Use, and only when more than one owns the converter, since a
// converter that one package owns has an owner it needs.
func duplicateTest(suites, converters, users []string) (holders, why, fix string) {
	if len(converters) > 0 {
		users = nil
	}
	n := len(suites) + len(converters)
	if len(users) > 0 {
		n++
	}
	if n < 2 {
		return "", "", ""
	}
	// A converter owner that only reads the converter's product stops
	// owning it with hypercase.Use, so that is how the fix says to remove
	// one.
	useHint := ""
	if len(converters) > 1 {
		useHint = fmt.Sprintf(" Of %s, which own the converter, one that only reads its product stops owning it by giving the converter to hypercase.Use in place of hypercase.Own.", andList(converters))
	}
	switch {
	case len(converters) == 0 && len(users) == 0:
		holders = "owned by " + pkgsAs(suites, "suite")
		why = "Test names are unique per corpus root, and one package owns each test."
		fix = leaveOne(n, "one of the suites", "the suites")
	case len(suites) == 0:
		holders = "owned by " + pkgsAs(converters, "converter")
		why = "Test names are unique per corpus root, and one package owns each test."
		fix = leaveOne(n, "one of the converters", "the converters") + useHint
	case len(converters) > 0:
		holders = "owned by " + pkgsAs(suites, "suite") + ", and by " + pkgsAs(converters, "converter")
		why = "Converters share the suites' test names, which are unique per corpus root, and one package owns each test."
		fix = leaveOne(n, "the suite or the converter", "the tests") + useHint
	default:
		holders = "owned by " + pkgsAs(suites, "suite") + ", and used by " + pkgsAs(users, "converter")
		why = "Converters share the suites' test names, which are unique per corpus root. No package owns the converter, and owning it would add a test of the name."
		fix = leaveOne(n, "the suite or the converter", "the suites and the converter") + " To remove the converter, drop it from hypercase.Use in every package that uses it."
	}
	return holders, why, fix
}

// leaveOne words the fix that leaves one of n tests of a name: of two,
// rename or remove one, which two names; of more, every one but one, of
// those many names.
func leaveOne(n int, two, many string) string {
	if n == 2 {
		return "Rename " + two + ", or remove one."
	}
	return "Rename or remove all but one of " + many + "."
}

// pkgsAs names packages, and what each holds a test's name as: "./b as
// a suite", ". and ./b, each as a converter".
func pkgsAs(pkgs []string, kind string) string {
	if len(pkgs) == 1 {
		return pkgs[0] + " as a " + kind
	}
	return andList(pkgs) + ", each as a " + kind
}

// lowerFirst lowers a sentence's first letter, so another can lead it.
func lowerFirst(s string) string { return strings.ToLower(s[:1]) + s[1:] }

// trKey names a perturbation by its corpus directory and its name.
type trKey struct{ dir, name string }

// A converterEntry is one registry's entry of a converter, and the
// registry's package.
type converterEntry struct {
	pkg       string
	converter registry.Converter
}

// route shows a converter's path from a corpus, from the corpus to the
// converter: testdata/export/ → import → parse. converters run from the
// corpus.
func route(corpus string, converters []string, converter string) string {
	s := "testdata/" + corpus + "/"
	for _, l := range converters {
		s += " → " + l
	}
	return s + " → " + converter
}

// usedPaths fails where a package that uses a converter reaches it from a
// corpus otherwise than the converter's owner does, so that the converter's
// cases the owner writes are the ones the user's cases past it are built
// through, as a corpus check reads them on a case's Path. A converter with
// no owner, or two, has no one path to compare with, and rootCheck fails on
// it otherwise. entries are each converter's entries in the registries of
// the packages with tests, in the order of the packages, and owners each
// converter's owners among them.
//
// It fails once for each user, converter and corpus the user reaches the
// converter from otherwise than its owner: each failure is one conflict,
// whatever others share its cause. It states the conflict, and what must
// become true to end it, either way, and not the registrations that make it
// so: those depend on the converters and corpus types each package
// registers beside, and on the other packages that use them, and the
// maintainers choose the way.
func (r *runner) usedPaths(t *testing.T, entries map[string][]converterEntry, owners map[string][]string) {
	t.Helper()
	for _, name := range slices.Sorted(maps.Keys(entries)) {
		if len(owners[name]) != 1 {
			continue
		}
		owner := owners[name][0]
		owned := map[string][]string{} // corpus → the owner's converters from it, from the corpus
		for _, e := range entries[name] {
			if e.converter.Owned {
				for _, p := range e.converter.Paths {
					owned[p.Corpus] = reversed(p.Converters)
				}
			}
		}
		for _, u := range entries[name] {
			if u.converter.Owned {
				continue
			}
			for _, p := range u.converter.Paths {
				mine := reversed(p.Converters)
				theirs, ok := owned[p.Corpus]
				switch {
				case !ok:
					t.Errorf("the converter %s is used by %s on the path %s, and %s, which owns it, doesn't run it over testdata/%s/, so no package writes its cases of that corpus's inputs, which %s's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s runs %s over testdata/%s/ by that path, or %s doesn't reach %s from testdata/%s/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale: run %s, which rewrites the registry of every package with tests.",
						name, u.pkg, route(p.Corpus, mine, name), owner, p.Corpus, u.pkg,
						owner, name, p.Corpus, u.pkg, name, p.Corpus, r.updateCmd())
				case !slices.Equal(mine, theirs):
					t.Errorf("the converter %s is used by %s on the path %s, and %s, which owns it, runs it on the path %s, so no package writes the cases of %s that %s's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s reaches %s from testdata/%s/ by %s's path, or %s by %s's. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale: run %s, which rewrites the registry of every package with tests.",
						name, u.pkg, route(p.Corpus, mine, name), owner, route(p.Corpus, theirs, name), name, u.pkg,
						u.pkg, name, p.Corpus, owner, owner, u.pkg, r.updateCmd())
				}
			}
		}
	}
}

// reversed returns a reversed copy of s.
func reversed(s []string) []string {
	out := slices.Clone(s)
	slices.Reverse(out)
	return out
}

// converterFields are the fields of a converter's registry entry that every
// registry that owns or uses the converter records alike, each by its name
// in the registry and as the root-package check shows it. Whether a package
// owns the converter differs between them, and so may the corpora that
// reach it, and the paths from them, where the owner runs the converter
// over each corpus a user reaches it from, by the user's path, which
// rootCheck compares apart.
var converterFields = []struct {
	name  string
	value func(registry.Converter) string
}{
	{"description", func(l registry.Converter) string { return fmt.Sprintf("%q", l.Description) }},
	{"input", func(l registry.Converter) string { return l.Input }},
	{"product", func(l registry.Converter) string { return l.Product }},
	{"file", func(l registry.Converter) string { return fmt.Sprint(l.File) }},
	{"outputs", func(l registry.Converter) string { return outputsEntry(l.Outputs) }},
	{"productFiles", func(l registry.Converter) string { return outputsEntry(l.ProductFiles) }},
}

// outputsEntry shows a registry's output declarations: each pattern, with
// its description and what its Inputs states.
func outputsEntry(outs []registry.Output) string {
	if len(outs) == 0 {
		return "none"
	}
	var es []string
	for _, o := range outs {
		es = append(es, fmt.Sprintf("%s %q (inputs: %s)", o.Pattern, o.Description, o.Inputs))
	}
	return strings.Join(es, ", ")
}

// untestedOwners words what the root-package check knows of a converter or
// perturbation that no package owns, and that the registries of pkgs, which
// hold no _test.go file, record their packages own: why no test runs it,
// and the first half of the fix, which the caller ends.
func untestedOwners(what string, pkgs []string) (why, restore string) {
	if len(pkgs) == 1 {
		return fmt.Sprintf("The registry of %s records that its package owns the %s, and %s holds no _test.go file, so no test runs the %s there.", pkgs[0], what, pkgs[0], what),
			fmt.Sprintf("Restore the tests of %s, or delete its registry and", pkgs[0])
	}
	return fmt.Sprintf("The registries of %s record that their packages own the %s, and they hold no _test.go file, so no test runs the %s there.", andList(pkgs), what, what),
		"Restore the tests of one of them and delete the others' registries, or delete all their registries and"
}

// rawEntry is how the root-package check names the raw input view, which
// a suite that names a Corpus consumes, as a directory's type.
const rawEntry = "the raw input view, fs.FS, which a suite's Corpus names"

// typeEntry is how the root-package check names a corpus type: its Go type
// and description, and its perturbations, which every package that registers
// the type lists alike.
func typeEntry(ct registry.Type) string {
	e := fmt.Sprintf("%s: %q", ct.GoType, ct.Description)
	for _, tr := range ct.Perturbations {
		e += fmt.Sprintf("; the perturbation %s: %q, gives [%s], keeps [%s]", tr.Name, tr.Description, strings.Join(tr.Gives, " "), strings.Join(tr.Keeps, " "))
		if tr.Probe {
			e += ", with a probe"
		}
	}
	return e
}

// checkArchive reports the problems of one archive as a whole. tests are
// the tests over its corpus, products the file converters among them that a
// registry owns, in a package with tests or not, fileConverters what the
// registries say of the tests over it as strip reads them (see
// [registry.FileConverters]), disputed the converters whose entries in the
// registries differ on whether they are file converters, perturbations its
// corpus type's, and flaws and properties report whether a registry under
// the corpus root lists a flaw, or a property, of a name.
func (r *runner) checkArchive(t *testing.T, p, corpus string, tests, products, fileConverters, disputed, perturbations map[string]bool, flaws, properties func(string) bool) {
	t.Helper()
	rel := r.rel(p)
	data, err := os.ReadFile(p)
	if err != nil {
		t.Errorf("reading %s: %v", rel, err)
		return
	}
	a := archive.Parse(data)
	if ps := a.Check(); len(ps) > 0 {
		t.Errorf("%s has problems of form, so none of its cases run, and no update writes it:\n%s\nFix the archive by hand.", rel, problemList(ps))
		return
	}
	if ps := a.Description(); len(ps) > 0 {
		t.Errorf("%s: %s\nWrite the input's description, in prose, as the archive's comment, the text before its first section.", rel, problemLines(ps))
	}
	if ps := a.VariantDescriptions(); len(ps) > 0 {
		t.Errorf("%s: %s\nWrite each variant's description, in prose, in its about section.", rel, problemLines(ps))
	}
	if !archive.Placed(data) {
		t.Errorf("%s has update-written sections out of their place.\nRun %s to put them in place.", rel, r.updateCmd())
	}
	stated := func(section string, names []string) {
		for _, name := range names {
			if !flaws(name) {
				t.Errorf("%s: %s states %s, and no registry under %s lists a flaw of that name.\nDeclare the flaw, or correct the line.", rel, section, name, r.rootName())
			}
		}
	}
	statedProperties := func(section string, stmts []archive.Statement) {
		for _, st := range stmts {
			if !properties(st.Property) {
				t.Errorf("%s: %s states %s, and no registry under %s lists a property of that name.\nDeclare the property, or correct the line.", rel, section, st, r.rootName())
			}
		}
	}
	marked := func(section string, gaps []archive.Gap) {
		for _, g := range gaps {
			switch {
			case g.Perturbation != "" && !perturbations[g.Perturbation]:
				t.Errorf("%s: %s, line %d, names %s, and no corpus type of testdata/%s/ lists a perturbation of that name.\nList the perturbation, or remove the line.", rel, section, g.Line, archive.PerturbationID(g.Perturbation), corpus)
			case !tests[g.Test]:
				t.Errorf("%s: %s, line %d, names %s, and no registry has a test of that name over the corpus %s.\nRegister the test, or remove the line.", rel, section, g.Line, g.Test, corpus)
			}
		}
	}
	stated(archive.Flaws, a.Flaws())
	statedProperties(archive.Properties, a.Properties())
	marked(archive.Gaps, a.Gaps())
	for _, v := range a.Variants() {
		stated(v.ID.Section(archive.Flaws).String(), v.Flaws)
		statedProperties(v.ID.Section(archive.Properties).String(), v.Properties)
		marked(v.ID.Section(archive.Gaps).String(), v.Gaps)
	}

	// Sections no registry claims: a test's outputs and a file converter's
	// product, in any case, and a perturbation's variant, whole, when no
	// corpus type lists the perturbation. A claim's why says why no registry
	// claims them, and its strip is the flag that limits hypercase strip
	// to them, or "" where strip would refuse the flag; whose names them.
	// A claim of a file converter's product names the converter.
	type claim struct{ what, why, strip, whose, converter string }
	unclaimed := map[claim][]string{}
	// testClaim builds a claim of the sections of the test named test, of
	// which fact says why no registry claims them, and register what to
	// do if one should. A name that breaks the naming rule, by
	// archive.ValidName, no test or converter can have, and hypercase strip
	// refuses it as --test, so such a claim has no register and no strip.
	testClaim := func(what, fact, register, test, whose, converter string) claim {
		if !archive.ValidName(test) {
			return claim{what, fact + ", and none can, since the name breaks the naming rule: " + nameRule, "", whose, converter}
		}
		return claim{what, fact + ".\n" + register, "--test " + test, whose, converter}
	}
	// The gaps that keep strip from removing a claim's sections, as
	// strip reads the archive's cases, knowing what the registries say of
	// the tests over the corpus.
	kept := map[claim][]string{}
	marks := cases.Marks(a)
	keep := func(c claim, m archive.Member) {
		if l, ok := stripKeeps(marks, m, fileConverters); ok && !slices.Contains(kept[c], l) {
			kept[c] = append(kept[c], l)
		}
	}
	for _, s := range a.Sections {
		// The archive's check passed, so every section's name parses.
		m, _ := archive.ParseMember(s.Name)
		if in := m.Input(); in.Kind() == archive.Perturbation && !perturbations[in.Name()] {
			// archive.Check refuses a perturbation's name that breaks the
			// naming rule, so strip takes this one as --perturbation.
			c := claim{in.String(), fmt.Sprintf("no corpus type of testdata/%s/ lists a perturbation named %s.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations", corpus, in.Name()), "--perturbation " + in.Name(), "the sections under " + in.Prefix(), ""}
			unclaimed[c] = append(unclaimed[c], s.Name)
			keep(c, m)
			continue
		}
		switch test := m.Test(); {
		case m.Top() == archive.Out && !tests[test]:
			c := testClaim(test, fmt.Sprintf("no test named %s runs over the corpus %s", test, corpus), "If a test should write them, register the test", test, test+"'s sections", "")
			unclaimed[c] = append(unclaimed[c], s.Name)
			keep(c, m)
		case m.Top() == archive.Via && !products[test]:
			// A claim of a converter's product sorts by via/<converter>.
			what := strings.TrimSuffix(archive.InputID{}.ViaDir(test), "/")
			c := testClaim(what, fmt.Sprintf("no file converter named %s runs over the corpus %s", test, corpus), "If a file converter should write them, register it", test, test+"'s sections", test)
			unclaimed[c] = append(unclaimed[c], s.Name)
			keep(c, m)
		}
	}
	claims := make([]claim, 0, len(unclaimed))
	for c := range unclaimed {
		claims = append(claims, c)
	}
	slices.SortFunc(claims, func(a, b claim) int { return strings.Compare(a.what, b.what) })
	for _, c := range claims {
		if c.strip == "" {
			t.Errorf("%s: no registry claims %s: %s.\n%s leaves them in place. Delete them by hand, or run %s at the module root: with no flags, it removes every section an update writes but those of cases a gap marks, from every archive under %s, and the registries and findings files of the root, and lists what it leaves. Then run %s until it changes nothing, and read what it reports.", rel, andList(unclaimed[c]), c.why, r.updateCmd(), r.stripCmd(""), r.rootName(), r.updateCmd())
			continue
		}
		// Whether a gap keeps strip from removing a converter's product
		// turns on whether the converter is a file converter, so while the
		// registries differ on that, the advice waits on them.
		if ls := kept[c]; len(ls) > 0 && disputed[c.converter] {
			keeps := fmt.Sprintf("%s, which marks a case of theirs, keeps", ls[0])
			if len(ls) > 1 {
				keeps = fmt.Sprintf("%s, which mark cases of theirs, keep", andList(ls))
			}
			t.Errorf("%s: no registry claims %s: %s. If not, first settle whether %s is a file converter, on which the registries differ, as the check's failures on them say, then run the check again: until they agree, it can't tell whether %s strip from removing them.", rel, andList(unclaimed[c]), c.why, c.converter, keeps)
			continue
		}
		first := ""
		if ls := kept[c]; len(ls) == 1 {
			first = fmt.Sprintf("remove %s, which marks a case of theirs, so that strip removes them; then ", ls[0])
		} else if len(ls) > 1 {
			first = fmt.Sprintf("remove %s, which mark cases of theirs, so that strip removes them; then ", andList(ls))
		}
		t.Errorf("%s: no registry claims %s: %s. If not, %srun %s at the module root. It removes %s from every archive under %s, but those of cases a gap marks, and lists what it leaves. Then run %s until it changes nothing, and read what it reports.", rel, andList(unclaimed[c]), c.why, first, r.stripCmd(c.strip), c.whose, r.rootName(), r.updateCmd())
	}
}

// stripKeeps returns the gap that keeps hypercase strip, run without
// --gaps, from removing an archive's section, as strip reads the
// archive's cases, and whether one does: the gap that marks the case the
// section is part of. marks are the cases the archive's gaps mark,
// and fileConverters says which tests over its corpus are file converters.
func stripKeeps(marks map[cases.Case]cases.Mark, m archive.Member, fileConverters map[string]bool) (string, bool) {
	c, ok := cases.Of(m)
	if !ok || !cases.Part(m, fileConverters) {
		return "", false
	}
	mark, ok := marks[c]
	if !ok {
		return "", false
	}
	return fmt.Sprintf("the gap on line %d of %s", mark.Line, mark.Gaps), true
}

// pkgName names a package by its directory, as go test does: ., ./format.
func (r *runner) pkgName(dir string) string {
	if rel := r.rel(dir); rel != "." {
		return "./" + rel
	}
	return "."
}

func mustRel(base, target string) string {
	rel, err := filepath.Rel(base, target)
	if err != nil {
		return target
	}
	return rel
}
