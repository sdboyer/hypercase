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
// converter that produces it. The plan of a directory a suite's Corpus
// names has fs.FS as its root's type, and no converter.
type plan struct {
	root     *corpusType
	producer map[reflect.Type]*converter
	tests    []*aTest // the tests over the corpus type, by name
	// predicates are the hypotheses whose predicates the corpus type
	// reaches, by name.
	predicates []*hypothesis
	// inputs are the inputs of the corpus type's directory, as
	// walk.Inputs lists them, where the package reads it.
	inputs []walk.Input
}

// planPaths finds, from each corpus type, the one path to each type a test
// or a converter consumes. It fails the run, before any case runs, on a
// type reached by more than one path, a cycle counting as more, and on a
// type nothing reaches.
func (r *runner) planPaths(t *testing.T) bool {
	t.Helper()
	ok := true
	types := slices.Clone(r.types)
	slices.SortFunc(types, func(a, b *corpusType) int { return strings.Compare(a.dir, b.dir) })
	converters := slices.Clone(r.converters)
	slices.SortFunc(converters, func(a, b *converter) int { return strings.Compare(a.name, b.name) })

	// What consumes each type: the package's tests, and the converters it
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
	for _, l := range converters {
		if !l.owned {
			addConsumer(l.in, "the converter "+l.name)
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
		paths, cyclic := walkPaths(ct.goType, converters)
		p := &plan{root: ct, producer: map[reflect.Type]*converter{}}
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
				t.Errorf("from the corpus type %s, of testdata/%s/, %s, which %s, is reached %s:\n%s\nThere must be exactly one path to each type a test consumes. Remove a converter, or give the paths distinct product types.", ct.goType, ct.dir, typ, consume(typ), how, strings.Join(lines, "\n"))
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
		for _, l := range converters {
			if len(paths[l.in]) == 1 && cyclic[l.in] == "" {
				r.corpora[l.name] = append(r.corpora[l.name], ct.dir)
				r.paths[l.name] = append(r.paths[l.name], pathFrom(ct.dir, paths[l.in][0]))
			}
		}
		for _, c := range p.tests {
			if c.converter == nil {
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
			t.Errorf("%s fs.FS, which no corpus type is. A converter consumes a corpus type, for the raw trees, or a stage another converter reaches; only a suite runs over the raw input view, by naming a Corpus.\nDeclare a decl.Type for the archives' directory, and consume it.", consume(typ))
			continue
		}
		t.Errorf("%s %s, which no registered corpus type reaches.\nRegister the converter that produces it, or the corpus type.", consume(typ), typ)
	}
	if !ok {
		t.Log("No case runs until each type a test consumes is reached by one path.")
	}
	return ok
}

// planRaw adds a plan for each directory a suite's Corpus names: its
// archives' raw input views are fs.FS values, with no corpus type and no
// converter, and the suites that name it run over them. The plans join the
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
				producer: map[reflect.Type]*converter{},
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
// its registry entry records it: the converters of path, which runs from
// the corpus type, nearest the test first.
func pathFrom(dir string, path []*converter) registry.Path {
	p := registry.Path{Corpus: dir, Converters: []string{}}
	for _, l := range slices.Backward(path) {
		p.Converters = append(p.Converters, l.name)
	}
	return p
}

// walkPaths returns every path of converters from root to each type it
// reaches without a cycle, and, for each type a cycle reaches, the cycle.
func walkPaths(root reflect.Type, converters []*converter) (paths map[reflect.Type][][]*converter, cyclic map[reflect.Type]string) {
	paths = map[reflect.Type][][]*converter{}
	var cycles []string
	var cycleAt []reflect.Type
	onPath := map[reflect.Type]bool{}
	var walk func(typ reflect.Type, path []*converter)
	walk = func(typ reflect.Type, path []*converter) {
		paths[typ] = append(paths[typ], slices.Clone(path))
		onPath[typ] = true
		for _, l := range converters {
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
			for _, l := range converters {
				if l.in == typ {
					queue = append(queue, l.out)
				}
			}
		}
	}
	return paths, cyclic
}

func pathString(ct *corpusType, path []*converter) string {
	s := ct.goType.String()
	for _, l := range path {
		s += " → " + l.name + " → " + l.out.String()
	}
	return s
}

// An inputState holds an input's values: its corpus type's, and each
// stage's, memoized, so a converter runs at most once per input however
// many cases read its product, but for a normal run's asUpdate. Past a file
// converter, a normal run reads the product and the outcome that the
// archive commits for the input, and runs nothing before them; an update
// reads the product the converter makes.
type inputState struct {
	r *runner
	c *anInput
	// tb is the input's Go test, which the T of each converter's run
	// embeds.
	tb     testing.TB
	plan   *plan
	root   any
	origin *origin // the input's view, and where the archive commits its files
	runs   map[*converter]*converterRun
	reads  map[*converter]*converterRead
	// update says how the state stages the types past a file converter: by
	// running the converter, as an update does, or by reading what the
	// archive commits for it, as a normal run does.
	update bool
	// made is, in a normal run of a perturbation's variant whose committed
	// inputs give another input view than the one the perturbation makes,
	// what it makes: the input view the update stages the input on. It is
	// nil when the update stages the input on its origin, or on a view that
	// holds the same files.
	made *origin
	// asUpdate is, in a normal run, the input staged as the package's
	// update stages it, made when a case first asks what the update does
	// with it. Its normal is the normal run's state, whose runs it shares
	// for each converter no file converter precedes: such a converter's
	// input is the same in both. A converter past a file converter runs
	// once in each. When the update stages the input on made, no
	// converter's input need be the same in both, so it has no normal, and
	// shares no run.
	asUpdate *inputState
	normal   *inputState
}

// A converterRun is what one call of a converter's function left. A file
// converter's also holds its product's files, and the faults of its Run, if
// any: files with no call of its pipeline recorded, files jenny refuses, or
// a product an archive can't hold. Only a product with no fault has a view
// and a value.
type converterRun struct {
	value    any
	out      *called
	product  map[string][]byte // a file converter's product, by path in its view; nil when it made none
	origin   *origin
	problems notes
	verdict  *converterVerdict // a file converter's case's, once judged
	bare     *converterVerdict // a file converter's case's under a bare Project, once judged
}

// A converterRead is what a normal run reads of a file converter on an
// input: the committed product, which the cases past it read, or where
// converting stops before them.
type converterRead struct {
	value  any
	origin *origin
	stop   *stoppage
}

// A stoppage is what keeps a case from running: a converter on its path
// that has no product for the input, where converting stopped.
type stoppage struct {
	// converter is the converter that has no product, or the file converter
	// whose committed outcome or error stops converting before the case.
	converter *converter
	// failed names the converter that has no product, which the case's
	// outcome names.
	failed string
	// outcome is, for a stop a file converter's committed outcome makes,
	// the section that holds it, and committed its line; missing records
	// that the archive has no such section, and erred names the converter's
	// committed error.txt, where the archive commits one. outcome is "" for
	// a converter that failed in this run.
	outcome   string
	committed string
	missing   bool
	erred     string
	// broken records that, in an update, the file converter's case isn't
	// written, as a fault of its Run, a failure of its test or any other
	// problem of the case keeps it from being: the case runs nothing, and
	// the update writes nothing for it.
	broken bool
}

// stage returns the value of a type the plan reaches, and the input view it
// comes from, with where the archive commits its files: the input's, or,
// past a file converter, the last one's product. It returns where
// converting stops before the type instead, when it does.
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
	lr := s.runConverter(l, in)
	// Past a file converter, which runs here only in an update, or in a
	// normal run's staging of the input as its update stages it, a case is
	// written only with the converter's case: a normal run reads what that
	// writes.
	if l.file && s.heldBack(l, lr, in, from) {
		return nil, nil, &stoppage{converter: l, failed: l.name, broken: true}
	}
	switch {
	case lr.out.none():
		return nil, nil, &stoppage{converter: l, failed: l.name}
	case !l.file:
		return lr.value, from, nil
	}
	return lr.value, lr.origin, nil
}

// heldBack reports whether, in an update, the cases past the file converter
// l wait for its case: whether the update writes nothing for the case,
// whose outcome and product a normal run reads. The package that owns l
// holds them back on the case's verdict. Another package's Project doesn't
// judge l's case, and the owner's may differ, so it holds them back on the
// case's verdict under a bare Project, which fails no case: on what keeps
// the update from writing the case whatever the owner's Project, such as a
// fault of its Run, a failure of its test or a product an archive can't
// hold, when it registers the owner's declaration of l. The root-package
// check fails on two declarations whose registry entries differ.
func (s *inputState) heldBack(l *converter, lr *converterRun, in any, from *origin) bool {
	if l.owned {
		return !s.converterVerdict(l, lr, in, from).writable
	}
	if lr.bare == nil {
		lr.bare = s.judgeConverter(s.r.bare(), l, lr, in, from)
	}
	return !lr.bare.writable
}

// An updateFate is what the package's update does with a case, which a
// normal run tells by staging the input as the update stages it. The update
// runs the case when converting doesn't stop before it and its probe, if it
// has one, says the input is for it, with no fault.
type updateFate struct {
	// stop is where converting stops before the case in the update, when it
	// does.
	stop *stoppage
	// skip is the reason the case's probe gives, on the value the update
	// stages, for saying the input isn't for it, when it gives one an
	// outcome can hold.
	skip string
	// fault says how the case's probe fails the case on the value the
	// update stages, when it does: it panics, or says the input isn't for
	// it with no reason, or with one an outcome can't hold.
	fault string
	// panicked records that the fault is the probe's panic, for which the
	// update writes the outcome panicked, and the panic in error.txt, on a
	// case a gap marks. For the other faults, it writes nothing for
	// the case.
	panicked bool
}

// runs reports whether the update runs the case.
func (f updateFate) runs() bool { return f.stop == nil && f.skip == "" && f.fault == "" }

// same reports whether two fates of a case are one: both stop converting
// before it at one converter that failed, skip it for one reason, fail it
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
// test's case: whether the input, staged as the update stages it, reaches
// the type test consumes before converting stops, and if it does, what
// test's probe, if it has one, says of the value it reaches. The update
// stages a perturbation's variant on what the perturbation makes, where a
// normal run reads the committed inputs, and runs each file converter,
// where a normal run reads what the archive commits for it. A normal run
// runs only the file converters the package owns, so only a package that
// owns every file converter on the way asks.
func (s *inputState) updateFate(test *aTest) updateFate {
	if s.asUpdate == nil {
		s.asUpdate = &inputState{
			r:      s.r,
			c:      s.c,
			plan:   s.plan,
			root:   s.root,
			origin: s.origin,
			runs:   map[*converter]*converterRun{},
			reads:  map[*converter]*converterRead{},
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
// the reason why, fails the case: with no reason, or with one an outcome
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
// test's case, whether the update runs it on another value than this run
// does. Past a file converter, the case's value comes from the last file
// converter's product alone, so it differs when that converter makes
// another product than the one the archive commits. With no file converter
// on the path, it differs when the update stages a perturbation's variant
// on what the perturbation makes, whose input view differs from the
// committed inputs'.
func (s *inputState) restages(test *aTest) bool {
	last, _ := s.plan.fileConvertersOnPath(test.consumes)
	if last == nil {
		return s.made != nil
	}
	lr, ok := s.asUpdate.runs[last]
	if !ok && s.asUpdate.normal != nil {
		lr, ok = s.asUpdate.normal.runs[last]
	}
	return !ok || !maps.EqualFunc(lr.product, s.c.product(last), bytes.Equal)
}

// fileConvertersOnPath returns the last file converter on the plan's path
// to typ, and the last there that the package doesn't own, each nil when
// there is none.
func (p *plan) fileConvertersOnPath(typ reflect.Type) (last, unowned *converter) {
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

// reran returns the last file converter on the plan's path to typ that an
// update runs, where f is its fate for the case: past the converter where
// converting stops before the case, if it does, it runs nothing, so it is
// the last at or before that converter. It is nil where the update runs
// none.
func (p *plan) reran(typ reflect.Type, f updateFate) *converter {
	reached := f.stop == nil
	for typ != p.root.goType {
		l := p.producer[typ]
		reached = reached || l == f.stop.converter
		if reached && l.file {
			return l
		}
		typ = l.in
	}
	return nil
}

// read reads, once, what the archive commits for a file converter on the
// input. Its committed outcome decides: passed or failed, with no committed
// error.txt, gives the committed product, an empty one included; stopped at
// another converter stops converting before the cases past it at that
// converter; anything else, a committed error.txt, and no outcome, stops it
// at the converter itself.
func (s *inputState) read(l *converter) *converterRead {
	if rd, ok := s.reads[l]; ok {
		return rd
	}
	rd := &converterRead{}
	s.reads[l] = rd
	section := s.c.out(l.name, archive.OutcomeFile)
	data, ok := s.c.a.Section(section)
	if !ok {
		rd.stop = &stoppage{converter: l, failed: l.name, outcome: section, missing: true}
		return rd
	}
	b := &stoppage{converter: l, failed: l.name, outcome: section, committed: strings.TrimSuffix(string(data), "\n")}
	switch o, err := archive.ParseOutcome(data); {
	case err != nil:
		rd.stop = b
	case o.State == archive.Passed || o.State == archive.Failed:
		if e := s.c.out(l.name, errorFile); hasSection(s.c.a, e) {
			b.erred = e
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

// runConverter runs a converter on its input, once. A converter whose
// product type is an interface can return neither a product nor an error,
// which is the converter's own failure. A file converter's Run returns its
// product's files, made by the jenny pipeline it calls with t.Calls, which
// records each call: one that returns files with no call recorded fails the
// case, and so do files jenny refuses, and a product an archive can't hold.
func (s *inputState) runConverter(l *converter, in any) *converterRun {
	if s.normal != nil {
		if last, _ := s.plan.fileConvertersOnPath(l.in); last == nil {
			return s.normal.runConverter(l, in)
		}
	}
	if lr, ok := s.runs[l]; ok {
		return lr
	}
	lr := &converterRun{}
	s.runs[l] = lr
	if observe.converter != nil {
		observe.converter(s, l)
	}
	t := s.newT(s.tb, l.name, true)
	if !l.owned {
		// The owner's run checks the flaws the converter reads against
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
			closing{fmt.Sprintf("Fix %s's Run: call the pipeline with GenerateWith(t.Calls, in), so the case records each call it makes.", l.name), claims{Nothing: true}})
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
// the input's case's for a suite, the input's for a converter.
func (s *inputState) newT(tb testing.TB, test string, isConverter bool) *T {
	return newT(tb, s.c.archive, test, isConverter, s.c.flaws, s.r.flaw)
}

// productOf reads a file converter's product from what its Run made, for
// the input in, and says why an archive can't
// hold it, if it can't: a file whose name doesn't read back as written; a
// file outside any tree, or in the tree params; a file that is also a
// directory; a file no declaration matches, or two do; and a file an
// archive would read back differently.
func productOf(l *converter, in archive.InputID, made *jenny.FS) (map[string][]byte, notes) {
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
	at := func(p string) string { return in.Via(testID(l.name), p).String() }
	// A name that doesn't read back is quoted, since it may hold a
	// newline, and isn't checked further.
	var paths []string
	for _, p := range slices.Sorted(maps.Keys(files)) {
		if err := archive.HoldsName(at(p)); err != nil {
			problems.add(aboutFault,
				fmt.Sprintf("%q can't be held in an archive: %v.", at(p), err),
				closing{fmt.Sprintf("Fix %s's jenny so the file's name can be held.", l.name), claims{Nothing: true}})
			continue
		}
		paths = append(paths, p)
	}
	for _, p := range archive.CheckVia(in, testID(l.name), paths) {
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
		if err := archive.Holds(files[p]); err != nil {
			problems.add(aboutFault, fmt.Sprintf("%s can't be held in an archive: %v.", at(p), err),
				closing{fmt.Sprintf("Fix %s's jenny so the file can be held.", l.name), claims{Nothing: true}})
		}
	}
	return files, problems
}

// hasSection reports whether an archive has a section of a name.
func hasSection(a *archive.Archive, name string) bool {
	_, ok := a.Section(name)
	return ok
}
