package hypercase_test

import (
	"fmt"
	"io/fs"
	"maps"
	"path"
	"path/filepath"
	"reflect"
	"regexp"
	"slices"
	"strings"
	"testing"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/hypercase/internal/registry"
	"github.com/sdboyer/jenny"
)

// The topology grids are TestClosings' grids made from every shape a chain
// of converters takes, where each hand-picked grid takes one. A topology is
// a chain of one to maxChain converters from the corpus type Top0, of
// testdata/top0/, each a file converter (B) or a stage (N), then the suite
// list over the type the chain ends in, and the package that owns each of
// them: the module's root package, a, or ./b, with a owning one at least,
// and every stage. A package uses the converters on its tests' paths that
// it doesn't own.
//
// The converter at position k is lk, whose test passes where it errs just
// on an input that states the flaw pk. It follows its input view's lk/
// tree: a file converter as steerImport does, making its lk/out/ tree its
// product, and a stage as steerConverter does, passing its input view on.
// So the base's data, data/A1 and data/B1, sits below the out/ tree of each
// file converter in turn, and list lists the view the chain ends in.
//
// A topology's grid crosses each way the hand-picked grids make a converter
// fail, for each converter on the chain, with each edit of what the archive
// commits that they make. A converter fails by erring on the input, which
// states the flaw it errs on or doesn't, by its jenny's fault, for a file
// converter, or by its panic. The archive commits a file converter's
// product with a file changed, a file short or a file extra, or with a
// converter's tree saying it fails, in each way, for each converter that
// reads the product, a converter's outcome beside an error.txt, or list's
// files stale or with a stray. Every scenario is a hand-written variant of
// one archive, which each run reads at once. perturbationGrid gives one
// chain the perturbation t, whose variant is one to an archive, so its
// scenarios each run on an archive of its own.

// maxChain is the longest chain a topology has. On a case's path, a closing
// tells apart the converter that fails, F, the last file converter at or
// before it, R, which the update reruns, the file converter whose committed
// product the scenario edits, E, the last file converter, L, and the last
// one the case's package doesn't own, U. Chains of up to four converters
// stand them, and the case, in every order but the eight that
// ordersPastMaxChain lists, which take five converters, and
// TestTopologyOrders checks that the grids give each of the others. Five
// converters would give every order, in nearly five times the scenarios,
// more than CI's time affords.
const maxChain = 4

// The types a topology's converters take and make: Top0, the corpus type,
// and at position k, TopkB, the product of a file converter, a corpus type
// of testdata/topk/, which holds no archive, or *TopkN, a stage's.
type (
	Top0  struct{ fs.FS }
	Top1B struct{ fs.FS }
	Top2B struct{ fs.FS }
	Top3B struct{ fs.FS }
	Top4B struct{ fs.FS }
	Top1N struct{ view fs.FS }
	Top2N struct{ view fs.FS }
	Top3N struct{ view fs.FS }
	Top4N struct{ view fs.FS }
)

// A topologyValue is a value a topology's converter or list takes, which
// gives the input view it comes from.
type topologyValue interface{ topologyView() fs.FS }

func (v Top0) topologyView() fs.FS   { return v.FS }
func (v Top1B) topologyView() fs.FS  { return v.FS }
func (v Top2B) topologyView() fs.FS  { return v.FS }
func (v Top3B) topologyView() fs.FS  { return v.FS }
func (v Top4B) topologyView() fs.FS  { return v.FS }
func (v *Top1N) topologyView() fs.FS { return v.view }
func (v *Top2N) topologyView() fs.FS { return v.view }
func (v *Top3N) topologyView() fs.FS { return v.view }
func (v *Top4N) topologyView() fs.FS { return v.view }

// A topology is a chain's kinds, a letter for each converter, B or N, and
// its owners, a letter for each converter and then list's, a or b. Where
// perturbation is set, Top0 has the perturbation t, which a owns. starts
// gives, for a and then b, the position of the first converter the package
// registers, after the corpus type it starts from: 1, after Top0, or k+1,
// after the product of the file converter at k, and 0 for 1. Where shadow
// is set, b registers, in place of the stage at that position, which a
// owns, a copy of it it owns, named for it with an x: l2x for l2. Where
// third is set, a third package, ./c, starts at that position, as starts
// gives it, and owns listc, a copy of list, using every converter from its
// start, a's stage at the shadow's position among them.
type topology struct {
	kinds, owners string
	perturbation  bool
	starts        [2]int
	shadow        int
	third         int
}

// start is the position of the first converter the package pkg, a, b or c,
// registers.
func (tp topology) start(pkg byte) int {
	if pkg == 'c' {
		return tp.third
	}
	return max(tp.starts[pkg-'a'], 1)
}

// topologies are every chain of one to maxChain converters, crossed with
// every assignment of its file converters and list to a and b in which a
// owns one at least, with a owning every stage. A stage's owner moves only
// the stage's own case: a package runs the stages on its tests' paths in
// both runs, owned or used, where it reads a file converter's committed
// product in a normal run unless it owns the converter. And where b owns a
// stage, swapping a and b gives a topology here in which a does, whose
// cases stand to the file converters' owners as the stage's did.
func topologies() []topology {
	chains := []string{""}
	var all []string
	for range maxChain {
		var next []string
		for _, c := range chains {
			next = append(next, c+"B", c+"N")
		}
		chains = next
		all = append(all, chains...)
	}
	var out []topology
	for _, kinds := range all {
		for mask := range 1 << (len(kinds) + 1) {
			var owners strings.Builder
			for i := range len(kinds) + 1 {
				owners.WriteByte("ab"[mask>>i&1])
			}
			o := owners.String()
			if strings.Contains(o, "a") && !stagesOwnedByB(kinds, o) {
				out = append(out, topology{kinds: kinds, owners: o})
			}
		}
	}
	return out
}

// stagesOwnedByB reports whether owners gives b a stage of kinds.
func stagesOwnedByB(kinds, owners string) bool {
	for i := range len(kinds) {
		if kinds[i] == 'N' && owners[i] == 'b' {
			return true
		}
	}
	return false
}

func (tp topology) name() string {
	name := "topology-" + tp.kinds + "-" + tp.owners
	if tp.perturbation {
		name += "-t"
	}
	if tp.starts != [2]int{} {
		name += fmt.Sprintf("-s%d%d", tp.start('a'), tp.start('b'))
	}
	if tp.shadow > 0 {
		name += fmt.Sprintf("-x%d", tp.shadow)
	}
	if tp.third > 0 {
		name += fmt.Sprintf("-c%d", tp.third)
	}
	return name
}

// registration names the registration of the package pkg, a, b or c,
// which topologyRegistration reads.
func (tp topology) registration(pkg byte) string { return tp.name() + "-" + string(pkg) }

// topologyRegistration is the registration a name gives, as a topology's
// or a branching's registration names it.
func topologyRegistration(name string) (func(), bool) {
	if rest, ok := strings.CutPrefix(name, "branching-"); ok {
		parts := strings.Split(rest, "-")
		if len(parts) != 3 || len(parts[0]) != 6 || len(parts[1]) != 2 || len(parts[2]) != 1 {
			panic("selftest: no branching registration named " + name)
		}
		br := branching{owners: parts[0], late: [2]bool{parts[1][0] == 'l', parts[1][1] == 'l'}}
		return func() { br.register(parts[2][0]) }, true
	}
	rest, ok := strings.CutPrefix(name, "topology-")
	if !ok {
		return nil, false
	}
	parts := strings.Split(rest, "-")
	if len(parts) < 3 || len(parts[len(parts)-1]) != 1 {
		panic("selftest: no topology registration named " + name)
	}
	tp := topology{kinds: parts[0], owners: parts[1]}
	for _, p := range parts[2 : len(parts)-1] {
		switch {
		case p == "t":
			tp.perturbation = true
		case len(p) == 3 && p[0] == 's':
			tp.starts = [2]int{int(p[1] - '0'), int(p[2] - '0')}
		case len(p) == 2 && p[0] == 'x':
			tp.shadow = int(p[1] - '0')
		case len(p) == 2 && p[0] == 'c':
			tp.third = int(p[1] - '0')
		default:
			panic("selftest: no topology registration named " + name)
		}
	}
	pkg := parts[len(parts)-1][0]
	return func() { tp.register(pkg) }, true
}

