// Package snapshot provides the primitives a project's own command uses
// to make an input from real files, and to work on an input's files:
// serialize trees of files as an archive's in/ sections, write a new
// archive, load its input back through its corpus type, extract an input
// view to a directory, rewrite an archive's in/ sections, and read an
// archive merged with what updates wrote for it, as the run reads it, with
// the hypercases its gaps mark. What it writes reads back as the runner reads
// it.
//
// Which real files make a good input is the project's to say, so the
// command that takes them is the project's, and so is the update command
// it prints, which fills a new archive's outputs. The command finds the
// corpus root it passes them with root.Find, as a run finds it.
//
// Create and RewriteInputs write in/ sections, which no update writes,
// so each refuses while the project's update variable is set. Serialize,
// Load, Extract, ReadMerged and Marks write no archive.
//
// The package doesn't import testing, so a project's command can import
// it.
package snapshot

import (
	"bytes"
	"errors"
	"fmt"
	"io/fs"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/hooks"
	"github.com/sdboyer/hypercase/internal/hypercases"
	"github.com/sdboyer/hypercase/internal/registry"
	introot "github.com/sdboyer/hypercase/internal/root"
	"github.com/sdboyer/hypercase/internal/subtree"
	"github.com/sdboyer/hypercase/internal/walk"
	"github.com/sdboyer/hypercase/root"
)

// Serialize turns each tree's files into the sections in/<tree>/<path>,
// with each file's bytes exactly as read, through the walk
// [archive.TreeSections]. The sections are sorted by name, so the same
// trees always serialize to the same bytes.
//
// A tree's name is one path element, not params, which is reserved, and
// one an archive's section names can hold, so no newline. Each
// tree holds at least one file. What the walk refuses, an empty directory,
// a file that isn't regular or one that wouldn't read back as written,
// fails Serialize, and so does an error reading any path. Each failure
// names the tree and the path, and returns no sections. The project's
// command filters out what it doesn't take before it calls Serialize.
func Serialize(trees map[string]fs.FS) ([]archive.Section, error) {
	if len(trees) == 0 {
		return nil, errors.New("there are no trees to serialize, and an input holds at least one.\nPass the input's trees, by name.")
	}
	var ss []archive.Section
	for _, name := range slices.Sorted(maps.Keys(trees)) {
		if err := checkTree(name); err != nil {
			return nil, err
		}
		if trees[name] == nil {
			return nil, fmt.Errorf("the tree %s is nil.\nPass the tree's files as an fs.FS.", name)
		}
		got, err := archive.TreeSections(treeDir(name), trees[name])
		if err != nil {
			at := ""
			var te *archive.TreeError
			if errors.As(err, &te) {
				at, err = ", at "+te.Path, te.Err
			}
			return nil, fmt.Errorf("the tree %s%s: %v.\nFix the file, or leave it out of the tree: the project's command chooses which files make the input.", name, at, err)
		}
		if len(got) == 0 {
			return nil, fmt.Errorf("the tree %s holds no files, and an archive holds a tree only as its files.\nGive the tree its files, or leave it out.", name)
		}
		ss = append(ss, got...)
	}
	slices.SortFunc(ss, func(a, b archive.Section) int { return strings.Compare(a.Name, b.Name) })
	return ss, nil
}

// checkTree checks a tree's name: one path element, not params, and one
// a section's name holds. Every section of the tree is named
// in/<name>/<path>, so the name holds where in/<name>/ does.
func checkTree(name string) error {
	switch {
	case name == "." || !fs.ValidPath(name) || strings.Contains(name, "/"):
		return fmt.Errorf("the tree name %q isn't one path element: a tree is the directory under in/ that holds it, such as sheet for in/sheet/.\nName the tree with one element.", name)
	case name == archive.ParamsTree:
		return errors.New("the tree name params is reserved: a test's parameters are fixed in Go, or derived from the archive's name, and an archive carries none.\nName the tree otherwise.")
	}
	if err := archive.HoldsName(treeDir(name)); err != nil {
		return fmt.Errorf("the tree name %q can't be held in an archive, in the names of its sections: %v.\nName the tree otherwise.", name, err)
	}
	return nil
}

// treeDir is what the names of the base's sections of a tree's files start
// with: in/<name>/.
func treeDir(name string) string { return archive.InputID{}.InDir() + name + "/" }

// baseInput reports whether a section is one of the base's in/.
func baseInput(m archive.Member) bool { return m.Input().IsBase() && m.Top() == archive.In }

// notDuringUpdate refuses to run fn, a primitive that writes an archive's
// inputs, while the variable the project's UpdateVar names is set: no
// update writes an archive's inputs. what is what fn does, as "creates an
// input", and fix how a person does it otherwise.
func notDuringUpdate(fn string, project decl.Project, what, fix string) error {
	updateVar := project.UpdateVar
	if updateVar == "" {
		return fmt.Errorf("%s has no update variable to check: the project's UpdateVar is empty, and %s refuses during an update.\nPass the decl.Project the project registers.", fn, fn)
	}
	if os.Getenv(updateVar) != "" {
		return fmt.Errorf("%s is set, so this may be an update, and no update %s.\n%s from the project's command, or from a test run without %s.", updateVar, what, fix, updateVar)
	}
	return nil
}

// noCorpus refuses the zero root.Corpus, which names no corpus root.
func noCorpus(fn string) error {
	return fmt.Errorf("%s was given no corpus root.\nFind it with root.Find, from the command's directory and the path the package passes to hypercase.Root.", fn)
}

