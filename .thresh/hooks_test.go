package thresh

import (
	"bytes"
	"encoding/json"
	"maps"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"

	"go.yaml.in/yaml/v3"
)

// seamPaths returns the paths of each seam thresh.yaml declares, by name.
func seamPaths(t *testing.T) map[string][]string {
	t.Helper()
	data, err := os.ReadFile("thresh.yaml")
	if err != nil {
		t.Fatal(err)
	}
	var file struct {
		Seams map[string]struct {
			Paths []string `yaml:"paths"`
		} `yaml:"seams"`
	}
	if err := yaml.Unmarshal(data, &file); err != nil {
		t.Fatal(err)
	}
	if len(file.Seams) == 0 {
		t.Fatal("thresh.yaml declares no seams")
	}
	paths := map[string][]string{}
	for name, s := range file.Seams {
		paths[name] = s.Paths
	}
	return paths
}

// TestSeamPaths: every path a seam names matches a file of the repository.
// Thresh matches a seam's paths against the files a change touches, and says
// nothing of a path that matches no file, so without this test a seam whose
// file moved would never tap again, and no check would fail.
func TestSeamPaths(t *testing.T) {
	t.Parallel()
	seams := seamPaths(t)
	for _, name := range slices.Sorted(maps.Keys(seams)) {
		for _, p := range seams[name] {
			m, err := filepath.Glob(filepath.Join("..", filepath.FromSlash(p)))
			if err != nil {
				t.Errorf("seam %s: path %s: %v", name, p, err)
			} else if len(m) == 0 {
				t.Errorf("seam %s names %s, which matches no file", name, p)
			}
		}
	}
}

// TestSeamsCover: the archive and view-model seams cover the files whose
// facts they are about, in both languages. The archive seam covers every
// source file of the archive package, since the grammar's names are declared
// across them. The view-model seam covers every file that writes JSON the
// page reads: each Go file of the view whose types carry json tags, and each
// Rust file of the view that uses serde's Serialize.
func TestSeamsCover(t *testing.T) {
	t.Parallel()
	seams := seamPaths(t)
	for _, c := range []struct {
		seam, dir, ext, test string
		has                  string // what a file must say to be covered; "" for every file
	}{
		{"archive", "archive", ".go", "_test.go", ""},
		{"archive", "rust/crates/hypercase/src/archive", ".rs", "_test.rs", ""},
		{"view-model", "internal/view", ".go", "_test.go", `json:"`},
		{"view-model", "rust/crates/hypercase/src/internal/view", ".rs", "_test.rs", "Serialize"},
	} {
		var found int
		err := filepath.WalkDir(filepath.Join("..", c.dir), func(path string, d os.DirEntry, err error) error {
			if err != nil {
				return err
			}
			name := d.Name()
			if d.IsDir() || !strings.HasSuffix(name, c.ext) || strings.HasSuffix(name, c.test) {
				return nil
			}
			if c.has != "" {
				data, err := os.ReadFile(path)
				if err != nil {
					return err
				}
				if !bytes.Contains(data, []byte(c.has)) {
					return nil
				}
			}
			found++
			rel, err := filepath.Rel("..", path)
			if err != nil {
				return err
			}
			rel = filepath.ToSlash(rel)
			if !slices.ContainsFunc(seams[c.seam], func(p string) bool {
				ok, _ := filepath.Match(p, rel)
				return ok
			}) {
				t.Errorf("seam %s doesn't cover %s", c.seam, rel)
			}
			return nil
		})
		if err != nil {
			t.Fatal(err)
		}
		if found == 0 {
			t.Errorf("%s has no file for seam %s to cover, so this test checks nothing there", c.dir, c.seam)
		}
	}
}

// The seams file of the repositories the hook tests make: one seam, kernel,
// whose one file is a.go.
const testSeams = `seams:
  kernel:
    kind: shared-kernel
    purpose: "a test's seam"
    paths: [a.go]
`

