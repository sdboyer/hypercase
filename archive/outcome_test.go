package archive

import (
	"reflect"
	"strings"
	"testing"
)

// TestOutcomeFormat: every outcome an outcome file holds reads back as
// itself, and Format writes it again byte for byte.
func TestOutcomeFormat(t *testing.T) {
	for _, tt := range []struct {
		data string
		want Outcome
	}{
		{"passed\n", Outcome{State: Passed}},
		{"passed div-zero\n", Outcome{State: Passed, Detail: "div-zero"}},
		{"passed two words, and more\n", Outcome{State: Passed, Detail: "two words, and more"}},
		{"failed\n", Outcome{State: Failed}},
		{"failed div-zero\n", Outcome{State: Failed, Detail: "div-zero"}},
		{"passed\ncodes S201\n", Outcome{State: Passed, Codes: []string{"S201"}}},
		{"passed\ncodes S101 S201\n", Outcome{State: Passed, Codes: []string{"S101", "S201"}}},
		{"failed div-zero\ncodes S201\n", Outcome{State: Failed, Detail: "div-zero", Codes: []string{"S201"}}},
		{"passed\nreads circular\n", Outcome{State: Passed, Reads: []string{"circular"}}},
		{"passed\ncodes S201\nreads circular dangling\n", Outcome{State: Passed, Codes: []string{"S201"}, Reads: []string{"circular", "dangling"}}},
		{"panicked\n", Outcome{State: Panicked}},
		{"panicked\nreads circular\n", Outcome{State: Panicked, Reads: []string{"circular"}}},
		{"stopped resolve\n", Outcome{State: Stopped, Detail: "resolve"}},
		{"skipped no formulas\n", Outcome{State: Skipped, Detail: "no formulas"}},
	} {
		got, err := ParseOutcome([]byte(tt.data))
		if err != nil {
			t.Errorf("ParseOutcome(%q): %v", tt.data, err)
			continue
		}
		if !reflect.DeepEqual(got, tt.want) {
			t.Errorf("ParseOutcome(%q) = %+v, want %+v", tt.data, got, tt.want)
		}
		if f := string(tt.want.Format()); f != tt.data {
			t.Errorf("Format of %+v = %q, want %q", tt.want, f, tt.data)
		}
	}
}

// TestOutcomeLine: an outcome on one line joins its lines.
func TestOutcomeLine(t *testing.T) {
	o := Outcome{State: Passed, Detail: "div-zero", Codes: []string{"S201"}, Reads: []string{"circular"}}
	if got, want := o.Line(), "passed div-zero; codes S201; reads circular"; got != want {
		t.Errorf("Line() = %q, want %q", got, want)
	}
	if got := (Outcome{State: Passed}).Line(); got != "passed" {
		t.Errorf("Line() = %q, want passed", got)
	}
}

// TestOutcomeBytes: each code CheckCode accepts and each detail
// CheckDetail accepts, whatever byte it holds, makes an outcome that reads
// back as itself. Any other is refused before it is written.
func TestOutcomeBytes(t *testing.T) {
	for b := range 256 {
		s := "a" + string([]byte{byte(b)}) + "z"
		var outcomes []Outcome
		if CheckCode(s) == nil {
			outcomes = append(outcomes, Outcome{State: Passed, Codes: []string{s}}, Outcome{State: Failed, Codes: []string{s}, Detail: "d"})
		}
		if CheckDetail(s) == nil {
			outcomes = append(outcomes, Outcome{State: Passed, Detail: s}, Outcome{State: Failed, Codes: []string{"S1"}, Detail: s}, Outcome{State: Skipped, Detail: s})
		}
		for _, o := range outcomes {
			if err := o.Check(); err != nil {
				t.Errorf("%#v: %v", o, err)
				continue
			}
			got, err := ParseOutcome(o.Format())
			if err != nil {
				t.Errorf("ParseOutcome(%q), as Format writes %#v: %v", o.Format(), o, err)
			} else if !reflect.DeepEqual(got, o) {
				t.Errorf("ParseOutcome(%q) = %#v, want %#v", o.Format(), got, o)
			}
		}
	}
	for _, code := range []string{"", "a b", "a;b", "a\nb", "a\rb"} {
		if CheckCode(code) == nil {
			t.Errorf("CheckCode(%q) accepts it", code)
		}
	}
}

// TestOutcomeRefused: an outcome file holds one form of each outcome, and
// nothing else.
func TestOutcomeRefused(t *testing.T) {
	for _, tt := range []struct{ data, want string }{
		{"passed", "each ending with a newline"},
		{"passed\r\n", "no carriage return"},
		{"passed\nfailed\n", `the outcome line "failed" is not one an outcome file holds`},
		{"passed\n\n", `the outcome line "" is not one`},
		{"\n", `one of passed, failed, panicked, stopped, skipped, not ""`},
		{"accepted\n", `not "accepted"`},
		{"rejected S201\n", `not "rejected"`},
		{"Passed\n", `not "Passed"`},
		{"passed \n", `it reads as "passed"`},
		{"passed  two\n", `" two" can't be held in an outcome`},
		{"passed two \n", `"two " can't be held in an outcome`},
		// A detail with a semicolon would make the outcome's line one
		// that another outcome, with a codes line, has too.
		{"passed x; codes S1\n", `"x; codes S1" can't be an outcome's detail: it has a semicolon, which joins an outcome's lines when it is shown on one`},
		{"passed\ncodes S201 S101\n", "S101 follows S201"},
		{"passed\ncodes S201 S201\n", "S201 follows S201"},
		{"passed\ncodes  S201\n", `the code "" can't be held`},
		{"passed\ncodes\n", `the code "" can't be held`},
		{"passed\ncodes S201;\n", `the code "S201;" can't be held`},
		{"passed\ncodes S1\ncodes S2\n", `the outcome line "codes S2" is not one`},
		{"passed\nreads circular\ncodes S1\n", `the outcome line "codes S1" is not one`},
		{"passed\nreads dangling circular\n", "circular follows dangling"},
		{"passed\nreads Circular\n", `"Circular" is no flaw's name`},
		{"passed\nreads\n", `"" is no flaw's name`},
		{"passed\nnotes x\n", `the outcome line "notes x" is not one`},
		{"panicked now\n", "panicked has no detail"},
		{"panicked\ncodes S1\n", "only a passed or a failed outcome has codes"},
		{"stopped parse\nreads circular\n", "only a passed, a failed or a panicked outcome has reads"},
		{"stopped\n", "stopped is followed by the converter where converting stopped"},
		{"stopped Resolve\n", `"Resolve" is no converter's name`},
		{"stopped resolve parse\n", `"resolve parse" is no converter's name`},
		{"blocked resolve\n", `not "blocked"`},
		{"skipped\n", "skipped is followed by the probe's reason"},
	} {
		_, err := ParseOutcome([]byte(tt.data))
		if err == nil || !strings.Contains(err.Error(), tt.want) {
			t.Errorf("ParseOutcome(%q) = %v, want an error holding %q", tt.data, err, tt.want)
		}
	}
	if err := (Outcome{State: Skipped, Detail: "x", Codes: []string{"S1"}}).Check(); err == nil || !strings.Contains(err.Error(), "only a passed or a failed outcome has codes") {
		t.Errorf("a skipped outcome with codes: %v", err)
	}
}
