package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"path/filepath"
	"strings"
	"unicode/utf8"

	"github.com/spf13/cobra"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/view"
	"github.com/sdboyer/hypercase/internal/walk"
)

type sectionsCommand struct {
	dir    string
	asJSON onceBool
}

func (sc *sectionsCommand) setup(parent *cobra.Command) {
	cmd := &cobra.Command{
		Use:   "sections [--json] <archive>",
		Short: "Write the sections of an archive merged with what updates wrote for it",
		Args:  sc.args,
		RunE:  sc.run,
	}
	parent.AddCommand(cmd)
	cmd.Flags().VarPF(&sc.asJSON, "json", "", "write each section's name and bytes as JSON instead of its name alone").NoOptDefVal = "true"
}

func (sc *sectionsCommand) args(cmd *cobra.Command, args []string) error {
	switch {
	case len(args) != 1:
		return usageError(fmt.Sprintf("%s takes one archive, and was given %d.", cmd.CommandPath(), len(args)))
	case args[0] == "":
		return usagef(cmd, "the archive's path is empty.")
	}
	return nil
}

func (sc *sectionsCommand) run(cmd *cobra.Command, args []string) error {
	a, err := readSections(sc.dir, args[0])
	if err != nil {
		return err
	}
	stdout := cmd.OutOrStdout()
	if sc.asJSON.on() {
		err = writeSectionsJSON(stdout, a)
	} else {
		err = writeSections(stdout, a)
	}
	if err != nil {
		return fmt.Errorf("writing the sections: %w", err)
	}
	return nil
}

// readSections reads the archive at p, relative to dir or absolute, merged
// with its packed files, as subtree.ReadArchive reads it, under the corpus
// root its path gives: the directory its testdata/ is in. Its messages
// name the corpus root as a run does, by its path from its module root,
// and each other path relative to dir.
func readSections(dir, p string) (*archive.Archive, error) {
	dir, err := filepath.Abs(dir)
	if err != nil {
		return nil, fmt.Errorf("finding the current directory failed: %v.\nRun sections from a directory that exists.", err)
	}
	abs := p
	if !filepath.IsAbs(abs) {
		abs = filepath.Join(dir, abs)
	}
	abs = filepath.Clean(abs)
	parts := strings.Split(filepath.ToSlash(abs), "/")
	n := len(parts)
	// The archive's path from its corpus root, testdata/<corpus>/<name>.txtar,
	// where it is one; else from its nearest directory named testdata, or
	// its file name, whose refusal says where an archive is.
	rel := parts[n-1]
	if n >= 3 && root.IsTestdata(parts[n-3]) {
		rel = strings.Join(parts[n-3:], "/")
	} else {
		for i := n - 1; i >= 0; i-- {
			if root.IsTestdata(parts[i]) {
				rel = strings.Join(parts[i:], "/")
				break
			}
		}
	}
	if e := walk.ArchivePath(rel); e != nil {
		return nil, fmt.Errorf("%s: %s, so no run reads it as an input.\n%s.", p, e.Reason, e.Fix)
	}
	corpusRoot := filepath.Dir(filepath.Dir(filepath.Dir(abs)))
	mod, err := root.Module(corpusRoot)
	if err != nil {
		return nil, fmt.Errorf("finding the module of the corpus root %s failed: %v.\nName an archive of a corpus root in a Go module: a run names the corpus root by its path from the module root.", root.Rel(dir, corpusRoot), err)
	}
	c, err := root.ParseCorpusRoot(root.Rel(mod, corpusRoot))
	if err != nil {
		panic(err) // the module root is the corpus root or a directory above it
	}
	name, _ := root.ArchiveName(parts[n-1])
	return subtree.ReadArchive(corpusRoot, parts[n-2], name, abs, c.Named(), dir)
}

// writeSections writes the name of each of the archive's sections, a line
// each, in the archive's order.
func writeSections(w io.Writer, a *archive.Archive) error {
	var b bytes.Buffer
	for _, s := range a.Sections {
		b.WriteString(s.Name)
		b.WriteByte('\n')
	}
	_, err := w.Write(b.Bytes())
	return err
}

// writeSectionsJSON writes the archive's sections, in its order, as
// indented JSON, ending with a newline, with no character escaped for HTML,
// as view --json writes its model, each section as the model writes an
// archive's: its name and its data, its bytes as text where they are UTF-8,
// and else their base64, which base64 records, so that a reader gets back
// the bytes exactly.
func writeSectionsJSON(w io.Writer, a *archive.Archive) error {
	out := struct {
		Sections []view.Section `json:"sections"`
	}{Sections: []view.Section{}}
	for _, s := range a.Sections {
		vs := view.Section{Name: s.Name, Data: string(s.Data)}
		if !utf8.Valid(s.Data) {
			vs.Data, vs.Base64 = base64.StdEncoding.EncodeToString(s.Data), true
		}
		out.Sections = append(out.Sections, vs)
	}
	var b bytes.Buffer
	enc := json.NewEncoder(&b)
	enc.SetEscapeHTML(false)
	enc.SetIndent("", "  ")
	if err := enc.Encode(out); err != nil {
		return err
	}
	_, err := w.Write(b.Bytes())
	return err
}
