package hypercase

import (
	"bytes"
	"fmt"
	"io/fs"
	"maps"
	"path"
	"slices"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/revmap"
)

// A statement is what an output declaration states its files' ranges come
// from, in its Inputs.
type statement int

const (
	// statesNone is a declaration that states nothing: a nil Inputs, or a
	// nil InputsFunc.
	statesNone statement = iota
	// statesFunc maps each file with an InputsFunc.
	statesFunc
	// statesAll states AllInputs.
	statesAll
	// statesPositions states FromPositions.
	statesPositions
	// statesOther is a value of the kind of AllInputs and FromPositions
	// that is neither, as arithmetic on them makes.
	statesOther
)

// stated is what an Inputs states.
func stated(in decl.Inputs) statement {
	switch f := in.(type) {
	case nil:
		return statesNone
	case decl.InputsFunc:
		if f == nil {
			return statesNone
		}
		return statesFunc
	}
	switch in {
	case decl.AllInputs:
		return statesAll
	case decl.FromPositions:
		return statesPositions
	}
	return statesOther
}

// checkInputs refuses what a test's output declarations state in Inputs
// that no declaration may: a value that is none of an InputsFunc,
// AllInputs and FromPositions; FromPositions on a pattern that isn't
// error.txt; and an InputsFunc on a pattern that matches error.txt, whose
// ranges come from Positions or AllInputs. A declaration that states
// nothing is left to the run, which fails on every such declaration at
// once.
func checkInputs(kind, name string, outputs []decl.Output) {
	for _, o := range outputs {
		matches, _ := path.Match(o.Pattern, errorFile)
		switch stated(o.Inputs) {
		case statesOther:
			refuse(fmt.Sprintf("the %s %s declares the output %q with an Inputs that is none of decl.InputsFunc, decl.AllInputs and decl.FromPositions. State one of them.", kind, name, o.Pattern))
		case statesPositions:
			if o.Pattern != errorFile {
				refuse(fmt.Sprintf("the %s %s declares the output %q with Inputs: decl.FromPositions, which only a declaration whose pattern is %s states: Positions finds where an error points, and only %s holds one. Give it a decl.InputsFunc or decl.AllInputs.", kind, name, o.Pattern, errorFile, errorFile))
			}
		case statesFunc:
			switch {
			case o.Pattern == errorFile:
				refuse(fmt.Sprintf("the %s %s declares the output %s with a decl.InputsFunc. Its ranges come from where the error points, through the project's Positions, or from the whole input view: state decl.FromPositions or decl.AllInputs.", kind, name, errorFile))
			case matches:
				refuse(fmt.Sprintf("the %s %s declares the output %q with a decl.InputsFunc, and the pattern matches %s, whose ranges come from the project's Positions or the whole input view, never from a function. State decl.AllInputs, or change the pattern so it doesn't match %s and declare %s on its own, with decl.FromPositions or decl.AllInputs.", kind, name, o.Pattern, errorFile, errorFile, errorFile))
			}
		}
	}
}

// checkProductInputs refuses what a file morphism's product declarations
// state in Inputs that none may: a value that is none of an InputsFunc,
// AllInputs and FromPositions, and FromPositions, since no product file is
// an error.txt.
func checkProductInputs(l *morphism) {
	for _, o := range l.product {
		switch stated(o.Inputs) {
		case statesOther:
			refuse(fmt.Sprintf("the morphism %s declares the product file %q with an Inputs that is none of decl.InputsFunc, decl.AllInputs and decl.FromPositions. State a decl.InputsFunc or decl.AllInputs.", l.name, o.Pattern))
		case statesPositions:
			refuse(fmt.Sprintf("the morphism %s declares the product file %q with Inputs: decl.FromPositions, and Positions finds where an error points, which a product file never holds. Give it a decl.InputsFunc or decl.AllInputs.", l.name, o.Pattern))
		}
	}
}