// What a.go says: as committed, after an edit to a comment only, and after
// an edit to its code. tapLine is what a tap about the code edit says.
const (
	committed   = "package a\n\nvar A = 1\n"
	commentOnly = "package a\n\n// A is one.\nvar A = 1\n"
	codeEdit    = "package a\n\nvar A = 2\n"
	tapLine     = "[shared-kernel: kernel] a.go"
)

// git runs git in dir, with an identity of its own and no signing, so the
// user's configuration changes no commit.
func git(t *testing.T, dir string, args ...string) {
	t.Helper()
	cmd := exec.Command("git", append([]string{
		"-c", "user.name=test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false",
	}, args...)...)
	cmd.Dir = dir
	if out, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, out)
	}
}

func write(t *testing.T, path, data string) {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, []byte(data), 0o644); err != nil {
		t.Fatal(err)
	}
}

// tempDir is t.TempDir with its symbolic links resolved, as the hooks see a
// session's working directory.
func tempDir(t *testing.T) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	return dir
}

// seamRepo makes a git repository whose first commit has a.go, and whose
// second adds a .thresh/ with testSeams and this module's go.mod and go.sum,
// so that its thresh is the one this module names.
func seamRepo(t *testing.T) string {
	t.Helper()
	dir := tempDir(t)
	git(t, dir, "init", "-q")
	write(t, filepath.Join(dir, "a.go"), committed)
	git(t, dir, "add", "a.go")
	git(t, dir, "commit", "-q", "-m", "a")
	for _, f := range []string{"go.mod", "go.sum"} {
		data, err := os.ReadFile(f)
		if err != nil {
			t.Fatal(err)
		}
		write(t, filepath.Join(dir, ".thresh", f), string(data))
	}
	write(t, filepath.Join(dir, ".thresh", "thresh.yaml"), testSeams)
	git(t, dir, "add", ".thresh")
	git(t, dir, "commit", "-q", "-m", "seams")
	return dir
}

// hookEnv is the environment the hooks run in: the test's, with a tap log
// of the test's own.
func hookEnv(t *testing.T) []string {
	return append(os.Environ(), "THRESH_LOG="+filepath.Join(t.TempDir(), "taps.jsonl"))
}

// hook runs the script of hooks/ of the given name, given input as Claude
// Code gives it, and returns what it printed. A script that fails, or that
// writes to stderr, fails the test.
func hook(t *testing.T, env []string, script string, input map[string]any) string {
	t.Helper()
	in, err := json.Marshal(input)
	if err != nil {
		t.Fatal(err)
	}
	path, err := filepath.Abs(filepath.Join("hooks", script))
	if err != nil {
		t.Fatal(err)
	}
	cmd := exec.Command(path)
	cmd.Stdin = bytes.NewReader(in)
	cmd.Env = env
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	out, err := cmd.Output()
	if err != nil {
		t.Fatalf("%s: %v\n%s", script, err, &stderr)
	}
	if stderr.Len() > 0 {
		t.Errorf("%s wrote to stderr:\n%s", script, &stderr)
	}
	return string(out)
}

// stop runs the Stop hook as a session working in cwd, and returns the
// message it printed, or "" where it printed nothing.
func stop(t *testing.T, env []string, cwd string, active bool) string {
	t.Helper()
	out := hook(t, env, "run-thresh.sh", map[string]any{
		"hook_event_name": "Stop", "session_id": "s", "transcript_path": "", "cwd": cwd, "stop_hook_active": active,
	})
	if out == "" {
		return ""
	}
	var v struct {
		SystemMessage string `json:"systemMessage"`
	}
	if err := json.Unmarshal([]byte(out), &v); err != nil || v.SystemMessage == "" {
		t.Fatalf("the Stop hook printed no systemMessage: %v\n%s", err, out)
	}
	return v.SystemMessage
}

