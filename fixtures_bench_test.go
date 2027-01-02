package hypercase_test

import (
	"fmt"
	"hash/fnv"
	"io/fs"
	"os"
	"strconv"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/decl"
)

// The benchmark's declarations: benchTests suites over the format
// Bench, each writing the outputs its input's spec names, as
// BenchmarkLarge's archives give them.

// Bench is the type of the format of testdata/bench/, whose archives
// are specs of the outputs the benchmark's suites write.
type Bench struct{ fs.FS }

var benchFormat = decl.Format[Bench]{Dir: "bench", Description: "Specs of the outputs the benchmark's suites write, in in/spec/sizes."}

// benchTests is how many suites the benchmark registers, as a large
// corpus has about that many tests over each archive.
const benchTests = 13

// benchSaltEnv, set, changes what each benchmark suite writes, so an
// update with another value rewrites every output that isn't metadata.
const benchSaltEnv = "HYPERCASE_BENCH_SALT"

var benchRegistrations = map[string]func(){
	"bench": func() {
		decls := []any{project, rootPkg, benchFormat}
		for i := range benchTests {
			decls = append(decls, own(benchSuite(fmt.Sprintf("t%d", i+1))))
		}
		hypercase.Register(decls...)
	},
}

// benchSuite returns a suite that writes, for each line of in/spec/sizes that
// names it, "<suite> <size>...", one output of each size, o1.txt, o2.txt
// and so on. Its bytes follow from the spec's first line, the suite's
// name, the output's number and benchSaltEnv.
func benchSuite(name string) hypercase.Suite[Bench] {
	return hypercase.Suite[Bench]{
		Name:        name,
		Description: "Writes the outputs the input's spec names for it, each of the size the spec gives.",
		Outputs: []decl.Output{{
			Pattern:     "o*.txt",
			Description: "Text of the size the input's spec gives.",
			Inputs: decl.InputsFunc(func(fs.FS, string) ([]decl.Range, error) {
				return []decl.Range{{Path: "spec/sizes"}}, nil
			}),
		}},
		Run: func(t *hypercase.T, in Bench) {
			data, err := fs.ReadFile(in, "spec/sizes")
			if err != nil {
				t.Fatal(err)
			}
			lines := strings.Split(strings.TrimSuffix(string(data), "\n"), "\n")
			for _, line := range lines[1:] {
				fields := strings.Fields(line)
				if len(fields) == 0 || fields[0] != name {
					continue
				}
				for i, f := range fields[1:] {
					size, err := strconv.Atoi(f)
					if err != nil {
						t.Fatal(err)
					}
					file := fmt.Sprintf("o%d.txt", i+1)
					t.WriteFile(file, benchText(lines[0]+" "+name+" "+file+" "+os.Getenv(benchSaltEnv), size))
				}
			}
		},
	}
}

// benchText returns size bytes of lines of hex digits, the last ending
// the text with a newline, which follow from seed.
func benchText(seed string, size int) []byte {
	h := fnv.New64a()
	h.Write([]byte(seed))
	x := h.Sum64() | 1
	const hex = "0123456789abcdef"
	b := make([]byte, size)
	for i := range b {
		if i%64 == 63 || i == size-1 {
			b[i] = '\n'
			continue
		}
		x ^= x << 13
		x ^= x >> 7
		x ^= x << 17
		b[i] = hex[x&15]
	}
	return b
}
