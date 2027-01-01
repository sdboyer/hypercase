package archive

import (
	"bytes"
	"errors"
	"fmt"
	"slices"
	"strings"
)

// OutcomeFile is the name of a hypercase's outcome, in its test's directory:
// out/<test>/<lang>/outcome, and the same under a variant's prefix.
const OutcomeFile = "outcome"

// FailureFile is the name of a known gap's failure messages, beside its
// outcome: what its test reported, each message ending in a newline. Like
// the outcome, it is part of the verdict, and the inputs file doesn't map
// it.
const FailureFile = "failure"

// The states of an outcome, the first word of its first line.
const (
	Passed   = "passed"
	Failed   = "failed"
	Panicked = "panicked"
	Stopped  = "stopped"
	Skipped  = "skipped"
)

// States are the states an outcome may have, in the order a reader meets
// them.
var States = []string{Passed, Failed, Panicked, Stopped, Skipped}

// The keys of an outcome's lines after its first, in the order they come.
const (
	codesKey = "codes"
	readsKey = "reads"
)

// An Outcome is a hypercase's outcome, as its outcome file holds it: the test's
// verdict on the hypercase, with the codes of the error the hypercase wrote and the
// flaws its input states that its test read.
type Outcome struct {
	// State is one of [States].
	State string
	// Detail is what follows the state: a classifier's detail, for a passed
	// or a failed hypercase; the morphism where the input stopped, for a
	// stopped one; the probe's reason, for a skipped one. A panicked hypercase
	// has none.
	Detail string
	// Codes are the codes of the error a passed or a failed hypercase wrote,
	// as the project's Codes gives them, sorted byte by byte, each once.
	// Every other state has none.
	Codes []string
	// Reads are the flaws the hypercase's input states that its test read, by
	// name, sorted byte by byte, each once. A flaw the input doesn't state
	// is none of them, whether or not the test read it. A stopped or a
	// skipped hypercase ran nothing, and has none.
	Reads []string
}

// Format returns the outcome file's bytes: the state, then the detail
// after a space, if any, on the first line; then a line of the codes, if
// any; then a line of the reads, if any. Each line ends with a newline.
//
//	passed
//	passed <detail>
//	failed
//	failed <detail>
//	panicked
//	stopped <morphism>
//	skipped <reason>
//	codes <code> <code>
//	reads <flaw> <flaw>
func (o Outcome) Format() []byte {
	var b strings.Builder
	b.WriteString(o.State)
	if o.Detail != "" {
		b.WriteString(" " + o.Detail)
	}
	b.WriteString("\n")
	if len(o.Codes) > 0 {
		b.WriteString(codesKey + " " + strings.Join(o.Codes, " ") + "\n")
	}
	if len(o.Reads) > 0 {
		b.WriteString(readsKey + " " + strings.Join(o.Reads, " ") + "\n")
	}
	return []byte(b.String())
}

// Line is the outcome on one line, as a message or a report gives it: its
// lines joined by a semicolon and a space.
func (o Outcome) Line() string {
	return strings.ReplaceAll(strings.TrimSuffix(string(o.Format()), "\n"), "\n", "; ")
}

