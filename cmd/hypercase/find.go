package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"io"
	"strings"

	"github.com/spf13/cobra"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/report"
	"github.com/sdboyer/hypercase/internal/view"
)

type findCommand struct {
	dir                 string
	env                 []string
	root                once
	codes, issues, test []string
	asJSON              onceBool
}

func (fc *findCommand) setup(parent *cobra.Command) {
	cmd := &cobra.Command{
		Use:   "find [--root dir] [--code code]... [--issue ref]... [--test name/lang]... [--json] [word...]",
		Short: "List the gaps and inputs of a corpus root that match codes, issues, tests or words",
		Args:  fc.args,
		RunE:  fc.run,
	}
	parent.AddCommand(cmd)
	cmd.Flags().Var(&fc.root, "root", "the corpus root, at `dir` relative to the current directory")
	cmd.Flags().StringArrayVar(&fc.codes, "code", nil, "find what has a case whose outcome records `code` among its codes; given again, either code")
	cmd.Flags().StringArrayVar(&fc.issues, "issue", nil, "find the gaps whose text, and the inputs whose description, link to the issue `ref`, by the link's text or URL; given again, either issue")
	cmd.Flags().StringArrayVar(&fc.test, "test", nil, "find what has a case of the test `name/lang`, by its name and the language of the hypercase that ran it; given again, either test")
	cmd.Flags().VarPF(&fc.asJSON, "json", "", "write what it finds as JSON instead of text").NoOptDefVal = "true"
}

// args checks find's command line: its flags' values, then its words.
func (fc *findCommand) args(cmd *cobra.Command, args []string) error {
	if fc.root.set && fc.root.value == "" {
		return usagef(cmd, "--root names the corpus root, and was given an empty name.")
	}
	for _, f := range []struct {
		name, what string
		values     []string
	}{{"code", "an error code", fc.codes}, {"issue", "an issue", fc.issues}, {"test", "a test", fc.test}} {
		for _, v := range f.values {
			if v == "" {
				return usagef(cmd, "--%s names %s, and was given an empty name.", f.name, f.what)
			}
		}
	}
	for _, v := range fc.test {
		if _, err := archive.ParseTestID(v); err != nil {
			return usagef(cmd, "--test %v.", err)
		}
	}
	for _, w := range args {
		if strings.TrimSpace(w) == "" {
			return usagef(cmd, "a word to find is empty, or only white space.")
		}
	}
	if len(fc.codes)+len(fc.issues)+len(fc.test)+len(args) == 0 {
		return usagef(cmd, "find needs something to find: a --code, an --issue, a --test or a word.")
	}
	return nil
}

func (fc *findCommand) run(cmd *cobra.Command, words []string) error {
	m, err := report.BuildView(report.ViewOptions{Dir: fc.dir, Env: fc.env, Root: fc.root.value})
	if err != nil {
		return err
	}
	q := view.Query{Codes: fc.codes, Issues: fc.issues, Words: words}
	for _, v := range fc.test {
		id, _ := archive.ParseTestID(v) // args checked it
		q.Tests = append(q.Tests, id.String())
	}
	found := m.Find(q)
	stdout := cmd.OutOrStdout()
	if fc.asJSON.on() {
		err = writeFoundJSON(stdout, found)
	} else {
		err = writeFound(stdout, found)
	}
	if err != nil {
		return fmt.Errorf("writing what it found: %w", err)
	}
	return nil
}

// writeFoundJSON writes what find found as indented JSON, ending with a
// newline, with no character escaped for HTML, as view writes its model.
func writeFoundJSON(w io.Writer, f view.Found) error {
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(f); err != nil {
		return err
	}
	_, err := w.Write(b.Bytes())
	return err
}

// writeFound writes what find found as plain text: the heading gaps, then
// the heading inputs, each followed by its items, or by none where it has
// no item. A gap is a line of its case's address and outcome, or no
// outcome, marked where it is a closed or a misplaced gap, then a line of
// its text, which names the base's variant/* line where that is the line,
// then a line for each issue the text links to. An input is a
// line of its name and the first sentence of its description, then a line
// for each issue the description links to, a line of the flaws it states,
// where it states any, and a line for each of its cases that find matched,
// with its outcome.
func writeFound(w io.Writer, f view.Found) error {
	bw := bufio.NewWriter(w)
	issues := func(links []view.Segment) {
		for _, l := range links {
			if l.Text == l.URL {
				bw.WriteString("    issue " + l.URL + "\n")
			} else {
				bw.WriteString("    issue " + l.Text + ": " + l.URL + "\n")
			}
		}
	}
	bw.WriteString("gaps\n")
	if len(f.Gaps) == 0 {
		bw.WriteString("  none\n")
	}
	for _, g := range f.Gaps {
		line := "  " + g.Address + ": " + outcomeOrNone(g.Outcome)
		switch {
		case g.Closed:
			line += ", a closed gap"
		case g.Misplaced:
			line += ", a misplaced gap"
		}
		bw.WriteString(line + "\n")
		gap := g.Gap
		if g.Shared {
			gap = "the base's variant/* line: " + gap
		}
		bw.WriteString("    " + gap + "\n")
		issues(g.Issues)
	}
	bw.WriteString("inputs\n")
	if len(f.Inputs) == 0 {
		bw.WriteString("  none\n")
	}
	for _, in := range f.Inputs {
		line := "  " + in.Input
		if s := firstSentence(in.Description); s != "" {
			line += ": " + s
		}
		bw.WriteString(line + "\n")
		issues(in.Issues)
		if len(in.Flaws) > 0 {
			flaws := make([]string, len(in.Flaws))
			for i, st := range in.Flaws {
				flaws[i] = st.Name
				if st.How != "" {
					flaws[i] += " (" + st.How + ")"
				}
			}
			bw.WriteString("    flaws: " + strings.Join(flaws, ", ") + "\n")
		}
		for _, c := range in.Cases {
			bw.WriteString("    " + c.Test + ": " + outcomeOrNone(c.Outcome) + "\n")
		}
	}
	return bw.Flush()
}

// outcomeOrNone is a case's outcome on one line, or no outcome for a case
// that has none.
func outcomeOrNone(outcome string) string {
	if outcome == "" {
		return "no outcome"
	}
	return outcome
}

// firstSentence returns the first sentence of a description, on one line:
// its text up to the first full stop, question mark or exclamation mark
// that ends it or that white space follows, each run of white space one
// space. It returns the whole text where no such mark ends a sentence.
func firstSentence(s string) string {
	s = strings.Join(strings.Fields(s), " ")
	for i := 0; i < len(s); i++ {
		if strings.IndexByte(".?!", s[i]) >= 0 && (i+1 == len(s) || s[i+1] == ' ') {
			return s[:i+1]
		}
	}
	return s
}
