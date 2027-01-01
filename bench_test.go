package hypercase_test

import (
	"fmt"
	"io/fs"
	"math/rand/v2"
	"os"
	"os/exec"
	"path"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/internal/lang"
	"github.com/sdboyer/hypercase/internal/subtree"
)

// A benchCorpus is a corpus BenchmarkLarge builds: archives archives of
// the corpus type Bench, each with a base input and variants hand-written
// variants, inputs in all, whose hypercases make the output files a large
// corpus's do.
type benchCorpus struct {
	name     string
	archives int
	// variants is how many variants archive i has.
	variants func(i int) int
	// large is whether archive i's base has one output of 1 MB, the size
	// of the largest outputs a large corpus has, such as a syntax tree's
	// dump.
	large func(i int) bool
	// report is whether to time a report over two revisions.
	report bool
}

// benchCorpora are the corpora BenchmarkLarge times, of the sizes a
// realistic large corpus has. One archive's hypercases make about 800 output
// files, its largest archive's now, or about 3,200, once a dimension of
// four values multiplies its hypercases; and 2,000 archives make about 60 each,
// the median, about 120,000 in all.
var benchCorpora = []benchCorpus{
	{name: "archive-800", archives: 1, variants: func(int) int { return 21 }, large: func(int) bool { return true }, report: true},
	{name: "archive-3200", archives: 1, variants: func(int) int { return 85 }, large: func(int) bool { return true }, report: true},
	{name: "corpus-2000", archives: 2000, variants: func(i int) int { return min(i%10/7, 1) ^ 1 }, large: func(i int) bool { return i%500 == 0 }},
}

// BenchmarkLarge times runs of hypercase over each corpus of benchCorpora,
// in a temp dir: a normal run, an update with nothing to change, an update
// that rewrites every output but the inputs and outcome files, and, for
// the corpora that say so, a report over two revisions. Each output file
// that isn't metadata has a size drawn as a large corpus's are: a median
// of about 500 bytes, about 3 KB at the 90th percentile; about 70% of the
// files are the hypercases' inputs and outcome files, of tens of bytes. For a
// corpus of many archives, it times too the reading of every archive's
// packed file in its harness directory, one archive after another, which
// a run makes once, several archives at once. It builds each corpus again for
// each -count, which on a slow disk takes longer than go test's default
// timeout of ten minutes, so run it with -timeout 0:
//
//	go test -run '^$' -bench BenchmarkLarge -timeout 0 .
func BenchmarkLarge(b *testing.B) {
	for _, c := range benchCorpora {
		b.Run(c.name, func(b *testing.B) {
			dir := b.TempDir()
			benchWrite(b, dir, c)
			salt := "a"
			benchSettle(b, dir, salt)
			b.Logf("%d archives, %d output files in packed files", c.archives, benchOutputs(b, dir))
			b.Run("normal", func(b *testing.B) {
				for range b.N {
					benchRun(b, dir, false, salt)
				}
			})
			b.Run("update-noop", func(b *testing.B) {
				for range b.N {
					benchRun(b, dir, true, salt)
				}
			})
			b.Run("update-rewrite", func(b *testing.B) {
				for range b.N {
					salt = map[string]string{"a": "b", "b": "a"}[salt]
					benchRun(b, dir, true, salt)
				}
			})
			if c.archives > 1 {
				b.Run("read-files", func(b *testing.B) {
					for range b.N {
						benchRead(b, dir)
					}
				})
			}
			if !c.report {
				return
			}
			bin := filepath.Join(b.TempDir(), "hypercase")
			if out, err := exec.Command("go", "build", "-o", bin, "./cmd/hypercase").CombinedOutput(); err != nil {
				b.Fatalf("building hypercase: %v\n%s", err, out)
			}
			benchGit(b, dir, "init", "-q")
			benchGit(b, dir, "add", "-A")
			benchGit(b, dir, "commit", "-q", "-m", "a")
			salt = map[string]string{"a": "b", "b": "a"}[salt]
			benchRun(b, dir, true, salt)
			benchGit(b, dir, "add", "-A")
			benchGit(b, dir, "commit", "-q", "-m", "b")
			b.Run("report", func(b *testing.B) {
				for range b.N {
					cmd := exec.Command(bin, "report", "--format", "text", "HEAD~1", "HEAD")
					cmd.Dir = dir
					if out, err := cmd.CombinedOutput(); err != nil {
						b.Fatalf("hypercase report: %v\n%s", err, benchTail(out))
					}
				}
			})
		})
	}
}

// benchWrite writes the corpus c in dir, as a module with its root
// package's test file and the top of a repository.
func benchWrite(b testing.TB, dir string, c benchCorpus) {
	b.Helper()
	files := map[string]string{
		"go.mod":         "module example.com/fixture\n\ngo 1.27\n",
		"corpus_test.go": packageTestFile,
	}
	for i := range c.archives {
		r := rand.New(rand.NewPCG(uint64(i), 0))
		var a strings.Builder
		a.WriteString("A spec of the outputs the benchmark's suites write.\n")
		fmt.Fprintf(&a, "-- in/spec/sizes --\n%s", benchSpec(r, fmt.Sprintf("%d", i), c.large(i)))
		for v := range c.variants(i) {
			fmt.Fprintf(&a, "-- variant/v%d/about --\nAnother spec.\n-- variant/v%d/in/spec/sizes --\n%s", v+1, v+1, benchSpec(r, fmt.Sprintf("%d-%d", i, v+1), false))
		}
		files[fmt.Sprintf("testdata/bench/a%d.txtar", i+1)] = a.String()
	}
	for p, data := range files {
		name := filepath.Join(dir, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(name), 0o755); err != nil {
			b.Fatal(err)
		}
		if err := os.WriteFile(name, []byte(data), 0o644); err != nil {
			b.Fatal(err)
		}
	}
	if err := os.Mkdir(filepath.Join(dir, ".git"), 0o755); err != nil {
		b.Fatal(err)
	}
}

