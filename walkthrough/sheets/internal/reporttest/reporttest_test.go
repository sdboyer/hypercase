package reporttest

import (
	"encoding/json"
	"errors"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
)

// toy is a step of the toy, for the tests of what every step shares.
var toy = Step{UpdateVar: "SHEETS_UPDATE_GOLDEN"}

// TestGoEnv: the go env file applies to the go commands the test runs, but
// for its GOFLAGS and the variables goEnv sets. The file, where go env -w
// writes it, sets a module cache's location, which they use, GOFLAGS with
// an overlay, which would build the probe from another source, and a
// GOWORK, GOPROXY and GOTOOLCHAIN, which goEnv's replace. A file that the
// caller's GOENV names elsewhere applies too.
func TestGoEnv(t *testing.T) {
	probe := t.TempDir()
	for name, data := range map[string]string{
		"go.mod":       "module probe\n\ngo 1.27.0\n",
		"main.go":      "package main\n\nfunc main() { println(\"main.go\") }\n",
		"alt/main.txt": "package main\n\nfunc main() { println(\"the overlay\") }\n",
		"overlay.json": `{"Replace": {"main.go": "alt/main.txt"}}`,
	} {
		if err := writeFile(filepath.Join(probe, filepath.FromSlash(name)), []byte(data)); err != nil {
			t.Fatal(err)
		}
	}
	gocmd := func(env []string, args ...string) string {
		t.Helper()
		cmd := exec.Command("go", args...)
		cmd.Dir, cmd.Env = probe, env
		out, err := cmd.Output()
		if err != nil {
			var exit *exec.ExitError
			if errors.As(err, &exit) {
				t.Fatalf("go %s: %v\n%s", strings.Join(args, " "), err, exit.Stderr)
			}
			t.Fatalf("go %s: %v", strings.Join(args, " "), err)
		}
		return strings.TrimSpace(string(out))
	}

	// The file's default location is in the user's config directory, which
	// HOME, XDG_CONFIG_HOME or AppData names, by platform. The build cache
	// stays this process's, which serves the probe's build. The module
	// cache, GOWORK, GOPROXY and GOTOOLCHAIN are left to the file, so only
	// goEnv keeps the file's out of them.
	cache := gocmd(nil, "env", "GOCACHE")
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Setenv("XDG_CONFIG_HOME", filepath.Join(home, "config"))
	t.Setenv("AppData", filepath.Join(home, "AppData"))
	t.Setenv("GOENV", "")
	t.Setenv("GOCACHE", cache)
	for _, k := range []string{"GOMODCACHE", "GOWORK", "GOPROXY", "GOTOOLCHAIN"} {
		t.Setenv(k, "")
	}
	// Telemetry is kept in the same directory, and the first go command
	// there turns it off. Any other go command, run there first, takes the
	// upload token, and starts a process that writes there beside the
	// test's go commands.
	gocmd(nil, "telemetry", "off")
	envFile := gocmd(nil, "env", "GOENV")
	if !strings.HasPrefix(envFile, home+string(filepath.Separator)) {
		t.Fatalf("the go env file is %s, outside the test's HOME, %s", envFile, home)
	}
	modcache := filepath.Join(home, "modcache")
	file := "GOFLAGS=-overlay=overlay.json\nGOMODCACHE=" + modcache + "\n" +
		"GOWORK=" + filepath.Join(home, "go.work") + "\nGOPROXY=https://example.invalid\nGOTOOLCHAIN=path\n"
	if err := writeFile(envFile, []byte(file)); err != nil {
		t.Fatal(err)
	}

	if got := gocmd(toy.goEnv(""), "env", "GOMODCACHE"); got != modcache {
		t.Errorf("the go commands use the module cache %s, not the go env file's, %s", got, modcache)
	}
	if got, want := gocmd(toy.goEnv(""), "env", "GOWORK", "GOPROXY", "GOTOOLCHAIN"), "off\noff\nlocal"; got != want {
		t.Errorf("the go commands' GOWORK, GOPROXY and GOTOOLCHAIN are %q, not goEnv's, %q", got, want)
	}
	cmd := exec.Command("go", "run", ".")
	cmd.Dir = probe
	cmd.Env = toy.goEnv("")
	out, err := cmd.CombinedOutput()
	if err != nil {
		t.Fatalf("go run: %v\n%s", err, out)
	}
	if string(out) != "main.go\n" {
		t.Errorf("the probe built from the go env file's GOFLAGS, and wrote %q", out)
	}

	other := filepath.Join(t.TempDir(), "env")
	otherModcache := filepath.Join(home, "other-modcache")
	if err := writeFile(other, []byte("GOMODCACHE="+otherModcache+"\n")); err != nil {
		t.Fatal(err)
	}
	t.Setenv("GOENV", other)
	if got := gocmd(toy.goEnv(""), "env", "GOMODCACHE"); got != otherModcache {
		t.Errorf("with GOENV=%s, the go commands use the module cache %s, not that file's, %s", other, got, otherModcache)
	}
}