// Create writes sections, under an empty comment, as the new archive
// testdata/<typ.Dir>/<name>.txtar under the corpus root c, and returns its
// path. c is as root.Find finds it, and its directory exists; Create makes
// testdata/<typ.Dir>/ under it if it is missing. A registry that names c as
// its corpus root, at the top of c's git repository, declares typ.Dir, as a
// corpus type's directory or the corpus of a suite over the raw input, so
// that its package's tests read the archive: the path a package passes to
// hypercase.Root and the one a command passes to root.Find are written
// apart, and Create checks one against the other. Of typ, it checks the
// directory alone, not the Go type: the package's tests read its input as
// the corpus type they register with that directory. Every update writes
// the package's registry, so Create works once the package's first update
// has run. With no archive yet, that update fails for each suite the
// package registers, since the suite applies to no input, and writes the
// registry still. Create reads the repository's registries as a
// registry.Set: each it parses whole, and one of its test file patterns
// matches a file. While the set refuses one, c's registries disagree, as
// registry.Declare finds, or none of a language's registries records the
// root-package check, Create writes nothing. project is the project's
// declaration, as the project registers it: no update creates an archive,
// so while the variable its UpdateVar names is set, Create fails, naming
// it, and writes nothing.
//
// name is the archive's name, without .txtar, and follows the naming rule,
// which no path does. A new archive has only its base's in/ files, so every
// section is under in/, and there is at least one. The sections are an
// archive with no problem of form, and they read back as written. When any
// of these fails, nothing is written, and the error names what failed.
//
// The archive is written with [archive.CreateFile], under the corpus root's
// lock, testdata/.hypercase.lock under the corpus root, which RewriteInputs
// takes too. Under the lock, an archive that exists is
// refused, and otherwise the archive is written to a temp file beside it and
// renamed to its name. So Create never replaces an archive that is there
// when it takes the lock, one another Create made while it waited included,
// and no reader sees part of one. A writer that takes no lock, such as a
// person's editor, is outside that order: an archive it writes after Create
// looked is replaced. A write cut short leaves only a temp file, which
// blocks no later Create, and which the root-package check reports. A write
// that fails leaves no file, and keeps the directories Create made for it: a
// concurrent Create may have found one, and removing it would fail that
// write. A run reads an empty testdata/<typ.Dir>/ as it reads a missing one.
//
// The comment is left empty, since the description is for a person to
// write: until they do, the root-package check fails on the archive, and
// an update still writes its outputs. Nor does the new input state any
// flaw: an input states its flaws by hand.
func Create[T ~struct{ fs.FS }](c root.Corpus, project decl.Project, typ decl.Type[T], name string, sections []archive.Section) (string, error) {
	if err := notDuringUpdate("Create", project, "creates an input", "Create the input"); err != nil {
		return "", err
	}
	if c == (root.Corpus{}) {
		return "", noCorpus("Create")
	}
	if !archive.ValidName(name) {
		return "", fmt.Errorf("the input's name, %q, breaks the naming rule: %s. An input's name is its archive's file name, less .txtar, and never a path.\nName the input by the rule.", name, archive.NameRule)
	}
	if err := checkDir(typ); err != nil {
		return "", err
	}
	dir := c.Dir()
	if fi, err := os.Stat(dir); errors.Is(err, fs.ErrNotExist) {
		return "", fmt.Errorf("the corpus root %s doesn't exist, so no package's tests would read the input.\nPass the corpus root: the module root, or the directory a package passes to hypercase.Root.", dir)
	} else if err != nil {
		return "", fmt.Errorf("finding the corpus root %s: %v.\nPass the corpus root: the module root, or the directory a package passes to hypercase.Root.", dir, err)
	} else if !fi.IsDir() {
		return "", fmt.Errorf("the corpus root %s isn't a directory.\nPass the corpus root: the module root, or the directory a package passes to hypercase.Root.", dir)
	}
	if err := recorded(c, typ.Dir, project.UpdateVar); err != nil {
		return "", err
	}
	if len(sections) == 0 {
		return "", fmt.Errorf("there are no sections for the input %s, and a new archive holds its inputs.\nPass the sections Serialize makes from the input's trees.", name)
	}
	for _, s := range sections {
		// A name the grammar refuses is a problem of form, which the
		// archive's check below reports.
		if m, err := archive.ParseMember(s.Name); err == nil && !baseInput(m) {
			return "", fmt.Errorf("the section %s isn't under in/, and a new archive holds only inputs: the update writes its outputs, and a person its other sections.\nPass the archive's inputs alone.", s.Name)
		}
	}
	a := &archive.Archive{Sections: slices.Clone(sections)}
	if ps := a.Check(); len(ps) > 0 {
		return "", fmt.Errorf("the sections for the input %s have problems of form, so no test would run on it:\n%s\nFix the sections.", name, problemList(ps))
	}
	data, err := a.ReadBack()
	if err != nil {
		return "", fmt.Errorf("the sections for the input %s can't be written: %v.\nFix the section, or leave it out.", name, err)
	}
	corpusDir := under(c, corpusRoot(c).Corpus(typ.Dir))
	if err := os.MkdirAll(corpusDir, 0o755); err != nil {
		return "", fmt.Errorf("creating %s: %v.\nFix what stopped it, and create the input again.", corpusDir, err)
	}
	if hooks.AfterMkdir != nil {
		hooks.AfterMkdir(corpusDir)
	}
	file := under(c, corpusRoot(c).Archive(typ.Dir, name))
	if err := archive.CreateFile(lockPath(c), file, data); err != nil {
		if errors.Is(err, fs.ErrExist) {
			return "", fmt.Errorf("%s exists, and Create never replaces an input.\nName the new input otherwise, or remove the archive first.", file)
		}
		return "", fmt.Errorf("creating %s: %v.\nFix what stopped the write, and create the input again.", file, err)
	}
	return file, nil
}

