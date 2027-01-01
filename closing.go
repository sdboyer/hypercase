package hypercase

import (
	"bytes"
	"fmt"
	"path"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// A hypercase's failure is a list of notes, each one problem of the hypercase: its
// body says what is wrong, and its last line, its closing, what to do. One
// function, close, gives every closing, from what the package's update does
// with the hypercase, as the staging tells: the note's own default where the
// update does with the hypercase what this run does, what the update does where
// it does otherwise, and that the package can't tell where it doesn't own
// every file morphism on the hypercase's path. A note's default is all a
// message site gives of its closing, and report, which takes the notes and
// the staging, is the one way a hypercase's notes fail its test. The notes of a
// perturbation's variant that are about no one hypercase close on their
// defaults, and fail the variant's test through report too.

// A noteKind is what a note is about, which decides what its closing says
// when the update does otherwise with the hypercase than this run.
type noteKind int

const (
	// aboutFault is what the hypercase's run, its code, its test, its probe or
	// the project's hooks did wrong on the input, a failure of its test
	// among them.
	aboutFault noteKind = iota
	// aboutFile is a file the hypercase made, or a file morphism's product
	// file, that differs from its golden or has none.
	aboutFile
	// aboutOutcome is the hypercase's outcome, which differs from its golden or
	// has none.
	aboutOutcome
	// aboutOrphan is a file the hypercase commits under out/<test>/<lang>/ that this
	// run doesn't produce.
	aboutOrphan
	// aboutProductOrphan is a file of a file morphism's committed product
	// that this run of the morphism doesn't make.
	aboutProductOrphan
	// aboutGap is a gap that marks a hypercase that ran nothing.
	aboutGap
	// aboutClosed is a gap that marks a hypercase whose test passes.
	aboutClosed
	// aboutProbeFault is a probe's fault in a hypercase that ran nothing: it said
	// the input isn't for it with no reason, or with one an outcome can't
	// hold, so the hypercase has no outcome.
	aboutProbeFault
	// aboutKnownGap is a hypercase a gap marks, other than a closed gap,
	// whose run differs from its committed files, or that lacks an outcome.
	aboutKnownGap
	// aboutInputs is the committed inputs of a perturbation's variant, which
	// differ from what the perturbation makes, are invalid or missing, or are
	// written where the perturbation declines the base; or its declined
	// section, which is missing or differs where the perturbation declines
	// the base, or is written where it makes the variant. Such a note is
	// about no one hypercase.
	aboutInputs
	// aboutVariantsGap is a variant/* line of the base's gaps that marks no
	// hypercase of a hand-written variant. Such a note is about no one hypercase.
	aboutVariantsGap
)

// A note is one problem of a hypercase: body says what is wrong, and def what
// to do when the update does with the hypercase what this run does. file is
// the section a note about one file is about, which a closing may say the
// update leaves, removes or may still write.
type note struct {
	kind noteKind
	file string
	body string
	def  closing
}

// notes collects a hypercase's notes, in the order its message gives them.
type notes []note

// add adds a note of the given kind, with its body and its default
// closing.
func (ns *notes) add(kind noteKind, body string, def closing) {
	*ns = append(*ns, note{kind: kind, body: body, def: def})
}

// addFile adds a note about one section, file.
func (ns *notes) addFile(kind noteKind, file, body string, def closing) {
	*ns = append(*ns, note{kind: kind, file: file, body: body, def: def})
}

// A closing is what to do, its advice, which says nothing of what an
// update does, and what it claims the update does, writes and leaves.
// Every sentence of a closing that says what an update does comes from its
// claims, which render their own words, so TestClosings, which checks each
// claim against what the update then does, checks all a closing says of
// it.
type closing struct {
	advice string
	claims claims
}

// claims are what a closing says the update does with a hypercase, and writes
// or leaves. TestClosings checks each field against what the update did,
// and fails on a field it has no check for. A file is named as a message
// names it, by its member's name in the archive's packed file in the Go
// harness directory.
type claims struct {
	// Does is what the update does with the hypercase, as fateWords words its
	// fate there, where it does otherwise than this run. It is "" in the
	// note's default, which the update does where it does what this run
	// does, and where the package can't tell.
	Does string `json:"does,omitempty"`
	// Another records that the update runs the hypercase on another value than
	// this run, which ran it.
	Another bool `json:"another,omitempty"`
	// Variant names the perturbation on whose output the update stages the
	// input, a variant of it, where this run reads its committed inputs.
	Variant string `json:"variant,omitempty"`
	// Reruns names the file morphism the update reruns, whose committed
	// outcome and product this run reads: the last on the hypercase's path that
	// the update reaches.
	Reruns string `json:"reruns,omitempty"`
	// Reads names the last file morphism on the hypercase's path, whose
	// committed outcome and product this run reads, where, in the update,
	// the input stops at a morphism before every file morphism there, so
	// it reaches none of them, and stages no variant.
	Reads string `json:"reads,omitempty"`
	// Unwritten names the file morphism on the hypercase's path whose hypercase the
	// update writes nothing for, as a problem of the hypercase keeps it from
	// being written, so the update writes nothing for the hypercase either.
	Unwritten string `json:"unwritten,omitempty"`
	// CantTell names the file morphism on the hypercase's path that the package
	// doesn't own, so it can't tell what the update does with the hypercase: a
	// normal run of the package reads the morphism's committed outcome and
	// product, and only the package that owns it runs it. A
	// morphism before it may fail in the update, which then reaches it in
	// no package, so CantTell says nothing of what the update reruns.
	CantTell string `json:"cantTell,omitempty"`
	// PastFresh records, of a file morphism's hypercase that is a known gap,
	// that the update writes the hypercases past the morphism from what it
	// makes now, and leaves the hypercase's committed outcome and product in
	// place.
	PastFresh bool `json:"pastFresh,omitempty"`
	// RunWrites records that what the update writes for the hypercase, if
	// anything, is its run's.
	RunWrites bool `json:"runWrites,omitempty"`
	// MayWrite is a section the update's run of the hypercase, on another
	// value, may still write.
	MayWrite string `json:"mayWrite,omitempty"`
	// Outcome is the outcome the update writes for the hypercase, as its file
	// holds it, less its newline. Differs records that this run's outcome
	// differs from what the update writes, and Panic that the update
	// writes the probe's panic in error.txt.
	Outcome string `json:"outcome,omitempty"`
	Differs bool   `json:"differs,omitempty"`
	Panic   bool   `json:"panic,omitempty"`
	// Nothing records that the update writes nothing for the hypercase, and
	// MarkedWithFiles that a gap marks the hypercase, which has committed
	// files.
	Nothing         bool `json:"nothing,omitempty"`
	MarkedWithFiles bool `json:"markedWithFiles,omitempty"`
	// Writes is a section the update writes, OnlyAdds the sections of a
	// known gap's framework files that it adds, changing nothing else of
	// the hypercase, Leaves a section it leaves in place, and Removes one it
	// removes.
	Writes   string   `json:"writes,omitempty"`
	OnlyAdds []string `json:"onlyAdds,omitempty"`
	Leaves   string   `json:"leaves,omitempty"`
	Removes  string   `json:"removes,omitempty"`
	// RemovesInputs names the perturbation whose variant's inputs the update
	// removes, and WritesInputs one whose variant's inputs, which the
	// archive lacks, the update writes. RewritesInputs names one this
	// package owns, whose variant's inputs its update rewrites, and
	// OwnerRewritesInputs one it doesn't, whose variant's inputs the update
	// of the package that owns it rewrites, if a package does.
	RemovesInputs       string `json:"removesInputs,omitempty"`
	WritesInputs        string `json:"writesInputs,omitempty"`
	RewritesInputs      string `json:"rewritesInputs,omitempty"`
	OwnerRewritesInputs string `json:"ownerRewritesInputs,omitempty"`
}

// A staging is what a normal run tells of what the package's update does
// with one hypercase, which the hypercase's closings say. The update may stage the
// input otherwise than this run: on what a perturbation makes, where this
// run reads a variant's committed inputs, and rerunning each file morphism
// on the hypercase's path, where this run reads what the archive commits for it.
// It is told once, when a closing first needs it, since telling may run
// morphisms again.
type staging struct {
	r    *runner
	c    *anInput
	test *aTest
	// this is the hypercase's fate in this run, and ran says whether this run
	// ran the hypercase on a value, so that the update does what this run does
	// only when it runs the hypercase on that value too.
	this updateFate
	ran  bool
	// markedWithFiles records that a gap marks the hypercase, which has
	// committed files, so no update writes it.
	markedWithFiles bool
	// outcome is the hypercase's outcome in this run, as its file holds it, or
	// nil where it has none.
	outcome []byte
	// declined records the staging of a variant its perturbation declines,
	// which the update declines too.
	declined bool

	told bool
	// last is the last file morphism on the hypercase's path, nil where there
	// is none, and unowned the last there that the package doesn't own,
	// which keeps it from telling: only the package that owns a file
	// morphism runs it in a normal run.
	last, unowned *morphism
	// f is the hypercase's fate in the update, and otherwise says whether the
	// update does otherwise with the hypercase than this run. reran is the last
	// file morphism on the hypercase's path that the update runs, nil where it
	// runs none.
	f         updateFate
	otherwise bool
	reran     *morphism
}

// staging makes a hypercase's staging, untold: this is the hypercase's fate in this
// run, ran whether this run ran it on a value, markedWithFiles whether a
// gap marks it and it has committed files, and outcome its outcome in
// this run, if it has one.
func (r *runner) staging(c *anInput, test *aTest, this updateFate, ran, markedWithFiles bool, outcome []byte) *staging {
	return &staging{r: r, c: c, test: test, this: this, ran: ran, markedWithFiles: markedWithFiles, outcome: outcome}
}

// variantStaging is the staging of the notes of a perturbation's variant
// that are about no one hypercase, which close on their defaults.
func (r *runner) variantStaging(c *anInput) *staging {
	return &staging{r: r, c: c, told: true}
}

// declinedStaging is the staging of the notes of a perturbation's variant
// that the perturbation declines: the update stages the variant from the same
// base, and declines it too.
func (r *runner) declinedStaging(c *anInput) *staging {
	return &staging{r: r, c: c, told: true, declined: true}
}

// tell tells, once, what the update does with the hypercase. An update, and a
// normal run that stages the input as its update does, tell nothing.
func (st *staging) tell() {
	if st.told {
		return
	}
	st.told = true
	if st.r.update {
		return
	}
	s := st.c.state
	last, unowned := s.plan.fileMorphismsOnPath(st.test.consumes)
	st.last = last
	switch {
	case last == nil && s.made == nil:
		return
	case unowned != nil:
		st.unowned = unowned
		return
	}
	st.f = s.updateFate(st.test)
	// A hypercase this run ran meets another value in the update when the last
	// file morphism on its path makes another product, or, with none, when
	// the update stages the variant on what the perturbation makes.
	if st.f.same(st.this) && !(st.ran && st.this.runs() && s.restages(st.test)) {
		return
	}
	st.otherwise, st.reran = true, s.plan.reran(st.test.consumes, st.f)
}

// differs reports whether the update does otherwise with the hypercase than
// this run, or the package can't tell.
func (st *staging) differs() bool {
	st.tell()
	return st.otherwise || st.unowned != nil
}

// close gives a note's closing, and what it claims: the note's default
// where the update does with the hypercase what this run does, what the update
// does where it does otherwise, and where the package can't tell, that it
// can't.
func (st *staging) close(n note) (string, claims) {
	st.tell()
	var c closing
	switch {
	case st.unowned != nil:
		c.claims = claims{CantTell: st.unowned.name}
		c.advice = "Run it, fix what it reports, and read the diff before committing."
		if n.kind == aboutOrphan || n.kind == aboutProductOrphan {
			c.advice = "Delete nothing by hand before it has run."
		}
	case st.otherwise:
		c = st.tail(n)
		c.claims.Does, c.claims.Another = fateWords(st.f), st.f.runs() && st.ran
		if b := st.f.stop; b != nil && b.broken {
			c.claims.Unwritten = b.morphism.name
		}
		if st.reran != nil {
			c.claims.Reruns = st.reran.name
		} else if st.c.state.made == nil {
			// The update reaches no file morphism on the hypercase's path, so
			// the input stops there at a morphism before them all, and
			// this run differs from it by reading the last one's outcome
			// and product.
			c.claims.Reads = st.last.name
		}
	default:
		return st.text(n, n.def), n.def.claims
	}
	if st.c.state.made != nil {
		c.claims.Variant = st.c.tr.name
	}
	return st.text(n, c), c.claims
}

// tail is a note's closing where the update does otherwise with the hypercase
// than this run, but for what the update does, which close claims: what
// to do, by what the note is about, and what the update writes or leaves.
func (st *staging) tail(n note) closing {
	u := st.r.updateCmd()
	f := st.f
	if f.stop != nil && f.stop.broken {
		// The update writes nothing for the hypercase, past the morphism whose
		// hypercase it writes nothing for: what is left to do is that hypercase's.
		if n.kind == aboutOrphan || n.kind == aboutProductOrphan {
			return closing{advice: fmt.Sprintf("Fix what %s's hypercase reports, and delete nothing by hand before %s has run.", f.stop.morphism.name, u)}
		}
		return closing{advice: fmt.Sprintf("Fix what %s's hypercase reports.", f.stop.morphism.name)}
	}
	switch n.kind {
	case aboutOutcome:
		switch {
		case f.runs():
			// The normal run doesn't run the hypercase as the update does, so it
			// can't tell what outcome the update's run gives.
			return closing{claims: claims{RunWrites: true}}
		case f.fault != "":
			return closing{"Fix the probe.", st.faultWrites()}
		}
		return closing{claims: st.writesOutcome()}
	case aboutProbeFault:
		switch {
		case f.runs():
			return closing{claims: claims{RunWrites: true}}
		case st.markedWithFiles:
			return closing{claims: claims{Nothing: true, MarkedWithFiles: true}}
		case f.fault != "":
			return closing{claims: st.faultWrites()}
		}
		return closing{claims: st.writesOutcome()}
	case aboutOrphan:
		switch {
		case f.runs() && st.ran:
			return closing{claims: claims{MayWrite: n.file}}
		case f.runs():
			return closing{advice: "Delete nothing by hand before it has run."}
		case f.fault != "":
			return closing{advice: "Fix the probe."}
		case f.skip != "":
			return closing{"If the suite should run on the input, fix the probe. If not, delete the file by hand;", claims{Leaves: n.file}}
		}
		return closing{fmt.Sprintf("If the hypercase should run, fix the morphism or %s. If not, delete the file by hand;", st.c.inputsAt()), claims{Leaves: n.file}}
	case aboutProductOrphan:
		switch {
		case f.runs() && st.ran:
			return closing{claims: claims{MayWrite: n.file}}
		case f.runs():
			return closing{advice: "Delete nothing by hand before it has run."}
		}
		// A morphism's test has no probe, so the input stops before the
		// morphism in the update, which replaces its product with none.
		return closing{claims: claims{Removes: n.file}}
	case aboutGap:
		switch {
		case f.skip != "":
			return closing{advice: "Remove the line, or fix the probe."}
		case f.stop != nil:
			return closing{advice: fmt.Sprintf("Remove the line, or fix the morphism or %s.", st.c.inputsAt())}
		}
	}
	return closing{advice: "Run it, fix what it reports, and read the diff before committing."}
}

// faultWrites is what the update writes for a hypercase whose probe fails
// there: for a panic on a hypercase a gap marks, the outcome panicked, and
// the panic in error.txt; for a panic on any other hypercase, and for any other
// fault, nothing.
func (st *staging) faultWrites() claims {
	if _, marked := st.c.gap(st.test.name); !st.f.panicked || !marked {
		return claims{Nothing: true}
	}
	cl := st.writes(archive.Outcome{State: archive.Panicked})
	cl.Panic = true
	return cl
}

// writesOutcome is what the update writes for a hypercase it skips, or before
// which the input stops, otherwise than this run: that outcome. tail gives
// the closing past a morphism whose hypercase the update writes nothing for.
func (st *staging) writesOutcome() claims {
	if st.f.skip != "" {
		return st.writes(archive.Outcome{State: archive.Skipped, Detail: st.f.skip})
	}
	return st.writes(archive.Outcome{State: archive.Stopped, Detail: st.f.stop.failed})
}

// writes claims the update writes the outcome o for the hypercase, and whether
// this run's outcome, if it has one, differs from it.
func (st *staging) writes(o archive.Outcome) claims {
	return claims{Outcome: outcomeLine(o), Differs: st.outcome != nil && !bytes.Equal(st.outcome, o.Format())}
}

// text renders a closing of a note: what the update does, where the
// closing claims it does otherwise than this run, then the advice, then
// what the update writes or leaves. Each sentence that says what an update
// does is its claims' own. One that follows advice ending with a comma goes
// on from it, in the form it takes there.
func (st *staging) text(n note, c closing) string {
	u := st.r.updateCmd()
	cl := c.claims
	var lead []string
	sep := " "
	switch {
	case cl.CantTell != "":
		how := fmt.Sprintf("a normal run reads %s's committed outcome and product", cl.CantTell)
		if s := staged(cl); s != "" {
			how = s + ", and " + how
		}
		lead = append(lead, fmt.Sprintf("Only the package that owns %s runs it in a normal run, so this one can't tell what %s does with %s: %s.", cl.CantTell, u, st.test.name, how))
	case cl.Does != "":
		lead = append(lead, st.does(cl))
		if strings.HasPrefix(cl.Does, fateSkipped+" ") {
			// Its sentence ends with the probe's reason.
			sep = "\n"
		}
	}
	if cl.PastFresh {
		lead = append(lead, fmt.Sprintf("The hypercases past %s fail in normal runs until the known gap is resolved: an update writes them from what %s makes now, and leaves the hypercase's committed outcome and product in place, which a normal run reads.", st.test.name, st.test.name))
		sep = "\n"
	}
	staged := cl.Does != "" || cl.CantTell != ""
	var says []said
	if cl.RunWrites {
		says = append(says, said{"What it writes for the hypercase, if anything, is its run's.", "what it writes for the hypercase, if anything, is its run's."})
	}
	if cl.MayWrite != "" {
		made := "write"
		if n.kind == aboutProductOrphan {
			made = "make"
		}
		says = append(says, said{fmt.Sprintf("Its run may still %s the file: delete nothing by hand before it has run.", made), fmt.Sprintf("its run may still %s the file: delete nothing by hand before it has run.", made)})
	}
	if cl.Outcome != "" {
		s := said{fmt.Sprintf("It writes the outcome %q", cl.Outcome), fmt.Sprintf("it writes the outcome %q", cl.Outcome)}
		if cl.Differs {
			s = s.then(", not this one")
		}
		if cl.Panic {
			s = s.then(", and the panic in " + errorFile)
		}
		says = append(says, s.then("."))
	}
	if cl.Unwritten != "" && !staged {
		// Where the closing says what the update does with the hypercase, its
		// fate's sentence says it.
		l, test := cl.Unwritten, st.test.name
		says = append(says, said{fmt.Sprintf("An update writes nothing for the hypercase of the morphism %s, on %s's path, nor for this hypercase.", l, test), fmt.Sprintf("an update writes nothing for the hypercase of the morphism %s, on %s's path, nor for this hypercase.", l, test)})
	}
	if cl.Nothing {
		s := said{"An update writes nothing for this hypercase", "an update writes nothing for this hypercase"}
		if staged {
			s = said{"It writes nothing for the hypercase", "it writes nothing for the hypercase"}
		}
		if cl.MarkedWithFiles {
			s = s.then(", as a gap marks it while it has committed files")
		}
		says = append(says, s.then("."))
	}
	if cl.Writes != "" {
		says = append(says, said{fmt.Sprintf("Run %s to write it, and read it before committing.", u), fmt.Sprintf("run %s to write it, and read it before committing.", u)})
	}
	if len(cl.OnlyAdds) > 0 {
		them := "it"
		if len(cl.OnlyAdds) > 1 {
			them = "them"
		}
		adds := fmt.Sprintf("to add %s. The update adds %s and changes nothing else.", them, frameworkWords(cl.OnlyAdds))
		says = append(says, said{fmt.Sprintf("Run %s %s", u, adds), fmt.Sprintf("run %s %s", u, adds)})
	}
	if cl.Leaves != "" {
		s := fmt.Sprintf("%s leaves it in place.", u)
		says = append(says, said{s, s})
	}
	switch {
	case cl.Removes != "" && staged:
		says = append(says, said{"It removes the file: read the diff before committing.", "it removes the file: read the diff before committing."})
	case cl.Removes != "":
		says = append(says, said{fmt.Sprintf("Run %s, which removes it, and read the diff before committing.", u), fmt.Sprintf("run %s, which removes it, and read the diff before committing.", u)})
	}
	if cl.RemovesInputs != "" {
		says = append(says, said{fmt.Sprintf("Run %s to remove them.", u), fmt.Sprintf("run %s to remove them.", u)})
	}
	if cl.WritesInputs != "" {
		says = append(says, said{fmt.Sprintf("Run %s to write them, and read them before committing.", u), fmt.Sprintf("run %s to write them, and read them before committing.", u)})
	}
	if cl.RewritesInputs != "" {
		says = append(says, said{fmt.Sprintf("The module's update, %s, rewrites them, in the package that owns %s.", u, cl.RewritesInputs), fmt.Sprintf("the module's update, %s, rewrites them, in the package that owns %s.", u, cl.RewritesInputs)})
	}
	if cl.OwnerRewritesInputs != "" {
		// This package can't know some package owns the perturbation.
		tr := cl.OwnerRewritesInputs
		says = append(says, said{fmt.Sprintf("The module's update, %s, rewrites them, in the package that owns %s. If no package owns %s, no update rewrites the inputs.", u, tr, tr), fmt.Sprintf("the module's update, %s, rewrites them, in the package that owns %s. If no package owns %s, no update rewrites the inputs.", u, tr, tr)})
	}
	var rest []string
	if c.advice != "" {
		rest = append(rest, c.advice)
	}
	for i, s := range says {
		if i == 0 && strings.HasSuffix(c.advice, ",") {
			rest = append(rest, s.joined)
			continue
		}
		rest = append(rest, s.own)
	}
	all := strings.Join(lead, "\n")
	switch {
	case all == "":
		return strings.Join(rest, " ")
	case len(rest) == 0:
		return all
	}
	return all + sep + strings.Join(rest, " ")
}

// frameworkWords names, in a closing, the framework's files of a hypercase
// whose sections are given.
func frameworkWords(sections []string) string {
	var words []string
	for _, s := range sections {
		switch path.Base(s) {
		case outcomeFile:
			words = append(words, "the outcome")
		case inputsFile:
			words = append(words, "the inputs file")
		default:
			panic(fmt.Sprintf("hypercase: no words for the framework's file %s", s))
		}
	}
	return andList(words)
}

// A said is a sentence a closing's claims say: own, as it reads on its
// own, and joined, as it reads going on from advice that ends with a
// comma. Each is written whole, and neither is made from the other by
// changing a letter's case, which would change a name or the update
// command that opens it.
type said struct{ own, joined string }

// then is the sentence s, going on with more.
func (s said) then(more string) said { return said{s.own + more, s.joined + more} }

// staged says how the update stages the input otherwise than a normal run,
// as cl claims.
func staged(cl claims) string {
	var how []string
	if cl.Variant != "" {
		how = append(how, fmt.Sprintf("it runs the variant on what %s makes now, where a normal run reads the variant's committed inputs", cl.Variant))
	}
	if cl.Reruns != "" {
		how = append(how, fmt.Sprintf("it reruns %s, whose committed outcome and product a normal run reads", cl.Reruns))
	}
	return strings.Join(how, ", and ")
}

// does words what the package's update does with the hypercase, as cl claims:
// its fate there, and how it stages the input otherwise than this normal
// run. A skip's sentence ends with the probe's reason.
func (st *staging) does(cl claims) string {
	u, test, how := st.r.updateCmd(), st.test.name, staged(cl)
	verb, detail, _ := strings.Cut(cl.Does, " ")
	switch verb {
	case fateRuns:
		if cl.Another {
			return fmt.Sprintf("%s runs %s on another value than this run: %s.", u, test, how)
		}
		return fmt.Sprintf("%s runs %s: %s.", u, test, how)
	case fateFault, fatePanicked:
		return fmt.Sprintf("%s fails %s: %s, and %s.", u, test, how, detail)
	case fateSkipped:
		return fmt.Sprintf("%s skips %s: %s, and %s's probe says the input isn't for it: %s", u, test, how, test, detail)
	case fateBroken:
		// The update reruns the morphism whose hypercase it writes nothing for:
		// the last file morphism it runs on the hypercase's path, as Reruns
		// names it. Its claims name the morphism three times, and the
		// sentence names the one Does does, and says once whose outcome and
		// product a normal run reads, in how.
		if cl.Reruns != detail || cl.Unwritten != detail {
			panic(fmt.Sprintf("hypercase: an update that writes nothing for a hypercase past the morphism %s, whose claims say it reruns %q, and writes nothing for the hypercase of %q", detail, cl.Reruns, cl.Unwritten))
		}
		return fmt.Sprintf("%s writes nothing for %s: %s, and it writes nothing for the hypercase of the morphism %s, on %s's path.", u, test, how, detail, test)
	case fateStopped:
		// The update runs every morphism on the hypercase's path, so the
		// morphism where the input stops there has no product for the
		// input. One before every file morphism on the path, with no
		// variant, leaves the update nothing it stages otherwise than this
		// run: what differs is the outcome and product of the last one,
		// whose committed files this run reads, as Reads names it.
		if cl.Reads != "" {
			return fmt.Sprintf("%s doesn't run %s: the input stopped at %s, on %s's path, where the morphism has no product for the input, before %s, whose committed outcome and product a normal run reads.", u, test, detail, test, cl.Reads)
		}
		return fmt.Sprintf("%s doesn't run %s: %s, and the input stopped at %s, on %s's path, where the morphism has no product for it.", u, test, how, detail, test)
	}
	panic(fmt.Sprintf("hypercase: no words for what an update does with a hypercase, %q", cl.Does))
}

// The first word of each kind of fate, as fateWords words it.
const (
	fateRuns     = "runs"
	fateStopped  = "stopped"
	fateBroken   = "broken"
	fateSkipped  = "skipped"
	fatePanicked = "panicked"
	fateFault    = "fault"
)

// fateWords words a fate: runs, stopped <morphism>, broken <morphism>,
// skipped <why>, panicked <fault> or fault <fault>. It panics on a fate its
// words don't hold whole, one whose fields no one kind of fate gives.
func fateWords(f updateFate) string {
	var words string
	var whole updateFate
	switch {
	case f.stop != nil && f.stop.broken:
		words, whole = fateBroken+" "+f.stop.morphism.name, updateFate{stop: f.stop}
	case f.stop != nil:
		words, whole = fateStopped+" "+f.stop.failed, updateFate{stop: f.stop}
	case f.skip != "":
		words, whole = fateSkipped+" "+f.skip, updateFate{skip: f.skip}
	case f.panicked:
		words, whole = fatePanicked+" "+f.fault, updateFate{fault: f.fault, panicked: true}
	case f.fault != "":
		words, whole = fateFault+" "+f.fault, updateFate{fault: f.fault}
	default:
		words = fateRuns
	}
	if f != whole {
		panic(fmt.Sprintf("hypercase: a fate whose words, %q, don't hold it whole: %+v", words, f))
	}
	return words
}

// report fails a test with notes, under the header: each note's body, then
// its closing.
func report(t *testing.T, header string, ns notes, st *staging) {
	t.Helper()
	parts := make([]string, len(ns))
	for i, n := range ns {
		closing, cl := st.close(n)
		if observe.note != nil {
			observe.note(st, n, closing, cl)
		}
		parts[i] = n.body + "\n" + closing
	}
	t.Errorf("%s\n%s", header, strings.Join(parts, "\n"))
}

// observe is nil but in hypercase's own tests, which set its functions in
// the test binaries they run as children, to see each hypercase's result and
// fate in every run, each note's closing, and each run of a morphism's
// function, and check what a normal run says the update does against what
// the update did.
var observe struct {
	hypercase func(c *anInput, test *aTest, res *hypercaseResult, failed bool)
	note      func(st *staging, n note, closing string, cl claims)
	morphism  func(s *inputState, l *morphism)
}

// outcomeLine is an outcome as its file holds it, less its newline.
func outcomeLine(o archive.Outcome) string {
	return strings.TrimSuffix(string(o.Format()), "\n")
}