// register registers the package pkg, a, b or c, of the topology: the flaws
// of its chain, the corpus type it starts from and each file converter's
// product past it, the tests it owns, and the converters it uses, those on
// its tests' paths from its start that it doesn't own, but for b the stage
// its shadow replaces, whose copy it owns. c owns listc.
func (tp topology) register(pkg byte) {
	start := tp.start(pkg)
	items := []any{project}
	if start == 1 {
		top0 := topologyTop0
		if tp.perturbation {
			top0.Perturbations = []decl.Perturbation[Top0]{topologyPerturbation}
		}
		items = append(items, top0)
	} else {
		items = append(items, topologyType(start-1))
	}
	if pkg == 'a' {
		items = append(items, rootPkg)
	}
	for k := 1; k <= len(tp.kinds); k++ {
		items = append(items, topologyFlaw(k))
		if k >= start && tp.kinds[k-1] == 'B' {
			items = append(items, topologyType(k))
		}
	}
	last := tp.last(pkg) - 1
	var owned, used []any
	for i := range tp.owners {
		switch test := tp.test(i); {
		case pkg == 'c' && i == len(tp.kinds):
			owned = append(owned, renamed(test, "listc"))
		case tp.owners[i] == pkg:
			owned = append(owned, test)
		case pkg == 'b' && i+1 == tp.shadow:
			owned = append(owned, renamed(test, fmt.Sprintf("l%dx", i+1)))
		case i < last && i+1 >= start:
			used = append(used, test)
		}
	}
	if tp.perturbation && pkg == 'a' {
		owned = append(owned, topologyPerturbation)
	}
	items = append(items, own(owned...))
	if len(used) > 0 {
		items = append(items, hypercase.Use(used...))
	}
	hypercase.Register(items...)
}

// topologyTop0 is the corpus type Top0, of testdata/top0/.
var topologyTop0 = decl.Type[Top0]{Dir: "top0", Description: "Trees of instructions, under in/<converter>/, that a chain of converters follows, and the data, under in/data/ or below a file converter's tree."}

// renamed is a copy of a converter declared as a decl.Converter, or of a
// suite, under another name.
func renamed(converter any, name string) any {
	v := reflect.New(reflect.TypeOf(converter)).Elem()
	v.Set(reflect.ValueOf(converter))
	v.FieldByName("Name").SetString(name)
	return v.Interface()
}

// topologyPerturbation is the perturbation t of Top0: it makes the base's input
// view with t/made added, and the base's t/add/ tree laid over it, so that
// a scenario that adds to that tree makes a converter fail on what t makes, and
// not on the inputs the archive holds for its variant.
var topologyPerturbation = decl.Perturbation[Top0]{
	Name:        "t",
	Description: "Adds t/made to the base, and lays the base's t/add/ tree over it.",
	Jenny: jenny.For[Top0]().New("t", func(base Top0) (jenny.Files, error) {
		paths, err := archive.Paths(base)
		if err != nil {
			return nil, err
		}
		files := map[string][]byte{"t/made": []byte("made by t\n")}
		for _, p := range paths {
			data, err := fs.ReadFile(base, p)
			if err != nil {
				return nil, err
			}
			files[p] = data
			if rel, ok := strings.CutPrefix(p, "t/add/"); ok {
				files[rel] = data
			}
		}
		var out jenny.Files
		for _, p := range slices.Sorted(maps.Keys(files)) {
			out = append(out, jenny.NewFile(p, files[p]))
		}
		return out, nil
	}),
}

func topologyFlaw(k int) decl.Flaw {
	return decl.Flaw{Name: fmt.Sprintf("p%d", k), Description: fmt.Sprintf("The input is one the converter l%d errs on.", k)}
}

func topologyType(k int) any {
	desc := fmt.Sprintf("The products of the file converter l%d.", k)
	switch k {
	case 1:
		return decl.Type[Top1B]{Dir: "top1", Description: desc}
	case 2:
		return decl.Type[Top2B]{Dir: "top2", Description: desc}
	case 3:
		return decl.Type[Top3B]{Dir: "top3", Description: desc}
	}
	return decl.Type[Top4B]{Dir: "top4", Description: desc}
}

// test is the topology's test at index i: the converter at position i+1, or
// list, past the chain.
func (tp topology) test(i int) any {
	if i == len(tp.kinds) {
		return topologyList(tp.kinds)
	}
	k := i + 1
	if k == 1 {
		return topologyConverter[Top0](tp.kinds, k)
	}
	switch b := tp.kinds[k-2] == 'B'; {
	case k == 2 && b:
		return topologyConverter[Top1B](tp.kinds, k)
	case k == 2:
		return topologyConverter[*Top1N](tp.kinds, k)
	case k == 3 && b:
		return topologyConverter[Top2B](tp.kinds, k)
	case k == 3:
		return topologyConverter[*Top2N](tp.kinds, k)
	case b:
		return topologyConverter[Top3B](tp.kinds, k)
	}
	return topologyConverter[*Top3N](tp.kinds, k)
}

// topologyConverter is the converter at position k of a chain, on In, the
// type the converter before it makes.
func topologyConverter[In topologyValue](kinds string, k int) any {
	switch b := kinds[k-1] == 'B'; {
	case k == 1 && b:
		return topologyFile[In, Top1B](kinds, k)
	case k == 1:
		return topologyStage[In](k, func(v fs.FS) *Top1N { return &Top1N{v} })
	case k == 2 && b:
		return topologyFile[In, Top2B](kinds, k)
	case k == 2:
		return topologyStage[In](k, func(v fs.FS) *Top2N { return &Top2N{v} })
	case k == 3 && b:
		return topologyFile[In, Top3B](kinds, k)
	case k == 3:
		return topologyStage[In](k, func(v fs.FS) *Top3N { return &Top3N{v} })
	case b:
		return topologyFile[In, Top4B](kinds, k)
	}
	return topologyStage[In](k, func(v fs.FS) *Top4N { return &Top4N{v} })
}

// topologyTree is where the tree of the converter at position j sits, or
// the data, for j past the chain, in the input view the converter at
// position from makes, or in the input's, for from 0: below the out/ tree
// of each file converter between them.
func topologyTree(kinds string, from, j int) string {
	var b strings.Builder
	for m := from + 1; m < j; m++ {
		if kinds[m-1] == 'B' {
			fmt.Fprintf(&b, "l%d/out/", m)
		}
	}
	if j > len(kinds) {
		return b.String() + "data/"
	}
	return b.String() + fmt.Sprintf("l%d/", j)
}

func topologyFile[In topologyValue, Out ~struct{ fs.FS }](kinds string, k int) hypercase.FileConverter[In, Out] {
	in := importedFrom(fmt.Sprintf("l%d", k))
	var product []decl.Output
	for j := k + 1; j <= len(kinds); j++ {
		product = append(product, decl.Output{Pattern: topologyTree(kinds, k, j) + "*", Description: fmt.Sprintf("What l%d does, as its tree says.", j), Inputs: in})
	}
	product = append(product, decl.Output{Pattern: topologyTree(kinds, k, len(kinds)+1) + "*", Description: "The data list lists.", Inputs: in})
	return topologyFileOf[In, Out](k, product)
}

// topologyFileOf is the file converter at position k, whose product holds
// the files product declares.
func topologyFileOf[In topologyValue, Out ~struct{ fs.FS }](k int, product []decl.Output) hypercase.FileConverter[In, Out] {
	name := fmt.Sprintf("l%d", k)
	j := jenny.For[In]().New(name, func(in In) (jenny.Files, error) {
		return steerImport(name, in.topologyView())
	})
	return hypercase.FileConverter[In, Out]{
		Name:        name,
		Description: fmt.Sprintf("Makes its input view's %s/out/ tree its product, as its %s/ tree says.", name, name),
		Outputs:     []decl.Output{{Pattern: "error.txt", Description: "Why the converter errs on the input.", Inputs: decl.FromPositions}},
		Product:     product,
		Run: func(t *hypercase.T, in In) (jenny.Files, error) {
			files, err := j.GenerateWith(t.Calls, in)
			judgeErr(t, err, topologyFlaw(k))
			return files, err
		},
	}
}

func topologyStage[In topologyValue, Out any](k int, mk func(fs.FS) Out) hypercase.Converter[In, Out] {
	name := fmt.Sprintf("l%d", k)
	return hypercase.Converter[In, Out]{
		Name:        name,
		Description: fmt.Sprintf("Passes its input view on, as its %s/ tree says.", name),
		Outputs:     converterOutputs,
		Run: func(t *hypercase.T, in In) (Out, error) {
			err := steerConverter(t, name, in.topologyView())
			judgeErr(t, err, topologyFlaw(k))
			if err != nil {
				var none Out
				return none, err
			}
			return mk(in.topologyView()), nil
		},
	}
}

// topologyList is list over the type a chain ends in.
func topologyList(kinds string) any {
	switch b := kinds[len(kinds)-1] == 'B'; {
	case len(kinds) == 1 && b:
		return topologySuite[Top1B]()
	case len(kinds) == 1:
		return topologySuite[*Top1N]()
	case len(kinds) == 2 && b:
		return topologySuite[Top2B]()
	case len(kinds) == 2:
		return topologySuite[*Top2N]()
	case len(kinds) == 3 && b:
		return topologySuite[Top3B]()
	case len(kinds) == 3:
		return topologySuite[*Top3N]()
	case b:
		return topologySuite[Top4B]()
	}
	return topologySuite[*Top4N]()
}

