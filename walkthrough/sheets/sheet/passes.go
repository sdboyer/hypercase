package sheet

import (
	"io/fs"
	"slices"
)

// EvalCellsByPassesFS reads discrete cell files under cells/ in fsys,
// evaluates them, and returns the evaluated ASCII table, as EvalCellsFS does.
// It differs in how it evaluates: it orders nothing, and computes the cells
// in passes.
func EvalCellsByPassesFS(fsys fs.FS) ([]byte, error) {
	return evalCellsFS(fsys, evalByPasses)
}

// evalByPasses computes the value of every cell of p without ordering the
// cells first. Each pass computes every cell whose references all have a
// value, and the passes end with the first that computes none. A cell with no
// value by then is on a cycle, or refers to a cell that is. Its values and
// its errors are those of Resolve and Graph.Evaluate.
func evalByPasses(p *Parsed) (Values, error) {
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
