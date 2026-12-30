package hypercase_test

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"golang.org/x/mod/module"
)

// The self-tests run hypercase on fixtures, small archives under
// testdata/fixtures/<fixture>/, which fail on purpose, so only these tests
// open them. Each test copies its fixture to a temp dir and runs this
// package's own test binary there, as a child process. The child registers
// the fixture's declarations, chosen by name through fixtureEnv when the
// package is initialized, and its TestCorpus runs hypercase.Test. So a
// refusal at registration is observed as the child's panic, and a failure as
// the child's test output.
//
// Each test records what it ran and saw as a transcript, compared with
// testdata/transcripts/<test>.txt. HYPERCASE_UPDATE_GOLDEN=1 go test ./...
// rewrites the transcripts.

const (
	fixtureEnv     = "HYPERCASE_SELFTEST"
	reverseEnv     = "HYPERCASE_SELFTEST_REVERSE"
	observeEnv     = "HYPERCASE_SELFTEST_OBSERVE"
	fixtureUpdate  = "FIXTURE_UPDATE_GOLDEN"
	transcriptsVar = "HYPERCASE_UPDATE_GOLDEN"
	// hooksEnv, set to a file's path, has the child record the views its
	// project's Positions receives (recordingViews).
	hooksEnv = "HYPERCASE_SELFTEST_HOOKS"
)

func init() {
	name := os.Getenv(fixtureEnv)
	if name == "" {
		registerCorpus()
		return
	}
	register, ok := registrations[name]
	if !ok {
		register, ok = morphismRegistrations[name]
	}
	if !ok {
		register, ok = rawRegistrations[name]
	}
	if !ok {
		register, ok = perturbationRegistrations[name]
	}
	if !ok {
		register, ok = outcomeRegistrations[name]
	}
	if !ok {
		register, ok = chainRegistrations[name]
	}
	if !ok {
		register, ok = topologyRegistration(name)
	}
	if !ok {
		register, ok = cycleRegistrations[name]
	}
	if !ok {
		register, ok = stripRegistrations[name]
	}
	if !ok {
		register, ok = inputsRegistrations[name]
	}
	if !ok {
		register, ok = hypothesisRegistrations[name]
	}
	if !ok {
		register, ok = crossCheckRegistrations[name]
	}
	if !ok {
		register, ok = layoutRegistrations[name]
	}
	if !ok {
		register, ok = concurrentRegistrations[name]
	}
	if !ok {
		register, ok = subtreeRegistrations[name]
	}
	if !ok {
		register, ok = benchRegistrations[name]
	}
	if !ok {
		register, ok = testingRegistrations[name]
	}
	if !ok {
		panic("selftest: no registration named " + name)
	}
	if p := os.Getenv(hooksEnv); p != "" {
		project = recordingViews(project, p)
	}
	register()
}

// TestCorpus runs hypercase's own corpus, and in a self-test's child, its
// fixture's.
func TestCorpus(t *testing.T) {
	if during, ok := duringTest[os.Getenv(fixtureEnv)]; ok {
		during(t)
	}
	runTest(t)
	if len(runLog) > 0 {
		t.Logf("what ran, in order:\n%s", strings.Join(runLog, "\n"))
	}
}

// sandbox is one self-test's copy of its fixture.
type sandbox struct {
	t          *testing.T
	dir        string
	dirs       []string // the sandbox's paths, as given and with symlinks resolved, longest first
	transcript strings.Builder
}

// newSandbox copies the fixture testdata/fixtures/<fixture> to a temp dir,
// as it is committed, the top of a git repository, as the .git directory
// it makes there makes it. Each fixture is a module of its own, with its
// go.mod and its root package's test file, and the top of a repository,
// with its registries in its testdata/hypercase/, so the copy runs as the
// committed fixture would as a repository of its own, and empty is the
// fixture of nothing else. A fixture of "" is a temp dir with nothing but
// the .git directory, for a sandbox that runs no child.
func newSandbox(t *testing.T, fixture string) *sandbox {
	t.Helper()
	s := &sandbox{t: t, dir: t.TempDir()}
	if err := os.Mkdir(filepath.Join(s.dir, ".git"), 0o755); err != nil {
		t.Fatal(err)
	}
	// A message may name the sandbox by its path with symlinks resolved,
	// as on macOS, whose temp dirs are under /var, a link to /private/var.
	// The longer path is replaced first, so no part of it is left behind.
	real, err := filepath.EvalSymlinks(s.dir)
	if err != nil {
		t.Fatal(err)
	}
	s.dirs = []string{s.dir}
	if real != s.dir {
		s.dirs = append(s.dirs, real)
	}
	slices.SortFunc(s.dirs, func(a, b string) int { return len(b) - len(a) })
	if fixture == "" {
		return s
	}
	src := filepath.Join("testdata", "fixtures", fixture)
	err = filepath.WalkDir(src, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(src, p)
		dst := filepath.Join(s.dir, rel)
		if d.IsDir() {
			return os.MkdirAll(dst, 0o755)
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		return os.WriteFile(dst, data, 0o644)
	})
	if err != nil {
		t.Fatal(err)
	}
	return s
}