func topologySuite[T topologyValue]() hypercase.Suite[T] {
	return hypercase.Suite[T]{
		Name:        "list",
		Description: "Lists the files of the input view the chain ends in, with their bytes.",
		Outputs:     []decl.Output{{Pattern: "files.txt", Description: "How many files the view holds, then each one's path and bytes, quoted.", Inputs: wholeView}},
		Run: func(t *hypercase.T, in T) {
			view := in.topologyView()
			paths, err := archive.Paths(view)
			if err != nil {
				t.Fatal(err)
			}
			var b strings.Builder
			fmt.Fprintf(&b, "%d files\n", len(paths))
			for _, p := range paths {
				data, err := fs.ReadFile(view, p)
				if err != nil {
					t.Fatal(err)
				}
				fmt.Fprintf(&b, "%s %q\n", p, data)
			}
			t.WriteFile("files.txt", []byte(b.String()))
		},
	}
}

// topologyGrids are the topology grids, one for each topology, and
// perturbationGrid.
func topologyGrids() []closingGrid {
	var gs []closingGrid
	for _, tp := range topologies() {
		gs = append(gs, tp.grid())
	}
	return append(gs, perturbationGrid())
}

// perturbationGrid is the grid of the topology NB, a stage, l1, then a file
// converter, l2, then list, which a owns, with the perturbation t. Its
// scenarios run on archives of their own, each of which the first update
// writes, with t's variant. One that adds l1's error to the base's t/add/
// tree makes l1 err on what t makes, which the update stages the variant
// on, and not the inputs the archive holds for it: in the update,
// converting stops at l1, before the variant's cases past it and every file
// converter on their paths. Each is crossed with an edit of what the
// archive commits for the variant.
func perturbationGrid() closingGrid {
	tp := topology{kinds: "NB", owners: "aaa", perturbation: true}
	g := closingGrid{name: tp.name(), fixture: "empty", archive: "testdata/top0/base.txtar", pkgs: []childRun{{pkg: "", registration: tp.registration('a')}}}
	at := topologyTree(tp.kinds, 0, len(tp.kinds)+1)
	base := fmt.Sprintf("A chain of converters, each following its tree.\n-- in/%sA1 --\n1\n-- in/%sB1 --\n2\n", at, at)
	g.prep = func(s *sandbox) { s.write(g.archive, []byte(base), "the topology's base") }
	const v = "perturbation/t/go/"
	fails := []gridEdit{
		{"no converter fails", func(*archive.Archive) {}},
		{"t makes l1 err", insert("in/t/add/l1/error", "l1 errs on the input\n", "out/")},
	}
	commits := []gridEdit{
		{"the archive commits what the first update wrote", func(*archive.Archive) {}},
		{"l1's error committed", set(v+"out/l1/go/error.txt", "stale\n")},
		{"l2's product with a file changed", set(v+"via/l2/go/"+topologyTree(tp.kinds, 2, len(tp.kinds)+1)+"A1", "9\n")},
		{"list's files stale", set(v+"out/list/go/files.txt", "0 files\n")},
	}
	g.scenarios = cross(fails, commits)
	return g
}

// A topologyEdit is one side of a topology's scenario: an edit of the
// variant whose sections start with a prefix, which says what it does. at
// is the position of the converter it makes fail, for a way a converter
// fails, and of the file converter whose committed product it edits, for an
// edit of what the archive commits, and 0 for an edit that does neither.
type topologyEdit struct {
	name, does string
	at         int
	fn         func(prefix string) func(a *archive.Archive)
}

// A topologyScenario is one of a topology's scenarios: a way one converter
// fails, under the variant's in/, crossed with an edit of what the archive
// commits for the variant.
type topologyScenario struct {
	name         string
	fail, commit topologyEdit
}

// scenarios are the topology's scenarios: each way the hand-picked grids
// make a converter on the chain fail, and none, crossed with each edit of
// what the archive commits that they make, and none.
func (tp topology) scenarios() []topologyScenario {
	n := len(tp.kinds)
	none := func(string) func(*archive.Archive) { return func(*archive.Archive) {} }
	setAt := func(name, data string) func(string) func(*archive.Archive) {
		return func(prefix string) func(*archive.Archive) { return set(prefix+name, data) }
	}
	fails := []topologyEdit{{"none", "no converter fails", 0, none}}
	commits := []topologyEdit{{"none", "the archive commits what the first update wrote", 0, none}}
	data := func(k int) string { return fmt.Sprintf("via/l%d/go/%s", k, topologyTree(tp.kinds, k, n+1)) }
	for k := 1; k <= n; k++ {
		l := fmt.Sprintf("l%d", k)
		tree := "in/" + topologyTree(tp.kinds, 0, k)
		stated := func(prefix string) func(*archive.Archive) {
			return seq(set(prefix+"flaws", fmt.Sprintf("p%d\n", k)), set(prefix+tree+"error", l+" errs on the input\n"))
		}
		fails = append(fails,
			topologyEdit{l + "-errs-stated", fmt.Sprintf("%s errs on the input, which states p%d", l, k), k, stated},
			topologyEdit{l + "-errs", l + " errs on the input, which states no flaw", k, setAt(tree+"error", l+" errs on the input\n")})
		if tp.kinds[k-1] == 'B' {
			short := func(prefix string) func(*archive.Archive) { return drop(prefix + data(k) + "A1") }
			fails = append(fails, topologyEdit{l + "-faults", l + "'s jenny fails", k, setAt(tree+"fail", l+"'s jenny fails\n")})
			commits = append(commits,
				topologyEdit{l + "-product-changed", "the archive commits " + l + "'s product with a file changed", k, setAt(data(k)+"A1", "9\n")},
				topologyEdit{l + "-product-short", "the archive commits " + l + "'s product short of a file", k, short},
				topologyEdit{l + "-product-extra", "the archive commits " + l + "'s product with a file it doesn't make", k, setAt(data(k)+"Z9", "9\n")})
			// A converter that reads the product, up to the next file
			// converter, fails on what it commits, in each way, where it
			// doesn't on what lk makes.
			for j := k + 1; j <= n; j++ {
				lj, at := fmt.Sprintf("l%d", j), fmt.Sprintf("via/l%d/go/%s", k, topologyTree(tp.kinds, k, j))
				was := "the archive commits " + l + "'s product with " + lj + "'s tree saying "
				commits = append(commits, topologyEdit{l + "-product-makes-" + lj + "-err", was + "it errs on the input", k, setAt(at+"error", lj+" errs on the input\n")})
				if tp.kinds[j-1] == 'B' {
					commits = append(commits, topologyEdit{l + "-product-makes-" + lj + "-fault", was + "its jenny fails", k, setAt(at+"fail", lj+"'s jenny fails\n")})
				}
				commits = append(commits, topologyEdit{l + "-product-makes-" + lj + "-panic", was + "it panics", k, setAt(at+"panic", lj+" panics\n")})
				if tp.kinds[j-1] == 'B' {
					break
				}
			}
		}
		fails = append(fails, topologyEdit{l + "-panics", l + " panics", k, setAt(tree+"panic", l+" panics\n")})
		commits = append(commits, topologyEdit{l + "-error-committed", "the archive commits an error.txt of " + l + "'s that its run doesn't write", 0, setAt(archive.InputID{}.Out(goTest(l), "error.txt").String(), "stale\n")})
	}
	commits = append(commits,
		topologyEdit{"list-files-stale", "the archive commits list's files stale", 0, setAt("out/list/go/files.txt", "0 files\n")},
		topologyEdit{"list-stray", "the archive commits a file of list's that it doesn't make", 0, setAt("out/list/go/stray.txt", "a stray\n")})
	var out []topologyScenario
	for _, f := range fails {
		for _, c := range commits {
			out = append(out, topologyScenario{"f-" + f.name + "-c-" + c.name, f, c})
		}
	}
	return out
}

