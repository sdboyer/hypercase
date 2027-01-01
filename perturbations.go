package hypercase

import (
	"bytes"
	"fmt"
	"io/fs"
	"maps"
	"reflect"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/erase"
	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/jenny"
)

// A perturbation is one of a registered corpus type's decl.Perturbation values.
type perturbation struct {
	name        string
	description string
	gives       []decl.Flaw
	keeps       []decl.Flaw
	goType      reflect.Type // the corpus type it is of
	probe       func(view fs.FS) (string, bool)
	generate    func(view fs.FS) (*jenny.FS, error)
}

func newPerturbation(e *erase.Perturbation) *perturbation {
	tr := &perturbation{
		name:        e.Name,
		description: e.Description,
		goType:      e.GoType,
		probe:       e.Probe,
		generate:    e.Generate,
	}
	for _, p := range e.Gives {
		tr.gives = append(tr.gives, decl.Flaw(p))
	}
	for _, p := range e.Keeps {
		tr.keeps = append(tr.keeps, decl.Flaw(p))
	}
	return tr
}

// sameDeclaration reports whether two perturbations are one declaration, as
// far as anything but their functions shows.
func (tr *perturbation) sameDeclaration(o *perturbation) bool {
	return tr.name == o.name && tr.description == o.description && tr.goType == o.goType &&
		slices.Equal(tr.gives, o.gives) && slices.Equal(tr.keeps, o.keeps) &&
		(tr.probe == nil) == (o.probe == nil) && (tr.generate == nil) == (o.generate == nil)
}

// checkPerturbations refuses a corpus type's perturbations that break a rule of
// their own, as the type is registered.
func checkPerturbations(t *corpusType) {
	for i, tr := range t.perturbations {
		if !validName(tr.name) {
			refuse(fmt.Sprintf("the corpus type %s lists a perturbation named %q, which breaks the naming rule: %s. Rename the perturbation.", t.goType, tr.name, nameRule))
		}
		for _, o := range t.perturbations[:i] {
			if o.name == tr.name {
				refuse(fmt.Sprintf("the corpus type %s lists two perturbations named %s. Perturbation names are unique per corpus type; rename one.", t.goType, tr.name))
			}
		}
		if tr.generate == nil {
			refuse(fmt.Sprintf("the perturbation %s, of the corpus type %s, has no Jenny. Give it the jenny that makes its variant's input view from the base's.", tr.name, t.goType))
		}
		checkListed("the perturbation "+tr.name, "Gives", tr.gives)
		checkListed("the perturbation "+tr.name, "Keeps", tr.keeps)
		for _, p := range tr.gives {
			for _, q := range tr.keeps {
				if p.Name == q.Name {
					refuse(fmt.Sprintf("the perturbation %s both gives and keeps %s. Every variant has a flaw the perturbation gives: list it in Gives alone.", tr.name, p.Name))
				}
			}
		}
	}
}

// ownPerturbation registers a perturbation the package owns. Whether a corpus
// type the package registers lists it waits until initialization is over.
func (r *registrations) ownPerturbation(tr *perturbation) {
	for _, o := range r.ownedPerturbations {
		if o.goType == tr.goType && o.name == tr.name {
			refuse(fmt.Sprintf("the perturbation %s is given to hypercase.Own twice. Own it once.", tr.name))
		}
	}
	r.ownedPerturbations = append(r.ownedPerturbations, tr)
}