// packageTestFile marks a fixture's directory as a package with tests. The
// child is this package's test binary, so the file is never compiled.
const packageTestFile = "package fixture\n"

// result is what one child run left.
type result struct {
	out  string // the child's output, normalized
	code int    // its exit code
}

func (r result) ok() bool { return r.code == 0 }

// run runs the child in the package directory pkg, relative to the
// sandbox, with the named registration, as a normal run or an update.
func (s *sandbox) run(pkg, registration string, update bool, args ...string) result {
	s.t.Helper()
	var env []string
	if update {
		env = []string{fixtureUpdate + "=1"}
	}
	return s.runEnv(pkg, registration, env, args...)
}

// runEnv runs the child with extra environment variables.
func (s *sandbox) runEnv(pkg, registration string, extra []string, args ...string) result {
	s.t.Helper()
	r := s.exec(pkg, registration, extra, args...)
	s.record(pkg, registration, extra, args, r)
	return r
}

// parallel runs several children at once, as go test ./... runs packages,
// and records them in the order given.
func (s *sandbox) parallel(runs ...childRun) []result {
	s.t.Helper()
	results := s.execParallel(runs...)
	s.recordAll(runs, results)
	return results
}

// execParallel runs several children at once, and records nothing.
func (s *sandbox) execParallel(runs ...childRun) []result {
	results := make([]result, len(runs))
	done := make(chan struct{})
	for i, c := range runs {
		go func() {
			defer func() { done <- struct{}{} }()
			results[i] = s.exec(c.pkg, c.registration, c.env())
		}()
	}
	for range runs {
		<-done
	}
	return results
}

// recordAll records the children of a parallel run, in the order given.
func (s *sandbox) recordAll(runs []childRun, results []result) {
	for i, c := range runs {
		s.record(c.pkg, c.registration, c.env(), nil, results[i])
	}
}

// A childRun is one child of a parallel run.
type childRun struct {
	pkg, registration string
	update            bool
}

func (c childRun) env() []string {
	if c.update {
		return []string{fixtureUpdate + "=1"}
	}
	return nil
}

// exec runs the child, and returns its normalized output and exit code.
// It only reports a failure to start it, so it can run on any goroutine.
func (s *sandbox) exec(pkg, registration string, extra []string, args ...string) result {
	r := s.execRaw(pkg, registration, extra, args...)
	return result{out: s.shown(r), code: r.code}
}

// A rawResult is what one child run left: its output as the child wrote
// it, its exit code, and what kept it from starting, if anything did.
type rawResult struct {
	out  []byte
	code int
	err  error
}

func (r rawResult) ok() bool { return r.code == 0 }

// shown is a child's output, normalized, as exec gives it.
func (s *sandbox) shown(r rawResult) string {
	out := s.normalize(r.out)
	if r.err != nil {
		out += fmt.Sprintf("running the child: %v\n", r.err)
	}
	return out
}

// childEnv is this process's environment for a child, less what would
// steer it: the self-tests' and the updates' variables, GOFLAGS and PWD.
func childEnv() []string {
	var env []string
	for _, kv := range os.Environ() {
		k, _, _ := strings.Cut(kv, "=")
		if k != fixtureEnv && k != reverseEnv && k != observeEnv && k != hooksEnv && k != fixtureUpdate && k != transcriptsVar && k != "GOFLAGS" && k != "PWD" {
			env = append(env, kv)
		}
	}
	return env
}