// grid is the topology's grid. Each scenario is a hand-written variant of
// the base, which the first update writes as it writes the base, and which
// the scenario then edits.
func (tp topology) grid() closingGrid {
	n := len(tp.kinds)
	g := closingGrid{name: tp.name(), fixture: "empty", archive: "testdata/top0/base.txtar", packed: true, unowned: map[string]string{}}
	two := strings.Contains(tp.owners, "b")
	g.pkgs = []childRun{{pkg: "", registration: tp.registration('a')}}
	if two {
		g.pkgs = append(g.pkgs, childRun{pkg: "b", registration: tp.registration('b')})
	}
	// Each test's case, in the package that owns it, past the last file
	// converter on its path that the package doesn't own.
	testName := func(i int) string {
		if i == n {
			return "list"
		}
		return fmt.Sprintf("l%d", i+1)
	}
	for i := range tp.owners {
		for j := i - 1; j >= 0; j-- {
			if tp.kinds[j] == 'B' && tp.owners[j] != tp.owners[i] {
				pkg := map[byte]string{'a': ".", 'b': "b"}[tp.owners[i]]
				g.unowned[pkg+" "+testName(i)] = testName(j)
				break
			}
		}
	}
	var b strings.Builder
	at := topologyTree(tp.kinds, 0, n+1)
	fmt.Fprintf(&b, "A chain of converters, each following its tree.\n-- in/%sA1 --\n1\n-- in/%sB1 --\n2\n", at, at)
	for _, sc := range tp.scenarios() {
		f, c := sc.fail, sc.commit
		prefix := packedPrefix(sc.name) + "/"
		// A variant changes a file of the base: each adds its name, in a
		// tree no converter reads, which no file converter's product holds.
		fmt.Fprintf(&b, "-- %sabout --\n%s, and %s.\n-- %sin/scenario/name --\n%s\n", prefix, strings.ToUpper(f.does[:1])+f.does[1:], c.does, prefix, sc.name)
		g.scenarios = append(g.scenarios, gridScenario{name: sc.name, edits: []gridEdit{{f.name, f.fn(prefix)}, {c.name, c.fn(prefix)}}})
	}
	g.prep = func(s *sandbox) {
		s.write(g.archive, []byte(b.String()), "the topology's base, and a variant for each scenario")
		if two {
			s.write("b/corpus_test.go", []byte(packageTestFile), "./b is a package with tests")
		}
	}
	return g
}

// pathOrder words the order in which the converters a closing tells apart
// stand on the path of a case, and the case, c, on a chain of kinds: the
// case is the test at position c, list's past the chain. The converter at
// position f fails, F, for f other than 0, and R is the last file converter
// at or before it, where it is on the case's path; E is the file converter
// at position e, whose committed product the scenario edits, for e other
// than 0; L is the last file converter on the case's path, and U the last
// there that unowned says the case's package doesn't own. A converter past
// the case is none of its: neither the case's run nor what the archive
// commits for it reads what that converter makes. Labels at one position
// are joined by =, in their order, and positions by <, along the chain.
func pathOrder(kinds string, c, f, e int, unowned func(j int) bool) string {
	at := map[int][]string{c: {"c"}}
	lastFile := func(j int) int {
		for ; j >= 1 && kinds[j-1] != 'B'; j-- {
		}
		return j
	}
	if f > 0 && f <= c {
		at[f] = append(at[f], "F")
		if r := lastFile(f); f < c && r > 0 {
			at[r] = append(at[r], "R")
		}
	}
	if e > 0 && e <= c {
		at[e] = append(at[e], "E")
	}
	if l := lastFile(c - 1); l > 0 {
		at[l] = append(at[l], "L")
	}
	for j := lastFile(c - 1); j > 0; j = lastFile(j - 1) {
		if unowned(j) {
			at[j] = append(at[j], "U")
			break
		}
	}
	var groups []string
	for _, p := range slices.Sorted(maps.Keys(at)) {
		slices.Sort(at[p])
		groups = append(groups, strings.Join(at[p], "="))
	}
	return strings.Join(groups, "<")
}

// An orderChain is the shortest chain that gives an order, as chainOrders
// finds it: its kinds, the case's position, the failing converter's, the
// edited product's, and the last unowned file converter's, 0 for none.
type orderChain struct {
	kinds         string
	c, f, e, last int
}

// chainOrders gives each order pathOrder words on some chain of up to
// longest converters, of each kind, for each case, failing converter or
// none, edited product or none, and last file converter on the case's path
// that its package doesn't own or none, with the shortest such chain.
func chainOrders(longest int) map[string]orderChain {
	out := map[string]orderChain{}
	for n := 1; n <= longest; n++ {
		for mask := range 1 << n {
			var b strings.Builder
			var fileAt []int
			for j := range n {
				b.WriteByte("NB"[mask>>j&1])
				if mask>>j&1 == 1 {
					fileAt = append(fileAt, j+1)
				}
			}
			kinds := b.String()
			for c := 1; c <= n+1; c++ {
				for f := range n + 1 {
					for _, e := range append([]int{0}, fileAt...) {
						for _, u := range append([]int{0}, fileAt...) {
							if u >= c {
								continue
							}
							o := pathOrder(kinds, c, f, e, func(j int) bool { return j == u })
							if _, ok := out[o]; !ok {
								out[o] = orderChain{kinds, c, f, e, u}
							}
						}
					}
				}
			}
		}
	}
	return out
}

// ordersPastMaxChain are the orders, as pathOrder words them, that only a
// chain of more than maxChain converters gives.
var ordersPastMaxChain = []string{
	"E<R<F<U<L<c",
	"E<U<R<F<L<c",
	"R<F<E<U<L<c",
	"R<F<U<E<L<c",
	"R<F<U<L<E=c",
	"U<E<R<F<L<c",
	"U<R<F<E<L<c",
	"U<R<F<L<E=c",
}

// TestTopologyOrders: the topology grids give each order, as pathOrder
// words it, in which a chain of up to maxChain converters stands the
// converters a closing tells apart on a case's path, and the case: some
// scenario of some topology gives a case whose path stands them so.
// ordersPastMaxChain lists the orders only a longer chain gives. An order
// labels five converters, and a converter no label names can be dropped
// from a chain with the order kept, so chains of six converters give every
// order any chain gives: the sixth converter adds none, as the test checks.
func TestTopologyOrders(t *testing.T) {
	t.Parallel()
	const longest = 6
	possible := chainOrders(longest)
	realized := map[string]string{} // each order, and the first scenario and case that gives it
	for _, tp := range topologies() {
		for _, sc := range tp.scenarios() {
			for i := range tp.owners {
				o := pathOrder(tp.kinds, i+1, sc.fail.at, sc.commit.at, func(j int) bool { return tp.owners[j-1] != tp.owners[i] })
				if _, ok := realized[o]; !ok {
					realized[o] = fmt.Sprintf("%s, %s, the case of the test at %d", tp.name(), sc.name, i+1)
				}
			}
		}
	}
	var past []string
	for _, o := range slices.Sorted(maps.Keys(possible)) {
		ch := possible[o]
		_, ok := realized[o]
		switch n := len(ch.kinds); {
		case n == longest:
			t.Errorf("only a chain of %d converters gives the order %s, %+v, so a longer one may give others: an order labels five converters", longest, o, ch)
		case n > maxChain:
			past = append(past, o)
			if ok {
				t.Errorf("%s gives the order %s, which only a chain of %d converters gives", realized[o], o, n)
			}
		case !ok:
			t.Errorf("no scenario of the topology grids gives a case whose path stands the converters in the order %s, which a chain of %d converters gives: %+v", o, n, ch)
		}
	}
	for _, o := range slices.Sorted(maps.Keys(realized)) {
		if _, ok := possible[o]; !ok {
			t.Errorf("%s gives the order %s, which no chain gives", realized[o], o)
		}
	}
	if !slices.Equal(past, ordersPastMaxChain) {
		t.Errorf("the orders only a chain of more than %d converters gives are\n%q\nand ordersPastMaxChain lists\n%q", maxChain, past, ordersPastMaxChain)
	}
	t.Logf("the topology grids give %d of the %d orders any chain gives", len(realized), len(possible))
}

// maxUsedChain is the longest chain usedPathTopologies gives.
const maxUsedChain = 3

// usedPathTopologies are the topologies, of chains of one to maxUsedChain
// converters, in which packages reach the converters they use in every way
// the root-package check tells apart, and topologies doesn't give: a and b
// each own a test, a package starts from Top0 or from the product of any
// file converter before the first test it owns, owns or uses each converter
// past its start up to its last test, and finds the owner of each converter
// it uses starting at or before it; and b may register, in place of a stage
// a owns that b would use, a copy of it it owns, its shadow. So a package
// uses a converter from a corpus its owner doesn't run it over where the
// user starts earlier, and by another path where one of them reaches it
// through the shadow, and each beside topologies that differ in a start or
// a shadow, which the check accepts.
func usedPathTopologies() []topology {
	in := map[topology]bool{}
	for _, tp := range topologies() {
		in[tp] = true
	}
	var out []topology
	for n := 1; n <= maxUsedChain; n++ {
		for kmask := range 1 << n {
			var kb strings.Builder
			for i := range n {
				kb.WriteByte("BN"[kmask>>i&1])
			}
			kinds := kb.String()
			starts := []int{1}
			for k := 1; k <= n; k++ {
				if kinds[k-1] == 'B' {
					starts = append(starts, k+1)
				}
			}
			for omask := range 1 << (n + 1) {
				var ob strings.Builder
				for i := range n + 1 {
					ob.WriteByte("ab"[omask>>i&1])
				}
				owners := ob.String()
				if !strings.Contains(owners, "a") || !strings.Contains(owners, "b") {
					continue
				}
				for _, sa := range starts {
					for _, sb := range starts {
						tp := topology{kinds: kinds, owners: owners, starts: [2]int{sa, sb}}
						if !tp.usesOwned() {
							continue
						}
						shadows := []int{0}
						last := strings.LastIndexByte(owners, 'b') + 1
						for j := sb; j < last && j <= n; j++ {
							if kinds[j-1] == 'N' && owners[j-1] == 'a' {
								shadows = append(shadows, j)
							}
						}
						for _, x := range shadows {
							tp.shadow = x
							if sa == 1 && sb == 1 && x == 0 {
								tp.starts = [2]int{}
								if in[tp] {
									continue
								}
							}
							out = append(out, tp)
						}
					}
				}
			}
		}
	}
	return out
}

