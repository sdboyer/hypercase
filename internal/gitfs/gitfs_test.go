package gitfs_test

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"
	"testing/fstest"
	"time"

	"github.com/sdboyer/hypercase/internal/gitfs"
	"github.com/sdboyer/hypercase/internal/gittest"
)

func open(t *testing.T, dir string) *gitfs.Repo {
	t.Helper()
	r, err := gitfs.Open(dir, gittest.Env())
	if err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() {
		if err := r.Close(); err != nil {
			t.Error(err)
		}
	})
	return r
}

// TestTreeIsTheCommit: a tree holds the files the commit holds, whatever
// the working tree holds now.
func TestTreeIsTheCommit(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{
		"go.mod":          "module x\n",
		"a/b/c.txt":       "c\n",
		"a/d.txt":         "d\n",
		"empty.txt":       "",
		"no-newline.txt":  "end",
		"a/b/deeper/e.go": "package deeper\n",
	})
	first := g.Commit("first")
	g.Write(map[string]string{"a/d.txt": "changed\n", "a/new.txt": "new\n"})
	g.Remove("a/b")
	second := g.Commit("second")
	g.Write(map[string]string{"a/d.txt": "uncommitted\n", "wt.txt": "only in the working tree\n"})

	r := open(t, g.Dir)
	tree, err := r.Tree(first)
	if err != nil {
		t.Fatal(err)
	}
	if err := fstest.TestFS(tree, "go.mod", "a/b/c.txt", "a/d.txt", "empty.txt", "no-newline.txt", "a/b/deeper/e.go"); err != nil {
		t.Error(err)
	}
	for name, want := range map[string]string{"a/d.txt": "d\n", "no-newline.txt": "end", "empty.txt": ""} {
		got, err := fs.ReadFile(tree, name)
		if err != nil || string(got) != want {
			t.Errorf("%s at the first commit: got %q, %v; want %q", name, got, err, want)
		}
	}
	for _, name := range []string{"a/new.txt", "wt.txt"} {
		if _, err := fs.Stat(tree, name); !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("%s at the first commit: got %v, want it not to exist", name, err)
		}
	}

	tree, err = r.Tree(second)
	if err != nil {
		t.Fatal(err)
	}
	if err := fstest.TestFS(tree, "go.mod", "a/d.txt", "a/new.txt"); err != nil {
		t.Error(err)
	}
	if got, _ := fs.ReadFile(tree, "a/d.txt"); string(got) != "changed\n" {
		t.Errorf("a/d.txt at the second commit: got %q", got)
	}
	for _, name := range []string{"a/b", "a/b/c.txt", "wt.txt"} {
		if _, err := fs.Stat(tree, name); !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("%s at the second commit: got %v, want it not to exist", name, err)
		}
	}
}

// TestSymlink: a symbolic link is listed with its mode, and not followed:
// reading it is refused, and ReadLink gives its target, which ReadLink of
// what is no link refuses.
func TestSymlink(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"target.txt": "t\n"})
	if err := os.Symlink("target.txt", filepath.Join(g.Dir, "link.txt")); err != nil {
		t.Skipf("no symbolic links here: %v", err)
	}
	c := g.Commit("link")
	tree, err := open(t, g.Dir).Tree(c)
	if err != nil {
		t.Fatal(err)
	}
	fi, err := fs.Stat(tree, "link.txt")
	if err != nil || fi.Mode()&fs.ModeSymlink == 0 {
		t.Errorf("link.txt: got %v, %v; want a symbolic link", fi, err)
	}
	if _, err := fs.ReadFile(tree, "link.txt"); err == nil || !strings.Contains(err.Error(), "symbolic link") {
		t.Errorf("reading link.txt: got %v, want a refusal", err)
	}
	if target, err := fs.ReadLink(tree, "link.txt"); err != nil || target != "target.txt" {
		t.Errorf("the target of link.txt: got %q, %v; want target.txt", target, err)
	}
	if fi, err := fs.Lstat(tree, "link.txt"); err != nil || fi.Mode()&fs.ModeSymlink == 0 {
		t.Errorf("link.txt, not followed: got %v, %v; want a symbolic link", fi, err)
	}
	if _, err := fs.ReadLink(tree, "target.txt"); !errors.Is(err, fs.ErrInvalid) || err.Error() != "readlink target.txt: invalid argument" {
		t.Errorf("the target of target.txt, which is no link: got %v, want a refusal", err)
	}
}

