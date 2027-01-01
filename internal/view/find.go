package view

import (
	"slices"
	"strings"
	"unicode"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/archive"
)

// A Query is what hypercase find asks a model for. Each of its fields
// that is empty asks nothing. A field with more than one member asks for
// any of them, and the fields together ask for all of what they ask.
type Query struct {
	// Codes are error codes, which a hypercase's outcome records.
	Codes []string
	// Issues are issues, each as a text names it: by its link's text or
	// URL, or by what the text says.
	Issues []string
	// Tests are tests, by their Name, as evaluate/go.
	Tests []string
	// Words are words that a gap's or an input's texts hold, as
	// Find says.
	Words []string
}

// Found is what a model has that a query asks for: the gaps, then the
// inputs, each in the model's order, and the model's problems, whatever
// the query, since a gap the loader can't place is among them.
type Found struct {
	// Root is the model's corpus root.
	Root     string       `json:"root"`
	Gaps     []FoundGap   `json:"gaps"`
	Inputs   []FoundInput `json:"inputs"`
	Problems []Problem    `json:"problems"`
}

// A FoundGap is a gap, by the address it marks: a known gap, where the run
// runs the hypercase and judges it failed, or any other address a gap marks;
// or by the perturbation's variant it marks.
type FoundGap struct {
	// Address is the hypercase's address, Input its row's input and Test its
	// test's Name; or, for a gap that marks a variant, the variant's
	// address, its row's input, and "".
	Address string `json:"address"`
	Input   string `json:"input"`
	Test    string `json:"test"`
	// Archive is the path of the archive whose gaps section has the line.
	Archive string `json:"archive"`
	// Outcome is the hypercase's outcome on one line, or "" where the hypercase has
	// none, and Codes the codes it records.
	Outcome string   `json:"outcome"`
	Codes   []string `json:"codes"`
	// Gap is the gap's text, and Issues the links it makes, each once,
	// in the order the text makes them first.
	Gap    string    `json:"gap"`
	Issues []Segment `json:"issues"`
	// Shared records that the line is the base's variant/* line, and
	// Variant that it marks a perturbation's variant itself, which has no
	// outcome.
	Shared  bool `json:"shared,omitempty"`
	Variant bool `json:"variant,omitempty"`
	// KnownGap, Fails, Closed and Misplaced are as Hypercase's fields: the hypercase
	// is a known gap; the run fails it as it is committed; its test
	// passed, a closed gap; or it ran nothing, a misplaced gap, which the
	// run refuses. A gap on a hypercase with no outcome has none of them. A gap
	// that marks a variant is a known gap, or closed, as Row.GapClosed
	// says, which the run fails, or Unrecorded, as Row.GapUnrecorded says.
	KnownGap   bool `json:"knownGap"`
	Fails      bool `json:"fails"`
	Closed     bool `json:"closed,omitempty"`
	Misplaced  bool `json:"misplaced,omitempty"`
	Unrecorded bool `json:"unrecorded,omitempty"`
}

// A FoundInput is an input: an archive's base, or one of its variants.
type FoundInput struct {
	// Input is its name, as Row.Input gives it, Archive its archive's
	// path, and Kind its kind, Base, HandVariant or PerturbationVariant.
	Input   string `json:"input"`
	Archive string `json:"archive"`
	Kind    string `json:"kind"`
	// Description is its description, or, for a perturbation's variant,
	// its perturbation's, where a registry lists the perturbation. Issues
	// are the links the description makes, each once, in the order it
	// makes them first.
	Description string    `json:"description"`
	Issues      []Segment `json:"issues"`
	// Flaws are the flaws it states.
	Flaws []Stated `json:"flaws"`
	// Hypercases are its hypercases that the query's tests and codes ask for, where
	// it asks for either, and otherwise none.
	Hypercases []FoundHypercase `json:"hypercases"`
}

// A FoundHypercase is a hypercase of a found input.
type FoundHypercase struct {
	Address string   `json:"address"`
	Test    string   `json:"test"`
	Outcome string   `json:"outcome"`
	Codes   []string `json:"codes"`
}