// usesOwned reports whether each package starts at or before the first
// test it owns, listc for c, and each converter a package uses has an owner
// that starts at or before it.
func (tp topology) usesOwned() bool {
	for _, p := range tp.pkgs() {
		first := strings.IndexByte(tp.owners, p) + 1
		if p == 'c' {
			first = len(tp.kinds) + 1
		}
		if tp.start(p) > first {
			return false
		}
		for k := tp.start(p); k < tp.last(p); k++ {
			if o := tp.owners[k-1]; o != p && tp.start(o) > k {
				return false
			}
		}
	}
	return true
}

// last is the position of the last test the package pkg owns: for c,
// listc's, past the chain.
func (tp topology) last(pkg byte) int {
	if pkg == 'c' {
		return len(tp.kinds) + 1
	}
	return strings.LastIndexByte(tp.owners, pkg) + 1
}

// thirdPackageCandidates are the topologies of topologies, of chains of up
// to maxUsedChain converters, and of usedPathTopologies, with ./c added,
// from each start from which the converters it uses have owners that start
// at or before them.
func thirdPackageCandidates() []topology {
	var bases []topology
	for _, tp := range topologies() {
		if len(tp.kinds) <= maxUsedChain {
			bases = append(bases, tp)
		}
	}
	var out []topology
	for _, tp := range append(bases, usedPathTopologies()...) {
		starts := []int{1}
		for k := 1; k <= len(tp.kinds); k++ {
			if tp.kinds[k-1] == 'B' {
				starts = append(starts, k+1)
			}
		}
		for _, c := range starts {
			tp.third = c
			if tp.usesOwned() {
				out = append(out, tp)
			}
		}
	}
	return out
}

// thirdPackageTopologies are thirdPackageCandidates, one for each signature
// c's converters give, as usedSignature words it. The pruning rests on
// usedPaths reading no more of c's uses than the signature holds: it
// compares each use with the converter's owner's entry alone. No run checks
// the root-package check over the candidates it drops, and
// TestThirdPackageSignatures checks refusals, the oracle, alone. What a and
// b do, the topologies without c vary.
func thirdPackageTopologies() []topology {
	var out []topology
	seen := map[string]bool{}
	for _, tp := range thirdPackageCandidates() {
		if sig := tp.usedSignature('c'); !seen[sig] {
			seen[sig] = true
			out = append(out, tp)
		}
	}
	return out
}

// TestThirdPackageSignatures: of thirdPackageCandidates, those that give
// c one signature, as usedSignature words it, get the same refusals for c
// from refusals, the oracle: the oracle reads no more of c's uses than
// the signature holds. It runs no package, so it checks the oracle
// against itself, and not the root-package check over the candidates
// thirdPackageTopologies drops.
func TestThirdPackageSignatures(t *testing.T) {
	t.Parallel()
	byUser := func(tp topology, user string) []usedRefusal {
		return slices.DeleteFunc(tp.refusals(), func(r usedRefusal) bool { return r.user != user })
	}
	first := map[string]topology{}
	for _, tp := range thirdPackageCandidates() {
		sig := tp.usedSignature('c')
		kept, ok := first[sig]
		if !ok {
			first[sig] = tp
			continue
		}
		if got, want := byUser(tp, "./c"), byUser(kept, "./c"); !slices.Equal(got, want) {
			t.Errorf("%s and %s give c the signature\n%s\nand refusals gives c\n%s\nand\n%s", tp.name(), kept.name(), sig, refusalLines(got), refusalLines(want))
		}
	}
	t.Logf("%d candidates give %d signatures", len(thirdPackageCandidates()), len(first))
}

// usedSignature is what the root-package check reads of the converters the
// package pkg uses: each one's name and owner, and its paths in pkg's
// registry and in its owner's, each as route shows it.
func (tp topology) usedSignature(pkg byte) string {
	var b strings.Builder
	for k := tp.start(pkg); k < tp.last(pkg); k++ {
		o := tp.owner(pkg, k)
		if o == pkg {
			continue
		}
		converter := fmt.Sprintf("l%d", k)
		fmt.Fprintf(&b, "%s, owned by %s:", converter, pkgDir(o))
		for _, c := range tp.corpora(pkg, k) {
			fmt.Fprintf(&b, " %s;", usedRoute(fmt.Sprintf("top%d", c), tp.converters(pkg, k, c), converter))
		}
		b.WriteString(" owned:")
		for _, c := range tp.corpora(o, k) {
			fmt.Fprintf(&b, " %s;", usedRoute(fmt.Sprintf("top%d", c), tp.converters(o, k, c), converter))
		}
		b.WriteString("\n")
	}
	return b.String()
}

// corpora are the positions of the corpus types from which the package
// pkg reaches the test at position j: its start's, and each file
// converter's past it, before j.
func (tp topology) corpora(pkg byte, j int) []int {
	start := tp.start(pkg)
	out := []int{start - 1}
	for k := start; k < j; k++ {
		if tp.kinds[k-1] == 'B' {
			out = append(out, k)
		}
	}
	return out
}

// converters names the converters the package pkg reaches the test at
// position j through from the corpus type at position c, nearest the test
// first.
func (tp topology) converters(pkg byte, j, c int) []string {
	out := []string{}
	for m := j - 1; m > c; m-- {
		name := fmt.Sprintf("l%d", m)
		if tp.owner(pkg, m) == 'b' && m == tp.shadow {
			name += "x"
		}
		out = append(out, name)
	}
	return out
}

// owner is the package that owns the converter at position k that the
// package pkg registers: b for its shadow.
func (tp topology) owner(pkg byte, k int) byte {
	if k == tp.shadow && pkg == 'b' {
		return 'b'
	}
	return tp.owners[k-1]
}

// A usedRefusal is one failure of the root-package check over a converter a
// package uses: the user's directory, the owner's, the corpus, the
// converter, the user's path from the corpus to the converter, and the
// owner's, or none where the owner doesn't run the converter over the
// corpus, each path as route shows it.
type usedRefusal struct{ user, owner, corpus, converter, mine, theirs string }

// usedRoute shows the path from the corpus to the converter through
// converters, nearest the converter first, as route shows it.
func usedRoute(corpus string, converters []string, converter string) string {
	s := "testdata/" + corpus + "/"
	for i := len(converters) - 1; i >= 0; i-- {
		s += " → " + converters[i]
	}
	return s + " → " + converter
}

// pkgDir is the directory of the package pkg, a, b or c, as the
// root-package check names it.
func pkgDir(pkg byte) string {
	if pkg == 'a' {
		return "."
	}
	return "./" + string(pkg)
}

// refusals are the root-package check's failures over the topology, from
// its description alone: one for each package that uses a converter, and
// each corpus it reaches the converter from that the converter's owner
// doesn't reach it from alike, as where the user starts earlier, or reaches
// it by another path, as through b's shadow.
func (tp topology) refusals() []usedRefusal {
	var out []usedRefusal
	for _, u := range tp.pkgs() {
		for k := tp.start(u); k < tp.last(u); k++ {
			o := tp.owner(u, k)
			if o == u {
				continue
			}
			converter := fmt.Sprintf("l%d", k)
			for _, c := range tp.corpora(u, k) {
				corpus := fmt.Sprintf("top%d", c)
				r := usedRefusal{pkgDir(u), pkgDir(o), corpus, converter, usedRoute(corpus, tp.converters(u, k, c), converter), ""}
				switch {
				case !slices.Contains(tp.corpora(o, k), c):
				case !slices.Equal(tp.converters(u, k, c), tp.converters(o, k, c)):
					r.theirs = usedRoute(corpus, tp.converters(o, k, c), converter)
				default:
					continue
				}
				out = append(out, r)
			}
		}
	}
	return out
}

// usedFailure is the first line of a failure of the root-package check over
// a converter a package uses: the converter's name, before its language,
// the user, the user's path and its corpus, the owner, and the corpus the
// owner doesn't run the converter over, or the owner's path.
var usedFailure = regexp.MustCompile(`the converter (\S+)/go is used by (\S+) on the path (testdata/(\w+)/(?: → \S+)*), and (\S+), which owns it, (?:doesn't run it over testdata/(\w+)/|runs it on the path (testdata/\w+/(?: → \S+)*)), so `)