// deliver runs the deliver hook for the event, as the session working in
// cwd, and returns the context it gave, or "" where it printed nothing.
func deliver(t *testing.T, env []string, event, session, cwd string) string {
	t.Helper()
	in := map[string]any{"hook_event_name": event, "transcript_path": "", "cwd": cwd}
	if session != "" {
		in["session_id"] = session
	}
	out := hook(t, env, "thresh-deliver.sh", in)
	if out == "" {
		return ""
	}
	var v struct {
		HookSpecificOutput struct {
			HookEventName     string `json:"hookEventName"`
			AdditionalContext string `json:"additionalContext"`
		} `json:"hookSpecificOutput"`
	}
	if err := json.Unmarshal([]byte(out), &v); err != nil || v.HookSpecificOutput.AdditionalContext == "" {
		t.Fatalf("the deliver hook printed no additionalContext: %v\n%s", err, out)
	}
	if v.HookSpecificOutput.HookEventName != event {
		t.Errorf("the deliver hook's hookEventName is %q, for the event %q", v.HookSpecificOutput.HookEventName, event)
	}
	return v.HookSpecificOutput.AdditionalContext
}

// checkMessage fails the test where got lacks want, or, where want is "",
// where got is not empty.
func checkMessage(t *testing.T, got, want string) {
	t.Helper()
	switch {
	case want == "" && got != "":
		t.Errorf("want no message, got:\n%s", got)
	case !strings.Contains(got, want):
		t.Errorf("want a message with %q, got:\n%s", want, got)
	}
}

// TestStopHook: the Stop hook taps about a code edit to a seam's file, from
// anywhere in the checkout, and says nothing of a clean tree, an edit to a
// comment only, or a continuation. It says so where thresh can't run.
func TestStopHook(t *testing.T) {
	t.Parallel()
	for _, c := range []struct {
		name   string
		seams  string // the seams file, where it isn't testSeams
		a      string // what a.go says when the hook runs
		sub    bool   // the session works in a subdirectory of the checkout
		active bool   // the turn is a Stop hook's continuation
		want   string // what the message says; "" for no message
	}{
		{name: "a clean tree", a: committed},
		{name: "a comment-only edit", a: commentOnly},
		{name: "a code edit", a: codeEdit, want: tapLine},
		{name: "a code edit, from a subdirectory", a: codeEdit, sub: true, want: tapLine},
		{name: "a code edit, in a continuation", a: codeEdit, active: true},
		{name: "an invalid seams file", seams: "seams:\n  kernel:\n    kind: no-such-kind\n", a: codeEdit, want: "thresh could not run"},
	} {
		t.Run(c.name, func(t *testing.T) {
			t.Parallel()
			repo := seamRepo(t)
			if c.seams != "" {
				write(t, filepath.Join(repo, ".thresh", "thresh.yaml"), c.seams)
			}
			write(t, filepath.Join(repo, "a.go"), c.a)
			cwd := repo
			if c.sub {
				cwd = filepath.Join(repo, "sub")
				if err := os.Mkdir(cwd, 0o755); err != nil {
					t.Fatal(err)
				}
			}
			checkMessage(t, stop(t, hookEnv(t), cwd, c.active), c.want)
		})
	}
}

// TestDeliverHook: the deliver hook gives a session each tap once, for the
// event it runs for, and gives nothing without a session.
func TestDeliverHook(t *testing.T) {
	t.Parallel()
	repo := seamRepo(t)
	write(t, filepath.Join(repo, "a.go"), codeEdit)
	env := hookEnv(t)
	checkMessage(t, deliver(t, env, "PostToolUse", "", repo), "")
	checkMessage(t, deliver(t, env, "PostToolUse", "s", repo), tapLine)
	checkMessage(t, deliver(t, env, "UserPromptSubmit", "s", repo), "")
	checkMessage(t, deliver(t, env, "UserPromptSubmit", "s2", repo), tapLine)
}

// TestHooksWorktree: the hooks check the checkout the session works in. A
// worktree inside the repository is a checkout of its own, whose own seams
// apply, and one whose commit has no .thresh/ declares none, though the
// checkout it sits in has an edit that taps.
func TestHooksWorktree(t *testing.T) {
	t.Parallel()
	repo := seamRepo(t)
	write(t, filepath.Join(repo, "a.go"), codeEdit)
	seams := filepath.Join(repo, "wt", "seams")
	none := filepath.Join(repo, "wt", "none")
	git(t, repo, "worktree", "add", "-q", "--detach", seams, "HEAD")
	git(t, repo, "worktree", "add", "-q", "--detach", none, "HEAD~1")
	env := hookEnv(t)
	checkMessage(t, stop(t, env, repo, false), tapLine)
	checkMessage(t, stop(t, env, seams, false), "")
	write(t, filepath.Join(seams, "a.go"), codeEdit)
	checkMessage(t, stop(t, env, seams, false), tapLine)
	write(t, filepath.Join(none, "a.go"), codeEdit)
	checkMessage(t, stop(t, env, none, false), "")
	checkMessage(t, deliver(t, env, "PostToolUse", "s", none), "")
}

