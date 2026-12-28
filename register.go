package hypercase

import (
	"fmt"
	"io/fs"
	"path"
	"regexp"
	"runtime"
	"strings"
	"sync"
	"unicode/utf8"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/erase"
	introot "github.com/sdboyer/hypercase/internal/root"
)

// Register registers what a package declares to hypercase: its project,
// its flaws, its properties, its corpus types, its suites, its corpus
// checks, hypotheses and cross-checks, and its options, among them the tests it owns
// and the converters it uses. A suite given to
// Register is one the package owns, as one given to [Own] is. It is called
// when the package is initialized, from an init function, before any test
// runs. A test function runs what was registered with [Test], and
// registers nothing.
//
// A refusal, such as two tests with one name, panics with the message
// the framework would otherwise print, so no test in the package runs. A
// check that needs the whole set, such as a perturbation's Gives naming a
// flaw, or the paths from the corpus types to the types the tests
// consume, waits until initialization is over, and fails the run before
// any case runs.
func Register(items ...any) {
	reg.mu.Lock()
	defer reg.mu.Unlock()
	if reg.started || inTest() {
		refuse("Register was called after a test started. Register what the package declares from an init function, before any test runs.")
	}
	for _, item := range items {
		switch v := item.(type) {
		case decl.Project:
			reg.addProject(v)
		case decl.Flaw:
			reg.addFlaw(v)
		case decl.Property:
			reg.addProperty(v)
		case Hypothesis:
			reg.addHypothesis(v)
		case CrossCheck:
			reg.addCrossCheck(v)
		case Option:
			v.apply(&reg)
		case testDecl:
			reg.addTest(v.test())
		case Check:
			reg.addCheck(v)
		case converterDecl:
			refuse(fmt.Sprintf("Register was given the converter %s. Pass it to hypercase.Own, in the package that owns its test, or to hypercase.Use, in a package that only reads its product.", v.converter(false).name))
		default:
			e, _ := erase.Of(item)
			switch e := e.(type) {
			case *erase.Type:
				reg.addType(e)
			case *erase.Perturbation:
				refuse(fmt.Sprintf("Register was given the perturbation %s. List it in its corpus type's Perturbations, and pass it to hypercase.Own in the package that owns it.", e.Name))
			default:
				refuse(fmt.Sprintf("Register was given a %T, which is nothing hypercase registers. Pass a decl.Project, a decl.Flaw, a decl.Property, a decl.Type, a hypercase.Suite, a hypercase.Check, a hypercase.Hypothesis, a hypercase.CrossCheck or an option, such as hypercase.Own or hypercase.Root.", item))
			}
		}
	}
}

// An Option is a registration that isn't a declaration: the tests the
// package owns, the converters it uses, where its corpus root is, that it
// runs the root-package check, that it runs its inputs at once, or that it
// runs its cases in a child process. [Register] takes it.
type Option struct {
	apply func(r *registrations)
}

// Own is the option that registers the tests the package owns: suites, and
// converters, [Converter] and [FileConverter] values. The package runs
// their cases, and writes and judges their sections. One package owns each
// test, by its name and language.
//
// Own also takes the corpus checks, hypotheses and cross-checks the package
// owns, [Check], [Hypothesis] and [CrossCheck] values, as Register does: it
// runs them, and writes and judges their findings.
//
// Own also takes the perturbations the package owns, [decl.Perturbation]
// values: it writes their variants' inputs, and judges them against what
// the perturbations make. Every package's normal run fails a variant the
// perturbation makes whose inputs make no input view; for a base the
// perturbation declines, the owner's normal run fails on any inputs the
// archive commits. Every package's update runs the variants' cases on
// what the perturbations make, and every normal run on the inputs the
// archive commits. So after a perturbation changed, the update of a
// package that doesn't own it, alone, leaves that package's normal run
// failing on each case whose output on those inputs differs from what the
// update wrote,
// until the module's update rewrites them. A corpus type the package
// registers lists each, and in each language one package owns each
// perturbation.
func Own(tests ...any) Option {
	return Option{apply: func(r *registrations) {
		for _, item := range tests {
			if c, ok := item.(testDecl); ok {
				r.addTest(c.test())
				continue
			}
			if c, ok := item.(Check); ok {
				r.addCheck(c)
				continue
			}
			if h, ok := item.(Hypothesis); ok {
				r.addHypothesis(h)
				continue
			}
			if c, ok := item.(CrossCheck); ok {
				r.addCrossCheck(c)
				continue
			}
			if l, ok := item.(converterDecl); ok {
				r.addConverter(l.converter(true))
				continue
			}
			if e, _ := erase.Of(item); e != nil {
				if e, ok := e.(*erase.Perturbation); ok {
					r.ownPerturbation(newPerturbation(e))
					continue
				}
			}
			refuse(fmt.Sprintf("hypercase.Own was given a %T. It takes the tests the package owns, hypercase.Suite, hypercase.Converter and hypercase.FileConverter values, the perturbations it owns, decl.Perturbation values, and the corpus checks, hypotheses and cross-checks it owns, hypercase.Check, hypercase.Hypothesis and hypercase.CrossCheck values.", item))
		}
	}}
}