// checkPerturbationRelations checks what relates a perturbation to the rest of
// the registrations, once initialization is over: each perturbation the
// package owns is one a corpus type it registers lists, and each flaw
// a perturbation gives or keeps is registered. It records which of the
// types' perturbations the package owns.
func (r *runner) checkPerturbationRelations(t *testing.T, owned []*perturbation) bool {
	t.Helper()
	ok := true
	r.owned = map[*perturbation]bool{}
	for _, o := range owned {
		var ct *corpusType
		for _, c := range r.types {
			if c.goType == o.goType {
				ct = c
			}
		}
		if ct == nil {
			t.Errorf("the package owns the perturbation %s, of the corpus type %s, and registers no such corpus type.\nRegister the corpus type, which lists the perturbation in its Perturbations.", o.name, o.goType)
			ok = false
			continue
		}
		i := slices.IndexFunc(ct.perturbations, func(tr *perturbation) bool { return tr.name == o.name })
		switch {
		case i < 0:
			t.Errorf("the package owns the perturbation %s, and the corpus type %s lists no perturbation of that name.\nList the perturbation in the type's Perturbations, or remove it from hypercase.Own.", o.name, ct.goType)
			ok = false
		case !ct.perturbations[i].sameDeclaration(o):
			t.Errorf("the package owns a perturbation named %s that differs from the one the corpus type %s lists.\nOwn the declaration the type lists: declare the perturbation once, and use that declaration in both places.", o.name, ct.goType)
			ok = false
		default:
			r.owned[ct.perturbations[i]] = true
		}
	}
	for _, ct := range r.types {
		for _, tr := range ct.perturbations {
			what := fmt.Sprintf("the perturbation %s, of the corpus type %s,", tr.name, ct.goType)
			ok = checkRegistered(t, what, "gives", tr.name+"'s Gives", tr.gives) && ok
			ok = checkRegistered(t, what, "keeps", tr.name+"'s Keeps", tr.keeps) && ok
		}
	}
	return ok
}

// A plannedVariant is a variant of an archive's base, with what its hypercases
// run on. A perturbation's is made when its archive is read, so a perturbation
// runs once per base, outside the subtests.
type plannedVariant struct {
	id        archive.InputID
	about     []byte
	gapsAt    string // the section of the variant's gaps
	flaws     []string
	gaps      []archive.Gap
	committed archive.VariantInput

	// A perturbation's variant.
	tr *perturbation
	// gap is the line of the base's gaps that marks the variant itself,
	// and marked records that one does and that the archive commits
	// sections that record the variant: they record today's behavior, and
	// no update rewrites them. A variant a gap marks that the archive
	// records nothing of is one the update writes, as it writes one no gap
	// marks.
	gap      archive.Gap
	marked   bool
	declined string            // why the perturbation declines the base
	problem  string            // what went wrong making the variant
	fix      string            // what to do about it
	made     map[string][]byte // the input view the perturbation made
	sections []archive.Section // the sections that record it
}

// states says what the perturbation's variants state, for a message about
// what one of them states.
func (tr *perturbation) states() string {
	return fmt.Sprintf("The variant states what %s gives, and each flaw it keeps that the base states.", tr.name)
}

// runs reports whether the variant's hypercases run. A marked variant's hypercases
// run as its committed sections record it: on its committed inputs, and
// not where they record that the perturbation declines the base.
func (v *plannedVariant) runs() bool {
	switch {
	case v.tr == nil:
		return true
	case v.problem != "":
		return false
	case v.marked:
		return v.committed.Inputs
	}
	return v.declined == ""
}

