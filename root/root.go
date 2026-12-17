// Package root finds the corpus root a package's tests read their inputs
// under, and the module root above it. It doesn't import testing, so a
// command finds them the same way a test does.
package root

import (
	"path/filepath"

	"github.com/sdboyer/hypercase/internal/root"
)

// A Corpus is a corpus root, as [Find] finds it: the module root, and the
// corpus root's path under it. The zero Corpus is none.
type Corpus struct {
	module string          // the module root, an absolute path
	rel    root.CorpusRoot // the corpus root, relative to module
}

// Find returns the corpus root of a package in dir whose corpus root is
// rel: the path the package passes to hypercase.Root, a slash path relative
// to the module root, or "." for a package that passes none. The module root
// is the nearest directory, from dir upward, whose go.mod exists and is no
// directory, as the go command finds it. A corpus root that lies inside a
// module nested in that one is refused: the report, the view and hypercase
// strip read a corpus root's registries in the module it lies in, and the
// package's registry is in another. A command that writes an archive under
// the corpus root Find returns writes where the package's tests read.
func Find(dir, rel string) (Corpus, error) {
	c, err := root.ParseCorpusRoot(rel)
	if err != nil {
		return Corpus{}, err
	}
	m, err := root.Find(dir, c)
	if err != nil {
		return Corpus{}, err
	}
	return Corpus{module: m, rel: c}, nil
}

// Dir returns the corpus root's directory.
func (c Corpus) Dir() string { return filepath.Join(c.module, filepath.FromSlash(c.rel.String())) }

// Module returns the module root.
func (c Corpus) Module() string { return c.module }

// Rel returns the corpus root's path relative to the module root, as a
// package passes it to hypercase.Root: "." for the module root itself.
func (c Corpus) Rel() string { return c.rel.String() }
