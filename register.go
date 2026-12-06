package hypercase

import (
	"fmt"
	"io/fs"
	"path"
	"regexp"
	"runtime"
	"strings"
	"sync"

	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/erase"
)

// Register registers what a package declares to hypercase: its project,
// its properties, its corpus types, its suites, and its options, among
// them the columns it owns and the lifts it uses. A suite given to
// Register is one the package owns, as one given to [Own] is. It is called
// when the package is initialized, from an init function, before any test
// runs. A test function runs what was registered with [Test], and
// registers nothing.
//
// A refusal, such as two columns with one name, panics with the message
// the framework would otherwise print, so no test in the package runs. A
// check that needs the whole set, such as a Rejects entry naming a
// property, or the paths from the corpus types to the types the columns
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
		case decl.Property:
			reg.addProperty(v)
		case Option:
			v.apply(&reg)
		case columnDecl:
			reg.addColumn(v.column())
		case Check:
			reg.addCheck(v)
		default:
			e, _ := erase.Of(item)
			switch e := e.(type) {
			case *erase.Type:
				reg.addType(e)
			case *erase.Lift:
				refuse(fmt.Sprintf("Register was given the lift %s. Pass it to hypercase.Own, in the package that owns its column, or to hypercase.Use, in a package that only reads its product.", e.Name))
			case *erase.Perturbation:
				refuse(fmt.Sprintf("Register was given the perturbation %s. List it in its corpus type's Perturbations, and pass it to hypercase.Own in the package that owns it.", e.Name))
			default:
				refuse(fmt.Sprintf("Register was given a %T, which is nothing hypercase registers. Pass a decl.Project, a decl.Property, a decl.Type, a hypercase.Suite, a hypercase.Check or an option, such as hypercase.Own or hypercase.Root.", item))
			}
		}
	}
}

// An Option is a registration that isn't a declaration: the columns the
// package owns, the lifts it uses, where its corpus root is, or that it
// runs the root-package check. [Register] takes it.
type Option struct {
	apply func(r *registrations)
}

// Own is the option that registers the columns the package owns: suites,
// and lifts, [decl.Lift] values. The package runs their cells, and writes
// and judges their sections. One package owns each column.
//
// Own also takes the corpus checks the package owns, [Check] values, as
// Register does: it runs them, and writes and judges their findings.
//
// Own also takes the perturbations the package owns, [decl.Perturbation]
// values: it writes their variants' inputs, and judges them against what
// the perturbations make. Every package's normal run fails a variant the
// perturbation makes whose inputs make no input view; for a base the
// perturbation declines, the owner's normal run fails on any inputs the
// archive holds. Every package's update runs the variants' cells on what
// the perturbations make, and every normal run on the inputs the archive
// holds. So after a perturbation changed, the update of a package that
// doesn't own it, alone, leaves that package's normal run failing on each
// cell whose output on those inputs differs from what the update wrote,
// until the module's update rewrites them. A corpus type the package
// registers lists each, and one package owns each perturbation.
func Own(columns ...any) Option {
	return Option{apply: func(r *registrations) {
		for _, item := range columns {
			if c, ok := item.(columnDecl); ok {
				r.addColumn(c.column())
				continue
			}
			if c, ok := item.(Check); ok {
				r.addCheck(c)
				continue
			}
			if e, _ := erase.Of(item); e != nil {
				switch e := e.(type) {
				case *erase.Lift:
					r.addLift(newLift(e, true))
					continue
				case *erase.Perturbation:
					r.ownPerturbation(newPerturbation(e))
					continue
				}
			}
			refuse(fmt.Sprintf("hypercase.Own was given a %T. It takes the columns the package owns, hypercase.Suite and decl.Lift values, the perturbations it owns, decl.Perturbation values, and the corpus checks it owns, hypercase.Check values.", item))
		}
	}}
}

