package view

import (
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
)

// A Query is what hypercase find asks a model for. Each of its fields
// that is empty asks nothing. A field with more than one member asks for
// any of them, and the fields together ask for all of what they ask.
type Query struct {
	// Codes are error codes, which a case's outcome records.
	Codes []string
	// Issues are issues, each by the text or the URL of a link that a
	// text makes through the project's issue link patterns.
	Issues []string
	// Tests are tests, by their Name, as evaluate/go.
	Tests []string
	// Words are words that a gap's or an input's texts hold, as
	// Find says.
	Words []string
}

// Found is what a model has that a query asks for: the gaps, then the
// inputs, each in the model's order.
type Found struct {
	// Root is the model's corpus root.
	Root   string       `json:"root"`
	Gaps   []FoundGap   `json:"gaps"`
	Inputs []FoundInput `json:"inputs"`
}

// A FoundGap is a gap, by the case it marks: a known gap, where the run
// runs the case and judges it failed (Case.KnownGap), or any other case a
// gap marks, as one whose test passed (Closed) or that ran nothing
// (Misplaced).
type FoundGap struct {
	// Address is the case's address, Input its row's input and Test its
	// test's Name.
	Address string `json:"address"`
	Input   string `json:"input"`
	Test    string `json:"test"`
	// Archive is the path of the archive whose gaps section has the line.
	Archive string `json:"archive"`
	// Outcome is the case's outcome on one line, or "" where the case has
	// none, and Codes the codes it records.
	Outcome string   `json:"outcome"`
	Codes   []string `json:"codes"`
	// Gap is the gap's text, and Issues the links it makes, each once,
	// in the order the text makes them first.
	Gap    string    `json:"gap"`
	Issues []Segment `json:"issues"`
	// Shared records that the line is the base's variant/* line.
	Shared bool `json:"shared,omitempty"`
	// Closed records that the case's test passed, a closed gap, which the
	// run fails until the gap is removed, and Misplaced that the case ran
	// nothing, which the run refuses, as Case's fields say.
	Closed    bool `json:"closed,omitempty"`
	Misplaced bool `json:"misplaced,omitempty"`
}

// A FoundInput is an input: an archive's base, or one of its variants.
type FoundInput struct {
	// Input is its name, as Row.Input gives it, Archive its archive's
	// path, and Kind its kind, Base, HandVariant or PerturbationVariant.
	Input   string `json:"input"`
	Archive string `json:"archive"`
	Kind    string `json:"kind"`
	// Description is its description: a perturbation's variant's is its
	// perturbation's, where a registry lists the perturbation. Issues are the links the description makes, each
	// once, in the order it makes them first.
	Description string    `json:"description"`
	Issues      []Segment `json:"issues"`
	// Flaws are the flaws it states.
	Flaws []Stated `json:"flaws"`
	// Cases are its cases that the query's tests and codes ask for, where
	// it asks for either, and otherwise none.
	Cases []FoundCase `json:"cases"`
}

// A FoundCase is a case of a found input.
type FoundCase struct {
	Address string   `json:"address"`
	Test    string   `json:"test"`
	Outcome string   `json:"outcome"`
	Codes   []string `json:"codes"`
}

// Find returns what the model has that q asks for. It reads a model that
// BuildView built, whose cases have their addresses (AddStages).
//
// A case matches q's tests where its test is one of them, and q's codes
// where its outcome records one of them. A gap is found where the case it
// marks matches q's tests and codes, its text links to one of q's issues,
// and each of q's words is in the case's address or outcome, the gap's
// text, or one of its input's texts. An input is found where one of its
// cases matches q's tests and codes, its description links to one of q's
// issues, and each of q's words is in one of its texts: its name, its
// description and the names of the flaws it states. A text links to an
// issue where one of its links has the issue as its text or its URL,
// whatever the case of their letters. A word is in a text where the text
// holds it, whatever the case of its letters, with each run of white
// space in either read as one space.
func (m *Model) Find(q Query) Found {
	f := Found{Root: m.Root, Gaps: []FoundGap{}, Inputs: []FoundInput{}}
	words := make([]string, len(q.Words))
	for i, w := range q.Words {
		words[i] = folded(w)
	}
	// holds reports whether each word is in one of the texts.
	holds := func(texts []string) bool {
		in := make([]string, len(texts))
		for i, t := range texts {
			in[i] = folded(t)
		}
		for _, w := range words {
			if !slices.ContainsFunc(in, func(t string) bool { return strings.Contains(t, w) }) {
				return false
			}
		}
		return true
	}
	linksTo := func(t Text) bool {
		if len(q.Issues) == 0 {
			return true
		}
		for _, seg := range t {
			if seg.URL != "" && slices.ContainsFunc(q.Issues, func(i string) bool {
				return strings.EqualFold(i, seg.Text) || strings.EqualFold(i, seg.URL)
			}) {
				return true
			}
		}
		return false
	}
	matches := func(c Case) bool {
		return (len(q.Tests) == 0 || slices.Contains(q.Tests, c.Test)) &&
			(len(q.Codes) == 0 || slices.ContainsFunc(c.Codes, func(code string) bool { return slices.Contains(q.Codes, code) }))
	}
	asksCases := len(q.Tests) > 0 || len(q.Codes) > 0
	for _, corpus := range m.Corpora {
		for _, r := range corpus.Rows {
			desc := r.Description
			if r.Kind == PerturbationVariant {
				for _, p := range corpus.Perturbations {
					if archive.PerturbationID(p.Name, p.Lang) == r.ID.Input() {
						desc = p.Description
					}
				}
			}
			texts := []string{r.Input, plainText(desc)}
			for _, st := range r.Flaws {
				texts = append(texts, st.Name)
			}
			for _, c := range r.Cases {
				gap := plainText(c.Gap)
				if c.Gap != nil && matches(c) && linksTo(c.Gap) && holds(append([]string{c.Address, c.Outcome, gap}, texts...)) {
					f.Gaps = append(f.Gaps, FoundGap{
						Address: c.Address, Input: r.Input, Test: c.Test, Archive: r.Archive,
						Outcome: c.Outcome, Codes: append([]string{}, c.Codes...), Gap: gap, Issues: links(c.Gap),
						Shared: c.Shared, Closed: c.Closed, Misplaced: c.Misplaced,
					})
				}
			}
			cases := []FoundCase{}
			if asksCases {
				for _, c := range r.Cases {
					if matches(c) {
						cases = append(cases, FoundCase{Address: c.Address, Test: c.Test, Outcome: c.Outcome, Codes: append([]string{}, c.Codes...)})
					}
				}
			}
			if asksCases && len(cases) == 0 || !linksTo(desc) || !holds(texts) {
				continue
			}
			f.Inputs = append(f.Inputs, FoundInput{
				Input: r.Input, Archive: r.Archive, Kind: r.Kind,
				Description: plainText(desc), Issues: links(desc), Flaws: append([]Stated{}, r.Flaws...), Cases: cases,
			})
		}
	}
	return f
}

// folded is s as Find compares words: its letters in lower case, and each
// run of white space one space.
func folded(s string) string {
	return strings.Join(strings.Fields(strings.ToLower(s)), " ")
}

// links returns the links a text makes, each once, in the order it makes
// them first.
func links(t Text) []Segment {
	out := []Segment{}
	for _, seg := range t {
		if seg.URL != "" && !slices.Contains(out, seg) {
			out = append(out, seg)
		}
	}
	return out
}