// benchSpec returns an input's spec: its seed, then, for each suite that
// writes an output, a line of the sizes of its outputs. A hypercase writes no
// output in one in five, one in three of four, and two in one in twenty,
// so its inputs and outcome files are about 70% of its files. With large,
// t1's first output is 1 MB.
func benchSpec(r *rand.Rand, seed string, large bool) string {
	var s strings.Builder
	fmt.Fprintf(&s, "seed %s\n", seed)
	for t := range benchTests {
		n := 1
		switch u := r.IntN(20); {
		case u < 4:
			n = 0
		case u == 19:
			n = 2
		}
		if large && t == 0 {
			n = max(n, 1)
		}
		if n == 0 {
			continue
		}
		fmt.Fprintf(&s, "t%d", t+1)
		for k := range n {
			size := benchSize(r)
			if large && t == 0 && k == 0 {
				size = 1 << 20
			}
			fmt.Fprintf(&s, " %d", size)
		}
		s.WriteString("\n")
	}
	return s.String()
}

// benchSize draws an output's size: half from 100 to 800 bytes, two in
// five from 800 bytes to 3 KB, and one in ten from 3 KB to 20 KB.
func benchSize(r *rand.Rand) int {
	switch u := r.IntN(10); {
	case u < 5:
		return 100 + r.IntN(700)
	case u < 9:
		return 800 + r.IntN(2200)
	default:
		return 3000 + r.IntN(17000)
	}
}

// benchSettle runs the update in dir until a normal run after it passes,
// as the first updates write the registry and then the hypercases' files.
func benchSettle(b testing.TB, dir, salt string) {
	b.Helper()
	for range 3 {
		if r := benchExec(dir, true, salt); r.code != 0 {
			continue
		}
		if r := benchExec(dir, false, salt); r.code == 0 {
			return
		}
	}
	b.Fatalf("the corpus doesn't settle:\n%s", benchTail(benchExec(dir, false, salt).out))
}

// benchRun runs the child in dir, as a normal run or an update, with the
// salt given, and fails the benchmark if it fails.
func benchRun(b *testing.B, dir string, update bool, salt string) {
	b.Helper()
	if r := benchExec(dir, update, salt); r.code != 0 {
		b.Fatalf("the run failed:\n%s", benchTail(r.out))
	}
}

// benchExec runs the child in dir with the registration bench, as
// execRaw does, but for its verbose output, which a large corpus's hypercases
// would swell.
func benchExec(dir string, update bool, salt string) rawResult {
	cmd := exec.Command(os.Args[0], "-test.run=^TestCorpus$", "-test.count=1")
	cmd.Dir = dir
	cmd.Env = append(childEnv(), fixtureEnv+"=bench", benchSaltEnv+"="+salt)
	if update {
		cmd.Env = append(cmd.Env, fixtureUpdate+"=1")
	}
	out, err := cmd.CombinedOutput()
	r := rawResult{out: out}
	if e, ok := err.(*exec.ExitError); ok {
		r.code = e.ExitCode()
	} else if err != nil {
		r.code, r.err = -1, err
	}
	return r
}

// benchOutputs counts the output files of the hypercases in dir, the members of
// the packed files the update wrote in the harness directory.
func benchOutputs(b testing.TB, dir string) int {
	b.Helper()
	n := 0
	err := filepath.WalkDir(filepath.Join(dir, "testdata", "hypercase", "go", "_top", "bench"), func(p string, d fs.DirEntry, err error) error {
		if err != nil || d.IsDir() {
			return err
		}
		data, err := os.ReadFile(p)
		if err != nil {
			return err
		}
		ms, err := subtree.Unpack(data)
		n += len(ms)
		return err
	})
	if err != nil {
		b.Fatal(err)
	}
	return n
}

// benchRead reads each archive's packed file in the root package's
// harness directory in dir, as a run does, but one archive after another.
func benchRead(b *testing.B, dir string) {
	b.Helper()
	fsys := os.DirFS(dir)
	harness := "testdata/hypercase/go/_top"
	es, err := os.ReadDir(filepath.Join(dir, filepath.FromSlash(path.Join(harness, "bench"))))
	if err != nil {
		b.Fatal(err)
	}
	for _, e := range es {
		name, _ := subtree.ArchiveOf(e.Name())
		if _, err := subtree.Read(fsys, harness, lang.Go, "bench", name); err != nil {
			b.Fatal(err)
		}
	}
}

// benchGit runs git in dir, as no person's configuration steers it.
func benchGit(b *testing.B, dir string, args ...string) {
	b.Helper()
	cmd := exec.Command("git", append([]string{"-c", "user.name=bench", "-c", "user.email=bench@example.com", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"}, args...)...)
	cmd.Dir = dir
	if out, err := cmd.CombinedOutput(); err != nil {
		b.Fatalf("git %s: %v\n%s", strings.Join(args, " "), err, out)
	}
}

// benchTail is the last lines of a child's output, for a failure.
func benchTail(out []byte) string {
	lines := strings.Split(string(out), "\n")
	return strings.Join(lines[max(0, len(lines)-40):], "\n")
}
