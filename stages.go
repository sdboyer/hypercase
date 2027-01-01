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
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/walk"
	"github.com/sdboyer/jenny"
)

// A plan is how the package's tests reach the types they consume from one
// corpus type: along one path each, so each type reached on the way has one
// morphism that produces it. The plan of a directory a suite's Corpus
// names has fs.FS as its root's type, and no morphism.
type plan struct {
	root     *corpusType
	producer map[reflect.Type]*morphism
	tests    []*aTest // the tests over the corpus type, by name
	// predicates are the hypotheses whose predicates the corpus type
	// reaches, by name.
	predicates []*hypothesis
	// inputs are the inputs of the corpus type's directory, as
	// walk.Inputs lists them, where the package reads it.
	inputs []walk.Input
}

// planPaths finds, from each corpus type, the one path to each type a test
// or a morphism consumes. It fails the run, before any hypercase runs, on a
// type reached by more than one path, a cycle counting as more, and on a
// type nothing reaches.
func (r *runner) planPaths(t *testing.T) bool {
	t.Helper()
	ok := true
	types := slices.Clone(r.types)
	slices.SortFunc(types, func(a, b *corpusType) int { return strings.Compare(a.dir, b.dir) })
	morphisms := slices.Clone(r.morphisms)
	slices.SortFunc(morphisms, func(a, b *morphism) int { return strings.Compare(a.name, b.name) })

	// What consumes each type: the package's tests, and the morphisms it
	// uses.
	consumers := map[reflect.Type][]string{}
	var consumed []reflect.Type
	addConsumer := func(typ reflect.Type, who string) {
		if _, seen := consumers[typ]; !seen {
			consumed = append(consumed, typ)
		}
		consumers[typ] = append(consumers[typ], who)
	}
	for _, c := range r.tests {
		if c.corpus == "" {
			addConsumer(c.consumes, "the "+c.kind()+" "+c.name)
		}
	}
	for _, l := range morphisms {
		if !l.owned {
			addConsumer(l.in, "the morphism "+l.name)
		}
	}
	var hypotheses []*hypothesis
	for _, c := range r.checks {
		if h := c.hypothesis; h != nil && h.predicate != nil {
			hypotheses = append(hypotheses, h)
			addConsumer(h.predicate.consumes, "the predicate of the hypothesis "+h.name)
		}
	}
	consume := func(typ reflect.Type) string {
		if who := consumers[typ]; len(who) > 1 {
			return andList(who) + " consume"
		}
		return consumers[typ][0] + " consumes"
	}

	reached := map[reflect.Type]bool{}
	for _, ct := range types {
		paths, cyclic := walkPaths(ct.goType, morphisms)
		p := &plan{root: ct, producer: map[reflect.Type]*morphism{}}
		for _, typ := range consumed {
			ps := paths[typ]
			if len(ps) == 0 {
				continue
			}
			reached[typ] = true
			if len(ps) > 1 || cyclic[typ] != "" {
				ok = false
				var lines []string
				for _, path := range ps {
					lines = append(lines, "  "+pathString(ct, path))
				}
				how := fmt.Sprintf("by %d paths", len(ps))
				if c := cyclic[typ]; c != "" {
					how = fmt.Sprintf("through the cycle %s, so by more than one path", c)
				}
				t.Errorf("from the corpus type %s, of testdata/%s/, %s, which %s, is reached %s:\n%s\nThere must be exactly one path to each type a test consumes. Remove a morphism, or give the paths distinct product types.", ct.goType, ct.dir, typ, consume(typ), how, strings.Join(lines, "\n"))
				continue
			}
			for _, l := range ps[0] {
				p.producer[l.out] = l
			}
		}
		for _, c := range r.tests {
			if c.corpus == "" && len(paths[c.consumes]) == 1 && cyclic[c.consumes] == "" {
				p.tests = append(p.tests, c)
			}
		}
		for _, l := range morphisms {
			if len(paths[l.in]) == 1 && cyclic[l.in] == "" {
				r.corpora[l.name] = append(r.corpora[l.name], ct.dir)
				r.paths[l.name] = append(r.paths[l.name], pathFrom(ct.dir, paths[l.in][0]))
			}
		}
		for _, c := range p.tests {
			if c.morphism == nil {
				r.corpora[c.name] = append(r.corpora[c.name], ct.dir)
				r.paths[c.name] = append(r.paths[c.name], pathFrom(ct.dir, paths[c.consumes][0]))
			}
		}
		for _, h := range hypotheses {
			if typ := h.predicate.consumes; len(paths[typ]) == 1 && cyclic[typ] == "" {
				p.predicates = append(p.predicates, h)
				r.predicateCorpora[h.name] = append(r.predicateCorpora[h.name], ct.dir)
				r.predicatePaths[h.name] = append(r.predicatePaths[h.name], pathFrom(ct.dir, paths[typ][0]))
			}
		}
		r.plans = append(r.plans, p)
	}
	r.planRaw()
	for _, typ := range consumed {
		if reached[typ] {
			continue
		}
		ok = false
		if typ == fsType {
			t.Errorf("%s fs.FS, which no corpus type is. A morphism consumes a corpus type, for the raw trees, or a stage another morphism reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it.", consume(typ))
			continue
		}
		t.Errorf("%s %s, which no registered corpus type reaches.\nRegister the morphism that produces it, or the corpus type.", consume(typ), typ)
	}
	if !ok {
		t.Log("No test runs until each type a test consumes is reached by one path.")
	}
	return ok
}