// planVariants plans an archive's variants: its hand-written ones, in the
// order written, then one per perturbation of its corpus type, by name. Each
// perturbation runs here, on the base's input view, since whether its variant
// has hypercases sets the count of each suite's hypercases, which doesn't depend on
// -run. It makes the view if a perturbation runs, and drops it once the
// archive is planned; runArchive makes it again for the base's hypercases.
func (r *runner) planVariants(p *plan, a *archive.Archive, base archive.Base) []*plannedVariant {
	var vs []*plannedVariant
	committed := map[string]archive.VariantInput{}
	for _, v := range a.Variants() {
		if v.ID.Kind() == archive.Perturbation {
			if v.ID.Lang() == lang.Go {
				committed[v.ID.Name()] = v
			}
			continue
		}
		vs = append(vs, &plannedVariant{
			id:        v.ID,
			about:     v.About,
			gapsAt:    v.ID.Section(archive.Gaps).String(),
			flaws:     v.Flaws,
			gaps:      ownGaps(v.Gaps),
			committed: v,
		})
	}
	trs := slices.Clone(p.root.perturbations)
	slices.SortFunc(trs, func(a, b *perturbation) int { return strings.Compare(a.name, b.name) })
	stated, gaps := a.Flaws(), ownGaps(a.Gaps())
	var view fs.FS
	for _, tr := range trs {
		v := &plannedVariant{
			id:        archive.PerturbationID(tr.name, lang.Go),
			about:     []byte(tr.description),
			gapsAt:    archive.Gaps,
			committed: committed[tr.name],
			tr:        tr,
		}
		for _, g := range gaps {
			switch {
			case g.Perturbation != v.id:
			case g.MarksVariant():
				v.gap, v.marked = g, len(v.recorded(a)) > 0
			default:
				v.gaps = append(v.gaps, g)
			}
		}
		var neither []string
		v.flaws, neither = registry.VariantFlaws(flawNames(tr.gives), flawNames(tr.keeps), stated)
		if len(neither) > 0 {
			v.declined = fmt.Sprintf("the base states %s, which %s neither gives nor keeps", andList(neither), tr.name)
		} else {
			if view == nil {
				view = base.View()
			}
			r.makeVariant(v, base, view)
		}
		vs = append(vs, v)
	}
	return vs
}

// makeVariant runs a perturbation on a base, whose input view is view: its
// probe, then its jenny.
func (r *runner) makeVariant(v *plannedVariant, base archive.Base, view fs.FS) {
	tr := v.tr
	if tr.probe != nil {
		var why string
		var ok bool
		c := call(func(*called) { why, ok = tr.probe(view) })
		switch {
		case c.panicked:
			v.problem, v.fix = fmt.Sprintf("%s's probe panicked on the base: %v", tr.name, c.panicValue), "Fix the probe."
			return
		case !ok && strings.TrimSpace(why) == "":
			v.problem, v.fix = fmt.Sprintf("%s's probe said the base isn't for it, and gave no reason.", tr.name), "Fix the probe: when it says no, it says why."
			return
		case !ok:
			if err := archive.CheckDeclined(why); err != nil {
				v.problem, v.fix = fmt.Sprintf("%s's probe said the base isn't for it, and %v", tr.name, err), "Fix the probe."
				return
			}
			v.declined = why
			return
		}
	}
	var made *jenny.FS
	var err error
	c := call(func(*called) { made, err = tr.generate(view) })
	switch {
	case c.panicked:
		v.problem, v.fix = fmt.Sprintf("%s panicked on the base: %v", tr.name, c.panicValue), "Fix its jenny."
		return
	case err != nil:
		v.problem, v.fix = fmt.Sprintf("%s failed on the base: %v", tr.name, err), "Fix its jenny, or make its probe decline such a base."
		return
	}
	files := map[string][]byte{}
	for _, f := range made.AsFiles() {
		// A jenny's FS renders each file it adds, and AsFiles gives each
		// one as Bytes, so no perturbation reaches this, and no test does: it
		// guards against a change to jenny, which would otherwise record
		// an unrendered file as empty bytes.
		data, ok := jenny.BytesOf(f)
		if !ok {
			v.problem, v.fix = fmt.Sprintf("%s made %s, which its FS gave as a %T, not as rendered bytes.", tr.name, f.Path(), f), "An FS renders each file it adds, so this is a bug in hypercase or jenny: report it to hypercase."
			return
		}
		files[f.Path()] = data
	}
	if ns := archive.Nested(files); len(ns) > 0 {
		v.problem, v.fix = fmt.Sprintf("%s made an input view no file tree holds: it holds %s.", tr.name, strings.Join(ns, "; ")), "Fix its jenny."
		return
	}
	sections := base.VariantSections(archive.PerturbationID(tr.name, lang.Go), files)
	if len(sections) == 0 {
		v.problem, v.fix = fmt.Sprintf("%s made an input view equal to the base's. A variant changes the base.", tr.name), "Make its probe decline such a base."
		return
	}
	// The variant's sections, as an archive of their own, have no problem
	// of form. The base's are left out: the archive's check passed them,
	// and it reads a perturbation's variant apart from the base.
	if ps := (&archive.Archive{Sections: sections}).CheckWithWritten(); len(ps) > 0 {
		// A section the grammar refuses keeps the language in its name,
		// and in its problem's, which a message leaves out, as the
		// harness directory does.
		id := archive.PerturbationID(tr.name, lang.Go)
		for i := range ps {
			ps[i].Section = strings.Replace(ps[i].Section, id.Prefix(), id.HarnessPrefix(), 1)
			ps[i].Msg = strings.ReplaceAll(ps[i].Msg, id.Prefix(), id.HarnessPrefix())
		}
		v.problem, v.fix = fmt.Sprintf("%s made a variant with problems of form:\n%s", tr.name, shownProblems(ps)), "Fix its jenny: what it makes is the variant's whole input view, with the trees as its top-level directories."
		return
	}
	v.made, v.sections = files, sections
}