// execRaw runs the child, as exec does, and returns what it left, its
// output as the child wrote it, for a caller that shows it only on a
// failure.
func (s *sandbox) execRaw(pkg, registration string, extra []string, args ...string) rawResult {
	return runRaw(s.childCmd(pkg, registration, extra, args...))
}

// childCmd is the command that runs the child, as execRaw runs it.
func (s *sandbox) childCmd(pkg, registration string, extra []string, args ...string) *exec.Cmd {
	cmd := exec.Command(os.Args[0], append([]string{"-test.run=^TestCorpus$", "-test.v", "-test.count=1"}, args...)...)
	cmd.Dir = filepath.Join(s.dir, pkg)
	env := childEnv()
	env = append(env, fixtureEnv+"="+registration)
	env = append(env, extra...)
	cmd.Env = env
	return cmd
}

// runRaw runs a child's command, and returns what it left.
func runRaw(cmd *exec.Cmd) rawResult {
	out, err := cmd.CombinedOutput()
	r := rawResult{out: out}
	var exit *exec.ExitError
	if errors.As(err, &exit) {
		r.code = exit.ExitCode()
	} else if err != nil {
		r.code, r.err = -1, err
	}
	return r
}

// runByTest runs the child as run does, and records its output by test,
// as byTest gives it: the output of a package that runs its inputs at
// once.
func (s *sandbox) runByTest(registration string, update bool, args ...string) result {
	s.t.Helper()
	var env []string
	if update {
		env = []string{fixtureUpdate + "=1"}
	}
	r := s.execByTest(registration, env, args...)
	s.record("", registration, env, args, r)
	return r
}

// execByTest runs the child in the sandbox's root as exec does, and
// returns its output by test, as byTest gives it. It records nothing.
func (s *sandbox) execByTest(registration string, extra []string, args ...string) result {
	r := s.execRaw("", registration, extra, args...)
	out := s.byTest(r.out)
	if r.err != nil {
		out += fmt.Sprintf("running the child: %v\n", r.err)
	}
	return result{out: out, code: r.code}
}

var (
	framingLine = regexp.MustCompile(`^=== (?:RUN|PAUSE|CONT|NAME) +(.+)$`)
	resultLine  = regexp.MustCompile(`^((?:    )*)--- (PASS|FAIL|SKIP): (.+?)(?: \(\d+\.\d+s\))?$`)
)

// byTest is a child's output with each message under the test that gave
// it, so it is the same however the runs of its tests interleave, as where
// a package runs its inputs at once. go test -v names the test whose
// messages follow in a line of its own, === RUN, PAUSE, CONT or NAME, which
// normalize drops. byTest gives the messages of each test that gave any,
// under the line === NAME  <test>, the tests in the order of their names,
// by the names' parts between slashes, and each test's messages in the
// order it gave them; then the tree of results, each test's subtests in the
// order of their names, as go test -v gives the tree in the order they
// ended; then the lines after the tree. Each part is as normalize leaves
// it.
func (s *sandbox) byTest(out []byte) string {
	text := string(out)
	for _, dir := range s.dirs {
		text = strings.ReplaceAll(text, dir, "$SANDBOX")
	}
	type node struct {
		line, name string
		subtests   []*node
	}
	var tree node
	var open []*node // the nodes of the tree last given at each depth
	messages := map[string]*strings.Builder{}
	var tests []string
	var after strings.Builder
	current := ""
	for _, line := range strings.SplitAfter(text, "\n") {
		if line == "" {
			continue
		}
		bare := strings.TrimSuffix(line, "\n")
		if m := framingLine.FindStringSubmatch(bare); m != nil && len(open) == 0 {
			current = m[1]
			continue
		}
		if m := resultLine.FindStringSubmatch(bare); m != nil {
			depth := len(m[1]) / 4
			if depth > len(open) {
				s.t.Fatalf("the child's tree of results skips a level at %q", bare)
			}
			n := &node{line: "--- " + m[2] + ": " + m[3] + "\n", name: m[3]}
			parent := &tree
			if depth > 0 {
				parent = open[depth-1]
			}
			parent.subtests = append(parent.subtests, n)
			open = append(open[:depth], n)
			continue
		}
		if len(open) > 0 {
			after.WriteString(line)
			continue
		}
		b, ok := messages[current]
		if !ok {
			b = &strings.Builder{}
			messages[current] = b
			tests = append(tests, current)
		}
		b.WriteString(line)
	}
	byName := func(a, b string) int { return slices.Compare(strings.Split(a, "/"), strings.Split(b, "/")) }
	slices.SortFunc(tests, byName)
	var b strings.Builder
	for _, name := range tests {
		if name != "" {
			fmt.Fprintf(&b, "=== NAME  %s\n", name)
		}
		b.WriteString(s.normalize([]byte(messages[name].String())))
	}
	var write func(n *node, depth int)
	write = func(n *node, depth int) {
		slices.SortFunc(n.subtests, func(x, y *node) int { return byName(x.name, y.name) })
		for _, sub := range n.subtests {
			b.WriteString(strings.Repeat("    ", depth) + sub.line)
			write(sub, depth+1)
		}
	}
	write(&tree, 0)
	b.WriteString(s.normalize([]byte(after.String())))
	return b.String()
}

