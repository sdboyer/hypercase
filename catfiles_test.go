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
)

// catWithFiles records an archive in the transcript, then each file of
// the archive's directory in every harness directory of the sandbox, by
// its path from the sandbox's top, in order: the archive's hand-written
// sections, and what the updates wrote for its cases.
func (s *sandbox) catWithFiles(rel string) {
	s.t.Helper()
	s.cat(rel)
	for _, p := range s.harnessFilesOf(rel) {
		s.cat(p)
	}
}

// harnessFilesOf returns the files of an archive's directory in every
// harness directory of the sandbox, by path from the sandbox's top, in
// order.
func (s *sandbox) harnessFilesOf(rel string) []string {
	s.t.Helper()
	corpus, name := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	var files []string
	for _, h := range s.harnessDirs() {
		files = append(files, s.filesUnder(path.Join(h.dir, corpus, name))...)
	}
	return files
}

// filesOf returns an archive and the files of its directory in every
// harness directory of the sandbox, by path from the sandbox's top.
func (s *sandbox) filesOf(rel string) map[string][]byte {
	s.t.Helper()
	files := map[string][]byte{rel: s.read(rel)}
	for _, p := range s.harnessFilesOf(rel) {
		files[p] = s.read(p)
	}
	return files
}

// sameFiles checks an archive and the files of its directory in the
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

// restore writes an archive and the files of its directory in the harness
// directories back to those filesOf gave before, as a person's edit, and
// removes each file of its directory that was written since, then notes it.
func (s *sandbox) restore(rel string, before map[string][]byte, why string) {
	s.t.Helper()
	for _, p := range s.harnessFilesOf(rel) {
		if _, ok := before[p]; !ok {
			if err := os.Remove(s.path(p)); err != nil {
				s.t.Fatal(err)
			}
			// The directories it empties go too, up to its harness
			// directory, as an update prunes them.
			for d := path.Dir(p); strings.Count(d, "/") > 3; d = path.Dir(d) {
				if os.Remove(s.path(d)) != nil {
					break
				}
			}
		}
	}
	for _, p := range slices.Sorted(maps.Keys(before)) {
		if err := os.MkdirAll(filepath.Dir(s.path(p)), 0o755); err != nil {
			s.t.Fatal(err)
		}
		if err := os.WriteFile(s.path(p), before[p], 0o644); err != nil {
			s.t.Fatal(err)
		}
	}
	fmt.Fprintf(&s.transcript, "$ edit %s and its files  # %s\n", rel, why)
}

// filesText returns an archive and the files of its directory in the
// harness directories as one text to diff: each file under a line that
// names it by its path from the sandbox's top.
func (s *sandbox) filesText(rel string) []byte {
	s.t.Helper()
	files := s.filesOf(rel)
	var b bytes.Buffer
	for _, p := range slices.Sorted(maps.Keys(files)) {
		fmt.Fprintf(&b, "=== %s\n%s", p, files[p])
	}
	return b.Bytes()
}
