package report

import (
	"cmp"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/registry"
)

// A Described is something a registry or an archive describes, with its
// description: at B, or at A for what B lacks, which OnlyAtA records.
type Described struct {
	Name        string
	Description Text
	OnlyAtA     bool
}

// A Corpus describes one corpus, and what the registries declare over it.
// Its Name is its directory, and its Description its corpus type's.
type Corpus struct {
	Described
	Tests         []TestDescribed         // by name, then language
	Perturbations []PerturbationDescribed // its corpus type's, by name, then language
	// Inputs are the archives and hand-written variants only at A, by input,
	// which no row of the matrix at B describes.
	Inputs []Described
}

// A TestDescribed is a test, named <name>/<lang>, with its output
// declarations and its classifier.
type TestDescribed struct {
	Described
	Outputs    []OutputDescribed // by pattern, those of one pattern as their registry lists them
	Classifier *Described
}

// An OutputDescribed is an output declaration, named by its pattern, with
// what its Inputs states at the revision it is described from: one of
// registry.InputsFunc, InputsPositions, InputsAll and InputsNone. Positions
// records that the registry that claims its test there records that the
// project supplies Positions.
type OutputDescribed struct {
	Described
	Inputs    string
	Positions bool
}

// A PerturbationDescribed is a perturbation, as the registries of one
// language list it, named <name>/<lang>, with the flaws it gives and
// keeps.
type PerturbationDescribed struct {
	Described
	Gives, Keeps []string
}

// describe returns the descriptions of each corpus and each flaw at B,
// and at A of what B lacks, each by name.
func describe(a, b *snapshot, links *linker) ([]Corpus, []Described) {
	// pick returns the snapshot to describe a thing from: B when it has
	// it, and A otherwise.
	pick := func(atB bool) (*snapshot, bool) {
		if atB {
			return b, false
		}
		return a, true
	}
	var corpora []Corpus
	inB := b.corpora()
	for _, dir := range union(a.corpora(), inB, strings.Compare) {
		desc, ok := b.types[dir]
		if !ok {
			desc = a.types[dir]
		}
		c := Corpus{Described: Described{Name: dir, Description: links.text(desc), OnlyAtA: !inB[dir]}}

		for _, id := range union(a.testsOver(dir), b.testsOver(dir), archive.TestID.Compare) {
			testB, atB := b.test(dir, id)
			testA, atA := a.test(dir, id)
			test, onlyA := testB, false
			if !atB {
				test, onlyA = testA, true
			}
			cd := TestDescribed{Described: Described{Name: id.String(), Description: links.text(test.description), OnlyAtA: onlyA}}
			output := func(o registry.Output, test *aTest, onlyA bool) OutputDescribed {
				return OutputDescribed{Described: Described{Name: o.Pattern, Description: links.text(o.Description), OnlyAtA: onlyA}, Inputs: o.Inputs, Positions: test.positions}
			}
			for _, o := range test.outputs {
				cd.Outputs = append(cd.Outputs, output(o, test, onlyA))
			}
			if cl := test.classifier; cl != nil {
				cd.Classifier = &Described{Name: cl.Name, Description: links.text(cl.Description), OnlyAtA: onlyA}
			}
			// What the test declares at A and not at B, B lacks: an
			// output declaration of another pattern, or a classifier. A
			// test in conflict at either revision has no declarations to
			// take from.
			if atA && atB && !testA.conflict && !testB.conflict {
				for _, o := range testA.outputs {
					if !slices.ContainsFunc(testB.outputs, func(p registry.Output) bool { return p.Pattern == o.Pattern }) {
						cd.Outputs = append(cd.Outputs, output(o, testA, true))
					}
				}
				if cl := testA.classifier; cl != nil && testB.classifier == nil {
					cd.Classifier = &Described{Name: cl.Name, Description: links.text(cl.Description), OnlyAtA: true}
				}
			}
			slices.SortStableFunc(cd.Outputs, func(x, y OutputDescribed) int { return cmp.Compare(x.Name, y.Name) })
			c.Tests = append(c.Tests, cd)
		}

		for _, id := range union(a.perturbations[dir], b.perturbations[dir], archive.InputID.Compare) {
			_, atB := b.perturbations[dir][id]
			s, onlyA := pick(atB)
			tr := s.perturbations[dir][id]
			c.Perturbations = append(c.Perturbations, PerturbationDescribed{
				Described: Described{Name: id.NameAndLang(), Description: links.text(tr.Description), OnlyAtA: onlyA},
				Gives:     tr.Gives, Keeps: tr.Keeps,
			})
		}

		var gone []inputKey
		for k := range a.inputs {
			if _, ok := b.inputs[k]; !ok && k.corpus == dir && k.in.Kind() != archive.Perturbation {
				gone = append(gone, k)
			}
		}
		slices.SortFunc(gone, inputKey.compare)
		for _, k := range gone {
			c.Inputs = append(c.Inputs, Described{Name: k.String(), Description: links.text(a.inputs[k].description), OnlyAtA: true})
		}
		corpora = append(corpora, c)
	}

	var flaws []Described
	for _, name := range union(a.flaws, b.flaws, strings.Compare) {
		_, atB := b.flaws[name]
		s, onlyA := pick(atB)
		flaws = append(flaws, Described{Name: name, Description: links.text(s.flaws[name]), OnlyAtA: onlyA})
	}
	return corpora, flaws
}

// corpora returns the directories of the corpora the registries declare:
// each corpus type's, and each a test runs over.
func (s *snapshot) corpora() map[string]bool {
	out := map[string]bool{}
	for dir := range s.types {
		out[dir] = true
	}
	for _, c := range s.tests {
		for dir := range c.corpora {
			out[dir] = true
		}
	}
	return out
}

// testsOver returns the tests the registries claim over a corpus.
func (s *snapshot) testsOver(corpus string) map[archive.TestID]bool {
	out := map[archive.TestID]bool{}
	for id, c := range s.tests {
		if c.corpora[corpus] {
			out[id] = true
		}
	}
	return out
}

// union returns the keys of two maps, sorted by compare.
func union[K comparable, V1, V2 any](x map[K]V1, y map[K]V2, compare func(K, K) int) []K {
	keys := map[K]bool{}
	for k := range x {
		keys[k] = true
	}
	for k := range y {
		keys[k] = true
	}
	return slices.SortedFunc(maps.Keys(keys), compare)
}