// planRaw adds a plan for each directory a suite's Corpus names: its
// archives' raw input views are fs.FS values, with no corpus type and no
// morphism, and the suites that name it run over them. The plans join the
// corpus types', in the order of their directories.
func (r *runner) planRaw() {
	raw := map[string]*plan{}
	for _, c := range r.tests {
		if c.corpus == "" {
			continue
		}
		p := raw[c.corpus]
		if p == nil {
			p = &plan{
				root:     &corpusType{dir: c.corpus, goType: fsType, new: func(view fs.FS) any { return view }},
				producer: map[reflect.Type]*morphism{},
			}
			raw[c.corpus] = p
			r.plans = append(r.plans, p)
		}
		p.tests = append(p.tests, c)
		r.corpora[c.name] = []string{c.corpus}
		r.paths[c.name] = []registry.Path{pathFrom(c.corpus, nil)}
	}
	slices.SortFunc(r.plans, func(a, b *plan) int { return strings.Compare(a.root.dir, b.root.dir) })
}

// pathFrom is a test's path from the corpus type of the directory dir, as
// its registry entry records it: the morphisms of path, which runs from
// the corpus type, nearest the test first.
func pathFrom(dir string, path []*morphism) registry.Path {
	p := registry.Path{Corpus: dir, Morphisms: []string{}}
	for _, l := range slices.Backward(path) {
		p.Morphisms = append(p.Morphisms, l.name)
	}
	return p
}