// declinedSection is the section that records why a perturbation declines
// the base: perturbation/<name>/<lang>/declined.
func (v *plannedVariant) declinedSection() string {
	return v.id.Section(archive.Declined).String()
}

// declinedData is what the variant's declined section holds: the reason
// the perturbation declines the base, as one line.
func (v *plannedVariant) declinedData() []byte {
	return []byte(v.declined + "\n")
}

// inputs returns the committed sections that record a perturbation's
// variant: its in/ and delete.
func (v *plannedVariant) inputs(a *archive.Archive) []archive.Section {
	var ss []archive.Section
	for _, s := range a.Sections {
		if m, err := archive.ParseMember(s.Name); err == nil && m.Input() == v.id && (m.Top() == archive.In || m.Top() == archive.Delete) {
			ss = append(ss, s)
		}
	}
	return ss
}

// recorded returns the committed sections that record a perturbation's
// variant: its in/ and delete, then its declined.
func (v *plannedVariant) recorded(a *archive.Archive) []archive.Section {
	ss := v.inputs(a)
	if data, ok := a.Section(v.declinedSection()); ok {
		ss = append(ss, archive.Section{Name: v.declinedSection(), Data: data})
	}
	return ss
}

// makes returns the sections that record what a perturbation makes of the
// base: its variant's in/ and delete, or its declined section.
func (v *plannedVariant) makes() []archive.Section {
	if v.declined != "" {
		return []archive.Section{{Name: v.declinedSection(), Data: v.declinedData()}}
	}
	return v.sections
}

// markedNotes compares what a perturbation makes of the base with the
// committed sections of its variant, which a gap marks, in the package
// that owns it, in normal runs and updates alike, and returns the note of
// a change.
func (r *runner) markedNotes(c *anInput, pc plannedArchive, v *plannedVariant) notes {
	var ns notes
	if d := sectionDiffs(v.recorded(pc.a), v.makes()); d != "" {
		ns.add(aboutInputs, fmt.Sprintf("%s marks the variant: %q\nIts committed files record today's behavior, and %s now gives different ones:\n%s", c.gapAt(v.gap), v.gap.Raw, v.id.Name(), d), closing{advice: "If the gap is closed, remove the line. If the wrong behavior changed shape, delete the variant's in/, delete and declined files."})
	}
	return ns
}