// Use is the option that registers converters, [Converter] and
// [FileConverter] values, whose products the package's tests read, and
// whose tests another package owns. The package computes their products,
// and neither writes nor judges their sections. Converting still stops at a
// converter that has no product, before the package's cases past it, and
// what the converter writes, to stderr and with WriteFile, is dropped. A
// file converter's product is the exception in a normal run: the package's
// cases past it read the product and the outcome the archive commits, as
// every package's do, and the converter doesn't run.
func Use(converters ...any) Option {
	return Option{apply: func(r *registrations) {
		for _, item := range converters {
			if l, ok := item.(converterDecl); ok {
				r.addConverter(l.converter(false))
				continue
			}
			if e, _ := erase.Of(item); e != nil {
				if e, ok := e.(*erase.Perturbation); ok {
					refuse(fmt.Sprintf("hypercase.Use was given the perturbation %s. It takes converters only: every package that runs a corpus type runs its perturbations, from the type's declaration. Pass the perturbation to hypercase.Own in the package that owns it.", e.Name))
				}
			}
			if c, ok := item.(testDecl); ok {
				refuse(fmt.Sprintf("hypercase.Use was given the suite %s. It takes converters only: a package runs only its own suites. Register the suite, or give it to hypercase.Own, in the package that runs it.", c.test().name))
			}
			refuse(fmt.Sprintf("hypercase.Use was given a %T. It takes converters, hypercase.Converter and hypercase.FileConverter values.", item))
		}
	}}
}

// Root is the option that passes the package's corpus root, as a clean slash
// path relative to the module root, such as tutorial/step03, or .. for the
// directory above it: the path is ., or else none of its names is empty or .,
// and each .. comes first, so it has no slash at either end. Root(".") passes
// the module root itself, which a package elsewhere that registers
// [RootPackage] names so. Without it, the corpus root is the module root.
// Corpora live under the corpus root, at testdata/<corpus>/, and every package
// over one corpus root shares its archives. The corpus root is a directory of
// the package's git repository, by a path through no symbolic link, and the
// repository's top has the package's registry, which records the corpus root,
// where each command finds it. A corpus root outside the module lets a project
// keep each language's code in a directory of its own. A module download is in
// no git repository, so [Test] run from one fails.
func Root(dir string) Option {
	return Option{apply: func(r *registrations) {
		if r.rootSet {
			refuse(fmt.Sprintf("Register was given hypercase.Root a second time, with %q. A package has one corpus root; pass it once.", dir))
		}
		c, err := introot.ParseCorpusRoot(dir)
		if err != nil {
			refuse(fmt.Sprintf("hypercase.Root was given %q, which is not a clean slash path relative to the module root, such as walkthrough/step05, or .. for the directory above it. Pass the corpus root's path.", dir))
		}
		r.root, r.rootSet = c, true
	}}
}

// RootPackage is the option that registers the root-package check for the
// package's corpus root. In each language whose tests run over a corpus
// root, one package registers it: for the module-root corpus, the module's
// root package, or a package elsewhere that names the module root with
// Root("."). While none of a language's registries over the corpus root
// records the check, a normal run of any language over it fails, and the
// report and the view refuse the registries. [Test] runs the check on the
// test itself, before the package's cases, in normal runs only. It reads
// every package's registry and every archive under the root, and reports
// what no test owns.
//
// It also compares the files of the languages whose tests run over the corpus
// root. A test of one name is one test, which each language runs, so each of
// its cases commits the same files in every language: its case on the base, and
// on each hand-written variant, and on the variants of a perturbation of one
// name, each language's case on the variant its own perturbation makes. A
// perturbation of one name is one perturbation, so each language's variant of
// an input has the same in/ tree and delete section, or the same declined
// section, and a variant that one language makes and another declines differs.
// A case that commits no file, or a variant no section, as one whose language's
// update hasn't written it yet, isn't compared, nor is a case a gap marks, nor
// a variant a gap marks and the cases on it, which the gap says are wrong: the
// check compares the others with each other, where at least two remain. Where
// the variants that commit sections and that no gap marks, of one at least, are
// each the same as a marked one, the gap is closed, and the check fails.
func RootPackage() Option {
	return Option{apply: func(r *registrations) {
		if r.rootPackage {
			refuse("Register was given hypercase.RootPackage a second time. Register the root-package check once.")
		}
		r.rootPackage = true
	}}
}