// Use is the option that registers lifts, [decl.Lift] values, whose
// products the package's columns read, and whose columns another package
// owns. The package computes their products, and neither writes nor judges
// their sections. Lifting still stops at a failing lift, before the
// package's cells past it, and what the lift writes to stderr is dropped.
// A bytes lift's product is the exception in a normal run: the package's
// cells past it read the product and the outcome the archive commits, as
// every package's do, and the lift doesn't run.
func Use(lifts ...any) Option {
	return Option{apply: func(r *registrations) {
		for _, item := range lifts {
			if e, _ := erase.Of(item); e != nil {
				switch e := e.(type) {
				case *erase.Lift:
					r.addLift(newLift(e, false))
					continue
				case *erase.Perturbation:
					refuse(fmt.Sprintf("hypercase.Use was given the perturbation %s. It takes lifts only: every package that runs a corpus type runs its perturbations, from the type's declaration. Pass the perturbation to hypercase.Own in the package that owns it.", e.Name))
				}
			}
			if c, ok := item.(columnDecl); ok {
				refuse(fmt.Sprintf("hypercase.Use was given the suite %s. It takes lifts only: a package runs only its own suites. Register the suite, or give it to hypercase.Own, in the package that runs it.", c.column().name))
			}
			refuse(fmt.Sprintf("hypercase.Use was given a %T. It takes lifts, decl.Lift values.", item))
		}
	}}
}

// Root is the option that passes the package's corpus root, as a slash
// path relative to the module root. Without it, the corpus root is the
// module root. Corpora live under the corpus root, at testdata/<corpus>/,
// and every package over one corpus root shares its archives.
func Root(dir string) Option {
	return Option{apply: func(r *registrations) {
		if r.rootSet {
			refuse(fmt.Sprintf("Register was given hypercase.Root a second time, with %q. A package has one corpus root; pass it once.", dir))
		}
		if !fs.ValidPath(dir) {
			refuse(fmt.Sprintf("hypercase.Root was given %q, which is not a slash path relative to the module root, such as walkthrough/step05. Pass the corpus root's path.", dir))
		}
		r.root, r.rootSet = dir, true
	}}
}

// RootPackage is the option that registers the root-package check for the
// package's corpus root. One package per corpus root registers it: for the
// module-root corpus, the module's root package. [Test] runs the check on
// the test itself, before the package's cells. It reads every package's
// registry and every archive under the root, and reports what no column
// owns.
func RootPackage() Option {
	return Option{apply: func(r *registrations) {
		if r.rootPackage {
			refuse("Register was given hypercase.RootPackage a second time. Register the root-package check once.")
		}
		r.rootPackage = true
	}}
}

// reg holds what the package registered. A test binary is one package, so
// the registry is the package's.
var reg = registrations{root: "."}

type registrations struct {
	mu         sync.Mutex
	started    bool
	project    *decl.Project
	properties []decl.Property
	types      []*corpusType
	lifts      []*lift   // owned and used
	columns    []*column // the owned suites and lifts
	// ownedPerturbations are the perturbations given to Own.
	ownedPerturbations []*perturbation
	checks             []Check
	root               string // the corpus root, relative to the module root
	rootSet            bool
	rootPackage        bool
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

func (r *registrations) addProperty(p decl.Property) {
	if !validName(p.Name) {
		refuse(fmt.Sprintf("the property name %q breaks the naming rule: %s. Rename the property.", p.Name, nameRule))
	}
	for _, o := range r.properties {
		if o.Name == p.Name {
			refuse(fmt.Sprintf("two properties are named %s. Register each property once.", p.Name))
		}
	}
	r.properties = append(r.properties, p)
}

func (r *registrations) addColumn(c *column) {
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
	case c.corpus == archive.ChecksDir:
		refuse(fmt.Sprintf("the suite %s names the corpus %s, a name reserved for the findings of corpus checks. Name another directory.", c.name, c.corpus))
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
			refuse(fmt.Sprintf("the suite %s's classifier %s has no Classify. Give it the function that gives a cell's detail.", c.name, cl.name))
		}
	}
	checkListed("the suite "+c.name, "Rejects", c.rejects)
	checkPatterns("suite", c.name, c.outputs)
	checkInputs("suite", c.name, c.outputs)
	r.checkColumnName("suite", c.name, c.describe())
	r.columns = append(r.columns, c)
}

