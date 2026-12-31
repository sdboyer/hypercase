package main

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io/fs"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/internal/conflict"
	"github.com/sdboyer/hypercase/internal/diff"
	"github.com/sdboyer/hypercase/internal/gittest"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/hypercase/internal/root"
	pubroot "github.com/sdboyer/hypercase/root"
	"github.com/sdboyer/hypercase/snapshot"
)

// The sections fixture: a module at the top of its repository, whose
// corpus root is its root, with the archive loop of the corpus sheet, as a
// person writes it, and the members of its packed files, as the updates
// of the Go root package and of the Rust package r write them: the cases
// of evaluate in each language, a hand-written variant's, extra, the
// variant of the perturbation looped, and the decline of the perturbation
// emptied. The base's Go error.txt has no final newline, looped's has a
// line shaped like a txtar marker, and the base's Rust error.txt has a
// byte that isn't UTF-8, none of which txtar can carry.

const sectionsArchive = `A1 and B1 refer to each other.
-- in/sheet/A1 --
=B1
-- in/sheet/B1 --
=A1
-- flaws --
circular
-- gaps --
evaluate/go Names each cell of the cycle once. Waits on sheets#7.
variant/* evaluate/go Names each cell of the cycle once. Waits on sheets#7.
perturbation/looped/go evaluate/go Names the cell that refers to itself. Waits on sheets#8.
-- variant/extra/about --
C1 is a number no formula refers to, so the cycle is the same.
-- variant/extra/in/sheet/C1 --
4
`

// sectionsFiles returns the fixture's files, each member of a packed file
// by its location, as write takes it.
func sectionsFiles() map[string]string {
	rustType := registry.TypeName{Spelling: "corpus::Sheet", Path: "corpus::Sheet"}
	goType := registry.TypeName{Spelling: "m.Sheet", Path: "example.com/m.Sheet"}
	const sheetDesc = "A spreadsheet: one file per cell under in/sheet/, holding a number or a formula."
	evaluate := func(typ registry.TypeName) registry.Suite {
		return registry.Suite{Name: "evaluate", Description: "Evaluates every cell of the sheet.", Consumes: typ, Corpora: []string{"sheet"},
			Paths: []registry.Path{{Corpus: "sheet"}}, Probe: new(false),
			Outputs: []registry.Output{{Pattern: "error.txt", Description: "The cells of the cycle the sheet has, if any.", Inputs: registry.InputsNone}}}
	}
	goReg := registry.Registry{
		Update: mUpdate, RootPackage: true,
		Flaws: []registry.Flaw{{Name: "circular", Description: "A loop."}},
		Types: []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: goType, Perturbations: []registry.Perturbation{
			{Name: "emptied", Description: "Removes every formula but A1's.", Owned: true},
			{Name: "looped", Description: "Makes A1 refer to itself, and removes B1.", Gives: []string{"circular"}, Owned: true},
		}}},
		Suites: []registry.Suite{evaluate(goType)},
	}
	rustReg := registry.Registry{
		Update: registry.Update{Dir: root.TopDir(), Command: "M_UPDATE_GOLDEN=1 cargo test --workspace"}, RootPackage: true,
		CorpusRoot: dirAt("."), TestFiles: []string{"tests/[^.]*.rs"},
		Types:  []registry.Type{{Dir: "sheet", Description: sheetDesc, Type: rustType}},
		Suites: []registry.Suite{evaluate(rustType)},
	}
	goFile := registry.DirOf("go", dirAt(".")) + "/sheet/loop.hypercase/"
	rustFile := registry.DirOf("rust", dirAt("r")) + "/sheet/loop.hypercase/"
	return map[string]string{
		"go.mod":                                              "module example.com/m\n\ngo 1.27\n",
		"m_test.go":                                           "package m\n",
		"r/tests/corpus.rs":                                   "// A rust harness.\n",
		regPath("."):                                          regIn(".", goReg),
		registry.PathOf("rust", dirAt("r")):                   string(rustReg.Marshal()),
		"testdata/sheet/loop.txtar":                           sectionsArchive,
		goFile + "out/evaluate/outcome":                       "failed\n",
		goFile + "out/evaluate/failure":                       "evaluate failed: cycle: A1 -> B1 -> A1\n",
		goFile + "out/evaluate/error.txt":                     "cycle: A1 -> B1 -> A1",
		goFile + "variant/extra/out/evaluate/outcome":         "failed\n",
		goFile + "variant/extra/out/evaluate/failure":         "evaluate failed: cycle: A1 -> B1 -> A1\n",
		goFile + "perturbation/looped/in/sheet/A1":            "=A1\n",
		goFile + "perturbation/looped/delete":                 "sheet/B1\n",
		goFile + "perturbation/looped/out/evaluate/outcome":   "failed\n",
		goFile + "perturbation/looped/out/evaluate/error.txt": "cycle: A1 -> A1\n-- sheet/A1 --\n=A1\n",
		goFile + "perturbation/emptied/declined":              "the base states circular, which emptied neither gives nor keeps\n",
		rustFile + "out/evaluate/outcome":                     "failed\n",
		rustFile + "out/evaluate/error.txt":                   "cycle: A1 \xff B1\n",
	}
}