// TestSubmodule: a submodule is listed with its mode, gitfs.ModeSubmodule,
// and size 0, and none of its files is in the tree: they are in another
// repository. Reading it is refused, and it is no directory.
func TestSubmodule(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"a.txt": "a\n", "sub/b.txt": "b\n"})
	g.Git("-C", "sub", "init", "-q", "-b", "main", "--object-format=sha1")
	g.Git("-C", "sub", "add", "-A")
	g.Git("-C", "sub", "commit", "-q", "-m", "sub")
	c := g.Commit("a submodule")
	tree, err := open(t, g.Dir).Tree(c)
	if err != nil {
		t.Fatal(err)
	}
	for _, stat := range []func(fs.FS, string) (fs.FileInfo, error){fs.Stat, fs.Lstat} {
		if fi, err := stat(tree, "sub"); err != nil || fi.Name() != "sub" || fi.Mode() != gitfs.ModeSubmodule || fi.Size() != 0 || fi.IsDir() {
			t.Errorf("sub: got %v, %v; want a submodule", fi, err)
		}
	}
	entries, err := fs.ReadDir(tree, ".")
	if err != nil {
		t.Fatal(err)
	}
	var got []string
	for _, e := range entries {
		fi, err := e.Info()
		if err != nil {
			t.Fatalf("%s: %v", e.Name(), err)
		}
		got = append(got, fmt.Sprintf("%s %v %v", e.Name(), e.Type(), fi.Mode()))
	}
	if want := []string{"a.txt ---------- -r--r--r--", "sub ?--------- ?---------"}; !slices.Equal(got, want) {
		t.Errorf("the tree's top lists %q, want %q", got, want)
	}
	if _, err := fs.ReadFile(tree, "sub"); err == nil || err.Error() != "readfile sub: is a submodule, whose files are in another repository" {
		t.Errorf("reading sub: got %v, want a refusal", err)
	}
	if _, err := tree.Open("sub"); err == nil || err.Error() != "open sub: is a submodule, whose files are in another repository" {
		t.Errorf("opening sub: got %v, want a refusal", err)
	}
	for _, name := range []string{"sub/b.txt", "sub/.git"} {
		if _, err := fs.Stat(tree, name); !errors.Is(err, fs.ErrNotExist) {
			t.Errorf("%s: got %v, want it not to exist", name, err)
		}
	}
	if _, err := fs.ReadDir(tree, "sub"); !errors.Is(err, fs.ErrNotExist) {
		t.Errorf("listing sub: got %v, want no directory", err)
	}
}

