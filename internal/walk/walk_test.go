package walk

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"slices"
	"testing"
	"testing/fstest"

	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/root"
)

// TestTestdata: Testdata calls file with each file under testdata/, in
// lexical order, past the repository's registries, testdata/hypercase/,
// past each directory below it that is another corpus root, as the
// registries name them, and past each that is another repository's top,
// or a copy of one, as a fixture is, one with a testdata/hypercase/ of
// its own, in any language's layout, but not testdata/ itself. It knows
// no language: a directory with a go.mod or a Cargo.toml, and one whose
// testdata/hypercase is no directory, are read like any other. It returns
// the walk's error, as for a testdata/ that doesn't exist.
func TestTestdata(t *testing.T) {
	td := t.TempDir()
	for _, f := range []string{
		"a/x.txtar", "a/y.txt", "b.txtar",
		"hypercase/go/..json", "hypercase/go/h.txtar",
		"nested/testdata/hypercase/go/..json", "nested/z.txtar",
		"deep/x/testdata/hypercase/rust/a.json", "deep/x/y.txtar", "deep/w.txtar",
		"mod/go.mod", "mod/m.txtar", "crate/Cargo.toml",
		"not-root/testdata/hypercase", "not-root/u.txtar",
		"other-not/v.txtar",
		"named/n.txtar", "named/x/o.txtar", "deep/named/p.txtar",
	} {
		p := filepath.Join(td, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	var got []string
	others := []string{filepath.Join(td, "named"), filepath.Join(td, "deep", "named"), filepath.Join(td, "missing")}
	links, err := Testdata(td, others, func(p string, d fs.DirEntry) {
		rel, _ := filepath.Rel(td, p)
		got = append(got, filepath.ToSlash(rel))
	})
	want := []string{"a/x.txtar", "a/y.txt", "b.txtar", "crate/Cargo.toml", "deep/w.txtar", "mod/go.mod", "mod/m.txtar", "not-root/testdata/hypercase", "not-root/u.txtar", "other-not/v.txtar"}
	if err != nil || links != nil || !slices.Equal(got, want) {
		t.Errorf("Testdata visited %q, with the links %q and the error %v; want %q", got, links, err, want)
	}

	// testdata/ itself is read whole, though it has a testdata/hypercase/
	// of its own: only its hypercase/ is passed over.
	got = nil
	_, err = Testdata(filepath.Join(td, "nested"), nil, func(p string, d fs.DirEntry) {
		rel, _ := filepath.Rel(filepath.Join(td, "nested"), p)
		got = append(got, filepath.ToSlash(rel))
	})
	if want := []string{"testdata/hypercase/go/..json", "z.txtar"}; err != nil || !slices.Equal(got, want) {
		t.Errorf("Testdata of a testdata/ that has a testdata/hypercase/ visited %q, with the error %v; want %q", got, err, want)
	}

	got = nil
	_, err = Testdata(filepath.Join(td, "missing"), nil, func(p string, d fs.DirEntry) { got = append(got, p) })
	if !errors.Is(err, fs.ErrNotExist) || got != nil {
		t.Errorf("Testdata of a missing directory visited %q, with the error %v; want none, and an error that it doesn't exist", got, err)
	}
}

// TestArchivesOutside: the archives outside a set of corpora are the
// files ending in .txtar that Testdata reaches, but those in the
// directory of a corpus of the set or below it: one directly in
// testdata/, one in the directory of a corpus not in the set, and one
// two directories down from one, in the walk's order. Those of another
// corpus root the registries name, and of a directory with registries of
// its own, as a copy of a project with its own archives is, are none of
// them. It returns the links and the error Testdata does.
func TestArchivesOutside(t *testing.T) {
	td := t.TempDir()
	for _, f := range []string{"a.txtar", "grid/notes.md", "grid/z.txtar", "hypercase/h.txtar", "nested/testdata/hypercase/go/..json", "nested/n.txtar", "nested/testdata/sheet/m.txtar", "other/o.txtar", "sheet/sub/y.txtar", "sheet/x.txtar", "sheetx/w.txtar", "x/y/v.txtar"} {
		p := filepath.Join(td, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink("sheet", filepath.Join(td, "link")); err != nil {
		t.Fatal(err)
	}
	archives, links, err := ArchivesOutside(td, []string{filepath.Join(td, "other")}, map[string]bool{"sheet": true})
	var got []string
	for _, p := range archives {
		rel, _ := filepath.Rel(td, p)
		got = append(got, filepath.ToSlash(rel))
	}
	if want := []string{"a.txtar", "grid/z.txtar", "sheetx/w.txtar", "x/y/v.txtar"}; err != nil || !slices.Equal(got, want) || !slices.Equal(links, []string{filepath.Join(td, "link")}) {
		t.Errorf("ArchivesOutside gave %q, with the links %q and the error %v; want %q, and the link", got, links, err, want)
	}
	if _, _, err := ArchivesOutside(filepath.Join(td, "missing"), nil, nil); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("ArchivesOutside of a missing directory gave the error %v, want one that it doesn't exist", err)
	}
}

// TestTestdataLinks: Testdata follows no symbolic link, and returns each
// one under testdata/, whatever it names and wherever it sits: a link to
// a directory, to a file, to another corpus root, under testdata/checks/,
// below a corpus's directory, one in place of testdata/hypercase/, one
// that names nothing, a loop, and one in place of testdata/. It calls
// file with none of them.
func TestTestdataLinks(t *testing.T) {
	dir := t.TempDir()
	for _, f := range []string{"shared/sheet/x.txtar", "shared/other/w.txtar", "td/a/z.txtar", "td/b.txtar", "td/checks/found.txt"} {
		p := filepath.Join(dir, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	td := filepath.Join(dir, "td")
	for _, l := range []struct{ link, target string }{
		{"td/sheet", "../shared/sheet"},
		{"td/c.txtar", "b.txtar"},
		{"td/other", "../shared/other"},
		{"td/hypercase", "../shared/other"},
		{"td/checks/linked.txt", "found.txt"},
		{"td/a/old", "../../shared/sheet"},
		{"td/dangling", "../shared/missing"},
		{"td/loop", "loop"},
		{"linked", "td"},
	} {
		if err := os.Symlink(filepath.FromSlash(l.target), filepath.Join(dir, filepath.FromSlash(l.link))); err != nil {
			t.Skipf("making a symbolic link failed: %v", err)
		}
	}
	var got []string
	links, err := Testdata(td, []string{filepath.Join(td, "other")}, func(p string, d fs.DirEntry) {
		rel, _ := filepath.Rel(td, p)
		got = append(got, filepath.ToSlash(rel))
	})
	var rels []string
	for _, l := range links {
		rel, _ := filepath.Rel(td, l)
		rels = append(rels, filepath.ToSlash(rel))
	}
	want, wantLinks := []string{"a/z.txtar", "b.txtar", "checks/found.txt"}, []string{"a/old", "c.txtar", "checks/linked.txt", "dangling", "hypercase", "loop", "other", "sheet"}
	if err != nil || !slices.Equal(got, want) || !slices.Equal(rels, wantLinks) {
		t.Errorf("Testdata visited %q, with the links %q and the error %v; want %q, with the links %q", got, rels, err, want, wantLinks)
	}

	got = nil
	linked := filepath.Join(dir, "linked")
	links, err = Testdata(linked, nil, func(p string, d fs.DirEntry) { got = append(got, p) })
	if err != nil || got != nil || !slices.Equal(links, []string{linked}) {
		t.Errorf("Testdata of a link in place of testdata/ visited %q, with the links %q and the error %v; want none, with the link alone", got, links, err)
	}
}

// TestLinks: Links returns each symbolic link under a directory, in
// lexical order, a directory's links before those of a name that follows
// the directory's but sorts before its links' paths, and passes over no
// directory: it returns the links in the repository's registries,
// testdata/hypercase/, and in another corpus root below it, which
// Testdata passes over, besides those Testdata returns too. It returns a
// link in place of the directory alone, and the walk's error, as for a
// directory that doesn't exist.
func TestLinks(t *testing.T) {
	dir := t.TempDir()
	for _, f := range []string{"td/a/x.txtar", "td/hypercase/go/..json", "td/nested/testdata/hypercase/go/..json", "td/nested/m.txtar"} {
		p := filepath.Join(dir, filepath.FromSlash(f))
		if err := os.MkdirAll(filepath.Dir(p), 0o755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(p, nil, 0o644); err != nil {
			t.Fatal(err)
		}
	}
	td := filepath.Join(dir, "td")
	for _, l := range []struct{ link, target string }{
		{"td/a/y.txtar", "x.txtar"},
		{"td/a-z.txtar", "a/x.txtar"},
		{"td/hypercase/go/b.json", "..json"},
		{"td/nested/n.txtar", "m.txtar"},
		{"linked", "td"},
	} {
		if err := os.Symlink(filepath.FromSlash(l.target), filepath.Join(dir, filepath.FromSlash(l.link))); err != nil {
			t.Skipf("making a symbolic link failed: %v", err)
		}
	}
	rels := func(links []string) []string {
		var rels []string
		for _, l := range links {
			rel, _ := filepath.Rel(td, l)
			rels = append(rels, filepath.ToSlash(rel))
		}
		return rels
	}
	links, err := Links(td)
	if want := []string{"a/y.txtar", "a-z.txtar", "hypercase/go/b.json", "nested/n.txtar"}; err != nil || !slices.Equal(rels(links), want) {
		t.Errorf("Links gave %q and the error %v; want %q", rels(links), err, want)
	}
	links, err = Testdata(td, nil, func(string, fs.DirEntry) {})
	if want := []string{"a/y.txtar", "a-z.txtar"}; err != nil || !slices.Equal(rels(links), want) {
		t.Errorf("Testdata gave the links %q and the error %v; want %q", rels(links), err, want)
	}

	linked := filepath.Join(dir, "linked")
	if links, err := Links(linked); err != nil || !slices.Equal(links, []string{linked}) {
		t.Errorf("Links of a link in place of the directory gave %q and the error %v; want the link alone", links, err)
	}
	if _, err := Links(filepath.Join(dir, "missing")); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("Links of a missing directory gave the error %v, want one that it doesn't exist", err)
	}
}

// TestLinksFirstError: of two directories Links can't read, it returns the
// error of the one a walk in lexical order reaches first, though it lies
// deeper than the other, and no links.
func TestLinksFirstError(t *testing.T) {
	if os.Geteuid() == 0 {
		t.Skip("root reads a directory of mode 0")
	}
	td := t.TempDir()
	deep, shallow := filepath.Join(td, "a", "b", "x"), filepath.Join(td, "c")
	for _, d := range []string{deep, shallow} {
		if err := os.MkdirAll(d, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.Symlink("x", filepath.Join(td, "a", "b", "y")); err != nil {
		t.Skipf("making a symbolic link failed: %v", err)
	}
	for _, d := range []string{deep, shallow} {
		if err := os.Chmod(d, 0); err != nil {
			t.Fatal(err)
		}
		t.Cleanup(func() { os.Chmod(d, 0o755) })
	}
	links, err := Links(td)
	var pe *fs.PathError
	if links != nil || !errors.As(err, &pe) || pe.Path != deep || !errors.Is(err, fs.ErrPermission) {
		t.Errorf("Links gave %q and the error %v; want none, and the error that it can't read %s", links, err, deep)
	}
}

// TestOthers: the other corpus roots of a repository are those its
// registries name but the one walked, on disk.
func TestOthers(t *testing.T) {
	var roots []root.RepoDir
	for _, s := range []string{".", "a", "a/testdata/b"} {
		d, err := root.ParseRepoDir(s)
		if err != nil {
			t.Fatal(err)
		}
		roots = append(roots, d)
	}
	top := filepath.Join("x", "top")
	got := Others(top, roots[1], roots)
	if want := []string{top, filepath.Join(top, "a", "testdata", "b")}; !slices.Equal(got, want) {
		t.Errorf("Others = %q, want %q", got, want)
	}
	if got := Others(top, roots[0], roots[:1]); got != nil {
		t.Errorf("Others of the one corpus root = %q, want none", got)
	}
}

// TestLinkReason: a link in place of testdata/ is worded on its own, one
// link under it as one, and more as a list, which the fix's word, "each",
// matches.
func TestLinkReason(t *testing.T) {
	name := func(p string) string { return filepath.ToSlash(p) }
	for _, tt := range []struct {
		links      []string
		reason, it string
	}{
		{[]string{"td"}, "td is a symbolic link, and a corpus root's testdata/ is a directory that holds none", "it"},
		{[]string{"td/sheet"}, "testdata/ holds no symbolic links: td/sheet is one", "it"},
		{[]string{"td/a", "td/b"}, "testdata/ holds no symbolic links: td/a and td/b are links", "each"},
		{[]string{"td/a", "td/b", "td/c"}, "testdata/ holds no symbolic links: td/a, td/b and td/c are links", "each"},
	} {
		if reason, it := LinkReason("td", tt.links, name); reason != tt.reason || it != tt.it {
			t.Errorf("LinkReason(td, %q) = %q, %q; want %q, %q", tt.links, reason, it, tt.reason, tt.it)
		}
	}
}

// TestIsFile: a regular file is one, and a directory and a missing path
// aren't.
func TestIsFile(t *testing.T) {
	dir := t.TempDir()
	f := filepath.Join(dir, "go.mod")
	if err := os.WriteFile(f, nil, 0o644); err != nil {
		t.Fatal(err)
	}
	for p, want := range map[string]bool{f: true, dir: false, filepath.Join(dir, "missing"): false} {
		if got := IsFile(p); got != want {
			t.Errorf("IsFile(%s) = %v, want %v", p, got, want)
		}
	}
}

// TestInputsEntries: what an archive's in/ tree can't carry, which
// hypercase's own corpus, testdata/listings/, can't show. A symbolic link
// on disk, read through os.DirFS, and one in a tree, are refused, and so
// is a file that is not regular. A directory that doesn't exist lists no
// input, and one that can't be listed fails as it is.
func TestInputsEntries(t *testing.T) {
	dir := t.TempDir()
	if err := os.WriteFile(filepath.Join(dir, "a.txtar"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("a.txtar", filepath.Join(dir, "b.txtar")); err != nil {
		t.Fatal(err)
	}
	// A corpus's directory that is a link to a directory of archives.
	if err := os.Mkdir(filepath.Join(dir, "real"), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "real", "a.txtar"), nil, 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.Symlink("real", filepath.Join(dir, "sheet")); err != nil {
		t.Fatal(err)
	}
	for _, tt := range []struct {
		what string
		fsys fs.FS
		dir  string
		want string
	}{
		{"a link on disk", os.DirFS(dir), ".", "b.txtar is no archive a run reads: it is a symbolic link, and an archive is a regular file.\nRemove it, or replace it with a copy of what it names, if it names anything."},
		{"a link in a tree", fstest.MapFS{"sheet/a.txtar": {}, "sheet/b.txtar": {Mode: fs.ModeSymlink}}, "sheet", "sheet/b.txtar is no archive a run reads: it is a symbolic link, and an archive is a regular file.\nRemove it, or replace it with a copy of what it names, if it names anything."},
		{"a named pipe", fstest.MapFS{"sheet/a.txtar": {}, "sheet/b.txtar": {Mode: fs.ModeNamedPipe}}, "sheet", "sheet/b.txtar is no archive a run reads: it is not a regular file, and an archive is one.\nMove it out of the corpus's directory, or delete it."},
		{"a corpus's directory that is a link on disk", os.DirFS(dir), "sheet", "testdata/ holds no symbolic links: sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything."},
		{"a corpus's directory that is a link in a tree", fstest.MapFS{"real/a.txtar": {}, "sheet": {Mode: fs.ModeSymlink, Data: []byte("real")}}, "sheet", "testdata/ holds no symbolic links: sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything."},
	} {
		got, err := Inputs(tt.fsys, tt.dir, false)
		var e *EntryError
		if !errors.As(err, &e) || err.Error() != tt.want || got != nil {
			t.Errorf("Inputs of %s listed %v, with the error %v; want none, and the error %q", tt.what, got, err, tt.want)
		}
	}

	got, err := Inputs(fstest.MapFS{"other/a.txtar": {}}, "sheet", false)
	if got != nil || err != nil {
		t.Errorf("Inputs of a directory that doesn't exist listed %v, with the error %v; want none, and no error", got, err)
	}
	_, err = Inputs(fstest.MapFS{"sheet": {}}, "sheet", false)
	var e *EntryError
	if err == nil || errors.As(err, &e) {
		t.Errorf("Inputs of a file in place of the directory gave the error %v; want the error of listing it", err)
	}
}

// TestInputsSubmodule: a submodule in a corpus's directory is refused in a
// commit's tree, as an entry that is no regular file, as it is on disk and
// in the working tree, where it is a directory. The commit records only the
// submodule's commit, whose files are in another repository, so a reader
// of the commit can't read it as the readers of the disk can't.
func TestInputsSubmodule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"sheet/a.txtar": "", "sheet/sub/b.txtar": ""})
	g.Git("-C", "sheet/sub", "init", "-q", "-b", "main", "--object-format=sha1")
	g.Git("-C", "sheet/sub", "add", "-A")
	g.Git("-C", "sheet/sub", "commit", "-q", "-m", "sub")
	commit := g.Commit("a submodule in a corpus's directory")
	repo, err := gitfs.Open(g.Dir, gittest.Env())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := repo.Close(); err != nil {
			t.Error(err)
		}
	})
	tree, err := repo.Tree(commit)
	if err != nil {
		t.Fatal(err)
	}
	const dir = "sheet/sub is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it."
	const irregular = "sheet/sub is no archive a run reads: it is not a regular file, and an archive is one.\nMove it out of the corpus's directory, or delete it."
	for _, tt := range []struct {
		what string
		fsys fs.FS
		want string
	}{
		{"on disk", os.DirFS(g.Dir), dir},
		{"in the working tree", gitfs.WorkTree(g.Dir), dir},
		{"in a commit", tree, irregular},
	} {
		got, err := Inputs(tt.fsys, "sheet", false)
		var e *EntryError
		if !errors.As(err, &e) || err.Error() != tt.want || got != nil {
			t.Errorf("Inputs %s of a corpus's directory with a submodule listed %v, with the error %v; want none, and the error %q", tt.what, got, err, tt.want)
		}
	}
}