// TestSections: sections --json writes the archive's comment and every
// section of the archive merged with its packed files, in the merged
// archive's order, each section's bytes as text where they are UTF-8 and
// in base64, which base64 true records, where they aren't, as the golden
// records, and the JSON reads back as the comment and the sections
// snapshot.ReadMerged reads, byte for byte. A comment that isn't UTF-8 it
// writes in base64, which commentBase64 true records. Without --json, it
// writes the sections' names, a line each. Run in the archive's
// directory, with the archive's path from there, it writes the same.
func TestSections(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	write(t, g, sectionsFiles())
	out := ok(t, g, "", "sections", "--json", "testdata/sheet/loop.txtar")
	golden(t, "sections.json", out)

	var got struct {
		Comment       string           `json:"comment"`
		CommentBase64 bool             `json:"commentBase64"`
		Sections      []map[string]any `json:"sections"`
	}
	if err := json.Unmarshal([]byte(out), &got); err != nil {
		t.Fatal(err)
	}
	var read []archive.Section
	for _, s := range got.Sections {
		name, _ := s["name"].(string)
		data, isText := s["data"].(string)
		switch b64, _ := s["base64"].(bool); {
		case !isText || len(s) != 2 && !(len(s) == 3 && b64):
			t.Errorf("the section %s is %v, and has its name, its data and, where the data is base64, base64 true, alone", name, s)
		case b64:
			bytes, err := base64.StdEncoding.DecodeString(data)
			if err != nil {
				t.Fatal(err)
			}
			read = append(read, archive.Section{Name: name, Data: bytes})
		default:
			read = append(read, archive.Section{Name: name, Data: []byte(data)})
		}
	}
	c, err := pubroot.Find(g.Dir, ".")
	if err != nil {
		t.Fatal(err)
	}
	a, err := snapshot.ReadMerged(c, filepath.Join(g.Dir, "testdata", "sheet", "loop.txtar"))
	if err != nil {
		t.Fatal(err)
	}
	if got, want := quoted(read), quoted(a.Sections); got != want {
		t.Errorf("the JSON reads back as:\n%s\nand snapshot.ReadMerged reads:\n%s", got, want)
	}
	if got.Comment != string(a.Comment) || got.CommentBase64 {
		t.Errorf("the JSON's comment is %q, base64 %v, and snapshot.ReadMerged reads the comment %q", got.Comment, got.CommentBase64, a.Comment)
	}
	for _, name := range []string{"out/evaluate/go/error.txt", "out/evaluate/rust/error.txt", "perturbation/looped/go/out/evaluate/go/error.txt", "perturbation/emptied/go/declined"} {
		if _, ok := a.Section(name); !ok {
			t.Errorf("the merged archive has no section %s", name)
		}
	}

	var names strings.Builder
	for _, s := range a.Sections {
		names.WriteString(s.Name + "\n")
	}
	if got := ok(t, g, "", "sections", "testdata/sheet/loop.txtar"); got != names.String() {
		t.Errorf("sections without --json writes (-want +got):\n%s", diff.Lines([]byte(names.String()), []byte(got)))
	}
	if got := ok(t, g, "testdata/sheet", "sections", "--json", "loop.txtar"); got != out {
		t.Errorf("sections run in the archive's directory writes (-want +got):\n%s", diff.Lines([]byte(out), []byte(got)))
	}

	const comment = "A1 and B1 refer to each other \xff.\n"
	write(t, g, map[string]string{"testdata/sheet/loop.txtar": comment + strings.SplitN(sectionsArchive, "\n", 2)[1]})
	got.Comment, got.CommentBase64 = "", false
	if err := json.Unmarshal([]byte(ok(t, g, "", "sections", "--json", "testdata/sheet/loop.txtar")), &got); err != nil {
		t.Fatal(err)
	}
	if want := base64.StdEncoding.EncodeToString([]byte(comment)); got.Comment != want || !got.CommentBase64 {
		t.Errorf("of a comment that isn't UTF-8, the JSON's comment is %q, base64 %v, want %q, base64 true", got.Comment, got.CommentBase64, want)
	}
}