func (s *sandbox) record(pkg, registration string, extra, args []string, r result) {
	cmdline := strings.Join(append(slices.Clone(extra), "go test"), " ")
	if pkg != "" && pkg != "." {
		cmdline += " ./" + pkg
	}
	for _, a := range args {
		cmdline += " -" + strings.TrimPrefix(a, "-test.")
	}
	fmt.Fprintf(&s.transcript, "$ %s  # %s\n%s", cmdline, registration, r.out)
	if r.code != 0 {
		fmt.Fprintf(&s.transcript, "[exit %d]\n", r.code)
	}
}

func (s *sandbox) normal(registration string, args ...string) result {
	s.t.Helper()
	return s.run("", registration, false, args...)
}

func (s *sandbox) update(registration string, args ...string) result {
	s.t.Helper()
	return s.run("", registration, true, args...)
}

var (
	runLine    = regexp.MustCompile(`^=== (RUN|PAUSE|CONT|NAME)`)
	timing     = regexp.MustCompile(` \(\d+\.\d+s\)`)
	location   = regexp.MustCompile(`^(\s*)[\w.-]+\.go:\d+: `)
	stackStart = "stack of the panic:"
)

func (s *sandbox) normalize(out []byte) string {
	text := string(out)
	for _, dir := range s.dirs {
		text = strings.ReplaceAll(text, dir, "$SANDBOX")
	}
	if i := strings.Index(text, "\n\ngoroutine "); i >= 0 && strings.Contains(text[:i], "panic: ") {
		// A panic the framework didn't recover: its stack holds addresses.
		text = text[:i+1] + "[stack]\n"
	}
	var b strings.Builder
	skipIndent := -1
	for _, line := range strings.SplitAfter(text, "\n") {
		if line == "" {
			continue
		}
		if runLine.MatchString(line) || strings.HasPrefix(line, "coverage:") {
			continue
		}
		line = timing.ReplaceAllString(line, "")
		line = location.ReplaceAllString(line, "$1")
		ind := len(line) - len(strings.TrimLeft(line, " "))
		if skipIndent >= 0 {
			if ind > skipIndent {
				continue
			}
			skipIndent = -1
		}
		if strings.TrimSpace(line) == stackStart {
			b.WriteString(strings.Repeat(" ", ind) + stackStart + " [stack]\n")
			skipIndent = ind
			continue
		}
		b.WriteString(line)
	}
	return b.String()
}

func (s *sandbox) path(rel string) string { return filepath.Join(s.dir, filepath.FromSlash(rel)) }

// read returns a file in the sandbox, or a member of a packed file, by
// its location, as subtree.SplitMember splits it.
func (s *sandbox) read(rel string) []byte {
	s.t.Helper()
	if data, ok := s.member(rel); ok {
		return data
	}
	data, err := os.ReadFile(s.path(rel))
	if err != nil {
		s.t.Fatal(err)
	}
	return data
}

// member returns the bytes of the member of a packed file at rel, by its
// location, as subtree.SplitMember splits it, and reports whether rel is
// a member's location. It fails the test where the packed file has no
// such member.
func (s *sandbox) member(rel string) ([]byte, bool) {
	s.t.Helper()
	file, name, ok := subtree.SplitMember(rel)
	if !ok {
		return nil, false
	}
	data, found := s.packed(file)[name]
	if !found {
		s.t.Fatalf("%s has no member %s", file, name)
	}
	return data, true
}