// Find returns what the model has that q asks for. It reads a model that
// BuildView built, whose hypercases have their addresses (AddStages).
//
// A hypercase matches q's tests where its test is one of them, and q's codes where
// its outcome records one of them, whatever the case of their letters. A gap is
// found where the hypercase it marks matches q's tests and codes, its text names one
// of q's issues, and each of q's words is in the hypercase's address or outcome, the
// gap's text, or one of its input's texts. A gap that marks a perturbation's
// variant, which has no hypercase, is found where q asks for no test and no code,
// its text names one of q's issues, and each of q's words is in the variant's
// address, the gap's text, or one of the variant's texts. An input is found
// where one of its hypercases matches q's tests and codes, its description names one
// of q's issues, and each of q's words is in one of its texts: its name, its
// description and the names of the flaws it states. A text names an issue where
// one of its links has the issue as its text or its URL, or where the text
// holds the issue with no letter or digit next to it, each whatever the case of
// their letters. A word is in a text where the text holds it, whatever the case
// of its letters, with each run of white space in either read as one space.
func (m *Model) Find(q Query) Found {
	f := Found{Root: m.Root, Gaps: []FoundGap{}, Inputs: []FoundInput{}, Problems: append([]Problem{}, m.Problems...)}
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
	namesIssue := func(t Text) bool {
		if len(q.Issues) == 0 {
			return true
		}
		plain := strings.ToLower(plainText(t))
		for _, issue := range q.Issues {
			for _, seg := range t {
				if seg.URL != "" && (strings.EqualFold(issue, seg.Text) || strings.EqualFold(issue, seg.URL)) {
					return true
				}
			}
			if holdsAlone(plain, strings.ToLower(issue)) {
				return true
			}
		}
		return false
	}
	matches := func(c Hypercase) bool {
		return (len(q.Tests) == 0 || slices.Contains(q.Tests, c.Test)) &&
			(len(q.Codes) == 0 || slices.ContainsFunc(c.Codes, func(code string) bool {
				return slices.ContainsFunc(q.Codes, func(want string) bool { return strings.EqualFold(want, code) })
			}))
	}
	asksHypercases := len(q.Tests) > 0 || len(q.Codes) > 0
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
			if gap := plainText(r.Gap); r.Gap != nil && !asksHypercases && namesIssue(r.Gap) && holds(append([]string{r.ID.String(), gap}, texts...)) {
				f.Gaps = append(f.Gaps, FoundGap{
					Address: r.ID.String(), Input: r.Input, Archive: r.Archive,
					Codes: []string{}, Gap: gap, Issues: links(r.Gap), Variant: true,
					KnownGap: !r.GapClosed && !r.GapUnrecorded, Fails: r.GapClosed, Closed: r.GapClosed, Unrecorded: r.GapUnrecorded,
				})
			}
			for _, c := range r.Hypercases {
				gap := plainText(c.Gap)
				if c.Gap != nil && matches(c) && namesIssue(c.Gap) && holds(append([]string{c.Address, c.Outcome, gap}, texts...)) {
					f.Gaps = append(f.Gaps, FoundGap{
						Address: c.Address, Input: r.Input, Test: c.Test, Archive: r.Archive,
						Outcome: c.Outcome, Codes: append([]string{}, c.Codes...), Gap: gap, Issues: links(c.Gap),
						Shared: c.Shared, KnownGap: c.KnownGap, Fails: c.Fails, Closed: c.Closed, Misplaced: c.Misplaced,
					})
				}
			}
			hypercases := []FoundHypercase{}
			if asksHypercases {
				for _, c := range r.Hypercases {
					if matches(c) {
						hypercases = append(hypercases, FoundHypercase{Address: c.Address, Test: c.Test, Outcome: c.Outcome, Codes: append([]string{}, c.Codes...)})
					}
				}
			}
			if asksHypercases && len(hypercases) == 0 || !namesIssue(desc) || !holds(texts) {
				continue
			}
			f.Inputs = append(f.Inputs, FoundInput{
				Input: r.Input, Archive: r.Archive, Kind: r.Kind,
				Description: plainText(desc), Issues: links(desc), Flaws: append([]Stated{}, r.Flaws...), Hypercases: hypercases,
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

// holdsAlone reports whether s holds sub with no letter or digit next to
// it, on either side.
func holdsAlone(s, sub string) bool {
	if sub == "" {
		return false
	}
	for i := 0; i+len(sub) <= len(s); {
		j := strings.Index(s[i:], sub)
		if j < 0 {
			return false
		}
		j += i
		before, _ := utf8.DecodeLastRuneInString(s[:j])
		after, _ := utf8.DecodeRuneInString(s[j+len(sub):])
		if !wordRune(before) && !wordRune(after) {
			return true
		}
		_, size := utf8.DecodeRuneInString(s[j:])
		i = j + size
	}
	return false
}

// wordRune reports whether r is a letter or a digit.
func wordRune(r rune) bool { return unicode.IsLetter(r) || unicode.IsDigit(r) }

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