// TestScratchModfile: the go command reads the scratch go.mod's replace of
// hypercase as the path it was given, a space in it included.
func TestScratchModfile(t *testing.T) {
	mod, err := os.ReadFile(filepath.Join("..", "..", "go.mod"))
	if err != nil {
		t.Fatal(err)
	}
	root := filepath.Join(t.TempDir(), "a dir", "hypercase")
	mod, err = scratchModfile(mod, root)
	if err != nil {
		t.Fatal(err)
	}
	modfile := filepath.Join(t.TempDir(), "go.mod")
	if err := os.WriteFile(modfile, mod, 0o644); err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command("go", "mod", "edit", "-json", modfile)
	cmd.Env = toy.goEnv("")
	out, err := cmd.Output()
	if err != nil {
		var exit *exec.ExitError
		if errors.As(err, &exit) {
			t.Fatalf("go mod edit -json: %v\n%s", err, exit.Stderr)
		}
		t.Fatalf("go mod edit -json: %v", err)
	}
	var got struct {
		Replace []struct {
			Old, New struct{ Path, Version string }
		}
	}
	if err := json.Unmarshal(out, &got); err != nil {
		t.Fatal(err)
	}
	if len(got.Replace) != 1 || got.Replace[0].Old.Path != "github.com/sdboyer/hypercase" || got.Replace[0].New.Path != root || got.Replace[0].New.Version != "" {
		t.Errorf("the go command reads the replaces as %+v, not hypercase replaced by %q", got.Replace, root)
	}
}

// TestGitInit: the scratch repository names its objects by SHA-1 where
// git's default is SHA-256.
func TestGitInit(t *testing.T) {
	repo := t.TempDir()
	cmd := exec.Command("git", gitInit...)
	cmd.Dir = repo
	cmd.Env = append(gitEnv(), "GIT_DEFAULT_HASH=sha256")
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git %s: %v\n%s", strings.Join(gitInit, " "), err, out)
	}
	if got := git(t, repo, "rev-parse", "--show-object-format"); got != "sha1\n" {
		t.Errorf("the repository's object print is %q, not sha1", strings.TrimSpace(got))
	}
}