func (r *registrations) addLift(l *lift) {
	if !validName(l.name) {
		refuse(fmt.Sprintf("the lift name %q breaks the naming rule: %s. Rename the lift.", l.name, nameRule))
	}
	if l.bytes {
		switch {
		case l.jenny && l.run != nil:
			refuse(fmt.Sprintf("the lift %s gives both Run and Jenny. Its product, %s, is a corpus type, whose files the jenny makes: remove Run.", l.name, l.out))
		case l.run != nil:
			refuse(fmt.Sprintf("the lift %s's product, %s, is a corpus type, and the lift gives Run. Give it Jenny in place of Run: the files the jenny generates from the input are the product's input view.", l.name, l.out))
		case !l.jenny:
			refuse(fmt.Sprintf("the lift %s's product, %s, is a corpus type, and the lift gives no Jenny. Give it the jenny that makes the product's files.", l.name, l.out))
		case len(l.product) == 0:
			refuse(fmt.Sprintf("the lift %s's product, %s, is a corpus type, and the lift declares no Product. Declare the product's files in Product, each with a pattern and a description, as a suite declares its outputs.", l.name, l.out))
		}
		checkProductPatterns(l)
		checkProductInputs(l)
	} else {
		switch {
		case l.jenny:
			refuse(fmt.Sprintf("the lift %s gives a Jenny, which makes a product that is a corpus type, and its product is %s. Give it Run, which makes the product.", l.name, l.out))
		case l.run == nil:
			refuse(fmt.Sprintf("the lift %s has no Run. Give it the function that makes its product.", l.name))
		case len(l.product) > 0:
			refuse(fmt.Sprintf("the lift %s declares a Product, and its product, %s, isn't a corpus type, so it makes no files. Remove Product.", l.name, l.out))
		}
	}
	checkListed("the lift "+l.name, "Rejects", l.rejects)
	checkPatterns("lift", l.name, l.outputs)
	for _, o := range l.outputs {
		a, _ := path.Match(o.Pattern, errorFile)
		b, _ := path.Match(o.Pattern, stderrFile)
		switch {
		case l.bytes && !a:
			refuse(fmt.Sprintf("the lift %s declares an output with the pattern %q, which doesn't match %s, the only file a bytes lift's cell writes: its jenny has no stderr. Remove the declaration.", l.name, o.Pattern, errorFile))
		case !a && !b:
			refuse(fmt.Sprintf("the lift %s declares an output with the pattern %q, which matches neither %s nor %s, the only files a lift's cell writes. Remove the declaration.", l.name, o.Pattern, errorFile, stderrFile))
		}
	}
	checkInputs("lift", l.name, l.outputs)
	for _, o := range r.lifts {
		if o.name != l.name || o.in != l.in || o.out != l.out {
			continue
		}
		switch {
		case o.owned && l.owned:
			refuse(fmt.Sprintf("the lift %s is given to hypercase.Own twice. Own it once.", l.name))
		case !o.owned && !l.owned:
			refuse(fmt.Sprintf("the lift %s is given to hypercase.Use twice. Use it once.", l.name))
		default:
			refuse(fmt.Sprintf("the lift %s is given to both hypercase.Own and hypercase.Use. A package owns a lift, or only uses it: pass it to one.", l.name))
		}
	}
	r.checkColumnName("lift", l.name, l.describe())
	r.lifts = append(r.lifts, l)
	if l.owned {
		r.columns = append(r.columns, l.column())
	}
}

