package hypercase

import (
	"cmp"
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
	"github.com/sdboyer/hypercase/internal/crosscheck/langs"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/walk"
)

// rootCheck is the root-package check: from the corpus root's registries,
// merged as d, and every archive in the directories they declare, it
// reports what no test owns, and the problems of an archive as a whole.
// It reads only files on disk and runs nothing, so its result doesn't
// depend on which packages ran, or in what order. It reads the registries
// of every language, and keys what it reports by name and language: each
// language registers the check in one package, and gives each property
// one predicate.
func (r *runner) rootCheck(t *testing.T, d *registry.Declared) {
	t.Helper()
	// A language's name and a property's.
	type named struct{ lang, name string }
	rootPkgs := map[string][]string{}  // language → the packages whose registries of that language register the check
	predicates := map[named][]string{} // property, by language → the hypotheses whose predicates classify it, each as "the hypothesis <name> in <package>"
	for _, g := range d.Regs {
		pkg := r.pkgName(r.underRoot(g.Package.Dir()))
		l := g.Lang
		if g.Registry.RootPackage {
			rootPkgs[l] = append(rootPkgs[l], pkg)
		}
		for _, c := range g.Registry.Checks {
			if h := c.Hypothesis; h != nil && h.Predicate != nil {
				k := named{l, h.Property}
				predicates[k] = append(predicates[k], fmt.Sprintf("the hypothesis %s in %s", c.Name, pkg))
			}
		}
	}
	for _, l := range slices.Sorted(maps.Keys(rootPkgs)) {
		if ps := rootPkgs[l]; len(ps) > 1 {
			t.Errorf("%s, each in a %s registry, register the root-package check for %s. It runs once per corpus root in each language.\nRegister it in one package of the language.", andList(ps), l, r.rootName())
		}
	}
	for _, c := range d.Tests {
		if c.Owner != nil || len(c.Uses) == 0 {
			continue
		}
		var users []string
		for _, u := range c.Uses {
			users = append(users, r.pkgName(r.underRoot(u.Package.Dir())))
		}
		t.Errorf("the converter %s is used by %s, and no package owns it, so its error is recorded nowhere.\nOwn the converter in one of them: give it to hypercase.Own in place of hypercase.Use.", c.ID, andList(users))
	}
	for _, k := range slices.SortedFunc(maps.Keys(predicates), func(a, b named) int { return cmp.Or(strings.Compare(a.name, b.name), strings.Compare(a.lang, b.lang)) }) {
		if hs := predicates[k]; len(hs) > 1 {
			t.Errorf("%s, each in a %s registry, classify inputs by a predicate for the property %s. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each.\nGive the predicate to one hypothesis, and let the others classify by statements.", andList(hs), k.lang, k.name)
		}
	}
	r.usedPaths(t, d)

	// The archives, as walk.Inputs lists each declared corpus's directory,
	// and the other directories with archives in them, as hypercase strip
	// walks them. A corpus root with no testdata/ has none. A symbolic
	// link under testdata/ fails the check, which lists no corpus's
	// directory while there is one, so as to read none through it.
	declared := map[string]bool{}
	for _, c := range d.Corpora {
		declared[c.Dir] = true
	}
	td := r.abs(r.root.Testdata())
	archives := map[string][]walk.Input{} // corpus → its inputs
	undeclared := map[string]bool{}       // directories, relative to td
	linked := false
	if _, err := os.Lstat(td); !errors.Is(err, fs.ErrNotExist) {
		outside, links, err := walk.ArchivesOutside(td, r.others, declared)
		if err != nil {
			t.Errorf("reading %s: %v", r.rel(td), err)
		}
		for _, p := range outside {
			undeclared[filepath.ToSlash(mustRel(td, filepath.Dir(p)))] = true
		}
		if len(links) > 0 {
			reason, it := walk.LinkReason(td, links, r.rel)
			t.Errorf("%s.\n"+walk.LinkFix+".", reason, it)
			linked = true
		}
	}
	for _, c := range d.Corpora {
		if linked {
			break
		}
		inputs, err := walk.Inputs(r.rootFS(), introot.Corpus(c.Dir), false)
		var e *walk.EntryError
		switch {
		case errors.As(err, &e) && e.Reason == "":
			t.Errorf("%s is a temp file left by a write that was cut short.\n%s.", r.inRoot(e.Path), e.Fix)
		case errors.As(err, &e):
			t.Errorf("%s is no archive a run reads: %s.\n%s.", r.inRoot(e.Path), e.Reason, e.Fix)
		case err != nil:
			t.Errorf("reading %s: %v", r.inRoot(introot.Corpus(c.Dir)), err)
		default:
			archives[c.Dir] = inputs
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
	for _, c := range d.Corpora {
		// The tests packages own over the corpus, the file converters
		// among them, what the registries say of the file converters over
		// it, as strip reads them, to say which gaps keep it from removing
		// a section, and the variants of its perturbations.
		tests, products := map[archive.TestID]bool{}, map[archive.TestID]bool{}
		for _, o := range d.Owned(c.Dir) {
			tests[o.ID] = true
			if o.Converter != nil && o.Converter.File {
				products[o.ID] = true
			}
		}
		variants := map[archive.InputID]bool{}
		for _, tr := range c.Perturbations {
			variants[tr.ID] = true
		}
		fileConverters := d.FileConverters(c.Dir)
		for _, in := range archives[c.Dir] {
			r.checkArchive(t, r.underRoot(in.Path), &c, in.Name, tests, products, fileConverters, variants, d)
		}
	}
}

// usedPaths fails where a package that uses a converter reaches it from a
// corpus otherwise than the converter's owner does, so that the converter's
// cases the owner writes are the ones the user's cases past it are built
// through, as a corpus check reads them on a case's Path. A converter with
// no owner has no path to compare with, and rootCheck fails on it
// otherwise.
//
// It fails once for each user, converter and corpus the user reaches the
// converter from otherwise than its owner: each failure is one conflict,
// whatever others share its cause. It states the conflict, and what must
// become true to end it, either way, and not the registrations that make it
// so: those depend on the converters and corpus types each package
// registers beside, and on the other packages that use them, and the
// maintainers choose the way.
func (r *runner) usedPaths(t *testing.T, d *registry.Declared) {
	t.Helper()
	for _, c := range d.Tests {
		if c.Owner == nil || c.Converter == nil {
			continue
		}
		name, owner := c.ID.Name(), r.pkgName(r.underRoot(c.Owner.Package.Dir()))
		owned := map[string][]string{} // corpus → the owner's converters from it, from the corpus
		for _, p := range c.Converter.Paths {
			owned[p.Corpus] = reversed(p.Converters)
		}
		for _, u := range c.Uses {
			user := r.pkgName(r.underRoot(u.Package.Dir()))
			for _, p := range u.Converter.Paths {
				mine := reversed(p.Converters)
				theirs, ok := owned[p.Corpus]
				switch {
				case !ok:
					t.Errorf("the converter %s is used by %s on the path %s, and %s, which owns it, doesn't run it over testdata/%s/, so no package writes its cases of that corpus's inputs, which %s's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s runs %s over testdata/%s/ by that path, or %s doesn't reach %s from testdata/%s/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale. %s",
						c.ID, user, route(p.Corpus, mine, name), owner, p.Corpus, user,
						owner, name, p.Corpus, user, name, p.Corpus, registry.Rewrite([]registry.Reg{*c.Owner, u.Reg}))
				case !slices.Equal(mine, theirs):
					t.Errorf("the converter %s is used by %s on the path %s, and %s, which owns it, runs it on the path %s, so no package writes the cases of %s that %s's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s reaches %s from testdata/%s/ by %s's path, or %s by %s's. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale. %s",
						c.ID, user, route(p.Corpus, mine, name), owner, route(p.Corpus, theirs, name), name, user,
						user, name, p.Corpus, owner, owner, user, registry.Rewrite([]registry.Reg{*c.Owner, u.Reg}))
				}
			}
		}
	}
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

// reversed returns a reversed copy of s.
func reversed(s []string) []string {
	out := slices.Clone(s)
	slices.Reverse(out)
	return out
}

// checkArchive reports the problems of one archive as a whole, at p, of
// the given name in the corpus c. tests are the tests packages own over
// the corpus, each in the language of the registry that records it,
// products the file converters among them, fileConverters what the
// registries say of the tests over it as strip reads them (see
// [registry.Declared.FileConverters]), variants the variants of its corpus
// type's perturbations, one per perturbation in the language of each
// registry that lists it, and d the corpus root's registries, whose flaws
// and properties the archive may state.
func (r *runner) checkArchive(t *testing.T, p string, c *registry.Corpus, name string, tests, products, fileConverters map[archive.TestID]bool, variants map[archive.InputID]bool, d *registry.Declared) {
	t.Helper()
	rel, corpus := r.rel(p), c.Dir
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
			if _, ok := d.Flaw(name); !ok {
				t.Errorf("%s: %s states %s, and no registry under %s lists a flaw of that name.\nDeclare the flaw, or correct the line.", rel, section, name, r.rootName())
			}
		}
	}
	statedProperties := func(section string, stmts []archive.Statement) {
		for _, st := range stmts {
			if _, ok := d.Property(st.Property); !ok {
				t.Errorf("%s: %s states %s, and no registry under %s lists a property of that name.\nDeclare the property, or correct the line.", rel, section, st, r.rootName())
			}
		}
	}
	marked := func(section string, gaps []archive.Gap) {
		for _, g := range gaps {
			switch {
			case !g.Perturbation.IsBase() && !variants[g.Perturbation]:
				t.Errorf("%s: %s, line %d, names %s, and no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s.\nList the perturbation, or remove the line.", rel, section, g.Line, g.Perturbation, corpus, g.Perturbation.Lang(), g.Perturbation.Name())
			case g.MarksVariant():
			case !tests[g.Test]:
				t.Errorf("%s: %s, line %d, names %s, and no %s registry has a test named %s over the corpus %s.\nRegister the test, or remove the line.", rel, section, g.Line, g.Test, g.Test.Lang(), g.Test.Name(), corpus)
			}
		}
	}
	// differ refuses a line of a differences section that names a test
	// no registry has over the corpus, in its language, as marked refuses
	// a gap's: the line names no cases to compare.
	differ := func(section string, ds []archive.Difference) {
		for _, l := range ds {
			for _, id := range l.Tests {
				if !tests[id] {
					t.Errorf("%s: %s, line %d, names %s, and no %s registry has a test named %s over the corpus %s.\nRegister the test, or remove the line.", rel, section, l.Line, id, id.Lang(), id.Name(), corpus)
				}
			}
		}
	}
	stated(archive.Flaws, a.Flaws())
	statedProperties(archive.Properties, a.Properties())
	marked(archive.Gaps, a.Gaps())
	differ(archive.Differences, a.Differences())
	for _, v := range a.Variants() {
		stated(v.ID.Section(archive.Flaws).String(), v.Flaws)
		statedProperties(v.ID.Section(archive.Properties).String(), v.Properties)
		marked(v.ID.Section(archive.Gaps).String(), v.Gaps)
		differ(v.ID.Section(archive.Differences).String(), v.Differences)
	}

	// Sections no registry claims: a test's outputs and a file converter's
	// product, in any case, and a perturbation's variant, whole, when no
	// corpus type lists the perturbation. A claim's why says why no registry
	// claims them, and its strip is the flag that limits hypercase strip
	// to them, or "" where strip would refuse the flag; whose names them.
	type claim struct{ what, why, strip, whose string }
	unclaimed := map[claim][]string{}
	// testClaim builds a claim of the sections of test, of which fact
	// says why no registry claims them, and register what to do if one
	// should. A test archive.ParseTestID refuses no test or converter can
	// be, and hypercase strip refuses it as --test, so such a claim has no
	// register and no strip.
	testClaim := func(what, fact, register string, test archive.TestID, whose string) claim {
		if !test.Valid() {
			why := "the name breaks the naming rule: " + nameRule
			// The archive's check refuses a language that breaks the
			// naming rule, so a name the rule accepts is a reserved one.
			if archive.ValidName(test.Name()) {
				why = fmt.Sprintf("the name %s is reserved: an input's subtests name its variants %s/<name> and %s/<name>/<lang>", test.Name(), archive.Variant, archive.Perturbation)
			}
			return claim{what, fact + ", and none can, since " + why, "", whose}
		}
		return claim{what, fact + ".\n" + register, "--test " + test.String(), whose}
	}
	// The gaps that keep strip from removing a claim's sections, as
	// strip reads the archive's cases, knowing what the registries say of
	// the tests over the corpus.
	kept := map[claim][]string{}
	marks := cases.Marks(a)
	r.compareLangs(t, rel, a, c, name, d)
	keep := func(c claim, m archive.Member) {
		if l, ok := stripKeeps(marks, m, fileConverters); ok && !slices.Contains(kept[c], l) {
			kept[c] = append(kept[c], l)
		}
	}
	for _, s := range a.Sections {
		// The archive's check passed, so every section's name parses.
		m, _ := archive.ParseMember(s.Name)
		if in := m.Input(); in.Kind() == archive.Perturbation && !variants[in] {
			// archive.Check refuses a perturbation's name, or language,
			// that breaks the naming rule, so strip takes this one as
			// --perturbation.
			c := claim{in.String(), fmt.Sprintf("no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s.\nIf a perturbation should make the variant, list it in its corpus type's Perturbations", corpus, in.Lang(), in.Name()), "--perturbation " + in.NameAndLang(), "the sections under " + in.Prefix()}
			unclaimed[c] = append(unclaimed[c], s.Name)
			keep(c, m)
			continue
		}
		switch test := m.Test(); {
		case m.Top() == archive.Out && !tests[test]:
			c := testClaim(test.String(), fmt.Sprintf("no %s test named %s runs over the corpus %s", test.Lang(), test.Name(), corpus), "If a test should write them, register the test", test, test.String()+"'s sections")
			unclaimed[c] = append(unclaimed[c], s.Name)
			keep(c, m)
		case m.Top() == archive.Via && !products[test]:
			// A claim of a converter's product sorts by via/<converter>/<lang>.
			what := strings.TrimSuffix(archive.InputID{}.ViaDir(test), "/")
			c := testClaim(what, fmt.Sprintf("no %s file converter named %s runs over the corpus %s", test.Lang(), test.Name(), corpus), "If a file converter should write them, register it", test, test.String()+"'s sections")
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
			t.Errorf("%s: no registry claims %s: %s.\n%s leaves them in place. Delete them by hand, or run %s at the module root: with no flags, it removes every section an update writes but those of cases and variants a gap marks, from every archive under %s, and the registries and findings files of the root, and lists what it leaves. Then %s until nothing changes, and read what each run reports.", rel, andList(unclaimed[c]), c.why, r.updateCmd(), r.stripCmd(""), r.rootName(), r.rootUpdates(d))
			continue
		}
		first := ""
		if ls := kept[c]; len(ls) == 1 {
			first = fmt.Sprintf("remove %s, which marks a case or a variant of theirs, so that strip removes them; then ", ls[0])
		} else if len(ls) > 1 {
			first = fmt.Sprintf("remove %s, which mark cases or variants of theirs, so that strip removes them; then ", andList(ls))
		}
		t.Errorf("%s: no registry claims %s: %s. If not, %srun %s at the module root. It removes %s from every archive under %s, but those of cases and variants a gap marks, and lists what it leaves. Then %s until nothing changes, and read what each run reports.", rel, andList(unclaimed[c]), c.why, first, r.stripCmd(c.strip), c.whose, r.rootName(), r.rootUpdates(d))
	}
}

// compareLangs fails where two languages commit different files, in the archive
// a, at rel, of the given name in the corpus c, for what is one in every
// language, as langs.Compare compares them by the registries d. A test of one
// name is one test, so each of its cases commits the same files in every
// language. A perturbation of one name is one perturbation, so it makes the
// same variant of each input in every language, or declines it alike, with the
// same reason. It reports each side that differs from the first side it
// compares, file by file, a file one of them commits and the other doesn't
// among them, so a variant one language makes and another declines differs. It
// compares the sides written that no gap marks, so a side a gap marks is left
// out, and a comparison that leaves fewer than two, which the gap exempts,
// reports none; but where a gap that marks a perturbation's variant is closed,
// as Comparison.Closed judges it, it fails, since the variant the gap says is
// wrong is the same as the others. A difference between two cases that a line
// of the input's differences section names fails nothing, since the line says
// it is by design; but the line fails where the two cases commit the same
// files, as Comparison.Stale judges it, since the difference is gone. It runs
// in normal runs only, as the root-package check does, so an update, which
// writes only its own language's files, never fails on it.
func (r *runner) compareLangs(t *testing.T, rel string, a *archive.Archive, c *registry.Corpus, name string, d *registry.Declared) {
	t.Helper()
	addr := func(x langs.Side) archive.CaseID { return archive.NewCaseID(c.Dir, name, x.Input, x.Test) }
	for _, cn := range langs.Compare(d, c, a) {
		for _, l := range cn.Stale() {
			x, y := cn.Sides[l.Sides[0]], cn.Sides[l.Sides[1]]
			t.Errorf("%s: %s, line %d, says %s and %s differ by design, and they commit the same files: the difference is gone.\nRemove the line.", rel, x.Input.Section(archive.Differences), l.Line.Line, addr(x), addr(y))
		}
		for _, df := range cn.Differences() {
			if df.ByDesign != nil {
				continue
			}
			x, y := cn.Sides[df.Against], cn.Sides[df.Of]
			// A line for each file one of them commits and the other
			// doesn't, and a diff for each both commit whose bytes differ.
			var lines []string
			for _, f := range df.Files {
				xs, ys := x.Section(f), y.Section(f)
				xd, xok := x.Files[f]
				yd, yok := y.Files[f]
				switch {
				case !yok:
					lines = append(lines, fmt.Sprintf("%s is committed, and %s isn't.", xs, ys))
				case !xok:
					lines = append(lines, fmt.Sprintf("%s is committed, and %s isn't.", ys, xs))
				default:
					lines = append(lines, fmt.Sprintf("%s and %s differ (-%s +%s):\n%s", xs, ys, x.Lang(), y.Lang(), strings.TrimSuffix(diff.Lines(xd, yd), "\n")))
				}
			}
			if x.Test.IsZero() {
				t.Errorf("%s: %s and %s are different variants.\n%s\nA perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: %s's is %s, and %s's is %s.",
					rel, addr(x), addr(y), strings.Join(lines, "\n"), x.Lang(), x.Reg.Registry.Update, y.Lang(), y.Reg.Registry.Update)
				continue
			}
			// No differences section marks the cases on a perturbation's
			// variants, so the message offers none.
			if x.Input.Kind() == archive.Perturbation {
				t.Errorf("%s: %s and %s commit different files.\n%s\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: %s's is %s, and %s's is %s.",
					rel, addr(x), addr(y), strings.Join(lines, "\n"), x.Lang(), x.Reg.Registry.Update, y.Lang(), y.Reg.Registry.Update)
				continue
			}
			t.Errorf("%s: %s and %s commit different files.\n%s\nA test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: %s's is %s, and %s's is %s. If the cases differ by design, say so in a line of %s instead: %s %s <doc> <why>, with the document that says why.",
				rel, addr(x), addr(y), strings.Join(lines, "\n"), x.Lang(), x.Reg.Registry.Update, y.Lang(), y.Reg.Registry.Update, x.Input.Section(archive.Differences), x.Test, y.Test)
		}
		closed := cn.Closed()
		if len(closed) == 0 {
			continue
		}
		var others []string // the variants written that no gap marks
		for _, y := range cn.Sides {
			if y.Written && !y.Marked {
				others = append(others, addr(y).String())
			}
		}
		marks := cases.Marks(a)
		for _, i := range closed {
			x := cn.Sides[i]
			m := marks[cases.Case{Input: x.Input}]
			t.Errorf("%s: %s, line %d, marks %s, which is the same variant as %s: the gap is closed.\nRemove the line.", rel, m.Gaps, m.Line, addr(x), andList(others))
		}
	}
}

// rootUpdates says to run the updates that write the registries of the
// corpus root, d's, after hypercase strip removes them: the package's own
// update, whose registry a normal run may not have yet, then each other
// update d's registries record.
func (r *runner) rootUpdates(d *registry.Declared) string {
	us := []registry.Update{r.ownUpdate()}
	for _, u := range registry.Updates(d.Regs) {
		if !slices.Contains(us, u) {
			us = append(us, u)
		}
	}
	return registry.RunUpdates(us)
}

// stripKeeps returns the gap that keeps hypercase strip, run without
// --gaps, from removing an archive's section, as strip reads the
// archive's cases, and whether one does: the gap that marks the case the
// section is part of. marks are the cases the archive's gaps mark,
// and fileConverters says which tests over its corpus are file converters.
func stripKeeps(marks map[cases.Case]cases.Mark, m archive.Member, fileConverters map[archive.TestID]bool) (string, bool) {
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

// pkgName names a package by its directory, as go test does: ., ./format,
// and ../rust for one outside the module.
func (r *runner) pkgName(dir string) string {
	switch rel := r.rel(dir); {
	case rel == "." || rel == ".." || strings.HasPrefix(rel, "../"):
		return rel
	default:
		return "./" + rel
	}
}

func mustRel(base, target string) string {
	rel, err := filepath.Rel(base, target)
	if err != nil {
		return target
	}
	return rel
}