// lockPath is the path of the lock of the corpus root c, which Create and
// RewriteInputs take.
func lockPath(c root.Corpus) string { return under(c, corpusRoot(c).Lock()) }

// corpusRoot is c's corpus root, relative to its module root. root.Find
// made c, and parsed it, so it parses again.
func corpusRoot(c root.Corpus) introot.CorpusRoot {
	r, err := introot.ParseCorpusRoot(c.Rel())
	if err != nil {
		panic(err) // root.Find made c, and refuses what ParseCorpusRoot refuses
	}
	return r
}

// under returns rel, a slash path from c's module root, on disk.
func under(c root.Corpus, rel string) string {
	return filepath.Join(c.Module(), filepath.FromSlash(rel))
}

// recorded refuses a corpus root that has no registry, and a corpus
// directory, dir, that none of its registries declares, as a corpus type's
// directory or the corpus of a suite over the raw input, by
// [registry.Registry.Declarations]: the kinds of declaration the
// root-package check counts, by the same rule. A refusal of the directory
// names what the registries do declare. It names each registry and each
// directory by its path from the module root, and says the paths are from
// there: the root-package check names a registry so, and a directory so in
// its refusal of an undeclared directory.
//
// It reads the corpus root's registries as a registry.Declared, from the
// top of the git repository the corpus root is in, as a reader of the
// repository's tree reads them, and each file the set refuses fails Create
// before it writes anything: one whose corpus root can't be told, one
// registry.Parse refuses, a stale one, whose test file patterns match no
// file, one whose package's path goes through a symbolic link, and one
// whose corpus root registry.CheckRoot refuses. So do
// registries that disagree, a language none of whose registries records the
// root-package check, as every other reader of the corpus root's registries
// but an update refuses them, and a registry, or a directory, that can't be
// read. A corpus root in no git repository has no registry.
func recorded(c root.Corpus, dir, updateVar string) error {
	// fromModule says the paths a refusal names are from the module root.
	fromModule := " Each path is from the module root, " + c.Module() + "."
	top, rel, err := introot.RepoOnDisk(c.Dir())
	if errors.As(err, new(*introot.NoRepoError)) {
		return fmt.Errorf("the corpus root %q has no registry: %v, and a repository's registries are at its top, so no package's tests would read the input.\nCreate the input in a git checkout of the corpus root's repository.", c.Rel(), err)
	}
	if err != nil {
		return fmt.Errorf("finding the corpus root %s: %v.\nFix what stopped it, and create the input again.", c.Dir(), err)
	}
	fromTop := func(p string) string { return filepath.Join(top, filepath.FromSlash(p)) }
	at, err := introot.ParseRepoDir(rel)
	if err != nil {
		return fmt.Errorf("finding the corpus root %s: %v.\nFix what stopped it, and create the input again.", c.Dir(), err)
	}
	d, err := registry.ReadDeclared(os.DirFS(top), at, false)
	var errs registry.SetErrors
	var disagree registry.Disagreements
	switch {
	case errors.As(err, &errs):
		var lines []string
		var unread, unowned, untested, linked, nested, rooted bool
		for _, e := range errs {
			p := introot.Rel(c.Module(), fromTop(e.Path))
			switch {
			case errors.As(e.Err, new(*registry.StaleError)):
				lines = append(lines, fmt.Sprintf("%s is a registry, and %v.", p, e.Err))
				untested = true
			case errors.As(e.Err, new(*registry.LinkError)):
				lines = append(lines, fmt.Sprintf("%s is a registry, and %v.", p, e.Err))
				linked = true
			case errors.As(e.Err, new(*registry.OutsideError)):
				lines = append(lines, fmt.Sprintf("%s is a registry, and %v.", p, e.Err))
				nested = true
			case errors.As(e.Err, new(*registry.RootError)):
				lines = append(lines, fmt.Sprintf("%s is a registry, and %v.", p, e.Err))
				rooted = true
			case e.Unowned:
				lines = append(lines, fmt.Sprintf("%s can't be read: %v, so Create can't tell what corpus root it names.", p, e.Err))
				unowned = true
			default:
				lines = append(lines, fmt.Sprintf("%s can't be read: %v. The update of the %s package in %s writes it.", p, e.Err, e.Lang, introot.Rel(c.Module(), fromTop(e.Package.Dir()))))
				unread = true
			}
		}
		var fixes []string
		if unread {
			fixes = append(fixes, "Run the update of each package whose registry can't be read, as its line names it, to write the registry again.")
		}
		if unowned {
			fixes = append(fixes, "Fix or delete each file whose corpus root can't be told.")
		}
		if untested {
			fixes = append(fixes, "Delete each registry whose test file patterns match no file, or restore its package's tests.")
		}
		if linked {
			fixes = append(fixes, "Delete each registry whose package's path goes through a symbolic link, and run the package's tests by its real path.")
		}
		if nested {
			fixes = append(fixes, "Delete each registry whose package is in a repository nested in this one, and pass hypercase.Root, in the package, a corpus root in the package's repository.")
		}
		if rooted {
			fixes = append(fixes, "Delete each registry whose corpus root's path goes through a symbolic link, or into a repository nested in this one, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.")
		}
		return fmt.Errorf("%s\nCreate writes nothing until each is fixed.%s\n%s", strings.Join(lines, "\n"), fromModule, strings.Join(fixes, " "))
	case errors.As(err, &disagree):
		return fmt.Errorf("the registries of the corpus root %q disagree: %v\nCreate writes nothing until each disagreement is ended, as it says.%s", c.Rel(), disagree, fromModule)
	case err != nil:
		return fmt.Errorf("reading the registries of the corpus root %q: %v.\nFix what stopped it, and create the input again.", c.Rel(), err)
	}
	if len(d.Regs) == 0 {
		return fmt.Errorf("the corpus root %q has no registry: none in %s/, from the module root %s, names it, so no package's tests would read the input.\nPass root.Find the path a package passes to hypercase.Root, or . for one that passes none. A new package's first update, %s=1 go test ./..., writes its registry: with no input yet, it fails for each suite the package registers, which applies to no input, and writes the registry still.", c.Rel(), introot.Rel(c.Module(), fromTop(introot.Registries)), c.Module(), updateVar)
	}
	if u := d.Unchecked(); len(u) > 0 {
		var each []string
		for _, e := range u {
			each = append(each, fmt.Sprintf("for the corpus root %q, %v.\n%s", c.Rel(), e, e.Fix()))
		}
		return fmt.Errorf("%s\nCreate writes nothing until each check is registered, as it says.", strings.Join(each, "\n"))
	}
	declared := map[string]bool{} // the directories the root's registries declare
	for _, cp := range d.Corpora {
		declared[cp.Dir] = true
	}
	if !declared[dir] {
		// dirPath names a corpus directory as the root-package check's
		// refusal of an undeclared directory does, by its path from the
		// module root.
		dirPath := func(d string) string { return corpusRoot(c).Corpus(d) + "/" }
		have := "the registries declare none"
		if len(declared) > 0 {
			var ds []string
			for _, d := range slices.Sorted(maps.Keys(declared)) {
				ds = append(ds, dirPath(d))
			}
			have = "the registries declare " + strings.Join(ds, ", ")
		}
		return fmt.Errorf("no registry of the corpus root %q declares the directory %s, as a corpus type's directory or the corpus of a suite over the raw input, so no package's tests would read the input: %s.%s\nPass the corpus type a package of the corpus root registers.", c.Rel(), dirPath(dir), have, fromModule)
	}
	return nil
}