// walkPaths returns every path of morphisms from root to each type it
// reaches without a cycle, and, for each type a cycle reaches, the cycle.
func walkPaths(root reflect.Type, morphisms []*morphism) (paths map[reflect.Type][][]*morphism, cyclic map[reflect.Type]string) {
	paths = map[reflect.Type][][]*morphism{}
	var cycles []string
	var cycleAt []reflect.Type
	onPath := map[reflect.Type]bool{}
	var walk func(typ reflect.Type, path []*morphism)
	walk = func(typ reflect.Type, path []*morphism) {
		paths[typ] = append(paths[typ], slices.Clone(path))
		onPath[typ] = true
		for _, l := range morphisms {
			if l.in != typ {
				continue
			}
			if onPath[l.out] {
				// The cycle runs from l.out along the path back to l.
				var names []string
				for i, pl := range path {
					if pl.in == l.out {
						for _, q := range path[i:] {
							names = append(names, q.name)
						}
						break
					}
				}
				names = append(names, l.name)
				cycles = append(cycles, strings.Join(names, ", "))
				cycleAt = append(cycleAt, l.out)
				continue
			}
			walk(l.out, append(path, l))
		}
		onPath[typ] = false
	}
	walk(root, nil)

	// Every type a cycle reaches is reached by more than one path.
	cyclic = map[reflect.Type]string{}
	for i, at := range cycleAt {
		queue := []reflect.Type{at}
		for len(queue) > 0 {
			typ := queue[0]
			queue = queue[1:]
			if cyclic[typ] != "" {
				continue
			}
			cyclic[typ] = cycles[i]
			for _, l := range morphisms {
				if l.in == typ {
					queue = append(queue, l.out)
				}
			}
		}
	}
	return paths, cyclic
}

func pathString(ct *corpusType, path []*morphism) string {
	s := ct.goType.String()
	for _, l := range path {
		s += " → " + l.name + " → " + l.out.String()
	}
	return s
}

// An inputState holds an input's values: its corpus type's, and each
// stage's, memoized, so a morphism runs at most once per input however
// many hypercases read its product, but for a normal run's asUpdate. Past a file
// morphism, a normal run reads the product and the outcome that the
// archive commits for the input, and runs nothing before them; an update
// reads the product the morphism makes.
type inputState struct {
	r *runner
	c *anInput
	// tb is the input's Go test, which the T of each morphism's run
	// embeds.
	tb     testing.TB
	plan   *plan
	root   any
	origin *origin // the input's view, and where the archive commits its files
	runs   map[*morphism]*morphismRun
	reads  map[*morphism]*morphismRead
	// update says how the state stages the types past a file morphism: by
	// running the morphism, as an update does, or by reading what the
	// archive commits for it, as a normal run does.
	update bool
	// made is, in a normal run of a perturbation's variant whose committed
	// inputs give another input view than the one the perturbation makes,
	// what it makes: the input view the update stages the input on. It is
	// nil when the update stages the input on its origin, or on a view that
	// holds the same files.
	made *origin
	// asUpdate is, in a normal run, the input staged as the package's
	// update stages it, made when a hypercase first asks what the update does
	// with it. Its normal is the normal run's state, whose runs it shares
	// for each morphism no file morphism precedes: such a morphism's
	// input is the same in both. A morphism past a file morphism runs
	// once in each. When the update stages the input on made, no
	// morphism's input need be the same in both, so it has no normal, and
	// shares no run.
	asUpdate *inputState
	normal   *inputState
}

// A morphismRun is what one call of a morphism's function left. A file
// morphism's also holds its product's files, and the faults of its Run, if
// any: files with no call of its pipeline recorded, files jenny refuses, or
// a product no update can write. Only a product with no fault has a view
// and a value.
type morphismRun struct {
	value    any
	out      *called
	product  map[string][]byte // a file morphism's product, by path in its view; nil when it made none
	origin   *origin
	problems notes
	verdict  *morphismVerdict // a file morphism's hypercase's, once judged
	bare     *morphismVerdict // a file morphism's hypercase's under a bare Project, once judged
}

// A morphismRead is what a normal run reads of a file morphism on an
// input: the committed product, which the hypercases past it read, or where
// the input stops before them.
type morphismRead struct {
	value  any
	origin *origin
	stop   *stoppage
}

