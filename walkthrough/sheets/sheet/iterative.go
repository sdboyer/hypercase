package sheet

import (
	"io/fs"
	"slices"
)

// EvalCellsIterativeFS reads the cell files under cells/ in fsys, evaluates
// them, and returns the evaluated ASCII table. It returns the same results
// as EvalCellsFS, but uses a different algorithm: instead of sorting the
// cells first, it goes over them repeatedly.
func EvalCellsIterativeFS(fsys fs.FS) ([]byte, error) {
	return evalCellsFS(fsys, evalIterative)
}

// evalIterative computes the value of every cell of p without sorting the
// cells first. It goes over the cells repeatedly. On each pass it computes
// every cell whose references all have values already, and it stops after a
// pass that computes no new cell. Any cell that still has no value is on a
// cycle, or refers to a cell that is. Its values and errors are the same as
// those of Resolve and Graph.Evaluate.
func evalIterative(p *Parsed) (Values, error) {
	byName := make(map[string]*cell, len(p.cells))
	for _, c := range p.cells {
		byName[c.name] = c
	}
	for _, c := range p.cells {
		for _, r := range c.refs {
			if byName[r] == nil {
				return nil, newError(codeDangling, c.at(), "%s: %s doesn't exist", c.name, r)
			}
		}
	}

	vals := make(Values, len(p.cells))
	valued := func(name string) bool {
		_, ok := vals[name]
		return ok
	}
	for computed := true; computed; {
		computed = false
		for _, c := range p.cells {
			if valued(c.name) || !containsOnly(c.refs, valued) {
				continue
			}
			if c.formula == nil {
				vals[c.name] = c.value
			} else {
				ev := evaluator{vals: vals}
				vals[c.name] = ev.eval(c.formula)
			}
			computed = true
		}
	}
	if len(vals) == len(p.cells) {
		return vals, nil
	}

	// The cycle Resolve reports is the one this walk ends on: from the first
	// cell with no value, in cell order, to the first reference of each that
	// has none.
	var walk []*cell
	c := p.cells[slices.IndexFunc(p.cells, func(c *cell) bool { return !valued(c.name) })]
	for !slices.Contains(walk, c) {
		walk = append(walk, c)
		c = byName[c.refs[slices.IndexFunc(c.refs, func(r string) bool { return !valued(r) })]]
	}
	return nil, cycleError(walk[slices.Index(walk, c):])
}

func containsOnly(names []string, ok func(string) bool) bool {
	return !slices.ContainsFunc(names, func(n string) bool { return !ok(n) })
}