// ConcurrentInputs is the option that runs the inputs of each corpus the
// package reads at once: [Test] runs each archive's subtest in parallel with
// the corpus's other archives, as a test that calls t.Parallel runs, so
// go test's -parallel flag bounds how many run at once. An archive's own
// inputs run in order on its subtest, as without the option: its base's
// cases, then each variant's, then, in an update, the write of what they
// made. An input's tests run in order too, since they share its converters'
// products. The corpora run one after another, and what runs before them,
// such as the root-package check, and after them, such as the corpus
// checks, runs as without the option.
//
// What the run writes is what a run of one input at a time writes, byte for
// byte, and each case's messages are its subtest's. The package's suites,
// converters, probes, predicates and Project hooks then run on several
// inputs at once, so each must be safe to call so. Go's testing refuses
// t.Setenv and t.Chdir in a test below one that runs in parallel, so under
// the option, a test's call of either, through the testing.TB a [T]
// embeds, panics with testing's message, which fails the case as any panic
// does.
func ConcurrentInputs() Option {
	return Option{apply: func(r *registrations) {
		if r.concurrentInputs {
			refuse("Register was given hypercase.ConcurrentInputs a second time. Pass it once.")
		}
		r.concurrentInputs = true
	}}
}

// reg holds what the package registered. A test binary is one package, so
// the registry is the package's.
var reg = registrations{root: introot.ModuleRoot()}

type registrations struct {
	mu      sync.Mutex
	started bool
	project *decl.Project
	flaws   []decl.Flaw
	// properties are what the package's hypotheses classify inputs by.
	properties []decl.Property
	types      []*corpusType
	converters []*converter // owned and used
	tests      []*aTest     // the owned suites and converters
	// ownedPerturbations are the perturbations given to Own.
	ownedPerturbations []*perturbation
	checks             []Check
	root               introot.CorpusRoot
	rootSet            bool
	rootPackage        bool
	concurrentInputs   bool
	childProcess       bool
}

func (r *registrations) addProject(p decl.Project) {
	if r.project != nil {
		refuse("Register was given a decl.Project a second time. Register the project once per package.")
	}
	if !updateVarRE.MatchString(p.UpdateVar) {
		refuse(fmt.Sprintf("the project's UpdateVar, %q, is not an environment variable's name: uppercase ASCII letters, digits and underscores, starting with a letter. Name the variable that runs an update, such as RECIPES_UPDATE_GOLDEN.", p.UpdateVar))
	}
	for _, l := range p.IssueLinks {
		if _, err := regexp.Compile(l.Pattern); err != nil {
			refuse(fmt.Sprintf("the project's issue link pattern %q is not a regular expression: %v. Fix the pattern.", l.Pattern, err))
		}
		if strings.TrimSpace(l.URL) == "" {
			refuse(fmt.Sprintf("the project's issue link pattern %q has no URL. Give the template of the issue's URL, such as https://example.com/sheets/issues/$1.", l.Pattern))
		}
	}
	r.project = &p
}

func (r *registrations) addFlaw(p decl.Flaw) {
	if !validName(p.Name) {
		refuse(fmt.Sprintf("the flaw name %q breaks the naming rule: %s. Rename the flaw.", p.Name, nameRule))
	}
	for _, o := range r.flaws {
		if o.Name == p.Name {
			refuse(fmt.Sprintf("two flaws are named %s. Register each flaw once.", p.Name))
		}
	}
	r.flaws = append(r.flaws, p)
}