// A stoppage is what keeps a hypercase from running: a morphism on its path
// that has no product for the input, where the input stopped.
type stoppage struct {
	// morphism is the morphism that has no product, or the file morphism
	// whose committed outcome or error stops the input before the hypercase.
	morphism *morphism
	// failed names the morphism that has no product, which the hypercase's
	// outcome names.
	failed string
	// outcome is, for a stop a file morphism's committed outcome makes,
	// the section that holds it, and committed its line; missing records
	// that the archive has no such section, and erred names the morphism's
	// committed error.txt, where the archive commits one. outcome is "" for
	// a morphism that failed in this run.
	outcome   string
	committed string
	missing   bool
	erred     string
	// broken records that, in an update, the file morphism's hypercase isn't
	// written, as a fault of its Run, a failure of its test or any other
	// problem of the hypercase keeps it from being: the hypercase runs nothing, and
	// the update writes nothing for it.
	broken bool
}

// stage returns the value of a type the plan reaches, and the input view it
// comes from, with where the archive commits its files: the input's, or,
// past a file morphism, the last one's product. It returns where
// the input stops before the type instead, when it does.
func (s *inputState) stage(typ reflect.Type) (any, *origin, *stoppage) {
	if typ == s.plan.root.goType {
		return s.root, s.origin, nil
	}
	l := s.plan.producer[typ]
	if l.file && !s.update {
		rd := s.read(l)
		return rd.value, rd.origin, rd.stop
	}
	in, from, b := s.stage(l.in)
	if b != nil {
		return nil, nil, b
	}
	lr := s.runMorphism(l, in)
	// Past a file morphism, which runs here only in an update, or in a
	// normal run's staging of the input as its update stages it, a hypercase is
	// written only with the morphism's hypercase: a normal run reads what that
	// writes.
	if l.file && s.heldBack(l, lr, in, from) {
		return nil, nil, &stoppage{morphism: l, failed: l.name, broken: true}
	}
	switch {
	case lr.out.none():
		return nil, nil, &stoppage{morphism: l, failed: l.name}
	case !l.file:
		return lr.value, from, nil
	}
	return lr.value, lr.origin, nil
}

// heldBack reports whether, in an update, the hypercases past the file morphism
// l wait for its hypercase: whether the update writes nothing for the hypercase,
// whose outcome and product a normal run reads. The package that owns l
// holds them back on the hypercase's verdict. Another package's Project doesn't
// judge l's hypercase, and the owner's may differ, so it holds them back on the
// hypercase's verdict under a bare Project, which fails no hypercase: on what keeps
// the update from writing the hypercase whatever the owner's Project, such as a
// fault of its Run, a failure of its test or a product an archive can't
// hold, when it registers the owner's declaration of l. The root-package
// check fails on two declarations whose registry entries differ.
func (s *inputState) heldBack(l *morphism, lr *morphismRun, in any, from *origin) bool {
	if l.owned {
		return !s.morphismVerdict(l, lr, in, from).writable
	}
	if lr.bare == nil {
		lr.bare = s.judgeMorphism(s.r.bare(), l, lr, in, from)
	}
	return !lr.bare.writable
}

// An updateFate is what the package's update does with a hypercase, which a
// normal run tells by staging the input as the update stages it. The update
// runs the hypercase when the input doesn't stop before it and its probe, if it
// has one, says the input is for it, with no fault.
type updateFate struct {
	// stop is where the input stops before the hypercase in the update, when it
	// does.
	stop *stoppage
	// skip is the reason the hypercase's probe gives, on the value the update
	// stages, for saying the input isn't for it, when it gives one an
	// outcome can hold.
	skip string
	// fault says how the hypercase's probe fails the hypercase on the value the
	// update stages, when it does: it panics, or says the input isn't for
	// it with no reason, or with one an outcome can't hold.
	fault string
	// panicked records that the fault is the probe's panic, for which the
	// update writes the outcome panicked, and the panic in error.txt, on a
	// hypercase a gap marks. For the other faults, it writes nothing for
	// the hypercase.
	panicked bool
}

// runs reports whether the update runs the hypercase.
func (f updateFate) runs() bool { return f.stop == nil && f.skip == "" && f.fault == "" }