// checkDir refuses a corpus type's directory that no corpus type can
// declare, as registration does: one the naming rule rejects, which a
// path is, and the directory of corpus checks' findings.
func checkDir[T ~struct{ fs.FS }](typ decl.Type[T]) error {
	switch {
	case !archive.ValidName(typ.Dir):
		return fmt.Errorf("the corpus type's directory, %q, breaks the naming rule: %s.\nPass the corpus type the project registers.", typ.Dir, archive.NameRule)
	case !archive.ValidCorpusDir(typ.Dir):
		return fmt.Errorf("the corpus type's directory, %s, is reserved for %s.\nPass the corpus type the project registers.", typ.Dir, archive.ReservedFor(typ.Dir))
	}
	return nil
}

// Load reads the archive at path back through its corpus type, typ: it reads
// the archive as the runner does, makes the base's input view from its in/
// sections as the runner does, and wraps the view in the type. So what a
// project checks after Load is what its tests see. Running morphisms on the
// result is the project's choice.
//
// A read error fails Load, and so does an archive the runner doesn't run
// as an archive of typ: one outside testdata/<typ.Dir>/, a file name that
// isn't <name>.txtar by the naming rule, and an archive with a problem of
// form, such as an in/params/ tree or a top-level name outside the closed
// set. Each failure names the path. Load isn't given the corpus root, so
// it takes an archive at testdata/<typ.Dir>/<name>.txtar under any
// directory, whether or not a package's corpus root is that directory.
func Load[T ~struct{ fs.FS }](typ decl.Type[T], path string) (T, error) {
	var zero T
	if err := checkDir(typ); err != nil {
		return zero, err
	}
	a, ps, abs, err := read(path)
	if err != nil {
		return zero, err
	}
	if len(ps) > 0 {
		return zero, formError(path, ps)
	}
	if dir := filepath.Base(filepath.Dir(abs)); dir != typ.Dir {
		return zero, fmt.Errorf("%s is in testdata/%s/, and the corpus type's directory is %s, so no run reads it as an input of that type.\nLoad it through the corpus type of its directory.", path, dir, typ.Dir)
	}
	return T(struct{ fs.FS }{a.View()}), nil
}

// read reads the archive at path, as the runner reads one: a file
// testdata/<dir>/<name>.txtar, whose name follows the naming rule. It
// returns the archive, its problems of form and the path made absolute,
// or why it can't read it.
func read(path string) (*archive.Archive, []archive.Problem, string, error) {
	abs, err := checkPath(path)
	if err != nil {
		return nil, nil, "", err
	}
	data, err := os.ReadFile(path)
	if err != nil {
		return nil, nil, "", fmt.Errorf("reading %s: %v.\nName an archive that exists, and that can be read.", path, err)
	}
	a := archive.Parse(data)
	return a, a.Check(), abs, nil
}