// packed returns the members of the packed file at rel, by name, or none
// where it isn't there.
func (s *sandbox) packed(rel string) map[string][]byte {
	s.t.Helper()
	data, err := os.ReadFile(s.path(rel))
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	} else if err != nil {
		s.t.Fatal(err)
	}
	ms, err := subtree.Unpack(data)
	if err != nil {
		s.t.Fatalf("%s: %v", rel, err)
	}
	members := map[string][]byte{}
	for _, m := range ms {
		members[m.Name] = m.Data
	}
	return members
}

// setMember sets the member at loc, a location as subtree.SplitMember
// splits it, to data in its packed file in a snapshot.
func (s *sandbox) setMember(files map[string][]byte, loc string, data []byte) {
	s.t.Helper()
	file, name, ok := subtree.SplitMember(loc)
	if !ok {
		s.t.Fatalf("%s is no member of a packed file", loc)
	}
	ms, err := subtree.Unpack(files[file])
	if err != nil {
		s.t.Fatalf("%s: %v", file, err)
	}
	members := map[string][]byte{name: data}
	for _, m := range ms {
		if m.Name != name {
			members[m.Name] = m.Data
		}
	}
	if files[file], err = subtree.Pack(members); err != nil {
		s.t.Fatal(err)
	}
}

// write writes a file in the sandbox, or a member of a packed file, by its
// location, as subtree.SplitMember splits it, as a person's edit, and
// notes it.
func (s *sandbox) write(rel string, data []byte, why string) {
	s.t.Helper()
	if file, name, ok := subtree.SplitMember(rel); ok {
		if err := subtree.Rewrite(s.path(file), func(m map[string][]byte) { m[name] = data }); err != nil {
			s.t.Fatal(err)
		}
	} else {
		if err := os.MkdirAll(filepath.Dir(s.path(rel)), 0o755); err != nil {
			s.t.Fatal(err)
		}
		if err := os.WriteFile(s.path(rel), data, 0o644); err != nil {
			s.t.Fatal(err)
		}
	}
	fmt.Fprintf(&s.transcript, "$ edit %s  # %s\n", rel, why)
}

// cat records a file in the transcript.
func (s *sandbox) cat(rel string) {
	s.t.Helper()
	fmt.Fprintf(&s.transcript, "$ cat %s\n%s", rel, s.read(rel))
}

// remove removes a file in the sandbox, or a member of a packed file, by
// its location, as subtree.SplitMember splits it, as a person's edit, and
// notes it.
func (s *sandbox) remove(rel, why string) {
	s.t.Helper()
	if file, name, ok := subtree.SplitMember(rel); ok {
		if _, found := s.packed(file)[name]; !found {
			s.t.Fatalf("%s has no member %s", file, name)
		}
		if err := subtree.Rewrite(s.path(file), func(m map[string][]byte) { delete(m, name) }); err != nil {
			s.t.Fatal(err)
		}
	} else if err := os.Remove(s.path(rel)); err != nil {
		s.t.Fatal(err)
	}
	fmt.Fprintf(&s.transcript, "$ rm %s  # %s\n", rel, why)
}

// exists reports whether a file is in the sandbox, or a member of a packed
// file, by its location, as subtree.SplitMember splits it.
func (s *sandbox) exists(rel string) bool {
	s.t.Helper()
	if file, name, ok := subtree.SplitMember(rel); ok {
		_, found := s.packed(file)[name]
		return found
	}
	_, err := os.Stat(s.path(rel))
	return err == nil
}

// A sandboxHarness is a harness directory of the sandbox: its slash path
// from the sandbox's top, and its language.
type sandboxHarness struct{ dir, lang string }

// harnessDirs returns the harness directories of the sandbox, in order.
func (s *sandbox) harnessDirs() []sandboxHarness {
	s.t.Helper()
	var hs []sandboxHarness
	langs, err := os.ReadDir(s.path(introot.Registries))
	if errors.Is(err, fs.ErrNotExist) {
		return nil
	} else if err != nil {
		s.t.Fatal(err)
	}
	for _, l := range langs {
		entries, err := os.ReadDir(s.path(path.Join(introot.Registries, l.Name())))
		if err != nil {
			continue
		}
		for _, e := range entries {
			if e.IsDir() {
				hs = append(hs, sandboxHarness{path.Join(introot.Registries, l.Name(), e.Name()), l.Name()})
			}
		}
	}
	return hs
}