// same reports whether two fates of a hypercase are one: both stop the input
// before it at one morphism that failed, skip it for one reason, fail it
// with one fault of its probe, or run it, on whatever value.
func (f updateFate) same(g updateFate) bool {
	if f.stop != nil || g.stop != nil {
		return f.stop != nil && g.stop != nil && !f.stop.broken && !g.stop.broken && f.stop.failed == g.stop.failed
	}
	return f.skip == g.skip && f.fault == g.fault
}

// probePanics is the fault of test's probe that panics with v.
func probePanics(test *aTest, v any) string {
	return fmt.Sprintf("%s's probe panics: %v", test.name, v)
}

// updateFate tells, in a normal run, what the package's update does with
// test's hypercase: whether the input, staged as the update stages it, reaches
// the type test consumes before the input stops, and if it does, what
// test's probe, if it has one, says of the value it reaches. The update
// stages a perturbation's variant on what the perturbation makes, where a
// normal run reads the committed inputs, and runs each file morphism,
// where a normal run reads what the archive commits for it. A normal run
// runs only the file morphisms the package owns, so only a package that
// owns every file morphism on the way asks.
func (s *inputState) updateFate(test *aTest) updateFate {
	if s.asUpdate == nil {
		s.asUpdate = &inputState{
			r:      s.r,
			c:      s.c,
			plan:   s.plan,
			root:   s.root,
			origin: s.origin,
			runs:   map[*morphism]*morphismRun{},
			reads:  map[*morphism]*morphismRead{},
			update: true,
			normal: s,
		}
		s.asUpdate.tb = s.tb
		if s.made != nil {
			s.asUpdate.root, s.asUpdate.origin, s.asUpdate.normal = s.plan.root.new(s.made.view), s.made, nil
		}
	}
	in, _, b := s.asUpdate.stage(test.consumes)
	if b != nil {
		return updateFate{stop: b}
	}
	if test.probe == nil {
		return updateFate{}
	}
	var why string
	var ok bool
	p := call(func(*called) { why, ok = test.probe(in) })
	switch {
	case p.panicked:
		return updateFate{fault: probePanics(test, p.panicValue), panicked: true}
	case ok:
		return updateFate{}
	}
	if fault := probeFault(test, why); fault != "" {
		return updateFate{fault: fault}
	}
	return updateFate{skip: why}
}

// probeFault says how test's probe, which said the input isn't for it, with
// the reason why, fails the hypercase: with no reason, or with one an outcome
// can't hold. It returns "" for a reason an outcome holds.
func probeFault(test *aTest, why string) string {
	if strings.TrimSpace(why) == "" {
		return fmt.Sprintf("%s's probe says the input isn't for it, and gives no reason", test.name)
	}
	if err := archive.CheckDetail(why); err != nil {
		return fmt.Sprintf("%s's probe says the input isn't for it, with a reason an outcome can't hold: %v", test.name, err)
	}
	return ""
}

// restages reports, in a normal run, once updateFate says the update runs
// test's hypercase, whether the update runs it on another value than this run
// does. Past a file morphism, the hypercase's value comes from the last file
// morphism's product alone, so it differs when that morphism makes
// another product than the one the archive commits. With no file morphism
// on the path, it differs when the update stages a perturbation's variant
// on what the perturbation makes, whose input view differs from the
// committed inputs'.
func (s *inputState) restages(test *aTest) bool {
	last, _ := s.plan.fileMorphismsOnPath(test.consumes)
	if last == nil {
		return s.made != nil
	}
	lr, ok := s.asUpdate.runs[last]
	if !ok && s.asUpdate.normal != nil {
		lr, ok = s.asUpdate.normal.runs[last]
	}
	return !ok || !maps.EqualFunc(lr.product, s.c.product(last), bytes.Equal)
}