func (r *registrations) addTest(c *aTest) {
	if !validName(c.name) {
		refuse(fmt.Sprintf("the suite name %q breaks the naming rule: %s. Rename the suite.", c.name, nameRule))
	}
	if c.run == nil {
		refuse(fmt.Sprintf("the suite %s has no Run. Give it the function that runs a case.", c.name))
	}
	switch {
	case c.corpus != "" && c.consumes != fsType:
		refuse(fmt.Sprintf("the suite %s consumes %s and names the Corpus %q. Only a suite over the raw input view, fs.FS, names a Corpus: the type a suite consumes says which archives it runs over. Remove Corpus.", c.name, c.consumes, c.corpus))
	case c.consumes == fsType && c.corpus == "":
		refuse(fmt.Sprintf("the suite %s consumes fs.FS and names no Corpus. Name the directory of the archives it runs over, testdata/<corpus>/ under the corpus root, or consume a corpus type.", c.name))
	case c.corpus != "" && !validName(c.corpus):
		refuse(fmt.Sprintf("the suite %s names the corpus %q, which breaks the naming rule: %s. Rename the corpus's directory.", c.name, c.corpus, nameRule))
	// The corpus follows the naming rule, as the case before checked, so
	// one archive.ValidCorpusDir refuses is a reserved one.
	case c.corpus != "" && !archive.ValidCorpusDir(c.corpus):
		refuse(fmt.Sprintf("the suite %s names the corpus %s, a name reserved for %s. Name another directory.", c.name, c.corpus, archive.ReservedFor(c.corpus)))
	}
	for _, t := range r.types {
		if c.corpus != "" && t.dir == c.corpus {
			refuseCorpusOfType(c, t)
		}
	}
	if cl := c.classifier; cl != nil {
		switch {
		case !validName(cl.name):
			refuse(fmt.Sprintf("the suite %s's classifier name %q breaks the naming rule: %s. Rename the classifier.", c.name, cl.name, nameRule))
		case cl.classify == nil:
			refuse(fmt.Sprintf("the suite %s's classifier %s has no Classify. Give it the function that gives a case's detail.", c.name, cl.name))
		}
	}
	checkPatterns("suite", c.name, c.outputs)
	checkInputs("suite", c.name, c.outputs)
	r.checkTestName("suite", c.name, c.describe())
	r.tests = append(r.tests, c)
}

func (r *registrations) addConverter(l *converter) {
	if !validName(l.name) {
		refuse(fmt.Sprintf("the converter name %q breaks the naming rule: %s. Rename the converter.", l.name, nameRule))
	}
	if l.file {
		switch {
		case l.files == nil:
			refuse(fmt.Sprintf("the file converter %s has no Run. Give it the function that makes its product's files.", l.name))
		case len(l.product) == 0:
			refuse(fmt.Sprintf("the file converter %s declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs.", l.name))
		}
		checkProductPatterns(l)
		checkProductInputs(l)
	} else {
		switch {
		case isCorpusShape(l.out):
			refuse(fmt.Sprintf("the converter %s is a hypercase.Converter, and its product, %s, is shaped as a corpus type, whose input view is files. Declare it as a hypercase.FileConverter, whose Run makes the product's files, or make the product a stage, a type that isn't a named fs.FS wrapper.", l.name, l.out))
		case l.run == nil:
			refuse(fmt.Sprintf("the converter %s has no Run. Give it the function that makes its product.", l.name))
		}
	}
	checkPatterns("converter", l.name, l.outputs)
	checkInputs("converter", l.name, l.outputs)
	for _, o := range l.outputs {
		if o.Pattern == stdoutFile {
			refuse(fmt.Sprintf("the converter %s declares the output stdout.txt, which a converter never writes: what it writes to t.Stderr is its stderr.txt. Remove the declaration.", l.name))
		}
	}
	for _, o := range r.converters {
		if o.name != l.name || o.in != l.in || o.out != l.out {
			continue
		}
		switch {
		case o.owned && l.owned:
			refuse(fmt.Sprintf("the converter %s is given to hypercase.Own twice. Own it once.", l.name))
		case !o.owned && !l.owned:
			refuse(fmt.Sprintf("the converter %s is given to hypercase.Use twice. Use it once.", l.name))
		default:
			refuse(fmt.Sprintf("the converter %s is given to both hypercase.Own and hypercase.Use. A package owns a converter, or only uses it: pass it to one.", l.name))
		}
	}
	r.checkTestName("converter", l.name, l.describe())
	r.converters = append(r.converters, l)
	if l.owned {
		r.tests = append(r.tests, l.test())
	}
}

