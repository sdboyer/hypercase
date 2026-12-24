// Package root finds the corpus root a package's tests read their inputs
// under, and the module root it is relative to. It doesn't import testing,
// so a command finds them the same way a test does.
package root

import (
	"path/filepath"

	"github.com/sdboyer/hypercase/internal/root"
)

// A Corpus is a corpus root, as [Find] finds it: the module root, and the
// corpus root's path from there. The zero Corpus is none.
type Corpus struct {
	module string          // the module root, an absolute path
	rel    root.CorpusRoot // the corpus root, relative to module
}

// Find returns the corpus root of a package in dir whose corpus root is
// rel: the path the package passes to hypercase.Root, a clean slash path
// relative to the module root, or "." for a package that passes none. The
// module root is the nearest directory, from dir upward, whose go.mod
// exists and is no directory, as the go command finds it. The corpus root
// may lie outside the module, as .. does. A command that writes an archive
// under the corpus root Find returns writes where the package's tests
// read.
func Find(dir, rel string) (Corpus, error) {
	c, err := root.ParseCorpusRoot(rel)
	if err != nil {
		return Corpus{}, err
	}
	m, err := root.Module(dir)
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