// usedFailures reads the root-package check's failures over converters
// packages use in out, each as a usedRefusal, sorted, and fails where one
// names its converter or its corpus twice otherwise, or where a failure it
// can't read speaks of a used converter.
func usedFailures(t *testing.T, out string) []usedRefusal {
	t.Helper()
	var got []usedRefusal
	ms := usedFailure.FindAllStringSubmatch(out, -1)
	for _, m := range ms {
		r := usedRefusal{m[2], m[5], m[4], m[1], m[3], m[7]}
		if m[6] != "" && m[6] != r.corpus {
			t.Errorf("a failure names the corpora testdata/%s/ and testdata/%s/: %q", r.corpus, m[6], m[0])
		}
		for _, p := range []string{r.mine, r.theirs} {
			if p != "" && (!strings.HasPrefix(p, "testdata/"+r.corpus+"/") || !strings.HasSuffix(p, " → "+r.converter)) {
				t.Errorf("a failure over %s from testdata/%s/ gives the path %s: %q", r.converter, r.corpus, p, m[0])
			}
		}
		got = append(got, r)
	}
	if n := strings.Count(out, " is used by "); n != len(ms) {
		t.Errorf("of the %d failures over used converters, %d can be read:\n%s", n, len(ms), out)
	}
	sortRefusals(got)
	return got
}

func sortRefusals(rs []usedRefusal) {
	slices.SortFunc(rs, func(a, b usedRefusal) int { return strings.Compare(fmt.Sprint(a), fmt.Sprint(b)) })
}

// A pathTopology is what TestTopologyPaths runs: a topology, or a
// branching.
type pathTopology interface {
	name() string
	sandbox(t *testing.T) (*sandbox, closingGrid)
	refusals() []usedRefusal
	checkPaths(t *testing.T, s *sandbox)
}

// TestTopologyPaths: over every topology, perturbationGrid's,
// usedPathTopologies', thirdPackageTopologies' and the branchings', the
// registry of each package records each test's paths as the topology gives
// them: one from the corpus type the package starts from, and one from the
// product of each file converter past it before the test, each naming the
// converters between, nearest the test first, with b's shadow for the stage
// it replaces. And after the first update, the root-package check fails
// exactly where refusals, worked out from the topology alone, says: the
// failures name the users, owners, corpora, converters and paths it gives,
// each once. Every other run of a topology it accepts passes. In one it
// refuses, a package's run may fail in its cases too, each a case of an
// input of a corpus refusals gives the package, past a converter refusals
// gives it from that corpus, whose case of the input no package writes: the
// run reads the converter's committed outcome. A run fails in nothing else,
// but the root package's, where the root-package check fails on used
// converters, and a package's run other than the root package's that fails,
// fails in such a case.
func TestTopologyPaths(t *testing.T) {
	t.Parallel()
	var tps []pathTopology
	family := map[string]string{} // each topology's family, by its name
	add := func(name string, tp pathTopology) {
		tps = append(tps, tp)
		family[tp.name()] = name
	}
	for _, tp := range append(topologies(), topology{kinds: "NB", owners: "aaa", perturbation: true}) {
		add("topologies and perturbationGrid", tp)
	}
	for _, tp := range usedPathTopologies() {
		add("usedPathTopologies", tp)
	}
	for _, tp := range thirdPackageTopologies() {
		add(fmt.Sprintf("thirdPackageTopologies, of %d candidates", len(thirdPackageCandidates())), tp)
	}
	for _, br := range branchings() {
		add("branchings", br)
	}
	counts := map[string][2]int{} // family → topologies, refused
	for _, tp := range tps {
		c := counts[family[tp.name()]]
		c[0]++
		if len(tp.refusals()) > 0 {
			c[1]++
		}
		counts[family[tp.name()]] = c
	}
	for _, f := range slices.Sorted(maps.Keys(counts)) {
		t.Logf("%s: %d topologies, of which the root-package check refuses %d", f, counts[f][0], counts[f][1])
	}
	for _, tp := range tps {
		t.Run(tp.name(), func(t *testing.T) {
			t.Parallel()
			s, g := tp.sandbox(t)
			want := tp.refusals()
			sortRefusals(want)
			dir := t.TempDir()
			for i, r := range g.runAll(s, false, filepath.Join(dir, "normal")) {
				user := "."
				if g.pkgs[i].pkg != "" {
					user = "./" + g.pkgs[i].pkg
				}
				switch {
				case len(want) == 0:
					if !r.ok() {
						t.Errorf("the run of %s failed:\n%s", user, s.shown(r))
					}
					continue
				case i == 0 && r.ok():
					t.Errorf("the root-package check accepts the topology, and should refuse\n%s", refusalLines(want))
				case i == 0:
					if got := usedFailures(t, string(r.out)); !slices.Equal(got, want) {
						t.Errorf("the root-package check refuses\n%s\nand should refuse\n%s\n%s", refusalLines(got), refusalLines(want), s.shown(r))
					}
				}
				if r.ok() {
					continue
				}
				failed := map[string]bool{}
				for _, o := range readObserved(t, filepath.Join(dir, fmt.Sprintf("normal-%d.jsonl", i))) {
					if o.Record != "case" || !o.Failed {
						continue
					}
					failed["TestCorpus/"+o.Input+"/"+o.Test] = true
					corpus, _, _ := strings.Cut(o.Input, "/")
					if !slices.ContainsFunc(want, func(w usedRefusal) bool {
						return w.user == user && w.corpus == corpus && slices.Contains(o.Path, w.converter)
					}) {
						t.Errorf("%s's case %s of %s failed, past the file converters %v, of which refusals gives it none from testdata/%s/:\n%s", user, o.Test, o.Input, o.Path, corpus, s.shown(r))
					}
				}
				if i > 0 && len(failed) == 0 {
					t.Errorf("the run of %s failed in none of its cases:\n%s", user, s.shown(r))
				}
				if test, msg, ok := failureOutside(string(r.out), failed, i == 0); ok {
					t.Errorf("the run of %s fails in %s, which is none of its failed cases, and not on a used converter: %s\n%s", user, test, msg, s.shown(r))
				}
			}
			tp.checkPaths(t, s)
		})
	}
}

// TestTopologyUsedPathLeft: in the topology BN, ./b owns the file converter
// l1, and . the stage l2 and list, starting from Top1B, the product of
// l1; ./c, which owns listc, starts from Top0, and so reaches l2 from
// testdata/top0/ through l1, where . doesn't run l2. The root-package
// check fails once, and applying the second way the failure states ends
// it: ./c no longer reaches l2 from testdata/top0/, starting from Top1B,
// and its cases of top0's base, which no package writes then, are
// deleted. Every run passes then. TestChainRootCheckUsedPath applies the
// first way, and TestRootCheckUsedPath both ways a failure over a path
// other than the owner's states.
func TestTopologyUsedPathLeft(t *testing.T) {
	t.Parallel()
	tp := topology{kinds: "BN", owners: "baa", starts: [2]int{2, 1}, third: 1}
	want := []usedRefusal{{"./c", ".", "top0", "l2", "testdata/top0/ → l1 → l2", ""}}
	if got := tp.refusals(); !slices.Equal(got, want) {
		t.Fatalf("refusals gives\n%s\nwhere the test expects\n%s", refusalLines(got), refusalLines(want))
	}
	s, _ := tp.sandbox(t)
	r := s.normal(tp.registration('a'))
	s.fails(r, "the converter l2/go is used by ./c on the path testdata/top0/ → l1 → l2, and ., which owns it, doesn't run it over testdata/top0/, so no package writes its cases of that corpus's inputs, which ./c's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either . runs l2 over testdata/top0/ by that path, or ./c doesn't reach l2 from testdata/top0/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.")
	if n := strings.Count(r.out, " is used by "); n != 1 {
		t.Errorf("the root-package check fails %d times on used converters, and should fail once", n)
	}

	left := tp
	left.third = 2
	s.edit("testdata/top0/base.txtar", "delete ./c's cases of top0's base, which no package writes now", drop("out/listc/go/"))
	s.passes(s.run("c", left.registration('c'), true))
	s.passes(s.normal(left.registration('a')))
	s.passes(s.run("b", left.registration('b'), false))
	s.passes(s.run("c", left.registration('c'), false))
	if got := left.refusals(); len(got) > 0 {
		t.Errorf("refusals gives\n%s\nwhere ./c starts from Top1B", refusalLines(got))
	}
	left.checkPaths(t, s)
	s.done()
}