// TestCopyTree: the copy leaves out a temp file of a write and copies the
// rest, and refuses a symlink, whether to a file, to a directory or to
// nothing.
func TestCopyTree(t *testing.T) {
	from, to := t.TempDir(), t.TempDir()
	tmp := filepath.Join("sheet", ".hypercase-tmp-divide.txtar-123")
	if !archive.IsTemp(tmp) {
		t.Fatalf("%s is not the name of a temp file", tmp)
	}
	for _, name := range []string{"hypercase.json", filepath.Join("sheet", "divide.txtar"), tmp} {
		if err := writeFile(filepath.Join(from, name), []byte(name)); err != nil {
			t.Fatal(err)
		}
	}
	if err := copyTree(from, to); err != nil {
		t.Fatal(err)
	}
	got := map[string]string{}
	err := filepath.WalkDir(to, func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		rel, err := filepath.Rel(to, p)
		if err != nil {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		got[rel] = string(data)
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
	want := map[string]string{
		"hypercase.json":                       "hypercase.json",
		filepath.Join("sheet", "divide.txtar"): filepath.Join("sheet", "divide.txtar"),
	}
	if !maps.Equal(got, want) {
		t.Errorf("copied %v, want %v", got, want)
	}

	for _, target := range []string{"divide.txtar", ".", "gone.txtar"} {
		from := t.TempDir()
		if err := writeFile(filepath.Join(from, "sheet", "divide.txtar"), []byte("divide\n")); err != nil {
			t.Fatal(err)
		}
		link := filepath.Join(from, "sheet", "link")
		if err := os.Symlink(target, link); err != nil {
			t.Fatal(err)
		}
		err := copyTree(from, t.TempDir())
		if want := link + " is not a regular file"; err == nil || !strings.HasPrefix(err.Error(), want) {
			t.Errorf("copying a symlink to %s: got %v, want an error that starts %q", target, err, want)
		}
	}
}

// TestEditDelete: an Edit that deletes removes the file it names, or the
// directory and everything below it, and leaves the rest of the module.
func TestEditDelete(t *testing.T) {
	repo := t.TempDir()
	for _, name := range []string{"a/x.txt", "b/c/y.txt", "b/z.txt", "kept.txt"} {
		if err := writeFile(filepath.Join(repo, filepath.FromSlash(name)), []byte(name+"\n")); err != nil {
			t.Fatal(err)
		}
	}
	Edit{Path: "a/x.txt", Delete: true}.apply(t, repo)
	Edit{Path: "b", Delete: true}.apply(t, repo)
	var left []string
	err := filepath.WalkDir(repo, func(p string, d fs.DirEntry, err error) error {
		if err == nil && p != repo {
			rel, _ := filepath.Rel(repo, p)
			left = append(left, filepath.ToSlash(rel))
		}
		return err
	})
	if err != nil {
		t.Fatal(err)
	}
	if want := []string{"a", "kept.txt"}; !slices.Equal(left, want) {
		t.Errorf("the module has %q, want %q", left, want)
	}
}

// TestScratchRepo: Report's scratch repository is a new temp dir, or the
// directory -reporttest.keep names, which it makes, refusing a path that is
// relative or names one that exists, so a second Report can't share it.
func TestScratchRepo(t *testing.T) {
	temp := t.TempDir()
	if got, err := scratchRepo("", func() string { return temp }); err != nil || got != temp {
		t.Errorf("with no keep: got %q, %v; want %q", got, err, temp)
	}
	none := func() string {
		t.Error("made a temp dir, though keep was set")
		return ""
	}
	keep := filepath.Join(t.TempDir(), "repo")
	got, err := scratchRepo(keep, none)
	if err != nil || got != keep {
		t.Fatalf("keeping in %s: got %q, %v; want the directory itself", keep, got, err)
	}
	if fi, err := os.Stat(keep); err != nil || !fi.IsDir() {
		t.Errorf("keeping in %s didn't make the directory: %v", keep, err)
	}
	if _, err := scratchRepo(keep, none); err == nil || !strings.HasPrefix(err.Error(), "-reporttest.keep: ") {
		t.Errorf("keeping in %s a second time: got %v, want an error that it exists", keep, err)
	}
	if _, err := scratchRepo("repo", none); err == nil || err.Error() != "-reporttest.keep is repo, which is not an absolute path" {
		t.Errorf("keeping in a relative path: got %v, want it refused", err)
	}
}

// TestNotes: notes returns each message a test logged, from a file of any
// name, its first line without its indent and the file and line that
// logged it, its further lines indented four spaces, and an empty further
// line empty, whatever the depth of the test that logged it; and none of the result lines, of a test or of the package, nor a line
// that follows a message at its test's indent or less.
func TestNotes(t *testing.T) {
	const out = "--- FAIL: TestCorpus (0.02s)\n" +
		"    evaluate_test.go:66: the registry differs:\n" +
		"          {\n" +
		"        -   \"version\": 14,\n" +
		"        Run the update.\n" +
		"    --- FAIL: TestCorpus/sheet (0.00s)\n" +
		"        --- FAIL: TestCorpus/sheet/loop (0.00s)\n" +
		"            run.go:1284: sheet/loop: A loop.\n" +
		"                evaluate: Evaluates.\n" +
		"                - A1 -> A1: cycle\n" +
		"            run.go:1290: a second message\n" +
		"            step6_test.go:7: a message with an empty line\n" +
		"                \n" +
		"                after it\n" +
		"            not a message's line\n" +
		"FAIL\n" +
		"FAIL\texample.com/sheets/step\t0.024s\n" +
		"FAIL\n"
	const want = "the registry differs:\n" +
		"      {\n" +
		"    -   \"version\": 14,\n" +
		"    Run the update.\n" +
		"sheet/loop: A loop.\n" +
		"    evaluate: Evaluates.\n" +
		"    - A1 -> A1: cycle\n" +
		"a second message\n" +
		"a message with an empty line\n" +
		"\n" +
		"    after it\n"
	if got := string(notes([]byte(out))); got != want {
		t.Errorf("the notes:\n%s\nwant:\n%s", got, want)
	}
	if got := notes([]byte("ok  \texample.com/sheets/step\t0.024s\n")); len(got) != 0 {
		t.Errorf("the notes of a run that passes: %q, want none", got)
	}
}