// runVariant runs one variant's hypercases, and, in the package that owns its
// perturbation, judges the variant's inputs. It returns the variant's
// input. base is the base's input, and shared the base's variant/* lines,
// which mark a hand-written variant's hypercases.
func (r *runner) runVariant(t *testing.T, p *plan, pc plannedArchive, v *plannedVariant, base *anInput, shared []archive.Gap, w *archiveWrites) *anInput {
	c := r.newInput(p, pc, v.id, v.about, v.gapsAt, v.flaws, v.gaps)
	r.setRan(c.name, true)
	c.tr = v.tr
	if v.tr == nil {
		c.base, c.shared = base, map[string]archive.Gap{}
		for _, g := range shared {
			c.shared[g.Test.Name()] = g
		}
	}
	owner := v.tr != nil && r.owned[v.tr]
	// stale is whether a failing hypercase may be one the module's update
	// fixes: another package's normal run reads committed inputs that may
	// differ from what the perturbation makes. diffs says how they differ.
	stale := false
	var diffs string
	switch {
	case v.tr == nil:
		c.setView(r, p, overlayOrigin(pc.base.VariantView(v.committed), v.id, v.committed.Overlay), t)
	case v.problem != "" && owner:
		var ns notes
		ns.add(aboutFault, v.problem, closing{advice: v.fix})
		report(t, c.header(), ns, r.variantStaging(c))
		return c
	case v.problem != "":
		// The package that owns the perturbation reports why, and this
		// one runs none of the variant's hypercases, as if -run had left them
		// out.
		r.setRan(c.name, false)
		t.Skipf("%s: the perturbation %s failed on the base, and the package that owns it reports why.", c.name, v.id.Name())
	case v.marked && !v.committed.Inputs:
		// A gap marks the variant, and the archive records that the
		// perturbation declines the base.
		r.declined(t, c, p, pc, v, owner, w)
		return c
	case v.marked:
		// A gap marks the variant, whose committed inputs record today's
		// behavior. No update rewrites them, so every run reads them, and
		// the package that owns the perturbation judges what it makes
		// against them.
		var ns notes
		if owner {
			ns = r.markedNotes(c, pc, v)
		}
		view, invalid := pc.base.InputView(v.committed)
		if len(invalid) > 0 {
			ns.add(aboutInputs, fmt.Sprintf("The committed inputs for %s's variant are invalid, and no test runs on them:\n%s", v.id.Name(), shownProblems(invalid)), closing{advice: "A gap marks the variant: fix them by hand."})
		}
		if len(ns) > 0 {
			report(t, c.header(), ns, r.variantStaging(c))
		}
		if len(invalid) > 0 {
			return c
		}
		c.setView(r, p, overlayOrigin(view, v.id, v.committed.Overlay), t)
	case v.declined != "":
		r.declined(t, c, p, pc, v, owner, w)
		return c
	case r.update || !v.committed.Inputs:
		// An update runs the hypercases on what the perturbation makes, in every
		// package: what it writes depends on the inputs and the code
		// alone, never on sections an update wrote.
		if owner {
			r.judgeInputs(t, c, pc, v, w)
		}
		c.setView(r, p, madeOrigin(v), t)
	default:
		// A normal run reads the committed inputs.
		view, invalid := pc.base.InputView(v.committed)
		if len(invalid) > 0 {
			// An update reads what the perturbation makes instead, and its
			// owner's rewrites them.
			var ns notes
			ns.add(aboutInputs, fmt.Sprintf("The committed inputs for %s's variant are invalid, and no test runs on them:\n%s", v.id.Name(), shownProblems(invalid)), closing{claims: r.rewritesInputs(v.tr)})
			report(t, c.header(), ns, r.variantStaging(c))
			return c
		}
		if owner {
			r.judgeInputs(t, c, pc, v, w)
		}
		c.setView(r, p, overlayOrigin(view, v.id, v.committed.Overlay), t)
		// A hypercase before which the input stops on the inputs may be one the
		// update, which stages the variant on what the perturbation makes,
		// runs. Inputs that differ only in a delete line naming a path the
		// base lacks give the same view, on which the update runs each hypercase
		// as this run does, so no failure is theirs.
		if diffs = v.inputDiffs(pc.a); diffs != "" && !holdsExactly(view, v.made) {
			c.state.made = madeOrigin(v)
			stale = !owner
		}
	}
	r.runHypercases(t, c, p.tests, w)
	r.classify(c)
	if !stale || !t.Failed() {
		return c
	}
	// However its hypercases failed, the failures may be the inputs'. Each
	// hypercase's notes say what the update does with it.
	var ns notes
	ns.add(aboutInputs, fmt.Sprintf("A hypercase of the variant failed, and the committed inputs for %s's variant, which a normal run reads, differ from what %s makes now:\n%s", v.id.Name(), v.id.Name(), diffs), closing{claims: r.rewritesInputs(v.tr)})
	report(t, c.header(), ns, r.variantStaging(c))
	return c
}