// checkColumnName refuses a second column, or lift, of one name: lifts and
// suites share the column names, and a lift the package uses is a column
// of the corpus root. It refuses the names a case's subtests give its
// variants, too.
func (r *registrations) checkColumnName(kind, name, what string) {
	if name == archive.Variant || name == archive.Perturbation {
		refuse(fmt.Sprintf("the %s name %s is reserved: a case's subtests name its variants variant/<name> and perturbation/<name>. Rename the %s.", kind, name, kind))
	}
	for _, c := range r.columns {
		if c.name == name {
			refuse(fmt.Sprintf("two columns are named %s: %s, and %s. Column names are unique; rename one.", name, c.describe(), what))
		}
	}
	for _, l := range r.lifts {
		if l.name == name {
			refuse(fmt.Sprintf("two columns are named %s: %s, and %s. Column names are unique; rename one.", name, l.describe(), what))
		}
	}
}

// checkListed refuses a property one of a registration's lists of
// properties holds twice: what names the registration, as "the suite
// echo", and field the list, as "Rejects".
func checkListed(what, field string, ps []decl.Property) {
	for i, p := range ps {
		for _, q := range ps[:i] {
			if p.Name == q.Name {
				refuse(fmt.Sprintf("%s %s %s twice. List each property once.", what, strings.ToLower(field), p.Name))
			}
		}
	}
}

func checkPatterns(kind, name string, outputs []decl.Output) {
	for _, o := range outputs {
		if _, err := path.Match(o.Pattern, ""); err != nil || !fs.ValidPath(o.Pattern) || o.Pattern == "." {
			refuse(fmt.Sprintf("the %s %s declares an output with the pattern %q, which is not a pattern of slash paths under out/%s/ in the syntax of path.Match. Fix the pattern.", kind, name, o.Pattern, name))
		}
	}
}

// checkProductPatterns refuses a bytes lift's product declaration whose
// pattern is no pattern of paths in an input view, or matches only files
// no input view holds: one outside any tree, or in the tree params, which
// every input view reserves. A pattern that could match a file of params,
// such as */x, is left to the lift's cell, which fails on such a file.
func checkProductPatterns(l *lift) {
	for _, o := range l.product {
		switch tree, _, _ := strings.Cut(o.Pattern, "/"); {
		case !validPattern(o.Pattern):
			refuse(fmt.Sprintf("the lift %s declares a product file with the pattern %q, which is not a pattern of slash paths in its product's input view, in the syntax of path.Match. Fix the pattern.", l.name, o.Pattern))
		case !strings.Contains(o.Pattern, "/"):
			refuse(fmt.Sprintf("the lift %s declares a product file with the pattern %q, which matches only files outside any tree. A product's file is in a tree, a top-level directory of its input view, as sheet/A1 is: fix the pattern.", l.name, o.Pattern))
		case tree == archive.ParamsTree:
			refuse(fmt.Sprintf("the lift %s declares a product file with the pattern %q, in the tree params, which every input view reserves. Fix the pattern.", l.name, o.Pattern))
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
	case t.dir == archive.ChecksDir:
		refuse(fmt.Sprintf("the corpus type %s declares the directory %s, a name reserved for the findings of corpus checks. Name another directory.", t.goType, t.dir))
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
	for _, c := range r.columns {
		if c.corpus == t.dir {
			refuseCorpusOfType(c, t)
		}
	}
	checkPerturbations(t)
	r.types = append(r.types, t)
}

// refuseCorpusOfType refuses a suite's Corpus that a corpus type declares:
// the suite would run over the type's archives on their raw input views.
func refuseCorpusOfType(c *column, t *corpusType) {
	refuse(fmt.Sprintf("the suite %s names the Corpus %s, and the corpus type %s declares that directory. An archive's directory gives its type: make the suite consume %s, or a stage it reaches, and remove Corpus.", c.name, t.dir, t.goType, t.goType))
}

// property returns the registered property of a name.
func (r *registrations) property(name string) (decl.Property, bool) {
	for _, p := range r.properties {
		if p.Name == name {
			return p, true
		}
	}
	return decl.Property{}, false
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