// fileMorphismsOnPath returns the last file morphism on the plan's path
// to typ, and the last there that the package doesn't own, each nil when
// there is none.
func (p *plan) fileMorphismsOnPath(typ reflect.Type) (last, unowned *morphism) {
	for typ != p.root.goType {
		l := p.producer[typ]
		if l.file && last == nil {
			last = l
		}
		if l.file && !l.owned && unowned == nil {
			unowned = l
		}
		typ = l.in
	}
	return last, unowned
}

// reran returns the last file morphism on the plan's path to typ that an
// update runs, where f is its fate for the hypercase: past the morphism where
// the input stops before the hypercase, if it does, it runs nothing, so it is
// the last at or before that morphism. It is nil where the update runs
// none.
func (p *plan) reran(typ reflect.Type, f updateFate) *morphism {
	reached := f.stop == nil
	for typ != p.root.goType {
		l := p.producer[typ]
		reached = reached || l == f.stop.morphism
		if reached && l.file {
			return l
		}
		typ = l.in
	}
	return nil
}

// read reads, once, what the archive commits for a file morphism on the
// input. Its committed outcome decides: passed or failed, with no committed
// error.txt, gives the committed product, an empty one included; stopped at
// another morphism stops the input before the hypercases past it at that
// morphism; anything else, a committed error.txt, and no outcome, stops it
// at the morphism itself.
func (s *inputState) read(l *morphism) *morphismRead {
	if rd, ok := s.reads[l]; ok {
		return rd
	}
	rd := &morphismRead{}
	s.reads[l] = rd
	section := s.c.out(l.name, archive.OutcomeFile)
	data, ok := s.c.a.Section(s.c.outName(l.name, archive.OutcomeFile))
	if !ok {
		rd.stop = &stoppage{morphism: l, failed: l.name, outcome: section, missing: true}
		return rd
	}
	b := &stoppage{morphism: l, failed: l.name, outcome: section, committed: strings.TrimSuffix(string(data), "\n")}
	switch o, err := archive.ParseOutcome(data); {
	case err != nil:
		rd.stop = b
	case o.State == archive.Passed || o.State == archive.Failed:
		if hasSection(s.c.a, s.c.outName(l.name, errorFile)) {
			b.erred = s.c.out(l.name, errorFile)
			rd.stop = b
			break
		}
		rd.origin = viaOrigin(l, s.c.id, s.c.product(l))
		rd.value = s.r.products[l].new(rd.origin.view)
	case o.State == archive.Stopped:
		b.failed = o.Detail
		rd.stop = b
	default:
		rd.stop = b
	}
	return rd
}

// runMorphism runs a morphism on its input, once. A morphism whose
// product type is an interface can return neither a product nor an error,
// which is the morphism's own failure. A file morphism's Run returns its
// product's files, made by the jenny pipeline it calls with t.Calls, which
// records each call: one that returns files with no call recorded fails the
// hypercase, and so do files jenny refuses, and a product no update can write.
func (s *inputState) runMorphism(l *morphism, in any) *morphismRun {
	if s.normal != nil {
		if last, _ := s.plan.fileMorphismsOnPath(l.in); last == nil {
			return s.normal.runMorphism(l, in)
		}
	}
	if lr, ok := s.runs[l]; ok {
		return lr
	}
	lr := &morphismRun{}
	s.runs[l] = lr
	if observe.morphism != nil {
		observe.morphism(s, l)
	}
	t := s.newT(s.tb, l.name, true)
	if !l.owned {
		// The owner's run checks the flaws the morphism reads against
		// its registrations, which needn't be this package's.
		t.flaw = nil
	}
	if !l.file {
		lr.out = runT(t, func(o *called) { lr.value, o.err = l.run(t, in) })
		lr.out.noProduct = !lr.out.none() && lr.value == nil
		return lr
	}
	var files jenny.Files
	lr.out = runT(t, func(o *called) { files, o.err = l.files(t, in) })
	if lr.out.none() {
		return lr
	}
	if len(t.calls) == 0 {
		lr.problems.add(aboutFault,
			fmt.Sprintf("%s's Run returned its product, and recorded no call of the jenny pipeline that makes it.", l.name),
			closing{fmt.Sprintf("Fix %s's Run: call the pipeline with GenerateWith(t.Calls, in), so the hypercase records each call it makes.", l.name), claims{Nothing: true}})
	}
	made := jenny.NewFS()
	if err := made.Add(files...); err != nil {
		lr.problems.add(aboutFault,
			fmt.Sprintf("%s's Run returned files that jenny refuses:\n  %s", l.name, indent(err.Error(), "  ")),
			closing{fmt.Sprintf("Fix %s's jenny pipeline.", l.name), claims{Nothing: true}})
		return lr
	}
	product, problems := productOf(l, s.c.id, made)
	lr.product, lr.problems = product, append(lr.problems, problems...)
	if len(lr.problems) == 0 {
		lr.origin = viaOrigin(l, s.c.id, lr.product)
		lr.value = s.r.products[l].new(lr.origin.view)
	}
	return lr
}