// checkTestName refuses a second test, or converter, of one name:
// converters and suites share the test names, and a converter the package
// uses is a test of the corpus root. It refuses the names an input's
// subtests give its variants, too.
func (r *registrations) checkTestName(kind, name, what string) {
	// The name follows the naming rule, as the caller checked, so a name
	// archive.ValidTestName refuses is one of those.
	if !archive.ValidTestName(name) {
		refuse(fmt.Sprintf("the %s name %s is reserved: an input's subtests name its variants variant/<name> and perturbation/<name>/<lang>. Rename the %s.", kind, name, kind))
	}
	for _, c := range r.tests {
		if c.name == name {
			refuse(fmt.Sprintf("two tests are named %s: %s, and %s. Test names are unique; rename one.", name, c.describe(), what))
		}
	}
	for _, l := range r.converters {
		if l.name == name {
			refuse(fmt.Sprintf("two tests are named %s: %s, and %s. Test names are unique; rename one.", name, l.describe(), what))
		}
	}
}

// checkListed refuses a flaw one of a registration's lists of
// flaws holds twice: what names the registration, as "the
// perturbation circle", and field the list, as "Gives".
func checkListed(what, field string, ps []decl.Flaw) {
	for i, p := range ps {
		for _, q := range ps[:i] {
			if p.Name == q.Name {
				refuse(fmt.Sprintf("%s %s %s twice. List each flaw once.", what, strings.ToLower(field), p.Name))
			}
		}
	}
}

func checkPatterns(kind, name string, outputs []decl.Output) {
	for _, o := range outputs {
		if _, err := path.Match(o.Pattern, ""); err != nil || !fs.ValidPath(o.Pattern) || o.Pattern == "." {
			refuse(fmt.Sprintf("the %s %s declares an output with the pattern %q, which is not a pattern of slash paths under out/%s/ in the syntax of path.Match. Fix the pattern.", kind, name, o.Pattern, name))
		}
		// A pattern that may match a path under via/, as */x may, and
		// other paths too, is left to the run, which fails a case on an
		// output there.
		if first, _, ok := strings.Cut(o.Pattern, "/"); ok && matchesOnly(first, archive.Via) {
			refuse(fmt.Sprintf("the %s %s declares an output with the pattern %q, under via/, where an inputs file names a file converter's product. Declare the output outside via/.", kind, name, o.Pattern))
		}
	}
}

// matchesOnly reports whether the path.Match pattern of one path segment,
// pattern, matches name and nothing else: whether each of its terms
// matches one character, name's, as a character, an escaped one, or a
// class that admits only it does. A pattern it can't read, which
// path.Match refuses, matches nothing only.
func matchesOnly(pattern, name string) bool {
	var got []rune
	for pattern != "" {
		var c rune
		switch pattern[0] {
		case '*', '?':
			return false
		case '[':
			var ok bool
			if c, pattern, ok = onlyInClass(pattern[1:]); !ok {
				return false
			}
		default:
			var ok bool
			if c, pattern, ok = patternChar(pattern); !ok {
				return false
			}
		}
		got = append(got, c)
	}
	return string(got) == name
}

// onlyInClass reads a character class, after its [, and returns the one
// character it admits, and the pattern after its ]. ok is false for a
// class that admits more than one character, or none, as a negated one
// does, and for one it can't read.
func onlyInClass(pattern string) (c rune, rest string, ok bool) {
	if strings.HasPrefix(pattern, "^") {
		return 0, "", false
	}
	n := 0
	for {
		if pattern == "" {
			return 0, "", false
		}
		if pattern[0] == ']' && n > 0 {
			return c, pattern[1:], true
		}
		lo, after, ok := patternChar(pattern)
		if !ok {
			return 0, "", false
		}
		hi := lo
		if strings.HasPrefix(after, "-") {
			if hi, after, ok = patternChar(after[1:]); !ok {
				return 0, "", false
			}
		}
		if lo != hi || n > 0 && lo != c {
			return 0, "", false
		}
		c, pattern, n = lo, after, n+1
	}
}

// patternChar reads one character of a pattern, or an escaped one, and
// returns it and the pattern after it. ok is false at a \ that ends the
// pattern, and at a byte that is no UTF-8.
func patternChar(pattern string) (c rune, rest string, ok bool) {
	if pattern[0] == '\\' {
		pattern = pattern[1:]
		if pattern == "" {
			return 0, "", false
		}
	}
	c, size := utf8.DecodeRuneInString(pattern)
	if c == utf8.RuneError && size <= 1 {
		return 0, "", false
	}
	return c, pattern[size:], true
}