// checkStatements fails the run on each output declaration that states
// nothing in Inputs, a suite's, a morphism's, owned or used, and a file
// morphism's product file's, each with the statements it may make; and,
// when the project has no Positions, on the declarations that state
// FromPositions, at once. Hypercases still run, and an update still writes their
// outputs, as after a missing description: so one run names every
// declaration to edit.
func (r *runner) checkStatements(t *testing.T) {
	t.Helper()
	var positioned []string
	check := func(kind, name string, outputs []decl.Output) {
		for _, o := range outputs {
			matches, _ := path.Match(o.Pattern, errorFile)
			switch stated(o.Inputs) {
			case statesPositions:
				positioned = append(positioned, fmt.Sprintf("the %s %s's %s", kind, name, o.Pattern))
			case statesNone:
				switch {
				case o.Pattern == errorFile:
					t.Errorf("the %s %s declares the output %s with no Inputs.\nState where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.", kind, name, o.Pattern)
				case matches:
					t.Errorf("the %s %s declares the output %s with no Inputs, and the pattern matches %s.\nState decl.AllInputs, or change the pattern so it doesn't match %s and declare %s on its own, with decl.FromPositions or decl.AllInputs, and the rest with a decl.InputsFunc or decl.AllInputs.", kind, name, o.Pattern, errorFile, errorFile, errorFile)
				default:
					t.Errorf("the %s %s declares the output %s with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.", kind, name, o.Pattern)
				}
			}
		}
	}
	for _, l := range r.morphisms {
		if !l.owned {
			check("morphism", l.name, l.outputs)
		}
		for _, o := range l.product {
			if stated(o.Inputs) == statesNone {
				t.Errorf("the morphism %s declares the product file %s with no Inputs.\nState where its files come from: a decl.InputsFunc, which maps each file to the lines of the morphism's input view it comes from, or decl.AllInputs.", l.name, o.Pattern)
			}
		}
	}
	for _, c := range r.tests {
		check(c.kind(), c.name, c.outputs)
	}
	if r.positions == nil && len(positioned) > 0 {
		states := "states"
		if len(positioned) > 1 {
			states = "state"
		}
		t.Errorf("the project has no Positions, and %s %s decl.FromPositions, which takes error.txt's ranges from it.\nGive the decl.Project its Positions, which finds where an error points, or state decl.AllInputs in place of decl.FromPositions.", andList(positioned), states)
	}
}

// An origin is an input view, and where the archive commits each of its
// files: the section a range of the file names. A view's file is committed
// where a normal run reads it from, or, for a view an update stages, where
// the update writes it: a base's files under in/; a variant's own files,
// those its in/ sections hold, under the variant's in/, and the files it
// keeps of the base's under in/; and, past a file morphism, every file of
// the product the hypercases read under the morphism's via/. A range names
// each section as revmap.Written writes it, without the language of a
// perturbation's variant or of a morphism's hypercase.
type origin struct {
	view fs.FS
	// files is the input whose sections commit the view's files but a
	// variant's own: the base, under its in/, or, past a file morphism,
	// the input whose via/<morphism>/<lang>/ commits the product, morphism
	// naming the morphism.
	files    archive.InputID
	morphism string
	// over is the variant whose own in/ sections commit its own files, and
	// own the paths of those files.
	over archive.InputID
	own  map[string]bool
}

// section names the section that commits a file of the view, as a range
// of an inputs file names it, as revmap.Written writes it.
func (o *origin) section(p string) string {
	switch {
	case o.own[p]:
		return revmap.Written(o.over.In(p))
	case o.morphism != "":
		return revmap.Product(o.files, o.morphism, p)
	}
	return revmap.Written(o.files.In(p))
}

// baseOrigin is the origin of a base's input view.
func baseOrigin(view fs.FS) *origin {
	return &origin{view: view}
}

// overlayOrigin is the origin of the view of the variant in, laid over the
// base: its own files are the paths of overlay. A hand-written variant's
// are its in/ sections' paths, a file of the base's bytes among them, and
// so are a perturbation's whose inputs a normal run reads.
func overlayOrigin(view fs.FS, in archive.InputID, overlay map[string][]byte) *origin {
	own := map[string]bool{}
	for p := range overlay {
		own[p] = true
	}
	return &origin{view: view, over: in, own: own}
}

// madeOrigin is the origin of the view a perturbation makes, which an update
// stages its variant on, as do the normal runs of a variant whose archive
// commits none of its inputs: its own files are those the sections that
// record it commit, the paths whose bytes differ from the base's or that
// the base lacks. A file the perturbation makes with the base's bytes is the
// base's.
func madeOrigin(v *plannedVariant) *origin {
	own := map[string]bool{}
	for _, s := range v.sections {
		if m, err := archive.ParseMember(s.Name); err == nil && m.Top() == archive.In {
			own[m.Path()] = true
		}
	}
	return &origin{view: archive.NewFS(v.made), over: v.id, own: own}
}

// viaOrigin is the origin of a file morphism's product, in the input in:
// every file is under its via/.
func viaOrigin(l *morphism, in archive.InputID, product map[string][]byte) *origin {
	return &origin{view: archive.NewFS(product), files: in, morphism: l.name}
}

// A rangeFault is what keeps a range from naming lines of the input view.
type rangeFault int