// mergedFrom returns the archive at rel merged with the members of its
// packed file in every harness directory of the sandbox, under the names an
// archive's grammar gives them, as a run reads its input, and the harness
// directory each update-written section's file is in.
func (s *sandbox) mergedFrom(rel string) (*archive.Archive, map[string]sandboxHarness) {
	s.t.Helper()
	a := archive.Parse(s.read(rel))
	corpus, name := path.Base(path.Dir(rel)), strings.TrimSuffix(path.Base(rel), ".txtar")
	from := map[string]sandboxHarness{}
	var files [][]archive.Section
	for _, h := range s.harnessDirs() {
		f, err := subtree.Read(os.DirFS(s.dir), h.dir, h.lang, corpus, name)
		if err != nil {
			s.t.Fatal(err)
		}
		for _, sec := range f.Sections {
			from[sec.Name] = h
		}
		files = append(files, f.Sections)
	}
	m, err := subtree.Merge(a, files...)
	if err != nil {
		s.t.Fatalf("merging %s: %v", rel, err)
	}
	return m, from
}

// merged returns the archive at rel merged with the members of its packed
// file in every harness directory of the sandbox, as mergedFrom does.
func (s *sandbox) merged(rel string) *archive.Archive {
	s.t.Helper()
	a, _ := s.mergedFrom(rel)
	return a
}

// ownerOf returns the harness directory of the sandbox whose registry
// says its package's update writes the file of m, an update-written
// section of an archive of the corpus, or the root package's of m's
// language where none does.
func (s *sandbox) ownerOf(corpus string, m archive.Member) sandboxHarness {
	s.t.Helper()
	l := m.Input().Lang()
	if m.Top() == archive.Out || m.Top() == archive.Via {
		l = m.Test().Lang()
	}
	for _, h := range s.harnessDirs() {
		data, err := os.ReadFile(s.path(path.Join(h.dir, introot.RegistryFile)))
		if err != nil || h.lang != l {
			continue
		}
		g, err := registry.Parse(data)
		if err != nil {
			continue
		}
		switch m.Top() {
		case archive.Out, archive.Via:
			for _, su := range g.Suites {
				if su.Name == m.Test().Name() {
					return h
				}
			}
			for _, c := range g.Morphisms {
				if c.Owned && c.Name == m.Test().Name() {
					return h
				}
			}
		default:
			for _, ty := range g.Types {
				for _, tr := range ty.Perturbations {
					if ty.Dir == corpus && tr.Owned && tr.Name == m.Input().Name() {
						return h
					}
				}
			}
		}
	}
	return sandboxHarness{registry.DirOf(l, introot.TopDir()), l}
}

// snapshot returns every file of the sandbox's work tree, by slash path:
// every file in the sandbox but those in its .git directory, which are
// git's, and no files of the work tree.
func (s *sandbox) snapshot() map[string][]byte {
	s.t.Helper()
	files := map[string][]byte{}
	git := filepath.Join(s.dir, introot.GitEntry)
	err := filepath.WalkDir(s.dir, func(p string, d fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if d.IsDir() {
			if p == git {
				return fs.SkipDir
			}
			return nil
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		rel, _ := filepath.Rel(s.dir, p)
		files[filepath.ToSlash(rel)] = data
		return nil
	})
	if err != nil {
		s.t.Fatal(err)
	}
	return files
}

// unchanged checks the sandbox's work tree has the files of a snapshot,
// and no others.
func (s *sandbox) unchanged(before map[string][]byte) {
	s.t.Helper()
	after := s.snapshot()
	for _, p := range slices.Sorted(maps.Keys(before)) {
		data := before[p]
		if got, ok := after[p]; !ok {
			s.t.Errorf("%s was removed", p)
		} else if !bytes.Equal(got, data) {
			s.t.Errorf("%s changed (-before +after):\n%s", p, diff.Lines(data, got))
		}
	}
	for _, p := range slices.Sorted(maps.Keys(after)) {
		if _, ok := before[p]; !ok {
			s.t.Errorf("%s was created", p)
		}
	}
}

// TestSnapshotLeavesOutGit: a snapshot is of the sandbox's work tree, so
// a file written in the sandbox's .git changes none. The file is the lock
// of git's maintenance, which on CI's runners a walk of .git listed after
// a commit, and found gone when it read it.
func TestSnapshotLeavesOutGit(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "")
	s.write("a.txt", []byte("a\n"), "a file of the work tree")
	before := s.snapshot()
	if got := before["a.txt"]; !bytes.Equal(got, []byte("a\n")) {
		t.Errorf("the snapshot has a.txt as %q, want %q", got, "a\n")
	}
	s.write(".git/objects/maintenance.lock", nil, "the lock of git's maintenance, in .git")
	s.unchanged(before)
}