// TestHooksNoSeams: where the session works in no checkout, or in one
// without .thresh/, the hooks print nothing.
func TestHooksNoSeams(t *testing.T) {
	t.Parallel()
	plain := tempDir(t)
	bare := tempDir(t)
	git(t, bare, "init", "-q")
	write(t, filepath.Join(bare, "a.go"), committed)
	git(t, bare, "add", "a.go")
	git(t, bare, "commit", "-q", "-m", "a")
	write(t, filepath.Join(bare, "a.go"), codeEdit)
	env := hookEnv(t)
	for _, cwd := range []string{plain, bare} {
		checkMessage(t, stop(t, env, cwd, false), "")
		checkMessage(t, deliver(t, env, "PostToolUse", "s", cwd), "")
	}
}

// TestStopHookDownloads: the go command's own output as it downloads thresh,
// on a clone's first run, is no message. The go command downloads into a
// module cache of the test's own, from a proxy that is the test's module
// cache's downloads, so it needs no network.
func TestStopHookDownloads(t *testing.T) {
	t.Parallel()
	goCmd := func(args ...string) string {
		cmd := exec.Command("go", args...)
		cmd.Env = append(os.Environ(), "GOWORK=off")
		out, err := cmd.CombinedOutput()
		if err != nil {
			t.Fatalf("go %s: %v\n%s", strings.Join(args, " "), err, out)
		}
		return strings.TrimSpace(string(out))
	}
	goCmd("mod", "download", "github.com/sdboyer/thresh")
	proxy := filepath.Join(goCmd("env", "GOMODCACHE"), "cache", "download")
	repo := seamRepo(t)
	env := append(hookEnv(t),
		"GOMODCACHE="+t.TempDir(), "GOFLAGS=-modcacherw",
		"GOPROXY=file://"+filepath.ToSlash(proxy), "GOSUMDB=off")
	checkMessage(t, stop(t, env, repo, false), "")
}

// pathOf makes a directory of links to the named programs, as found on the
// test's PATH, for a PATH that has those programs and no others.
func pathOf(t *testing.T, programs ...string) string {
	t.Helper()
	bin := t.TempDir()
	for _, p := range programs {
		path, err := exec.LookPath(p)
		if err != nil {
			t.Fatal(err)
		}
		if err := os.Symlink(path, filepath.Join(bin, p)); err != nil {
			t.Fatal(err)
		}
	}
	return bin
}

// TestHooksNoGo: without go on PATH, the Stop hook says thresh could not be
// built, at each Stop, and the deliver hook leaves that to the Stop hook.
func TestHooksNoGo(t *testing.T) {
	t.Parallel()
	repo := seamRepo(t)
	write(t, filepath.Join(repo, "a.go"), codeEdit)
	env := append(hookEnv(t), "PATH="+pathOf(t, "bash", "jq", "mktemp", "rm"))
	checkMessage(t, stop(t, env, repo, false), "thresh could not be built")
	checkMessage(t, deliver(t, env, "PostToolUse", "s", repo), "")
}

// TestHooksNoJq: without jq on PATH, the Stop hook says so, and the deliver
// hook leaves that to the Stop hook.
func TestHooksNoJq(t *testing.T) {
	t.Parallel()
	repo := seamRepo(t)
	write(t, filepath.Join(repo, "a.go"), codeEdit)
	env := append(hookEnv(t), "PATH="+pathOf(t, "bash"))
	checkMessage(t, stop(t, env, repo, false), "need jq, which is not on PATH")
	checkMessage(t, deliver(t, env, "PostToolUse", "s", repo), "")
}