// TestSectionsRustAlone: sections reads an archive of a repository with no
// go.mod, whose registries are Rust's alone, as a Rust project's are: it
// writes the archive's sections merged with the Rust package's members.
func TestSectionsRustAlone(t *testing.T) {
	t.Parallel()
	g := gittest.New(t)
	files := sectionsFiles()
	for p := range files {
		if p == "go.mod" || p == "m_test.go" || strings.HasPrefix(p, registry.DirOf("go", dirAt("."))+"/") {
			delete(files, p)
		}
	}
	write(t, g, files)
	const want = "in/sheet/A1\nin/sheet/B1\nflaws\ngaps\nout/evaluate/rust/error.txt\nout/evaluate/rust/outcome\nvariant/extra/about\nvariant/extra/in/sheet/C1\n"
	if got := ok(t, g, "", "sections", "testdata/sheet/loop.txtar"); got != want {
		t.Errorf("sections writes (-want +got):\n%s", diff.Lines([]byte(want), []byte(got)))
	}
}

// TestSectionsRefuses: sections exits 2 for a usage error, and 1, writing
// nothing on stdout, where it reads no merged archive, with the message
// snapshot.ReadMerged gives, each path named from the current directory
// and the corpus root by its path from the repository's top, wherever
// sections runs: a path that is no archive of a corpus root, a registry
// the run refuses, a packed file with git's conflict markers, a member no
// update writes, a corpus no registry declares, read from the corpus root
// and from below it, a corpus root in no git repository, which it names by
// its path on disk, and one no registry names, where it leaves no lock
// file; an archive or a corpus's directory that is a symbolic link, and a
// directory in the archive's place, in the run's words; and a corpus root
// that isn't the module's whose testdata/ is a symbolic link, dangling or
// not, in the run's words, where it leaves no lock file where the link
// links to, and one with no testdata/, which has no archive to read.
func TestSectionsRefuses(t *testing.T) {
	t.Parallel()
	const usage = "usage: hypercase sections [--json] <archive>\n"
	cobraUsage := usageOf(t, []string{"sections"})
	// other is a corpus root that isn't the module's, with its registry,
	// and its archive in other.real/, where its testdata/ links to.
	other := map[string]string{
		regPath("other"): regIn("other", registry.Registry{Update: mUpdate, RootPackage: true, Types: []registry.Type{{
			Dir: "sheet", Description: "A spreadsheet.",
			Type: registry.TypeName{Spelling: "other.Sheet", Path: "example.com/m/other.Sheet"},
		}}}),
		"other/other_test.go":         "package other\n",
		"other.real/sheet/loop.txtar": sectionsArchive,
	}
	const linkedTestdata = "hypercase sections: other/testdata is a symbolic link, and a corpus root's testdata/ is a directory that holds none.\nRemove it, or replace it with a copy of what it names, if it names anything.\n"
	for _, tt := range []struct {
		name  string
		files map[string]string // added to the fixture's
		drop  string            // the prefix of the fixture's files left out
		noGit bool              // the repository's .git removed
		// setup changes the repository at dir before the command runs.
		setup func(t *testing.T, dir string)
		// noLock is a lock file, relative to the repository, that the
		// refusal leaves missing.
		noLock string
		dir    string
		args   []string
		code   int
		want   string
	}{
		{name: "no archive", args: []string{"sections"}, code: 2, want: "hypercase sections takes one archive, and was given 0.\n" + usage},
		{name: "two archives", args: []string{"sections", "a.txtar", "b.txtar"}, code: 2, want: "hypercase sections takes one archive, and was given 2.\n" + usage},
		{name: "an empty path", args: []string{"sections", ""}, code: 2, want: "hypercase sections: the archive's path is empty.\n" + usage},
		{name: "json twice", args: []string{"sections", "--json", "--json", "x.txtar"}, code: 2, want: "hypercase sections: --json is given twice, and each flag may be given once\n" + cobraUsage},
		{name: "no archive's path", args: []string{"sections", "loop.txtar"}, code: 1, want: "hypercase sections: loop.txtar: it is not under the corpus root's testdata/, where a corpus's archives are, so no run reads it as an input.\nName an archive of the corpus root, testdata/<corpus>/<archive>.txtar under it.\n"},
		{
			name:  "a stale registry",
			files: map[string]string{regPath("gone"): regIn(".", registry.Registry{Update: mUpdate})},
			dir:   "testdata/sheet",
			args:  []string{"sections", "loop.txtar"},
			code:  1,
			want:  "hypercase sections: ../hypercase/go/gone/registry.json is a registry, and its test file patterns, [^._]*_test.go, match no regular file, or link to one, in its package's directory, so no test compares it with what the package registers.\nDelete its harness directory, ../hypercase/go/gone/, or restore its package's tests.\n",
		},
		{
			name:  "a packed file with git's conflict markers",
			files: map[string]string{registry.DirOf("rust", dirAt("r")) + "/sheet/loop.hypercase": "== out/evaluate/outcome 7 ==\n<<<<<<< HEAD\nfailed\n=======\npassed\n>>>>>>> main\n\n"},
			drop:  registry.DirOf("rust", dirAt("r")) + "/sheet/loop.hypercase/",
			args:  []string{"sections", "testdata/sheet/loop.txtar"},
			code:  1,
			want:  "hypercase sections: reading the files of testdata/sheet/loop.txtar in the harness directories: testdata/hypercase/rust/r/sheet/loop.hypercase has git's conflict markers at byte 29. " + conflict.Procedure + "\n",
		},
		{
			name:  "a corpus no registry declares",
			files: map[string]string{"testdata/notes/loop.txtar": sectionsArchive},
			args:  []string{"sections", "testdata/notes/loop.txtar"},
			code:  1,
			want:  "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of testdata/notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n",
		},
		{
			name:  "a corpus no registry declares, read from below the corpus root",
			files: map[string]string{"testdata/notes/loop.txtar": sectionsArchive},
			dir:   "testdata/sheet",
			args:  []string{"sections", "../notes/loop.txtar"},
			code:  1,
			want:  "hypercase sections: no registry of the corpus root . declares the directory testdata/notes/, as a corpus type's directory or the corpus of a suite over the raw input, so no update writes the files of ../notes/loop.txtar.\nName an archive of a corpus that a package of the corpus root registers.\n",
		},
		{
			name:  "a member no update writes",
			files: map[string]string{registry.DirOf("go", dirAt(".")) + "/sheet/loop.hypercase/out/format/outcome": "passed\n"},
			dir:   "testdata/sheet",
			args:  []string{"sections", "loop.txtar"},
			code:  1,
			want:  "hypercase sections: ../hypercase/go/_top/sheet/loop.hypercase/out/format/outcome is a member no update writes, by what the registries say.\nDelete it, or run hypercase strip, which removes it.\n",
		},
		{
			name:   "a corpus root no registry names",
			files:  map[string]string{"other/testdata/sheet/loop.txtar": sectionsArchive},
			args:   []string{"sections", "other/testdata/sheet/loop.txtar"},
			code:   1,
			noLock: "other/testdata/.hypercase.lock",
			want:   "hypercase sections: no registry names the corpus root other as its corpus root, so no update writes the files of other/testdata/sheet/loop.txtar.\nRun the update of each package whose tests read the archive: it writes the package's registry, then the archive's files.\n",
		},
		{
			name: "an archive that is a symbolic link",
			setup: func(t *testing.T, dir string) {
				rename(t, filepath.Join(dir, "testdata/sheet/loop.txtar"), filepath.Join(dir, "loop.real"))
				symlink(t, "../../loop.real", filepath.Join(dir, "testdata/sheet/loop.txtar"))
			},
			args: []string{"sections", "testdata/sheet/loop.txtar"},
			code: 1,
			want: "hypercase sections: testdata/ holds no symbolic links: testdata/sheet/loop.txtar is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n",
		},
		{
			name: "a corpus's directory that is a symbolic link",
			setup: func(t *testing.T, dir string) {
				rename(t, filepath.Join(dir, "testdata/sheet"), filepath.Join(dir, "sheet.real"))
				symlink(t, "../sheet.real", filepath.Join(dir, "testdata/sheet"))
			},
			args: []string{"sections", "testdata/sheet/loop.txtar"},
			code: 1,
			want: "hypercase sections: testdata/ holds no symbolic links: testdata/sheet is one.\nRemove it, or replace it with a copy of what it names, if it names anything.\n",
		},
		{
			name: "a directory in the archive's place",
			setup: func(t *testing.T, dir string) {
				p := filepath.Join(dir, "testdata/sheet/loop.txtar")
				if err := os.Remove(p); err != nil {
					t.Fatal(err)
				}
				if err := os.Mkdir(p, 0o755); err != nil {
					t.Fatal(err)
				}
			},
			args: []string{"sections", "testdata/sheet/loop.txtar"},
			code: 1,
			want: "hypercase sections: testdata/sheet/loop.txtar is no archive a run reads: it is a directory, and an archive is a regular file directly in its corpus's directory.\nMove it out of the corpus's directory, or delete it.\n",
		},
		{
			name:   "a corpus root whose testdata/ is a symbolic link",
			files:  other,
			setup:  func(t *testing.T, dir string) { symlink(t, "../other.real", filepath.Join(dir, "other/testdata")) },
			args:   []string{"sections", "other/testdata/sheet/loop.txtar"},
			code:   1,
			noLock: "other.real/.hypercase.lock",
			want:   linkedTestdata,
		},
		{
			name:   "a corpus root whose testdata/ is a dangling symbolic link",
			files:  other,
			setup:  func(t *testing.T, dir string) { symlink(t, "../other.gone", filepath.Join(dir, "other/testdata")) },
			args:   []string{"sections", "other/testdata/sheet/loop.txtar"},
			code:   1,
			noLock: "other.gone/.hypercase.lock",
			want:   linkedTestdata,
		},
		{
			name:   "a corpus root with no testdata/",
			files:  other,
			args:   []string{"sections", "other/testdata/sheet/loop.txtar"},
			code:   1,
			noLock: "other/testdata/.hypercase.lock",
			want:   "hypercase sections: reading other/testdata/sheet/loop.txtar: no such file or directory.\nName an archive that exists, and that can be read.\n",
		},
		{
			name:  "a corpus root in no git repository",
			noGit: true,
			dir:   "testdata/sheet",
			args:  []string{"sections", "loop.txtar"},
			code:  1,
			want:  "hypercase sections: the corpus root $DIR has no registry: no directory, from $DIR upward, has a .git, so it is in no git repository, and a repository's registries are at its top, so no update writes the files of loop.txtar.\nRead the archive in a git checkout of its repository.\n",
		},
	} {
		t.Run(tt.name, func(t *testing.T) {
			t.Parallel()
			g := gittest.New(t)
			files := sectionsFiles()
			for p := range files {
				if tt.drop != "" && strings.HasPrefix(p, tt.drop) {
					delete(files, p)
				}
			}
			for p, data := range tt.files {
				files[p] = data
			}
			write(t, g, files)
			if tt.noGit {
				if err := os.RemoveAll(filepath.Join(g.Dir, ".git")); err != nil {
					t.Fatal(err)
				}
				gittest.InNoRepo(t, g.Dir)
			}
			if tt.setup != nil {
				tt.setup(t, g.Dir)
			}
			r := hypercase(t, g, tt.dir, tt.args...)
			want := strings.ReplaceAll(tt.want, "$DIR", g.Dir)
			if r.code != tt.code || r.stdout != "" || r.stderr != want {
				t.Errorf("hypercase %s: exit %d, stdout %q, stderr (-want +got):\n%s", strings.Join(tt.args, " "), r.code, r.stdout, diff.Lines([]byte(want), []byte(r.stderr)))
			}
			if tt.noLock != "" {
				if _, err := os.Lstat(filepath.Join(g.Dir, filepath.FromSlash(tt.noLock))); !errors.Is(err, fs.ErrNotExist) {
					t.Errorf("hypercase %s leaves the lock file %s: %v", strings.Join(tt.args, " "), tt.noLock, err)
				}
			}
		})
	}
}

// rename renames the file at from to to, failing the test where it can't.
func rename(t *testing.T, from, to string) {
	t.Helper()
	if err := os.Rename(from, to); err != nil {
		t.Fatal(err)
	}
}

// symlink makes name a symbolic link to target, failing the test where it
// can't.
func symlink(t *testing.T, target, name string) {
	t.Helper()
	if err := os.Symlink(target, name); err != nil {
		t.Fatal(err)
	}
}

// quoted is each section's name and bytes, quoted, a line each.
func quoted(ss []archive.Section) string {
	var b strings.Builder
	for _, s := range ss {
		fmt.Fprintf(&b, "%s %q\n", s.Name, s.Data)
	}
	return b.String()
}