// checkPath refuses a path the runner reads no input from, by the rule of
// an archive of a corpus root, as [walk.CheckFile] judges it: a file
// testdata/<corpus>/<name>.txtar, where the corpus's directory isn't
// checks and each name follows the naming rule. It returns the path made
// absolute, which names the directories a relative path, such as a bare
// file name, leaves out.
func checkPath(path string) (string, error) {
	if path == "" {
		return "", errors.New("the archive's path is empty.\nPass the path of the input's archive.")
	}
	abs, err := filepath.Abs(path)
	if err != nil {
		return "", fmt.Errorf("finding %s: %v.\nName the input's archive.", path, err)
	}
	if err := walk.CheckFile(path, abs); err != nil {
		return "", err
	}
	return abs, nil
}

func formError(path string, ps []archive.Problem) error {
	return fmt.Errorf("%s has problems of form, so no test runs on it:\n%s\nFix the archive by hand.", path, problemList(ps))
}

func problemList(ps []archive.Problem) string {
	lines := make([]string, len(ps))
	for i, p := range ps {
		lines[i] = "  " + p.String()
	}
	return strings.Join(lines, "\n")
}

// Extract writes the input view of the archive at path under dir, which it
// creates: each file of the view at <dir>/<tree>/<path>, with its bytes
// exactly as read. The view is made as Load makes it. A non-empty variant
// names the hand-written variant variant/<variant>/, whose overlay and
// deletions Extract lays over the base, as the runner does. A perturbation's
// variant isn't extracted: its inputs are what the perturbation makes, which
// an update writes in a harness directory, and the archive hasn't.
// [ReadMerged] reads the archive with them.
//
// dir must not exist, and its parent must. Each of these fails before dir
// is created, naming the path or the variant: what Load refuses, a variant
// the archive doesn't have, and one that defines no input. Extract reads
// back what it wrote, and a write that fails part-way, or files that read
// back otherwise, as on a filesystem that folds names, remove dir.
func Extract(path, variant, dir string) error {
	a, ps, _, err := read(path)
	if err != nil {
		return err
	}
	if len(ps) > 0 {
		if variant != "" && slices.ContainsFunc(ps, func(p archive.Problem) bool { return inVariant(p.Section, variant) }) {
			return fmt.Errorf("%s: the variant %s defines no input, and the archive has problems of form:\n%s\nFix the archive by hand.", path, variant, problemList(ps))
		}
		return formError(path, ps)
	}
	base := a.Base()
	view := base.View()
	if variant != "" {
		v, err := handWritten(path, a, variant)
		if err != nil {
			return err
		}
		view = base.VariantView(v)
	}
	if err := os.Mkdir(dir, 0o755); err != nil {
		if errors.Is(err, fs.ErrExist) {
			return fmt.Errorf("%s exists, and Extract writes a directory of its own.\nName a directory that doesn't exist yet.", dir)
		}
		return fmt.Errorf("creating %s: %v.\nName a directory whose parent exists.", dir, err)
	}
	if err := writeView(view, dir); err != nil {
		fix := "Fix what stopped the write, and extract the input again."
		if errors.Is(err, errReadBack) {
			fix = "Extract to a filesystem that keeps each name and each byte as written."
		}
		if rerr := os.RemoveAll(dir); rerr != nil {
			return fmt.Errorf("%v, and removing %s: %v.\nRemove the directory. %s", err, dir, rerr, fix)
		}
		return fmt.Errorf("%v, so %s is removed.\n%s", err, dir, fix)
	}
	return nil
}