// note records a line in the transcript.
func (s *sandbox) note(format string, args ...any) {
	fmt.Fprintf(&s.transcript, "# "+format+"\n", args...)
}

// passes and fails check a run's result.
func (s *sandbox) passes(r result) {
	s.t.Helper()
	if !r.ok() {
		s.t.Errorf("the run failed, and should pass:\n%s", r.out)
	}
}

func (s *sandbox) fails(r result, want ...string) {
	s.t.Helper()
	if r.ok() {
		s.t.Errorf("the run passed, and should fail:\n%s", r.out)
	}
	s.contains(r, want...)
}

// contains checks a run's output holds each string. Lines are compared
// with their leading spaces removed, since go test indents a message's
// lines after the first.
func (s *sandbox) contains(r result, want ...string) {
	s.t.Helper()
	for _, w := range want {
		if !strings.Contains(flat(r.out), flat(w)) {
			s.t.Errorf("the output doesn't hold %q:\n%s", w, r.out)
		}
	}
}

func (s *sandbox) lacks(r result, unwanted ...string) {
	s.t.Helper()
	for _, w := range unwanted {
		if strings.Contains(flat(r.out), flat(w)) {
			s.t.Errorf("the output holds %q, and shouldn't:\n%s", w, r.out)
		}
	}
}

func flat(s string) string {
	lines := strings.Split(s, "\n")
	for i, l := range lines {
		lines[i] = strings.TrimLeft(l, " ")
	}
	return strings.Join(lines, "\n")
}

// same checks a file's bytes are what they were.
func (s *sandbox) same(rel string, before []byte) {
	s.t.Helper()
	if got := s.read(rel); !bytes.Equal(got, before) {
		s.t.Errorf("%s changed (-before +after):\n%s", rel, diff.Lines(before, got))
	}
}

// done compares the transcript with its golden. The golden is named from
// the test, and a module zip can't hold a file whose path
// module.CheckFilePath refuses, so a test whose golden would be one fails
// before the golden is read or written.
func (s *sandbox) done() {
	s.t.Helper()
	rel := path.Join("testdata", "transcripts", strings.ReplaceAll(s.t.Name(), "/", "-")+".txt")
	if err := module.CheckFilePath(rel); err != nil {
		s.t.Fatalf("%s can't be in a module zip: %v.\nA transcript is named from its test: rename the subtest, %s.", rel, ruleError(err), s.t.Name())
	}
	golden := filepath.FromSlash(rel)
	got := []byte(s.transcript.String())
	if os.Getenv(transcriptsVar) == "1" {
		if err := os.MkdirAll(filepath.Dir(golden), 0o755); err != nil {
			s.t.Fatal(err)
		}
		if err := os.WriteFile(golden, got, 0o644); err != nil {
			s.t.Fatal(err)
		}
		return
	}
	want, err := os.ReadFile(golden)
	if err != nil {
		s.t.Fatalf("%v\nRun %s=1 go test ./... to write the transcript, and read it.", err, transcriptsVar)
	}
	if !bytes.Equal(got, want) {
		s.t.Errorf("%s differs (-golden +got):\n%s\nIf the change is intended, run %s=1 go test ./... and read the diff.", golden, diff.Lines(want, got), transcriptsVar)
	}
}

// catInput records in the transcript the archive at rel, then each file
// of its directory in each harness directory of the sandbox, in path
// order: the archive's hand-written sections, and what the updates wrote
// for its cases.
func (s *sandbox) catInput(rel string) {
	s.t.Helper()
	s.cat(rel)
	for _, p := range s.harnessFilesOf(rel) {
		s.cat(p)
	}
}