// newT is the T of a test's run on the input: tb is the Go test it embeds,
// the input's hypercase's for a suite, the input's for a morphism.
func (s *inputState) newT(tb testing.TB, test string, isMorphism bool) *T {
	return newT(tb, s.c.archive, test, isMorphism, s.c.flaws, s.r.flaw)
}

// productOf reads a file morphism's product from what its Run made, for
// the input in, and says why no update writes it, if none does: a file
// outside any tree, or in the tree params; a file that is also a
// directory; and a file no declaration matches, or two do.
func productOf(l *morphism, in archive.InputID, made *jenny.FS) (map[string][]byte, notes) {
	files := map[string][]byte{}
	var problems notes
	for _, f := range made.AsFiles() {
		// A jenny's FS renders each file it adds, and AsFiles gives each
		// one as Bytes, as for a perturbation's, so no test reaches this.
		data, ok := jenny.BytesOf(f)
		if !ok {
			problems.add(aboutFault,
				fmt.Sprintf("%s made %s, which its FS gave as a %T, not as rendered bytes.", l.name, f.Path(), f),
				closing{advice: "An FS renders each file it adds, so this is a bug in hypercase or jenny: report it to hypercase."})
			continue
		}
		files[f.Path()] = data
	}
	at := func(p string) string { return in.HarnessPrefix() + archive.Via + "/" + l.name + "/" + p }
	paths := slices.Sorted(maps.Keys(files))
	// CheckVia names the product's files by their sections' names, with
	// the language, which a message leaves out, as the harness directory
	// does.
	section := in.ViaDir(testID(l.name))
	for _, p := range archive.CheckVia(in, testID(l.name), paths) {
		p.Section = strings.Replace(p.Section, section, at(""), 1)
		p.Msg = strings.ReplaceAll(p.Msg, section, at(""))
		problems.add(aboutFault, p.String()+".",
			closing{fmt.Sprintf("Fix %s's jenny: what it makes is its product's input view, with the trees as its top-level directories.", l.name), claims{Nothing: true}})
	}
	for _, p := range paths {
		switch hit := l.declaredProduct(p); len(hit) {
		case 0:
			problems.add(aboutFault, fmt.Sprintf("%s is not declared.", at(p)),
				closing{fmt.Sprintf("Declare it in %s's Product, with a description, or fix %s's jenny.", l.name, l.name), claims{Nothing: true}})
		case 1:
		default:
			problems.add(aboutFault, fmt.Sprintf("%s matches two of %s's product declarations, %s and %s.", at(p), l.name, hit[0], hit[1]),
				closing{"Change the patterns so that one declaration matches each file.", claims{Nothing: true}})
		}
	}
	return files, problems
}

// hasSection reports whether an archive has a section of a name.
func hasSection(a *archive.Archive, name string) bool {
	_, ok := a.Section(name)
	return ok
}
