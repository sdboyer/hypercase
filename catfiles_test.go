package hypercase_test

import (
	"bytes"
	"fmt"
	"maps"
	"os"
	"path"
	"path/filepath"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/internal/subtree"
)

// harnessFilesOf returns the members of an archive's packed file in every
// harness directory of the sandbox, by location from the sandbox's top,
// in order.
func (s *sandbox) harnessFilesOf(rel string) []string {
	s.t.Helper()
	corpus, name := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	var files []string
	for _, h := range s.harnessDirs() {
		files = append(files, s.filesUnder(path.Join(h.dir, subtree.PackedFile(corpus, name)))...)
	}
	return files
}

// filesOf returns an archive and the members of its packed file in every
// harness directory of the sandbox, by location from the sandbox's top.
func (s *sandbox) filesOf(rel string) map[string][]byte {
	s.t.Helper()
	files := map[string][]byte{rel: s.read(rel)}
	for _, p := range s.harnessFilesOf(rel) {
		files[p] = s.read(p)
	}
	return files
}

// sameFiles checks an archive and the members of its packed file in the
// harness directories are those filesOf gave before, byte for byte, with
// none added and none gone.
func (s *sandbox) sameFiles(rel string, before map[string][]byte) {
	s.t.Helper()
	after := s.filesOf(rel)
	for _, p := range slices.Sorted(maps.Keys(before)) {
		switch got, ok := after[p]; {
		case !ok:
			s.t.Errorf("%s is gone", p)
		case !bytes.Equal(got, before[p]):
			s.t.Errorf("%s changed:\n%s", p, got)
		}
	}
	for _, p := range slices.Sorted(maps.Keys(after)) {
		if _, ok := before[p]; !ok {
			s.t.Errorf("%s was written", p)
		}
	}
}

// restore writes an archive and the members of its packed files in the
// harness directories back to those filesOf gave before, as a person's
// edit, and removes each member written since, then notes it. A packed
// file left with no members goes, as an update removes it.
func (s *sandbox) restore(rel string, before map[string][]byte, why string) {
	s.t.Helper()
	for _, p := range s.harnessFilesOf(rel) {
		if _, ok := before[p]; !ok {
			file, name, _ := subtree.SplitMember(p)
			if err := subtree.Rewrite(s.path(file), func(m map[string][]byte) { delete(m, name) }); err != nil {
				s.t.Fatal(err)
			}
		}
	}
	for _, p := range slices.Sorted(maps.Keys(before)) {
		if file, name, ok := subtree.SplitMember(p); ok {
			if err := subtree.Rewrite(s.path(file), func(m map[string][]byte) { m[name] = before[p] }); err != nil {
				s.t.Fatal(err)
			}
			continue
		}
		if err := os.MkdirAll(filepath.Dir(s.path(p)), 0o755); err != nil {
			s.t.Fatal(err)
		}
		if err := os.WriteFile(s.path(p), before[p], 0o644); err != nil {
			s.t.Fatal(err)
		}
	}
	fmt.Fprintf(&s.transcript, "$ edit %s and its files  # %s\n", rel, why)
}

// filesText returns an archive and the members of its packed files in the
// harness directories as one text to diff: each under a line that names
// it by its location from the sandbox's top.
func (s *sandbox) filesText(rel string) []byte {
	s.t.Helper()
	files := s.filesOf(rel)
	var b bytes.Buffer
	for _, p := range slices.Sorted(maps.Keys(files)) {
		fmt.Fprintf(&b, "=== %s\n%s", p, files[p])
	}
	return b.Bytes()
}