// rewritesInputs is what a package's update does with a variant's inputs
// that differ from what the perturbation tr makes: in the package that owns
// tr, its update rewrites them, and in one that doesn't, the update of the
// package that owns it does, if a package does.
func (r *runner) rewritesInputs(tr *perturbation) claims {
	if r.owned[tr] {
		return claims{RewritesInputs: tr.name}
	}
	return claims{OwnerRewritesInputs: tr.name}
}

// inputDiffs says how the committed inputs of a perturbation's variant differ
// from those it made, one difference to a line, or "" when they don't.
func (v *plannedVariant) inputDiffs(a *archive.Archive) string {
	return sectionDiffs(v.inputs(a), v.sections)
}

// sectionDiffs says how the committed sections that record a perturbation's
// variant differ from those made, one difference to a line, or "" when they
// don't.
func sectionDiffs(recorded, made []archive.Section) string {
	committed := map[string][]byte{}
	for _, s := range recorded {
		committed[s.Name] = s.Data
	}
	var lines []string
	for _, s := range made {
		g, ok := committed[s.Name]
		switch {
		case !ok:
			lines = append(lines, fmt.Sprintf("%s is new", shown(s.Name)))
		case !bytes.Equal(g, s.Data):
			lines = append(lines, fmt.Sprintf("%s differs (-committed +made):\n%s", shown(s.Name), strings.TrimSuffix(diff.Lines(g, s.Data), "\n")))
		}
		delete(committed, s.Name)
	}
	for _, name := range slices.Sorted(maps.Keys(committed)) {
		lines = append(lines, fmt.Sprintf("%s is no longer made", shown(name)))
	}
	return strings.Join(lines, "\n")
}

// holdsExactly reports whether an input view holds files, and no other
// file.
func holdsExactly(view fs.FS, files map[string][]byte) bool {
	paths, err := archive.Paths(view)
	if err != nil || len(paths) != len(files) {
		return false
	}
	for _, p := range paths {
		data, err := fs.ReadFile(view, p)
		if want, ok := files[p]; err != nil || !ok || !bytes.Equal(data, want) {
			return false
		}
	}
	return true
}

// judgeInputs compares a perturbation's committed inputs with those it made,
// as goldens, in the package that owns it, and fails on a declined section
// the archive holds for the variant, which the perturbation makes. An update
// writes the inputs whole, in place of the declined section.
func (r *runner) judgeInputs(t *testing.T, c *anInput, pc plannedArchive, v *plannedVariant, w *archiveWrites) {
	t.Helper()
	if r.update {
		w.replaceInputs(v.id, v.sections)
		return
	}
	var ns notes
	if _, ok := pc.a.Section(v.declinedSection()); ok {
		ns.add(aboutInputs, fmt.Sprintf("%s is written, and %s doesn't decline the base: it makes its variant.", shown(v.declinedSection()), v.id.Name()), closing{claims: claims{Removes: shown(v.declinedSection())}})
	}
	if !v.committed.Inputs {
		ns.add(aboutInputs, fmt.Sprintf("%s's variant of the base isn't written: its owner's harness directory has none of its inputs.", v.id.Name()), closing{claims: claims{WritesInputs: v.id.Name()}})
	} else if d := v.inputDiffs(pc.a); d != "" {
		ns.add(aboutInputs, fmt.Sprintf("%s's variant of the base differs from its committed inputs:\n%s", v.id.Name(), d), closing{advice: fmt.Sprintf("If the change is intended, run %s and read the diff before committing.", r.updateCmd())})
	}
	if len(ns) > 0 {
		report(t, c.header(), ns, r.variantStaging(c))
	}
}