// ReadMerged reads the archive at path, under the corpus root c, merged
// with its packed files: the archive the root-package check, the corpus
// checks and the report read. An archive's file has only what people
// write, and so has what archive.Parse makes of it: each section an update
// writes, a hypercase's out/ and via/ files and a perturbation's variant's
// in/, delete and declined, is a member of the archive's packed file,
// testdata/hypercase/<lang>/<harness>/<corpus>/<archive>.hypercase at the
// top of the repository, in the harness directory of the package whose
// update writes it. ReadMerged puts each member back in its place, from
// every harness directory whose package's update writes it, by the
// registries, in every language, so that [archive.Archive.Section] finds a
// hypercase's committed files and [archive.Archive.Variants] lists each
// perturbation's variants, as if the archive had them. Each section's
// bytes are the member's, exactly as the update wrote them: one may have
// no final newline, lines shaped like txtar's markers, or bytes that
// aren't UTF-8, which [archive.Archive.Format] doesn't write back as they
// are. [Marks] says which of the archive's hypercases its gaps mark.
//
// c is as root.Find finds it, and path is an archive in a corpus's
// directory under it, testdata/<corpus>/<name>.txtar: one whose directory
// two up is c's testdata/, through symbolic links or not, or, where that
// directory doesn't exist, whose directory three up is c's directory,
// through symbolic links or not. A path through a link to c's testdata/,
// or to a directory above it, names an archive in it, and ReadMerged reads
// that archive as it reads it by its path under c, and names it the same
// way. Where c has no testdata/, a link in testdata/'s place to c's
// testdata/ dangles, and a path through it has no archive, as opening it
// would say: ReadMerged names it by the path through the link, from c's
// module root, before it checks c's repository and registries. ReadMerged
// reads the registries from the top of c's git repository, then the
// archive's corpus directory, the archive and its packed files, all under
// the corpus root's lock, testdata/.hypercase.lock under c, shared, as a run
// takes it to read them, so that it reads the packed files as one update
// left them; it checks c's testdata/, and reads the registries, once before
// it takes the lock too, so that a corpus root whose testdata/ is a symbolic
// link or no directory, or that the registries refuse, or don't name, or
// whose registries don't declare the corpus, gets no lock file. An update
// writes its package's registry outside the lock, by a temp file it then
// renames, before it takes the lock to rewrite the packed files, so a read
// while an update runs can fail on that temp file, or on members that update
// is about to remove. A caller that has the corpus root's lock, as the
// function archive.Modify calls with that lock has it, waits forever in
// ReadMerged, which waits for the lock to be released.
//
// It returns no archive where a run would fail, and fails with the run's
// message: on a registry the run refuses; on registries that disagree; on a
// language none of whose registries records the root-package check; on a
// symbolic link in place of c's testdata/ or of the archive's corpus
// directory, or anywhere in that directory, the archive among them, and on
// an entry of the directory the run refuses as no archive; on a packed file
// that can't be read, one with git's conflict markers among them; and on a
// symbolic link in a harness directory. It fails too where a run fails in
// another way: on a member of a packed file no update writes, by the
// registries, and on an archive that, merged with its packed files, has
// problems of form, as where one member's file is another's directory. And
// it fails on an archive outside testdata/<dir>/ under c, through links or
// not, a path with no archive to read, a corpus root no registry names, a
// corpus no registry declares, and an archive with problems of form: no
// update writes the files of any of them, so the archive alone would pass
// for one with no outputs. Where c's testdata/, or the corpus's directory,
// is no directory, it fails with a message of its own, which the run,
// whose message there is the error alone, doesn't give: hypercase#323.
// Where it fails because there is no archive at path, its error wraps the
// reason, which errors.Is(err, fs.ErrNotExist) finds, and neither its
// message nor any error it wraps names a path on disk.
//
// It checks in this order, and fails on the first check that fails: path's
// name, by the rule of an archive's path; that path is in a corpus's
// directory under c, which it doesn't check where c's testdata/ is a
// symbolic link or no directory, since a later check refuses that testdata/
// whatever path is, and where path's directory two up doesn't exist and
// isn't c's testdata/, path has no archive, as opening it would say; c's
// git repository; c's testdata/, which is no symbolic link, exists, and is
// a directory; the registries, which name c, record the root-package check,
// and declare the corpus; then, under the lock, the registries again; the
// corpus's directory, which is no symbolic link, has none in it, and, where
// it exists, is a directory of entries a run reads; and the archive, which
// exists, then its form and its packed files. So a corpus no registry
// declares fails as one, whatever its directory and the archive are, and a
// c with no testdata/ fails as a missing archive, whatever the registries
// say. hypercase sections checks in the same order, but for whether path is
// under c: it reads the corpus root path gives. A message names the
// archive, a registry and a member by its path from c's module root, as a
// run's does, and a packed file that can't be read by its path from the top
// of the repository.
func ReadMerged(c root.Corpus, path string) (*archive.Archive, error) {
	if c == (root.Corpus{}) {
		return nil, noCorpus("ReadMerged")
	}
	abs, err := checkPath(path)
	if err != nil {
		return nil, err
	}
	// Where c's testdata/ is a symbolic link, dangling or not, or is no
	// directory, ReadArchive refuses it, so inCorpus, whose stat follows
	// the link or fails on it, doesn't judge the path. Whatever is at path,
	// a link, an entry that isn't a regular file or nothing, is
	// ReadArchive's to refuse too, as is a corpus's directory that is
	// missing, a link or no directory: inCorpus looks at neither. Where
	// path's testdata/ doesn't exist, path names the archive under c where
	// the directory above that testdata/ is c's, through links or not, as
	// where c has no testdata/, which ReadArchive refuses as a missing
	// archive; and otherwise path has no archive, as opening it would say.
	td := under(c, corpusRoot(c).Testdata())
	if fi, err := os.Lstat(td); err != nil || fi.IsDir() {
		ptd := filepath.Dir(filepath.Dir(abs))
		if _, err := os.Stat(ptd); errors.Is(err, fs.ErrNotExist) {
			if up := filepath.Dir(ptd); up != c.Dir() && !sameFile(up, c.Dir()) {
				return nil, subtree.Missing(introot.Rel(c.Module(), abs), err)
			}
		} else if err := inCorpus(c, path, abs); err != nil {
			return nil, err
		}
	}
	// ReadArchive reads the archive of path's name in the corpus of path's
	// directory, under c, so that every message names it by its path under
	// c, as the run does, whatever links path goes through.
	corpus, file := filepath.Base(filepath.Dir(abs)), filepath.Base(abs)
	name, _ := introot.ArchiveName(file)
	return subtree.ReadArchive(c.Dir(), corpus, name, corpusRoot(c).Named(), c.Module())
}

// A Hypercase names a hypercase of an archive by its input and its test, in the
// language of the hypercase that ran it. A Hypercase with the zero Test names a
// perturbation's variant itself, whose in/, delete and declined sections a
// gap that names the variant, then *, marks.
type Hypercase struct {
	Input archive.InputID
	Test  archive.TestID
}

// A Mark is the gap that marks a hypercase, or a perturbation's variant.
type Mark struct {
	// Input is the input whose hypercase it marks, or the variant it marks.
	Input archive.InputID
	// Gaps is the section that has the gap: gaps, for the base's hypercases, a
	// perturbation's variant's, and a hand-written variant's that a
	// variant/* gap marks, or variant/<name>/gaps, for a hand-written
	// variant's that its own gap marks. Line is the gap's line number in
	// it, and Text its text: what is right, and the issue it waits on.
	Gaps string
	Line int
	Text string
}