// cycleRegistrations are TestUsedPathWayClosesCycle's: . owns the stages
// l2, from Top0, and l3, from l2's product, and the file converter l1, from
// l3's product to Top1B, and ./b starts from Top1B, owns l2b, a stage from
// Top1B to l2's product, and list, over l3's, and uses l3. cycle-a-l2b
// has . use l2b too, and cycle-a-l2b-no-l1 also gives up l1.
var cycleRegistrations = func() map[string]func() {
	l2 := topologyStage[Top0](2, func(v fs.FS) *Top2N { return &Top2N{v} })
	l3 := topologyStage[*Top2N](3, func(v fs.FS) *Top3N { return &Top3N{v} })
	l1 := topologyFileOf[*Top3N, Top1B](1, []decl.Output{{Pattern: "data/*", Description: "The data list lists.", Inputs: importedFrom("l1")}})
	l2b := renamed(topologyStage[Top1B](2, func(v fs.FS) *Top2N { return &Top2N{v} }), "l2b")
	register := func(items ...any) func() {
		return func() {
			hypercase.Register(append(items, project, topologyType(1), topologyFlaw(1), topologyFlaw(2), topologyFlaw(3))...)
		}
	}
	return map[string]func(){
		"cycle-a":           register(rootPkg, topologyTop0, own(l2, l3, l1)),
		"cycle-b":           register(own(l2b, topologySuite[*Top3N]()), hypercase.Use(l3)),
		"cycle-a-l2b":       register(rootPkg, topologyTop0, own(l2, l3, l1), hypercase.Use(l2b)),
		"cycle-a-l2b-no-l1": register(rootPkg, topologyTop0, own(l2, l3), hypercase.Use(l2b)),
	}
}()

// TestUsedPathWayClosesCycle: over cycleRegistrations, . doesn't run l3
// over testdata/top1/, which ./b reaches it from through l2b, and the
// root-package check fails once, saying so, and that making a way true
// may need other registrations to change. Taking the first way alone, .
// using l2b to run l3 over testdata/top1/ as ./b does, closes the cycle
// l3, l1, l2b, which the update refuses. Giving up l1 too, and deleting
// its cases, which no package writes then, makes every run pass.
func TestUsedPathWayClosesCycle(t *testing.T) {
	t.Parallel()
	s := newSandbox(t, "empty")
	s.write("b/corpus_test.go", []byte(packageTestFile), "./b is a package with tests")
	s.write("testdata/top0/base.txtar", []byte("An input for l2, l3 and l1.\n-- in/l1/out/data/A1 --\n1\n"), "a base at Top0")
	s.write("testdata/top1/base.txtar", []byte("An input for l2b.\n-- in/data/A1 --\n1\n"), "a base at Top1B")
	s.passes(s.run("b", "cycle-b", true))
	s.passes(s.update("cycle-a"))
	r := s.normal("cycle-a")
	s.fails(r, "the converter l3/go is used by ./b on the path testdata/top1/ → l2b → l3, and ., which owns it, doesn't run it over testdata/top1/, so no package writes its cases of that corpus's inputs, which ./b's cases past it are built through.\nA package that uses a converter reaches it from each corpus by the path the converter's owner does: either . runs l3 over testdata/top1/ by that path, or ./b doesn't reach l3 from testdata/top1/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale: run FIXTURE_UPDATE_GOLDEN=1 go test ./..., which rewrites the registry of every package with tests.")
	if n := strings.Count(r.out, " is used by "); n != 1 {
		t.Errorf("the root-package check fails %d times on used converters, and should fail once", n)
	}
	s.fails(s.update("cycle-a-l2b"), "which the converter l1 consumes, is reached through the cycle l3, l1, l2b, so by more than one path")
	s.edit("testdata/top0/base.txtar", "delete l1's cases, which no package writes now", seq(drop("out/l1/go/"), drop("via/l1/go/")))
	s.passes(s.update("cycle-a-l2b-no-l1"))
	s.passes(s.normal("cycle-a-l2b-no-l1"))
	s.passes(s.run("b", "cycle-b", false))
	s.done()
}

// messageHead matches the first line of a test's message, as go test -v
// prints it, and gives the message.
var messageHead = regexp.MustCompile(`^\s*\w+\.go:\d+: (.*)$`)

// failureOutside returns the first message of a run's output, out, that a
// test gives other than the failed cases, which cases names, and the test
// that gives it. It passes over the harness's log of what ran, and, where
// root is set, the root-package check's failures on used converters.
func failureOutside(out string, cases map[string]bool, root bool) (test, msg string, ok bool) {
	for _, line := range strings.Split(out, "\n") {
		if f := strings.Fields(line); len(f) == 3 && (f[0]+" "+f[1] == "=== RUN" || f[0]+" "+f[1] == "=== CONT" || f[0]+" "+f[1] == "=== NAME") {
			test = f[2]
			continue
		}
		m := messageHead.FindStringSubmatch(line)
		if m == nil || cases[test] || m[1] == "what ran, in order:" || root && strings.Contains(m[1], " is used by ") {
			continue
		}
		return test, m[1], true
	}
	return "", "", false
}

// refusalLines shows refusals, one to a line.
func refusalLines(rs []usedRefusal) string {
	var lines []string
	for _, r := range rs {
		lines = append(lines, fmt.Sprintf("  %+v", r))
	}
	return strings.Join(lines, "\n")
}

// sandbox is a sandbox holding the topology's packages and a base
// archive at each corpus type a package starts from, after the first
// update, and the grid of its packages.
func (tp topology) sandbox(t *testing.T) (*sandbox, closingGrid) {
	t.Helper()
	s := newSandbox(t, "empty")
	var g closingGrid
	for _, p := range tp.pkgs() {
		dir := ""
		if p != 'a' {
			dir = string(p)
			s.write(dir+"/corpus_test.go", []byte(packageTestFile), pkgDir(p)+" is a package with tests")
		}
		g.pkgs = append(g.pkgs, childRun{pkg: dir, registration: tp.registration(p)})
	}
	for _, c := range tp.startCorpora() {
		tree := topologyTree(tp.kinds, c, len(tp.kinds)+1)
		s.write(fmt.Sprintf("testdata/top%d/base.txtar", c), fmt.Appendf(nil, "A chain of converters, each following its tree.\n-- in/%sA1 --\n1\n-- in/%sB1 --\n2\n", tree, tree), "the topology's base, where a package starts")
	}
	updateAll(t, s, g)
	return s, g
}

// updateAll runs the update of each package of g in s, and fails the test
// where one fails.
func updateAll(t *testing.T, s *sandbox, g closingGrid) {
	t.Helper()
	for i, r := range g.runAll(s, true, "") {
		if !r.ok() {
			t.Fatalf("the update of %q failed:\n%s", g.pkgs[i].pkg, s.shown(r))
		}
	}
}

// pkgs are the topology's packages: a, b where it owns a test, and c
// where third is set.
func (tp topology) pkgs() []byte {
	pkgs := []byte("a")
	if strings.Contains(tp.owners, "b") {
		pkgs = append(pkgs, 'b')
	}
	if tp.third > 0 {
		pkgs = append(pkgs, 'c')
	}
	return pkgs
}

// startCorpora are the positions of the corpus types the packages start
// from, each once.
func (tp topology) startCorpora() []int {
	var out []int
	for _, p := range tp.pkgs() {
		if c := tp.start(p) - 1; !slices.Contains(out, c) {
			out = append(out, c)
		}
	}
	return out
}

// registryTests are the tests, suites and converters, owned or used, that
// the registry of the package in the directory dir in s records, by name,
// with their paths.
func registryTests(t *testing.T, s *sandbox, dir string) map[string][]registry.Path {
	t.Helper()
	g, err := registry.Parse(s.read(path.Join(dir, "testdata/hypercase.json")))
	if err != nil {
		t.Fatal(err)
	}
	got := map[string][]registry.Path{}
	for _, l := range g.Converters {
		got[l.Name] = l.Paths
	}
	for _, c := range g.Suites {
		got[c.Name] = c.Paths
	}
	return got
}

// checkPaths checks that the registry of each package of the topology, in
// s, records each test's paths as the chain gives them.
func (tp topology) checkPaths(t *testing.T, s *sandbox) {
	t.Helper()
	n := len(tp.kinds)
	for _, p := range tp.pkgs() {
		got := registryTests(t, s, pkgDir(p))
		if len(got) == 0 {
			t.Errorf("%s's registry records no test", pkgDir(p))
		}
		for j := 1; j <= n+1; j++ {
			test := fmt.Sprintf("l%d", j)
			switch {
			case j == n+1 && p == 'c':
				test = "listc"
			case j == n+1:
				test = "list"
			case j == tp.shadow && tp.owner(p, j) == 'b':
				test += "x"
			}
			var want []registry.Path
			for _, c := range tp.corpora(p, j) {
				want = append(want, registry.Path{Corpus: fmt.Sprintf("top%d", c), Converters: tp.converters(p, j, c)})
			}
			if ps, ok := got[test]; ok && !reflect.DeepEqual(ps, want) {
				t.Errorf("%s's registry records %s's paths as %+v, and the chain gives %+v", pkgDir(p), test, ps, want)
			}
		}
	}
}