// declined finishes a perturbation's variant that the perturbation declines:
// no test runs on it. Its owner's update replaces the variant's inputs with its
// declined section, which says why, and its owner's normal run compares
// the section as it does an outcome. What is left under
// perturbation/<name>/<lang>/out/ is each test's orphan. A file morphism has no
// product on the variant, so its owner's update removes the committed one,
// which other hypercases read, unless a gap marks its hypercase. A variant a gap
// marks, whose committed declined section records that the perturbation
// declines the base, is declined for the reason that section gives, and
// its owner judges what the perturbation makes against its committed
// sections, which no update rewrites.
func (r *runner) declined(t *testing.T, c *anInput, p *plan, pc plannedArchive, v *plannedVariant, owner bool, w *archiveWrites) {
	t.Helper()
	var ns notes
	why := v.declined
	switch {
	case v.marked:
		data, _ := pc.a.Section(v.declinedSection())
		why = strings.TrimSuffix(string(data), "\n")
		if owner {
			ns = r.markedNotes(c, pc, v)
		}
	case owner && r.update:
		w.replaceInputs(v.id, []archive.Section{{Name: v.declinedSection(), Data: v.declinedData()}})
	case owner:
		if ins := v.inputs(pc.a); len(ins) > 0 {
			var names []string
			for _, s := range ins {
				names = append(names, shown(s.Name))
			}
			ns.add(aboutInputs, fmt.Sprintf("%s %s written, and %s declines the base: %s", andList(names), isAre(len(names)), v.id.Name(), why), closing{claims: claims{RemovesInputs: v.id.Name()}})
		}
		switch g, ok := pc.a.Section(v.declinedSection()); {
		case !ok:
			ns.add(aboutInputs, fmt.Sprintf("%s has no golden, and %s declines the base: %s", shown(v.declinedSection()), v.id.Name(), why), closing{claims: claims{Writes: shown(v.declinedSection())}})
		case !bytes.Equal(g, v.declinedData()):
			ns.add(aboutInputs, fmt.Sprintf("%s differs (-golden +got):\n%s", shown(v.declinedSection()), strings.TrimSuffix(diff.Lines(g, v.declinedData()), "\n")), closing{advice: fmt.Sprintf("If the change is intended, run %s and read the diff before committing.", r.updateCmd())})
		}
	}
	for _, test := range p.tests {
		g, marked := c.gap(test.name)
		if marked {
			ns.add(aboutGap, fmt.Sprintf("%s marks %s, where no hypercase exists, since %s declines the base: %s", c.gapAt(g), g.Hypercase(), v.id.Name(), why), closing{advice: "Remove the line, or fix the perturbation."})
		}
		for _, f := range slices.Sorted(maps.Keys(c.goldens(test.name))) {
			ns.addFile(aboutOrphan, c.out(test.name, f), fmt.Sprintf("%s is recorded, and %s declines the base: %s", c.out(test.name, f), v.id.Name(), why), closing{"If the perturbation should make the variant, fix it. If not, delete the file by hand;", claims{Leaves: c.out(test.name, f)}})
		}
		if test.morphism == nil || !test.morphism.file || marked {
			continue
		}
		if r.update {
			w.replaceProduct(c.id, testID(test.morphism.name), nil)
			continue
		}
		for _, f := range slices.Sorted(maps.Keys(c.product(test.morphism))) {
			at := c.via(test.morphism, f)
			ns.addFile(aboutProductOrphan, at, fmt.Sprintf("%s is recorded, and %s declines the base: %s", at, v.id.Name(), why), closing{claims: claims{Removes: at}})
		}
	}
	if len(ns) > 0 {
		report(t, c.header(), ns, r.declinedStaging(c))
		return
	}
	t.Skipf("%s: %s declines the base: %s", c.name, v.id.Name(), why)
}

func isAre(n int) string {
	if n == 1 {
		return "is"
	}
	return "are"
}