// TestPrefixAndResolve: a repository opened below its top knows where it
// was opened, and a revision resolves to its commit, or fails by name.
func TestPrefixAndResolve(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"sub/dir/f.txt": "f\n"})
	c := g.Commit("first")
	g.Write(map[string]string{"sub/dir/f.txt": "g\n"})
	d := g.Commit("second")

	top := open(t, g.Dir)
	if got := top.Prefix(); got != "." {
		t.Errorf("Prefix at the top = %q, want .", got)
	}
	sub := open(t, filepath.Join(g.Dir, "sub", "dir"))
	if got := sub.Prefix(); got != "sub/dir" {
		t.Errorf("Prefix below the top = %q, want sub/dir", got)
	}
	for _, rev := range []string{"main~1", "HEAD~", c, c[:10]} {
		if got, err := sub.Resolve(rev); err != nil || got != c {
			t.Errorf("Resolve(%q) = %q, %v; want %s", rev, got, err, c)
		}
	}
	// A range is no commit, though rev-parse prints the commits it names
	// before it exits 1.
	if out := g.Git("rev-parse", c+".."+d); !strings.Contains(out, c) {
		t.Fatalf("git rev-parse %s..%s printed %q, and this test wants it to print the range's commits", c, d, out)
	}
	for _, rev := range []string{"nope", "--all", "-x", "HEAD~5", c + ".." + d, c + "..." + d, "main..HEAD"} {
		if _, err := sub.Resolve(rev); err == nil || err.Error() != rev+" names no commit in this repository" {
			t.Errorf("Resolve(%q): got %v", rev, err)
		}
	}
	if _, err := gitfs.Open(t.TempDir(), gittest.Env()); err == nil {
		t.Error("Open outside a repository: got no error")
	}
}

// TestSubject: a commit's subject is the first paragraph of its message,
// its lines joined, whichever revision names the commit.
func TestSubject(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"f.txt": "f\n"})
	c := g.Commit("Add f\nand its line\n\nThe body, which is no part of it.")
	g.Write(map[string]string{"f.txt": "g\n"})
	d := g.Commit("Change f")
	r := open(t, g.Dir)
	for commit, want := range map[string]string{c: "Add f and its line", d: "Change f"} {
		if got, err := r.Subject(commit); err != nil || got != want {
			t.Errorf("Subject(%s) = %q, %v; want %q", commit, got, err, want)
		}
	}
	if _, err := r.Subject("nope"); err == nil {
		t.Error("Subject of no commit: got no error")
	}
}

// TestMissingBlob: a blob the object store has lost is an error that says
// so, never an absent or empty file.
func TestMissingBlob(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"kept.txt": "kept\n", "lost.txt": "lost\n"})
	c := g.Commit("first")
	hash := strings.TrimSpace(g.Git("rev-parse", c+":lost.txt"))
	if err := os.Remove(filepath.Join(g.Dir, ".git", "objects", hash[:2], hash[2:])); err != nil {
		t.Fatal(err)
	}
	tree, err := open(t, g.Dir).Tree(c)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := fs.ReadFile(tree, "kept.txt"); err != nil || string(got) != "kept\n" {
		t.Errorf("kept.txt: got %q, %v", got, err)
	}
	want := "readfile lost.txt: git cat-file finds no object " + hash + " in the repository"
	if _, err := fs.ReadFile(tree, "lost.txt"); err == nil || err.Error() != want {
		t.Errorf("lost.txt: got %v, want %q", err, want)
	}
	if _, err := fs.Stat(tree, "lost.txt"); err == nil || !strings.Contains(err.Error(), "finds no object "+hash) {
		t.Errorf("stat lost.txt: got %v", err)
	}
}

// TestNotABlob: an object that cat-file gives as another kind than a blob,
// such as a tree, is an error, and the read goes past its content, so the
// next read gets its own object.
func TestNotABlob(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"a.txt": "a\n", "dir/b.txt": "b\n"})
	c := g.Commit("first")
	r := open(t, g.Dir)
	treeHash := strings.TrimSpace(g.Git("rev-parse", c+"^{tree}"))
	blobHash := strings.TrimSpace(g.Git("rev-parse", c+":a.txt"))
	want := "git cat-file gives a tree, not a blob, for " + treeHash
	for range 2 {
		if _, err := r.Blob(treeHash); err == nil || err.Error() != want {
			t.Errorf("Blob(tree): got %v, want %q", err, want)
		}
		if got, err := r.Blob(blobHash); err != nil || string(got) != "a\n" {
			t.Errorf("Blob(a.txt) after the tree: got %q, %v", got, err)
		}
	}
}