// Marks returns the hypercases the gaps of a, an archive ReadMerged reads, mark,
// with the gap that marks each, as a run reads them: the base's gaps mark
// the base's hypercases and, by entries that name a perturbation, its
// variant's, or the variant itself, for an entry whose test is *; a
// hand-written variant's gaps mark its own. A variant/* gap of the base's
// marks each hand-written variant's hypercase of its test that the variant's
// own gaps don't mark, and whose committed failure file is the base's
// hypercase's, byte for byte, but for a hypercase whose committed outcome says
// panicked. A hypercase with no committed failure file has none to match, so
// over an archive that isn't merged, which has none, a variant/* gap
// marks nothing. The root-package check, the corpus checks, the report and
// hypercase strip read the marks with the same code.
func Marks(a *archive.Archive) map[Hypercase]Mark {
	m := map[Hypercase]Mark{}
	for c, mk := range hypercases.Marks(a) {
		m[Hypercase(c)] = Mark(mk)
	}
	return m
}

// errReadBack marks the failure of what Extract wrote to read back as the
// input's view.
var errReadBack = errors.New("what was written doesn't read back as the input's view")

// inVariant reports whether a problem's section is a hand-written
// variant's, or the variant as a whole.
func inVariant(section, variant string) bool {
	id, _ := archive.SplitInput(section)
	return id == archive.VariantID(variant)
}

// handWritten returns the archive's hand-written variant of the given
// name, or why it has none. An archive has no perturbation's variant,
// whose inputs are what the perturbation makes, in a harness directory.
func handWritten(path string, a *archive.Archive, variant string) (archive.VariantInput, error) {
	var names []string
	for _, v := range a.Variants() {
		if v.ID == archive.VariantID(variant) {
			return v, nil
		}
		names = append(names, v.ID.Name())
	}
	hand := archive.VariantID(variant)
	if len(names) == 0 {
		return archive.VariantInput{}, fmt.Errorf("%s has no %s, and no hand-written variant at all.\nExtract the base, with no variant named.", path, hand.Prefix())
	}
	return archive.VariantInput{}, fmt.Errorf("%s has no %s.\nName one of its hand-written variants: %s.", path, hand.Prefix(), strings.Join(names, ", "))
}

// writeView writes a view's files under dir, then reads them back.
func writeView(view fs.FS, dir string) error {
	paths, err := archive.Paths(view)
	if err != nil {
		return fmt.Errorf("reading the input's view: %v", err)
	}
	for _, p := range paths {
		data, err := fs.ReadFile(view, p)
		if err != nil {
			return fmt.Errorf("reading %s of the input's view: %v", p, err)
		}
		dst := filepath.Join(dir, filepath.FromSlash(p))
		if err := os.MkdirAll(filepath.Dir(dst), 0o755); err != nil {
			return fmt.Errorf("writing %s: %v", dst, err)
		}
		if err := os.WriteFile(dst, data, 0o644); err != nil {
			return fmt.Errorf("writing %s: %v", dst, err)
		}
		if hooks.ExtractFile != nil {
			if err := hooks.ExtractFile(dst); err != nil {
				return fmt.Errorf("writing %s: %v", dst, err)
			}
		}
	}
	written := os.DirFS(dir)
	got, err := archive.Paths(written)
	if err != nil {
		return fmt.Errorf("reading back %s: %v", dir, err)
	}
	if !slices.Equal(got, paths) {
		return fmt.Errorf("%w: the files under %s are %s, and the view's are %s, as when a filesystem folds names", errReadBack, dir, strings.Join(got, ", "), strings.Join(paths, ", "))
	}
	for _, p := range paths {
		want, _ := fs.ReadFile(view, p)
		data, err := fs.ReadFile(written, p)
		if err != nil {
			return fmt.Errorf("reading back %s: %v", filepath.Join(dir, filepath.FromSlash(p)), err)
		}
		if !bytes.Equal(data, want) {
			return fmt.Errorf("%w: %s holds other bytes than the view's %s", errReadBack, filepath.Join(dir, filepath.FromSlash(p)), p)
		}
	}
	return nil
}