const (
	rangeHeld     rangeFault = iota // no fault: the view holds the lines
	rangeNoPath                     // the range names no file
	rangeInvalid                    // its path isn't a valid slash path
	rangeDir                        // its path is a directory of the view
	rangeAbsent                     // the view has no file at its path
	rangeNegative                   // a line number is negative
	rangeHalf                       // one of Start and End is 0, and not both
	rangeBackward                   // End is before Start
	rangePast                       // End is past the file's last line
)

// says is the fault, in a message about the range r, whose file has
// lines lines.
func (f rangeFault) says(r decl.Range, lines int) string {
	switch f {
	case rangeNoPath:
		return "it names no file: its Path is empty"
	case rangeInvalid:
		return fmt.Sprintf("its Path, %q, is no valid slash path of a view: one that is unrooted, with no empty, . or .. element", r.Path)
	case rangeDir:
		return fmt.Sprintf("%s is a directory of the input view the hypercase ran on, not a file", r.Path)
	case rangeAbsent:
		return fmt.Sprintf("the input view the hypercase ran on has no file %s", r.Path)
	case rangeNegative:
		return fmt.Sprintf("its Start, %d, or its End, %d, is negative", r.Start, r.End)
	case rangeHalf:
		return fmt.Sprintf("its Start is %d and its End %d: Start and End both 0 is the whole file, and lines count from 1", r.Start, r.End)
	case rangeBackward:
		return fmt.Sprintf("its End, %d, is before its Start, %d", r.End, r.Start)
	case rangePast:
		return fmt.Sprintf("its End, %d, is past the last line of %s, which has %s", r.End, r.Path, lineWords(lines))
	}
	panic(fmt.Sprintf("hypercase: no words for the range fault %d", f))
}

// lineWords is a number of lines, in words.
func lineWords(n int) string {
	switch n {
	case 0:
		return "none"
	case 1:
		return "1 line"
	}
	return fmt.Sprintf("%d lines", n)
}

// check checks a range against the view, the view the hypercase ran on, never
// the archive's bytes, and returns it as the inputs file records it, in
// the section that commits its file, as section names it. When the view
// has no such lines, it returns the fault, with the number of lines of
// the range's file, where it has one.
func (o *origin) check(r decl.Range) (revmap.Range, rangeFault, int) {
	switch {
	case r.Path == "":
		return revmap.Range{}, rangeNoPath, 0
	case !fs.ValidPath(r.Path):
		return revmap.Range{}, rangeInvalid, 0
	}
	info, err := fs.Stat(o.view, r.Path)
	switch {
	case err != nil:
		return revmap.Range{}, rangeAbsent, 0
	case info.IsDir():
		return revmap.Range{}, rangeDir, 0
	}
	data, err := fs.ReadFile(o.view, r.Path)
	if err != nil {
		panic(fmt.Sprintf("hypercase: an input view states the file %s, and can't read it: %v", r.Path, err))
	}
	n := lineCount(data)
	switch {
	case r.Start < 0 || r.End < 0:
		return revmap.Range{}, rangeNegative, n
	case r.Start == 0 && r.End == 0:
	case r.Start == 0 || r.End == 0:
		return revmap.Range{}, rangeHalf, n
	case r.End < r.Start:
		return revmap.Range{}, rangeBackward, n
	case r.End > n:
		return revmap.Range{}, rangePast, n
	}
	return revmap.Range{Section: o.section(r.Path), Start: r.Start, End: r.End}, rangeHeld, n
}

// lineCount is the number of lines of a file: those that end with a
// newline, and a last one that doesn't, if any. No file of an input view
// lacks a final newline, since an archive's last section gains one when
// it is read, and an archive must hold every file a jenny makes, but the
// count doesn't depend on that.
func lineCount(data []byte) int {
	n := bytes.Count(data, []byte("\n"))
	if len(data) > 0 && data[len(data)-1] != '\n' {
		n++
	}
	return n
}

// A mapped is one file a hypercase's inputs file maps: rel, its path under
// out/<test>/<lang>/, or a file morphism's product file's under via/<morphism>/<lang>/;
// section, the section that commits it; and the declaration it matches,
// in a test's Outputs, or in the morphism's Product.
type mapped struct {
	rel, section string
	product      bool
	decl         decl.Output
}