// Check reports what makes the outcome one no outcome file holds. Each
// code holds no space, semicolon, carriage return or newline, and the
// codes are sorted, each once; each read is a flaw's name, and the
// reads are sorted, each once; the detail is one line with no space at
// either end and no semicolon; and each state has the parts its format
// gives it.
func (o Outcome) Check() error {
	if !slices.Contains(States, o.State) {
		return fmt.Errorf("an outcome starts with its state, one of %s, not %q", strings.Join(States, ", "), o.State)
	}
	ran := o.State == Passed || o.State == Failed
	if len(o.Codes) > 0 && !ran {
		return fmt.Errorf("only a passed or a failed outcome has codes, and this one is %s", o.State)
	}
	if len(o.Reads) > 0 && !ran && o.State != Panicked {
		return fmt.Errorf("only a passed, a failed or a panicked outcome has reads, and this one is %s", o.State)
	}
	for i, c := range o.Codes {
		if err := CheckCode(c); err != nil {
			return err
		}
		if i > 0 && o.Codes[i-1] >= c {
			return fmt.Errorf("an outcome's codes are sorted byte by byte, each once, and %s follows %s", c, o.Codes[i-1])
		}
	}
	for i, r := range o.Reads {
		if !ValidName(r) {
			return fmt.Errorf("an outcome's reads are flaws' names, and %q is no flaw's name", r)
		}
		if i > 0 && o.Reads[i-1] >= r {
			return fmt.Errorf("an outcome's reads are sorted byte by byte, each once, and %s follows %s", r, o.Reads[i-1])
		}
	}
	if o.Detail != "" {
		if err := CheckDetail(o.Detail); err != nil {
			return err
		}
	}
	switch {
	case o.State == Panicked && o.Detail != "":
		return errors.New("panicked has no detail")
	case o.State == Stopped && o.Detail == "":
		return errors.New("stopped is followed by the morphism where the input stopped")
	case o.State == Stopped && !ValidName(o.Detail):
		return fmt.Errorf("stopped is followed by the morphism where the input stopped, and %q is no morphism's name", o.Detail)
	case o.State == Skipped && o.Detail == "":
		return errors.New("skipped is followed by the probe's reason")
	}
	return nil
}

// CheckCode reports what makes a string no code an outcome holds: a code
// is not empty, and holds no space, semicolon, carriage return or newline.
func CheckCode(code string) error {
	if code == "" || strings.ContainsAny(code, " ;\r\n") {
		return fmt.Errorf("the code %q can't be held in an outcome: a code is not empty, and holds no space, semicolon, carriage return or newline", code)
	}
	return nil
}

// CheckDetail reports what makes a string no detail an outcome holds: a
// probe's reason or a classifier's detail is one line, not empty, with no
// space at either end, and has no semicolon, so that the outcome's
// [Outcome.Line] is one no other outcome has.
func CheckDetail(text string) error {
	if !oneLine(text) {
		return fmt.Errorf("%q can't be held in an outcome: it is one line, not empty, with no space at either end", text)
	}
	if strings.Contains(text, ";") {
		return fmt.Errorf("%q can't be an outcome's detail: it has a semicolon, which joins an outcome's lines when it is shown on one", text)
	}
	return nil
}

// oneLine reports whether text is one line, not empty, with no space at
// either end.
func oneLine(text string) bool {
	return text != "" && !strings.ContainsAny(text, "\n\r") && strings.TrimSpace(text) == text
}

// ParseOutcome reads an outcome file. It accepts only the bytes
// [Outcome.Format] writes, so an outcome reads one way.
func ParseOutcome(data []byte) (Outcome, error) {
	text, ok := bytes.CutSuffix(data, []byte("\n"))
	if !ok || bytes.ContainsRune(text, '\r') {
		return Outcome{}, errors.New("an outcome is lines, each ending with a newline, with no carriage return")
	}
	lines := strings.Split(string(text), "\n")
	var o Outcome
	o.State, o.Detail, _ = strings.Cut(lines[0], " ")
	for _, line := range lines[1:] {
		key, list, _ := strings.Cut(line, " ")
		var into *[]string
		switch {
		case key == codesKey && o.Codes == nil && o.Reads == nil:
			into = &o.Codes
		case key == readsKey && o.Reads == nil:
			into = &o.Reads
		default:
			return Outcome{}, fmt.Errorf("the outcome line %q is not one an outcome file holds: the state's line is followed by a line of codes, then a line of reads, each at most once", line)
		}
		*into = strings.Split(list, " ")
	}
	if err := o.Check(); err != nil {
		return Outcome{}, err
	}
	if !bytes.Equal(o.Format(), data) {
		return Outcome{}, fmt.Errorf("the outcome %q is not one an outcome file holds: it reads as %q", text, strings.TrimSuffix(string(o.Format()), "\n"))
	}
	return o, nil
}