// RewriteInputs replaces named in/ sections of the archive at path, under
// the corpus root c: the base's in/<tree>/<path>, or, with a non-empty
// variant, those of the overlay of variant/<variant>/. Each section is
// passed by its in/ name either way, and each must be in the archive
// already. Every other byte of the archive comes back as it was, and a
// replaced section keeps its place.
//
// No update changes an archive's in/ sections, and RewriteInputs is the
// explicit way to change them. It refuses during an update, so who writes a
// section stays readable from its name: project is the project's
// declaration, and while the variable its UpdateVar names is set,
// RewriteInputs fails, naming it, before it takes any lock, and writes
// nothing. It reads no registry, so it works before a project's first
// update.
//
// It takes the corpus root's lock, testdata/.hypercase.lock under the
// corpus root, which Create takes too, re-reads the archive,
// replaces the sections, writes the result to a temp file beside the
// archive, renames it over the archive, and releases the lock. Each
// refusal writes nothing: a project with no UpdateVar; no corpus root; a
// section outside in/, named twice, or that an archive can't hold; an
// archive outside testdata/<dir>/ under the corpus root, a path there
// with no archive to read, or an archive with a problem of form, before
// or after the rewrite; one that isn't
// in txtar's canonical form, since rewriting it would change other
// bytes; a variant it lacks, a perturbation's among them, whose inputs
// are update-written; and a section it lacks. A write that fails leaves the
// archive as it was.
func RewriteInputs(c root.Corpus, project decl.Project, path, variant string, sections []archive.Section) error {
	if err := notDuringUpdate("RewriteInputs", project, "changes an archive's inputs", "Rewrite the inputs"); err != nil {
		return err
	}
	if c == (root.Corpus{}) {
		return noCorpus("RewriteInputs")
	}
	if len(sections) == 0 {
		return fmt.Errorf("there are no sections to rewrite in %s.\nPass the in/ sections to replace.", path)
	}
	seen := map[string]bool{}
	paths := map[string]string{} // each section's path in the input view, by its name
	for _, s := range sections {
		m, err := archive.ParseMember(s.Name)
		switch {
		case err != nil:
			return fmt.Errorf("the section %s is no input's: %v.\nPass in/ sections alone, a variant's by their in/ names too.", s.Name, err)
		case !baseInput(m):
			return fmt.Errorf("the section %s isn't under in/, and RewriteInputs rewrites only an archive's inputs.\nPass in/ sections alone, a variant's by their in/ names too.", s.Name)
		case seen[s.Name]:
			return fmt.Errorf("the section %s is passed twice.\nPass each section once.", s.Name)
		}
		seen[s.Name] = true
		paths[s.Name] = m.Path()
		if err := archive.Holds(s.Data); err != nil {
			return fmt.Errorf("the section %s can't be held in an archive: %v.\nChange its content.", s.Name, err)
		}
	}
	if err := checkUnder(c, path); err != nil {
		return err
	}
	in := archive.InputID{}
	if variant != "" {
		in = archive.VariantID(variant)
	}
	// refused is the refusal the rewrite returns, which Modify returns as
	// it is: anything else Modify returns stopped the write.
	var refused error
	refuse := func(err error) (*archive.Archive, error) {
		refused = err
		return nil, err
	}
	err := archive.Modify(lockPath(c), path, func(current *archive.Archive, read []byte) (*archive.Archive, error) {
		if ps := current.Check(); len(ps) > 0 {
			return refuse(formError(path, ps))
		}
		// The form judged is that of the bytes current was parsed from.
		if !bytes.Equal(current.Format(), read) {
			return refuse(fmt.Errorf("%s isn't in txtar's canonical form, so rewriting its inputs would change other bytes too.\nCorrect its form by hand, so that each section's name line reads -- <name> -- and the comment and each section end in a newline, then rewrite the inputs.", path))
		}
		if variant != "" {
			if _, err := handWritten(path, current, variant); err != nil {
				return refuse(err)
			}
		}
		next := current.Clone()
		for _, s := range sections {
			name := in.In(paths[s.Name]).String()
			i := slices.IndexFunc(next.Sections, func(x archive.Section) bool { return x.Name == name })
			if i < 0 {
				return refuse(fmt.Errorf("%s has no section %s, and RewriteInputs replaces only inputs the archive has.\nName a section the archive has, or add the input by hand.", path, name))
			}
			next.Sections[i].Data = bytes.Clone(s.Data)
		}
		if ps := next.Check(); len(ps) > 0 {
			return refuse(fmt.Errorf("%s would have problems of form once rewritten, so no test would run on it:\n%s\nChange what the sections hold.", path, problemList(ps)))
		}
		return next, nil
	})
	if err != nil && err != refused {
		return fmt.Errorf("rewriting %s: %v.\nThe archive is as it was. Fix what stopped the write, and rewrite again.", path, err)
	}
	return err
}

// checkUnder refuses an archive that isn't in a corpus directory of the
// corpus root c, testdata/<corpus>/ under it, since c's lock covers no
// other, and a path where no archive can be read.
func checkUnder(c root.Corpus, path string) error {
	abs, err := checkPath(path)
	if err != nil {
		return err
	}
	if err := inCorpus(c, path, abs); err != nil {
		return err
	}
	if fi, err := os.Stat(abs); err != nil {
		return fmt.Errorf("reading %s: %v.\nName an archive that exists, and that can be read.", path, err)
	} else if !fi.Mode().IsRegular() {
		return fmt.Errorf("%s isn't a file, and an archive is one.\nName the input's archive.", path)
	}
	return nil
}

// inCorpus refuses path, abs on disk, where it isn't in a corpus directory
// of the corpus root c, testdata/<corpus>/ under it, since c's lock covers
// no other: where c's testdata/ and the directory two up from abs aren't
// one directory, by os.Stat, which follows links, so that a path through a
// link to c's testdata/ is in it.
func inCorpus(c root.Corpus, path, abs string) error {
	if !sameFile(under(c, corpusRoot(c).Testdata()), filepath.Dir(filepath.Dir(abs))) {
		return fmt.Errorf("%s isn't in a corpus's directory under %s, testdata/<dir>/, so the corpus root's lock doesn't cover it.\nPass the corpus root the archive is under.", path, c.Dir())
	}
	return nil
}

// sameFile reports whether a and b name one file, which each can be
// stat'ed.
func sameFile(a, b string) bool {
	fa, err := os.Stat(a)
	if err != nil {
		return false
	}
	fb, err := os.Stat(b)
	return err == nil && os.SameFile(fa, fb)
}