// mapInputs computes a hypercase's inputs file: for each of the hypercase's files but
// its outcome and its failure, and each file of a file morphism's product,
// the ranges of the hypercase's input view, from, it comes from, as its
// declaration's Inputs states. from is the input view a morphism's hypercase
// runs its morphism on. lr is the run of a file morphism's hypercase, and nil
// for any other test.
//
// It returns the file's bytes, with ok, or leaves it unjudged: where a
// file of the hypercase is unjudged, a product file among them, so the map
// would leave it out; where a file's declaration states nothing, or
// FromPositions in a project with no Positions, which fails the run, and
// leaves the hypercase's other files to the update; and where an Inputs or
// Positions fails, which it reports in a note, and in fault, which keeps
// an update from writing the hypercase. A panic's error.txt, under
// FromPositions, maps to no range: there is no error to find positions of.
func (r *runner) mapInputs(ns *notes, c *anInput, test *aTest, from *origin, files map[string][]byte, unjudged map[string]bool, out *called, lr *morphismRun) (data []byte, ok, fault bool) {
	if len(unjudged) > 0 || lr != nil && len(lr.problems) > 0 {
		return nil, false, false
	}
	var each []mapped
	for _, p := range slices.Sorted(maps.Keys(files)) {
		if p == outcomeFile || p == failureFile {
			continue
		}
		each = append(each, mapped{rel: p, section: c.out(test.name, p), decl: declaration(test.outputs, p)})
	}
	if lr != nil {
		l := test.morphism
		for _, p := range slices.Sorted(maps.Keys(lr.product)) {
			each = append(each, mapped{rel: p, section: c.via(l, p), product: true, decl: declaration(l.product, p)})
		}
	}
	for _, f := range each {
		switch stated(f.decl.Inputs) {
		case statesNone:
			return nil, false, false
		case statesPositions:
			if r.positions == nil {
				return nil, false, false
			}
		}
	}
	var made []revmap.File
	for _, f := range each {
		m := revmap.File{Path: f.rel}
		if f.product {
			m.Path = revmap.Product(archive.InputID{}, test.morphism.name, f.rel)
		}
		var ranges []decl.Range
		// says names the declaration whose Inputs gave the ranges, and fix
		// is the closing of a note about them.
		says := fmt.Sprintf("The Inputs of %s's output %s", test.name, f.decl.Pattern)
		if f.product {
			says = fmt.Sprintf("The Inputs of %s's product file %s", test.name, f.decl.Pattern)
		}
		fix := closing{fmt.Sprintf("Fix %s's Inputs.", f.decl.Pattern), claims{Nothing: true}}
		switch stated(f.decl.Inputs) {
		case statesAll:
			m.All = true
		case statesPositions:
			if out.panicked {
				break
			}
			says, fix = fmt.Sprintf("The project's Positions, on %s's error,", test.name), closing{"Fix Positions.", claims{Nothing: true}}
			p := call(func(*called) { ranges = r.positions(from.view, out.err) })
			if p.panicked {
				ns.add(aboutFault, fmt.Sprintf("The project's Positions panicked on %s's error: %v", test.name, p.panicValue), fix)
				fault = true
				continue
			}
		case statesFunc:
			fn := f.decl.Inputs.(decl.InputsFunc)
			var err error
			p := call(func(*called) { ranges, err = fn(from.view, f.rel) })
			switch {
			case p.panicked:
				ns.add(aboutFault, fmt.Sprintf("%s panicked on %s: %v", says, f.section, p.panicValue), fix)
				fault = true
				continue
			case err != nil:
				ns.add(aboutFault, fmt.Sprintf("%s failed on %s: %v", says, f.section, err), fix)
				fault = true
				continue
			}
		}
		for _, rg := range ranges {
			got, bad, lines := from.check(rg)
			if bad != rangeHeld {
				ns.add(aboutFault, fmt.Sprintf("%s gave %s the range %s, and %s.", says, f.section, rangeLiteral(rg), bad.says(rg, lines)), fix)
				fault = true
				continue
			}
			m.Ranges = append(m.Ranges, got)
		}
		made = append(made, m)
	}
	if fault {
		return nil, false, true
	}
	data = revmap.Format(made)
	if data == nil {
		data = []byte{}
	}
	return data, true, false
}

// declaration is the one declaration of outputs whose pattern matches a
// file's path, which a judged file has.
func declaration(outputs []decl.Output, p string) decl.Output {
	for _, o := range outputs {
		if ok, _ := path.Match(o.Pattern, p); ok {
			return o
		}
	}
	panic(fmt.Sprintf("hypercase: no declaration matches the judged file %s", p))
}

// rangeLiteral is a range, in a message, as Go writes its literal.
func rangeLiteral(r decl.Range) string {
	return fmt.Sprintf("decl.Range{Path: %q, Start: %d, End: %d}", r.Path, r.Start, r.End)
}
