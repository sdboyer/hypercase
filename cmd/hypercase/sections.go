package main

import (
	"bytes"
	"encoding/base64"
	"encoding/json"
	"fmt"
	"io"
	"path/filepath"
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
// name the corpus root by its path from the top of its git repository,
// the same from every directory, or, in no repository, by its path on
// disk; and each other path relative to dir.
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
	if err := walk.CheckFile(p, abs); err != nil {
		return nil, err
	}
	corpusRoot := filepath.Dir(filepath.Dir(filepath.Dir(abs)))
	// In no repository, which ReadArchive refuses, the corpus root has no
	// path from a top.
	rootName := "the corpus root " + corpusRoot
	if _, rel, err := root.RepoOnDisk(corpusRoot); err == nil {
		rootName = "the corpus root " + rel
	}
	name, _ := root.ArchiveName(filepath.Base(abs))
	return subtree.ReadArchive(corpusRoot, filepath.Base(filepath.Dir(abs)), name, abs, rootName, dir)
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

// writeSectionsJSON writes the archive's comment and its sections, in its
// order, as indented JSON, ending with a newline, with no character
// escaped for HTML, as view --json writes its model, each section as the
// model writes an archive's: its name and its data, its bytes as text
// where they are UTF-8, and else their base64, which base64 records, so
// that a reader gets back the bytes exactly. The comment is written by the
// same rule, and commentBase64 records its base64.
func writeSectionsJSON(w io.Writer, a *archive.Archive) error {
	out := struct {
		Comment       string         `json:"comment"`
		CommentBase64 bool           `json:"commentBase64,omitempty"`
		Sections      []view.Section `json:"sections"`
	}{Comment: string(a.Comment), Sections: []view.Section{}}
	if !utf8.Valid(a.Comment) {
		out.Comment, out.CommentBase64 = base64.StdEncoding.EncodeToString(a.Comment), true
	}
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