// wrapGit puts a git on PATH that runs script, a shell script given the
// real git as $GIT, before git's arguments.
func wrapGit(t *testing.T, script string) {
	if runtime.GOOS == "windows" {
		t.Skip("the wrapper is a shell script")
	}
	real, err := exec.LookPath("git")
	if err != nil {
		t.Fatal(err)
	}
	dir := t.TempDir()
	body := "#!/bin/sh\nGIT='" + real + "'\n" + script
	if err := os.WriteFile(filepath.Join(dir, "git"), []byte(body), 0o755); err != nil {
		t.Fatal(err)
	}
	t.Setenv("PATH", dir+string(os.PathListSeparator)+os.Getenv("PATH"))
}

// TestStderr: git's stderr never reaches a file's content, and a git
// command that fails is an error that names the command and holds its
// stderr. It sets PATH, so it can't run in parallel.
func TestStderr(t *testing.T) {
	g := gittest.New(t)
	files := map[string]string{"a.txt": "a\n", "dir/b.txt": "b\n", "empty.txt": ""}
	g.Write(files)
	c := g.Commit("first")

	t.Run("noise", func(t *testing.T) {
		wrapGit(t, `echo "noise on stderr from git $1" >&2
"$GIT" "$@"
status=$?
echo "more noise from git $1" >&2
exit $status
`)
		r := open(t, g.Dir)
		got, err := r.Resolve("HEAD")
		if err != nil || got != c {
			t.Fatalf("Resolve(HEAD) = %q, %v", got, err)
		}
		tree, err := r.Tree(c)
		if err != nil {
			t.Fatal(err)
		}
		for name, want := range files {
			if got, err := fs.ReadFile(tree, name); err != nil || string(got) != want {
				t.Errorf("%s: got %q, %v; want %q", name, got, err, want)
			}
		}
	})
	for _, cmd := range []string{"rev-parse", "ls-tree", "cat-file"} {
		t.Run(cmd, func(t *testing.T) {
			wrapGit(t, `if [ "$1" = `+cmd+` ]; then echo "the wrapper fails $1" >&2; exit 3; fi
exec "$GIT" "$@"
`)
			want := "git " + cmd + ": the wrapper fails " + cmd
			r, err := gitfs.Open(g.Dir, gittest.Env())
			if cmd == "rev-parse" {
				if err == nil || err.Error() != want {
					t.Errorf("Open: got %v, want %q", err, want)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			defer r.Close()
			tree, err := r.Tree(c)
			if cmd == "ls-tree" {
				if err == nil || err.Error() != want {
					t.Errorf("Tree: got %v, want %q", err, want)
				}
				return
			}
			if err != nil {
				t.Fatal(err)
			}
			for range 2 { // the failure holds for every read after it
				if _, err := fs.ReadFile(tree, "a.txt"); err == nil || err.Error() != "readfile a.txt: "+want {
					t.Errorf("ReadFile: got %v, want %q", err, want)
				}
			}
		})
	}
	// A revision git resolves to no commit writes nothing on stderr, and a
	// rev-parse that fails otherwise is the failure, with its stderr.
	t.Run("resolve", func(t *testing.T) {
		wrapGit(t, `if [ "$1" = rev-parse ] && [ "$2" = --verify ]; then echo "the wrapper fails $1" >&2; exit 3; fi
exec "$GIT" "$@"
`)
		r := open(t, g.Dir)
		if _, err := r.Resolve("HEAD"); err == nil || err.Error() != "git rev-parse: the wrapper fails rev-parse" {
			t.Errorf("Resolve(HEAD): got %v, want %q", err, "git rev-parse: the wrapper fails rev-parse")
		}
	})
	// A header that says nothing of how much content follows leaves no
	// later read able to find its own: each gives the first one's error.
	t.Run("header", func(t *testing.T) {
		wrapGit(t, `if [ "$1" = cat-file ]; then while read -r line; do echo "nonsense"; done; exit 0; fi
exec "$GIT" "$@"
`)
		r := open(t, g.Dir)
		tree, err := r.Tree(c)
		if err != nil {
			t.Fatal(err)
		}
		_, err = fs.ReadFile(tree, "a.txt")
		if err == nil || !strings.Contains(err.Error(), `git cat-file gave "nonsense" for the blob `) {
			t.Fatalf("ReadFile(a.txt): got %v", err)
		}
		first := strings.TrimPrefix(err.Error(), "readfile a.txt: ")
		if _, err := fs.ReadFile(tree, "dir/b.txt"); err == nil || err.Error() != "readfile dir/b.txt: "+first {
			t.Errorf("ReadFile(dir/b.txt): got %v, want %q", err, "readfile dir/b.txt: "+first)
		}
	})
	// A bad header and a failure on stderr: the error holds both, for
	// every read after it.
	t.Run("header and stderr", func(t *testing.T) {
		wrapGit(t, `if [ "$1" = cat-file ]; then read -r line; echo "nonsense"; echo "fatal: the wrapper's reason" >&2; exit 3; fi
exec "$GIT" "$@"
`)
		r := open(t, g.Dir)
		tree, err := r.Tree(c)
		if err != nil {
			t.Fatal(err)
		}
		want := `git cat-file gave "nonsense" for the blob ` + strings.TrimSpace(g.Git("rev-parse", c+":a.txt")) + `: fatal: the wrapper's reason`
		for _, name := range []string{"a.txt", "dir/b.txt"} {
			if _, err := fs.ReadFile(tree, name); err == nil || err.Error() != "readfile "+name+": "+want {
				t.Errorf("ReadFile(%s): got %v, want %q", name, err, "readfile "+name+": "+want)
			}
		}
	})
	// answer has the wrapper answer one read as git does, which starts
	// cat-file and every process the wrapper starts. more then writes more
	// than a pipe holds, which no read takes, and starts no process: with
	// SIGPIPE ignored, each write after the pipe is closed fails, and the
	// loop ends.
	const answer = `read -r line; printf '%s\n' "$line" | "$GIT" cat-file --batch
`
	const more = `trap '' PIPE; s=0123456789abcdef; s=$s$s$s$s; s=$s$s$s$s; s=$s$s; i=0
while [ $i -lt 2048 ]; do echo "$s"; i=$((i+1)); done 2>/dev/null
while read -r line; do :; done; exit 0
`
	// A bad header, then more than a pipe holds: stopping cat-file closes
	// the pipe it writes to, so it exits, and the read doesn't wait on it.
	// The read before it has started every process, so the deadline fails
	// only a read that never returns.
	t.Run("header then more", func(t *testing.T) {
		wrapGit(t, `if [ "$1" = cat-file ]; then
`+answer+`read -r line; echo "nonsense"
`+more+`fi
exec "$GIT" "$@"
`)
		// Not open's Close, which would wait on a read that never returns.
		r, err := gitfs.Open(g.Dir, gittest.Env())
		if err != nil {
			t.Fatal(err)
		}
		tree, err := r.Tree(c)
		if err != nil {
			t.Fatal(err)
		}
		if got, err := fs.ReadFile(tree, "a.txt"); err != nil || string(got) != files["a.txt"] {
			t.Fatalf("ReadFile(a.txt) = %q, %v", got, err)
		}
		read := make(chan error, 1)
		go func() {
			_, err := fs.ReadFile(tree, "dir/b.txt")
			read <- err
		}()
		want := `readfile dir/b.txt: git cat-file gave "nonsense" for the blob ` + strings.TrimSpace(g.Git("rev-parse", c+":dir/b.txt"))
		select {
		case err := <-read:
			if err == nil || err.Error() != want {
				t.Errorf("ReadFile(dir/b.txt): got %v, want %q", err, want)
			}
		case <-time.After(time.Minute):
			t.Fatal("ReadFile(dir/b.txt) never returned: git cat-file is blocked writing what no read takes")
		}
	})
	// An answer, then more than a pipe holds: Close closes the pipe
	// cat-file writes to before it waits, so it exits, and Close doesn't
	// wait on it. The read before it has started every process, so the
	// deadline fails only a Close that never returns.
	t.Run("answer then more", func(t *testing.T) {
		wrapGit(t, `if [ "$1" = cat-file ]; then
`+answer+more+`fi
exec "$GIT" "$@"
`)
		r, err := gitfs.Open(g.Dir, gittest.Env())
		if err != nil {
			t.Fatal(err)
		}
		tree, err := r.Tree(c)
		if err != nil {
			t.Fatal(err)
		}
		if got, err := fs.ReadFile(tree, "a.txt"); err != nil || string(got) != files["a.txt"] {
			t.Fatalf("ReadFile(a.txt) = %q, %v", got, err)
		}
		closed := make(chan error, 1)
		go func() { closed <- r.Close() }()
		select {
		case err := <-closed:
			if err != nil {
				t.Errorf("Close: %v", err)
			}
		case <-time.After(time.Minute):
			t.Fatal("Close never returned: git cat-file is blocked writing what no read takes")
		}
	})
}

// TestWorkTreeAgrees: a clean checkout's symbolic links read in its
// working tree as in its commit's tree: a link is a file of its mode,
// which Open and ReadFile refuse, ReadDir doesn't list into, and ReadLink
// gives the target of, and no path goes through one, to a file or to a
// directory. A top reached through a link is the tree's root all the
// same.
func TestWorkTreeAgrees(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"go.mod": "module x\n", "dir/a.txt": "a\n", "dir/sub/b.txt": "b\n"})
	for link, target := range map[string]string{"link.txt": "go.mod", "dirlink": "dir", "dir/up": ".."} {
		if err := os.Symlink(target, filepath.Join(g.Dir, filepath.FromSlash(link))); err != nil {
			t.Skipf("no symbolic links here: %v", err)
		}
	}
	commit, err := open(t, g.Dir).Tree(g.Commit("links"))
	if err != nil {
		t.Fatal(err)
	}
	work := gitfs.WorkTree(g.Dir)
	// read says what the FS gives for name: its mode type, by Stat and
	// by Lstat, a link's target, its bytes, whether it opens, and a
	// directory's entries, or how each fails.
	read := func(fsys fs.FS, name string) string {
		var b strings.Builder
		if fi, err := fs.Stat(fsys, name); err != nil {
			fmt.Fprintf(&b, "stat: %s; ", failure(err))
		} else {
			fmt.Fprintf(&b, "stat: %v; ", fi.Mode().Type())
		}
		if fi, err := fs.Lstat(fsys, name); err != nil {
			fmt.Fprintf(&b, "lstat: %s; ", failure(err))
		} else {
			fmt.Fprintf(&b, "lstat: %v; ", fi.Mode().Type())
		}
		if target, err := fs.ReadLink(fsys, name); err != nil {
			fmt.Fprintf(&b, "readlink: %s; ", failure(err))
		} else {
			fmt.Fprintf(&b, "readlink: %q; ", target)
		}
		if data, err := fs.ReadFile(fsys, name); err != nil {
			fmt.Fprintf(&b, "read: %s; ", failure(err))
		} else {
			fmt.Fprintf(&b, "read: %q; ", data)
		}
		if f, err := fsys.Open(name); err != nil {
			fmt.Fprintf(&b, "open: %s; ", failure(err))
		} else {
			f.Close()
			b.WriteString("open: ok; ")
		}
		if entries, err := fs.ReadDir(fsys, name); err != nil {
			fmt.Fprintf(&b, "readdir: %s", failure(err))
		} else {
			b.WriteString("readdir:")
			for _, e := range entries {
				fmt.Fprintf(&b, " %s %v,", e.Name(), e.Type())
			}
		}
		return b.String()
	}
	for _, name := range []string{"go.mod", "dir", "dir/a.txt", "dir/sub", "link.txt", "dirlink", "dirlink/a.txt", "dirlink/sub/b.txt", "dir/up", "dir/up/go.mod", "go.mod/x"} {
		if got, want := read(work, name), read(commit, name); got != want {
			t.Errorf("%s: the working tree gives\n%s\nwant the commit's\n%s", name, got, want)
		}
	}
	if got := read(work, "dir"); !strings.Contains(got, "up L---------") {
		t.Errorf("dir: the working tree gives %s, want the link up listed as a link", got)
	}
	if got := read(work, "dir/up"); !strings.Contains(got, `readlink: ".."`) {
		t.Errorf("dir/up: the working tree gives %s, want the link's target", got)
	}
	top := filepath.Join(t.TempDir(), "top")
	if err := os.Symlink(g.Dir, top); err != nil {
		t.Fatal(err)
	}
	for _, name := range []string{".", "go.mod", "dir/a.txt"} {
		if got, want := read(gitfs.WorkTree(top), name), read(work, name); got != want {
			t.Errorf("%s, through a top that is a link: the working tree gives\n%s\nwant what it gives at the top itself\n%s", name, got, want)
		}
	}
}