// checkProductPatterns refuses a file converter's product declaration whose
// pattern is no pattern of paths in an input view, or matches only files
// no input view holds: one outside any tree, or in the tree params, which
// every input view reserves. A pattern that could match a file of params,
// such as */x, is left to the converter's case, which fails on such a file.
func checkProductPatterns(l *converter) {
	for _, o := range l.product {
		switch tree, _, _ := strings.Cut(o.Pattern, "/"); {
		case !validPattern(o.Pattern):
			refuse(fmt.Sprintf("the converter %s declares a product file with the pattern %q, which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.", l.name, o.Pattern))
		case !strings.Contains(o.Pattern, "/"):
			refuse(fmt.Sprintf("the converter %s declares a product file with the pattern %q, which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.", l.name, o.Pattern))
		case tree == archive.ParamsTree:
			refuse(fmt.Sprintf("the converter %s declares a product file with the pattern %q, in the tree params, which every input view reserves. Fix the pattern.", l.name, o.Pattern))
		}
	}
}

func validPattern(p string) bool {
	_, err := path.Match(p, "")
	return err == nil && fs.ValidPath(p) && p != "."
}

func (r *registrations) addType(e *erase.Type) {
	t := &corpusType{dir: e.Dir, description: e.Description, goType: e.GoType, new: e.New}
	for _, tr := range e.Perturbations {
		t.perturbations = append(t.perturbations, newPerturbation(tr))
	}
	switch {
	case !validName(t.dir):
		refuse(fmt.Sprintf("the corpus type %s declares the directory %q, which breaks the naming rule: %s. Rename the directory.", t.goType, t.dir, nameRule))
	// The directory follows the naming rule, as the case before checked,
	// so one archive.ValidCorpusDir refuses is a reserved one.
	case !archive.ValidCorpusDir(t.dir):
		refuse(fmt.Sprintf("the corpus type %s declares the directory %s, a name reserved for %s. Name another directory.", t.goType, t.dir, archive.ReservedFor(t.dir)))
	}
	for _, o := range r.types {
		switch {
		case o.goType == t.goType && o.dir == t.dir:
			refuse(fmt.Sprintf("the corpus type %s is registered twice. Register it once.", t.goType))
		case o.dir == t.dir:
			refuse(fmt.Sprintf("two corpus types declare the directory %s: %s and %s. An archive's directory gives its type; declare another directory for one of them.", t.dir, o.goType, t.goType))
		case o.goType == t.goType:
			refuse(fmt.Sprintf("the corpus type %s is declared twice, with the directories %s and %s. A corpus type has one directory; register one declaration.", t.goType, o.dir, t.dir))
		}
	}
	for _, c := range r.tests {
		if c.corpus == t.dir {
			refuseCorpusOfType(c, t)
		}
	}
	checkPerturbations(t)
	r.types = append(r.types, t)
}

// refuseCorpusOfType refuses a suite's Corpus that a corpus type declares:
// the suite would run over the type's archives on their raw input views.
func refuseCorpusOfType(c *aTest, t *corpusType) {
	refuse(fmt.Sprintf("the suite %s names the Corpus %s, and the corpus type %s declares that directory. An archive's directory gives its type: make the suite consume %s, or a stage it reaches, and remove Corpus.", c.name, t.dir, t.goType, t.goType))
}

// flaw returns the registered flaw of a name.
func (r *registrations) flaw(name string) (decl.Flaw, bool) {
	for _, p := range r.flaws {
		if p.Name == name {
			return p, true
		}
	}
	return decl.Flaw{}, false
}

// refuse panics with a refusal at registration.
func refuse(msg string) {
	panic("hypercase: " + msg)
}

// inTest reports whether the caller runs inside a test function.
func inTest() bool {
	pcs := make([]uintptr, 64)
	n := runtime.Callers(2, pcs)
	frames := runtime.CallersFrames(pcs[:n])
	for {
		f, more := frames.Next()
		if strings.HasPrefix(f.Function, "testing.tRunner") {
			return true
		}
		if !more {
			return false
		}
	}
}

var updateVarRE = regexp.MustCompile(`^[A-Z][A-Z0-9_]*$`)

const nameRule = archive.NameRule

func validName(s string) bool { return archive.ValidName(s) }