// A branching is a topology of two branches from Top0, where topologies
// gives chains alone: the file converters l1 and l2 take Top0 and make
// Top1B and Top2B, the stages l3 and l4 take those, and the suites list3
// and list4 list what l3 and l4 make. owners gives the owner, a or b, of
// the tests of branchTests, in their order, and late, for a and then b,
// that the package starts from Top1B and Top2B, and not from Top0. A
// package registers the tests it owns, the converters before them on their
// branch, from its start, that it doesn't own, with hypercase.Use, and the
// corpus type of each branch it registers a test of.
type branching struct {
	owners string
	late   [2]bool
}

// branchTests are a branching's tests: l1 and l2, then l3 and l4, then
// list3 and list4. The test at index i is on branch i%2+1, at depth
// i/2.
var branchTests = []string{"l1", "l2", "l3", "l4", "list3", "list4"}

// branchings are every branching in which a and b each own a test, and a
// package that starts late owns neither file converter: one starts from
// Top0. A package uses a converter from a corpus its owner doesn't run it
// over where it starts early and the owner late, and two such uses on two
// branches are two failures; every package reaches a test from a corpus by
// one path, so none uses a converter by another.
func branchings() []branching {
	var out []branching
	for mask := range 1 << len(branchTests) {
		var ob strings.Builder
		for i := range branchTests {
			ob.WriteByte("ab"[mask>>i&1])
		}
		owners := ob.String()
		if !strings.Contains(owners, "a") || !strings.Contains(owners, "b") {
			continue
		}
		for _, late := range [][2]bool{{false, false}, {false, true}, {true, false}} {
			br := branching{owners, late}
			if (!late[0] || !strings.ContainsRune(owners[:2], 'a')) && (!late[1] || !strings.ContainsRune(owners[:2], 'b')) {
				out = append(out, br)
			}
		}
	}
	return out
}

func (br branching) name() string {
	late := []byte("ee")
	for i, l := range br.late {
		if l {
			late[i] = 'l'
		}
	}
	return "branching-" + br.owners + "-" + string(late)
}

// registration names the registration of the package pkg, a or b, which
// topologyRegistration reads.
func (br branching) registration(pkg byte) string { return br.name() + "-" + string(pkg) }

// tests are the indices in branchTests of the tests the package pkg
// owns, and of the converters it uses.
func (br branching) tests(pkg byte) (owned, used []int) {
	for i := range branchTests {
		if br.owners[i] == pkg {
			owned = append(owned, i)
		}
	}
	for i := range 4 {
		if br.owners[i] == pkg || (br.late[pkg-'a'] && i < 2) {
			continue
		}
		if slices.ContainsFunc(owned, func(j int) bool { return j%2 == i%2 && j > i }) {
			used = append(used, i)
		}
	}
	return owned, used
}

// paths are the paths by which the package pkg reaches the test at
// index i in branchTests, as a registry records them: from Top0, where the
// package starts there, through the converters before the test on its
// branch, and from the product of the branch's file converter, past it,
// through the stage, for a suite.
func (br branching) paths(pkg byte, i int) []registry.Path {
	branch, depth := i%2+1, i/2
	value, file := fmt.Sprintf("l%d", branch+2), fmt.Sprintf("l%d", branch)
	var out []registry.Path
	if !br.late[pkg-'a'] {
		converters := []string{}
		switch depth {
		case 1:
			converters = []string{file}
		case 2:
			converters = []string{value, file}
		}
		out = append(out, registry.Path{Corpus: "top0", Converters: converters})
	}
	if depth > 0 {
		converters := []string{}
		if depth == 2 {
			converters = []string{value}
		}
		out = append(out, registry.Path{Corpus: fmt.Sprintf("top%d", branch), Converters: converters})
	}
	return out
}

// test is the branching's test at index i in branchTests.
func (br branching) test(i int) any {
	// product is the product of the file converter at position j, which
	// holds the tree of the stage at position k.
	product := func(j, k int) []decl.Output {
		in := importedFrom(fmt.Sprintf("l%d", j))
		return []decl.Output{
			{Pattern: fmt.Sprintf("l%d/*", k), Description: fmt.Sprintf("What l%d does, as its tree says.", k), Inputs: in},
			{Pattern: "data/*", Description: "The data a list lists.", Inputs: in},
		}
	}
	switch i {
	case 0:
		return topologyFileOf[Top0, Top1B](1, product(1, 3))
	case 1:
		return topologyFileOf[Top0, Top2B](2, product(2, 4))
	case 2:
		return topologyStage[Top1B](3, func(v fs.FS) *Top3N { return &Top3N{v} })
	case 3:
		return topologyStage[Top2B](4, func(v fs.FS) *Top4N { return &Top4N{v} })
	case 4:
		return renamed(topologySuite[*Top3N](), "list3")
	}
	return renamed(topologySuite[*Top4N](), "list4")
}

// register registers the package pkg, a or b, of the branching.
func (br branching) register(pkg byte) {
	owned, used := br.tests(pkg)
	items := []any{project}
	if !br.late[pkg-'a'] {
		items = append(items, topologyTop0)
	}
	for b := range 2 {
		if slices.ContainsFunc(append(slices.Clone(owned), used...), func(i int) bool { return i%2 == b }) {
			items = append(items, topologyType(b+1))
		}
	}
	if pkg == 'a' {
		items = append(items, rootPkg)
	}
	for k := 1; k <= 4; k++ {
		items = append(items, topologyFlaw(k))
	}
	var ownedTests, usedTests []any
	for _, i := range owned {
		ownedTests = append(ownedTests, br.test(i))
	}
	for _, i := range used {
		usedTests = append(usedTests, br.test(i))
	}
	items = append(items, own(ownedTests...))
	if len(usedTests) > 0 {
		items = append(items, hypercase.Use(usedTests...))
	}
	hypercase.Register(items...)
}

// sandbox is a sandbox holding the branching's packages, a base archive at
// Top0, whose data sits below each file converter's out/ tree, and one at
// the product of each branch a late package registers, after the first
// update, and the grid of its packages.
func (br branching) sandbox(t *testing.T) (*sandbox, closingGrid) {
	t.Helper()
	s := newSandbox(t, "empty")
	s.write("b/corpus_test.go", []byte(packageTestFile), "./b is a package with tests")
	g := closingGrid{fixture: "empty", pkgs: []childRun{{pkg: "", registration: br.registration('a')}, {pkg: "b", registration: br.registration('b')}}}
	s.write("testdata/top0/base.txtar", []byte("Two branches of converters, each following its tree.\n-- in/l1/out/data/A1 --\n1\n-- in/l2/out/data/B1 --\n2\n"), "the branching's base at Top0")
	for b := 1; b <= 2; b++ {
		for _, p := range []byte("ab") {
			owned, used := br.tests(p)
			if br.late[p-'a'] && slices.ContainsFunc(append(owned, used...), func(i int) bool { return i%2+1 == b }) {
				s.write(fmt.Sprintf("testdata/top%d/base.txtar", b), fmt.Appendf(nil, "A branch's data.\n-- in/data/A%d --\n%d\n", b, b), "the branching's base where a package starts late")
				break
			}
		}
	}
	updateAll(t, s, g)
	return s, g
}

// refusals are the root-package check's failures over the branching, from
// its description alone: one for each package that uses a converter, and
// each corpus it reaches the converter from that the converter's owner
// doesn't reach it from alike.
func (br branching) refusals() []usedRefusal {
	var out []usedRefusal
	for _, u := range []byte("ab") {
		_, used := br.tests(u)
		for _, i := range used {
			o, converter := br.owners[i], branchTests[i]
			theirs := br.paths(o, i)
			for _, p := range br.paths(u, i) {
				r := usedRefusal{pkgDir(u), pkgDir(o), p.Corpus, converter, usedRoute(p.Corpus, p.Converters, converter), ""}
				switch j := slices.IndexFunc(theirs, func(q registry.Path) bool { return q.Corpus == p.Corpus }); {
				case j < 0:
				case !slices.Equal(p.Converters, theirs[j].Converters):
					r.theirs = usedRoute(p.Corpus, theirs[j].Converters, converter)
				default:
					continue
				}
				out = append(out, r)
			}
		}
	}
	return out
}

// checkPaths checks that the registry of each package of the branching, in
// s, records the tests it owns and the converters it uses, and each one's
// paths as paths gives them.
func (br branching) checkPaths(t *testing.T, s *sandbox) {
	t.Helper()
	for _, p := range []byte("ab") {
		got := registryTests(t, s, pkgDir(p))
		owned, used := br.tests(p)
		want := map[string][]registry.Path{}
		for _, i := range append(owned, used...) {
			want[branchTests[i]] = br.paths(p, i)
		}
		if !reflect.DeepEqual(got, want) {
			t.Errorf("%s's registry records the tests and paths\n%+v\nand the branching gives\n%+v", pkgDir(p), got, want)
		}
	}
}