// TestWorkTreeKnownGaps records where the working tree still reads unlike
// a commit's tree, each a gap of #123. Each check fails once its gap is
// closed, to be removed then.
func TestWorkTreeKnownGaps(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	g.Write(map[string]string{"go.mod": "module x\n"})
	commit, err := open(t, g.Dir).Tree(g.Commit("init"))
	if err != nil {
		t.Fatal(err)
	}
	work := gitfs.WorkTree(g.Dir)

	t.Run("the root's name", func(t *testing.T) {
		// A commit's root is named ".", and the working tree's is named
		// for its top.
		fi, err := fs.Stat(commit, ".")
		if err != nil {
			t.Fatal(err)
		}
		wi, err := fs.Stat(work, ".")
		if err != nil {
			t.Fatal(err)
		}
		if got, want := [2]string{fi.Name(), wi.Name()}, [2]string{".", filepath.Base(g.Dir)}; got != want {
			t.Errorf("the roots of the commit and the working tree are named %q, want %q", got, want)
		}
	})

	t.Run("a named pipe", func(t *testing.T) {
		// A commit has no named pipe. The working tree has one where the
		// disk does, and opening it waits for a writer.
		fifo := filepath.Join(g.Dir, "pipe")
		if err := exec.Command("mkfifo", fifo).Run(); err != nil {
			t.Skipf("no named pipes here: %v", err)
		}
		if _, err := fs.Stat(commit, "pipe"); !errors.Is(err, fs.ErrNotExist) {
			t.Fatalf("the commit's pipe: got %v, want nothing there", err)
		}
		fi, err := fs.Stat(work, "pipe")
		if err != nil || fi.Mode().Type() != fs.ModeNamedPipe {
			t.Errorf("the working tree's pipe: got %v, %v; want a named pipe", fi, err)
		}
		opened := make(chan error, 1)
		go func() {
			f, err := work.Open("pipe")
			if err == nil {
				f.Close()
			}
			opened <- err
		}()
		select {
		case err := <-opened:
			t.Errorf("Open of the pipe returned %v with no writer, want it to wait for one", err)
			return
		case <-time.After(200 * time.Millisecond):
		}
		w, err := os.OpenFile(fifo, os.O_WRONLY, 0)
		if err != nil {
			t.Fatal(err)
		}
		w.Close()
		if err := <-opened; err != nil {
			t.Errorf("Open of the pipe, once it had a writer: %v", err)
		}
	})
}

// failure names how an FS failed: with nothing there, as a symbolic link,
// or otherwise.
func failure(err error) string {
	switch {
	case errors.Is(err, fs.ErrNotExist):
		return "not there"
	case strings.Contains(err.Error(), "symbolic link"):
		return "a symbolic link"
	}
	return "failed"
}
