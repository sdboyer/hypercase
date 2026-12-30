package hypercase

import (
	"go/ast"
	"go/constant"
	"go/printer"
	"go/token"
	"go/types"
	"maps"
	"regexp"
	"slices"
	"strings"
	"testing"
	"unicode"
)

// TestOneClosing: report is the one way a case's notes fail its test, so
// close gives every closing of a message about a case. The type checker
// reads every function of the package, its func literals and its
// package-level variables' initializers among them, and finds every use of
// a testing value: a value of *testing.T, testing.TB, a type that embeds
// one, or any type that implements testing.TB. Each use is a site but as
// the receiver of a method quietMethods lists, which neither writes a
// message nor ends a test, or of a method the package declares on a
// concrete type, as T's, whose body the check reads, or as an argument to
// a function the package
// declares, whose parameter, as the function declares it, has the value's
// own type, and whose body the check reads. A site is a message method,
// called or taken as a method value or a method expression, also through
// an interface that may hold a testing value; or the value passed to
// another function, assigned, converted, returned or made part of a
// composite literal, and any other use. Each is report's one t.Errorf, or
// a site messageSites lists for its function by what it is and its
// message, saying what it reports, which is no case's note: each listed
// site is one use. A message method's call gives its message's words in
// the constant it formats, which names it. And no note's body gives
// advice, which is its closing's: no body holds a run of the words of a
// closing's advice, or of what a closing's claims say. A closing's advice
// says nothing of what an update does: no constant of it names an update.
// Nor does a note's body mention the update at all, which is its
// closing's to name: no constant of a body says "update", in any case, or
// holds the words updateCmd gives the update command, followed into every
// package of the module that gives one, as the archive package's problems.
// What another module or the standard library gives a body is data here,
// as the corpus's is. TestClosings checks every body its grids give for
// the update's command, variable and name.
func TestOneClosing(t *testing.T) {
	s := loadSource(t)
	sites := s.messageSites(t)
	if got := sites["report"]; len(got) != 1 || got[0].what != "Errorf" {
		t.Errorf("report's uses of testing values are %v, and the boundary is its one t.Errorf.", got)
	}
	delete(sites, "report")
	// messageSites lists a site by its message, so a message method's call
	// gives its message's words in the constant it formats, which name it:
	// a message made elsewhere and passed whole, as "%s\n%s" or a variable,
	// would be listed by what names no message, and match any.
	for _, name := range slices.Sorted(maps.Keys(sites)) {
		for _, st := range sites[name] {
			if st.msg != "" && !st.text && slices.Contains(messageMethods, st.what) {
				t.Errorf("%s: %s uses %s, with the message %q, which holds no words of its own.\nmessageSites lists a site by its message, so the message's words are the constant it formats, which names it: give them there, and the values as its arguments.", st.at, name, st.what, st.msg)
			}
		}
	}
	type key struct{ what, msg string }
	names := slices.Sorted(maps.Keys(sites))
	for name := range messageSites {
		if !slices.Contains(names, name) {
			names = append(names, name)
		}
	}
	slices.Sort(names)
	for _, name := range names {
		listed := map[key][]messageSite{}
		for _, w := range messageSites[name] {
			listed[key{w.what, w.msg}] = append(listed[key{w.what, w.msg}], w)
			if strings.TrimSpace(w.reports) == "" {
				t.Errorf("messageSites lists %s's use of %s, with the message %q, with no reason.", name, w.what, w.msg)
			}
		}
		found := map[key][]site{}
		for _, st := range sites[name] {
			found[key{st.what, st.msg}] = append(found[key{st.what, st.msg}], st)
		}
		for _, k := range slices.SortedFunc(maps.Keys(found), func(a, b key) int { return strings.Compare(a.what+" "+a.msg, b.what+" "+b.msg) }) {
			for _, st := range found[k][min(len(listed[k]), len(found[k])):] {
				t.Errorf("%s: %s uses %s, with the message %q, a site messageSites doesn't list.\nA message about a case is a list of notes, which report fails its test with, so close gives its closings. If it is about no case, list it in messageSites, under %s, by what it is and its message, saying what it reports.", st.at, name, st.what, st.msg, name)
			}
		}
		for _, k := range slices.SortedFunc(maps.Keys(listed), func(a, b key) int { return strings.Compare(a.what+" "+a.msg, b.what+" "+b.msg) }) {
			for _, w := range listed[k][min(len(found[k]), len(listed[k])):] {
				t.Errorf("messageSites lists, under %s, a use of %s with the message %q, for %q, which no site is left to match: %s has %d such sites, and messageSites lists %d.", name, w.what, w.msg, w.reports, name, len(found[k]), len(listed[k]))
			}
		}
	}

	// A note's body is what is wrong, never what to do: no sentence of a
	// body holds a sentence of a closing's of three words or more, or is
	// one of two, counting the words that hold a letter. A constant that
	// both reach, as from a helper that names what both refer to, is
	// neither's own.
	advice, claimed, bodies := s.closingWords(t)
	// A closing's advice says what to do, and what an update does is its
	// claims' to say, which TestClosings checks: no constant of its advice
	// names an update. It runs the update only as the command, which it
	// formats in.
	for _, a := range advice {
		for _, w := range strings.FieldsFunc(strings.ToLower(a.text), func(r rune) bool { return !unicode.IsLetter(r) && r != '\'' }) {
			if strings.TrimSuffix(w, "'s") == "update" || w == "updates" {
				t.Errorf("%s: a closing's advice says %q, which names an update.\nWhat an update does is the closing's claims' to say, which TestClosings checks against what it does: say it in a field of claims, or say nothing of it.", a.at, a.text)
				break
			}
		}
	}
	advice = append(advice, claimed...)
	// The constants updateCmd formats the update command with.
	var cmd []string
	ast.Inspect(s.funcDecl(t, "runner.updateCmd").Body, func(n ast.Node) bool {
		if e, ok := n.(ast.Expr); ok {
			if tv, ok := s.info.Types[e]; ok && tv.Value != nil && tv.Value.Kind() == constant.String {
				cmd = append(cmd, constant.StringVal(tv.Value))
				return false
			}
		}
		return true
	})
	if len(cmd) == 0 {
		t.Fatalf("updateCmd formats the update command with no constant")
	}
	for _, b := range bodies {
		if strings.Contains(strings.ToLower(b.text), "update") {
			t.Errorf("%s: a note's body says %q, which mentions the update.\nA body says what is wrong; what the update does, and that it is the fix, is the closing's to say: say it in a field of claims, or say nothing of it.", b.at, b.text)
		}
		for _, c := range cmd {
			if strings.Contains(b.text, c) {
				t.Errorf("%s: a note's body says %q, which holds the update command's words, %q.\nA body says what is wrong; what the update does, and that it is the fix, is the closing's to say: say it in a field of claims, or say nothing of it.", b.at, b.text, c)
			}
		}
	}
	both := map[string]bool{}
	for _, a := range advice {
		for _, b := range bodies {
			if a.at == b.at {
				both[a.at] = true
			}
		}
	}
	said := map[string]string{} // a closing's sentence, and the closing's words it is from
	for _, a := range advice {
		if both[a.at] {
			continue
		}
		for _, sn := range sentences(a.text) {
			if words(sn) >= 2 {
				said[sn] = a.text
			}
		}
	}
	for _, b := range bodies {
		if both[b.at] {
			continue
		}
		for _, sn := range sentences(b.text) {
			padded := " " + sn + " "
			for _, c := range slices.Sorted(maps.Keys(said)) {
				if sn == c || words(c) >= 3 && strings.Contains(padded, " "+c+" ") {
					t.Errorf("%s: a note's body says %q, which a closing says, in %q: give it in the note's default closing.", b.at, c, said[c])
				}
			}
		}
	}
}

var (
	sentenceEnd = regexp.MustCompile(`[.;:!?\n]`)
	// formatVerb matches a format verb, as fmt's grammar has it: its
	// flags, a width and a precision, each a number or a *, an explicit
	// argument index before either's * and before the verb, and the verb,
	// %% among them.
	formatVerb = regexp.MustCompile(`%[-+# 0]*(?:(?:\[\d+\])?\*|\d+)?(?:\.(?:(?:\[\d+\])?\*|\d+)?)?(?:\[\d+\])?[a-zA-Z%]`)
)

// sentences splits a constant string into its sentences and clauses, each
// lower-cased, with each format verb as %, and its words single-spaced.
func sentences(s string) []string {
	var out []string
	for _, sn := range sentenceEnd.Split(formatVerb.ReplaceAllString(s, "%"), -1) {
		if w := strings.Fields(strings.ToLower(sn)); len(w) > 0 {
			out = append(out, strings.Join(w, " "))
		}
	}
	return out
}

// A site is a use of a testing value, and where it is: what is the name
// of the message method it is the receiver of, or how else it is used
// (pass, assign, convert, return, compose, use, or a method neither
// messageMethods nor quietMethods lists), and msg is the use's message: a
// message method's, as message gives it, or the source of what it is
// passed to, or of the statement or expression that uses it otherwise.
// text records, of a message method's call, that its message is a
// constant that holds words past its format verbs, which name it.
type site struct {
	what, msg, at string
	text          bool
}

// messageSites returns, for each function of the package, by funcName,
// and each package-level variable, as var <name>, the sites in its body or
// initializer, func literals included. It fails on a method of *testing.T
// or testing.TB that messageMethods and quietMethods don't sort.
func (s *source) messageSites(t *testing.T) map[string][]site {
	t.Helper()
	var testingPkg *types.Package
	for _, p := range s.pkg.Imports() {
		if p.Path() == "testing" {
			testingPkg = p
		}
	}
	if testingPkg == nil {
		t.Fatal("the package doesn't import testing")
	}
	tb := testingPkg.Scope().Lookup("TB").Type().Underlying().(*types.Interface)
	tbMethod := map[string]*types.Func{}
	for m := range tb.Methods() {
		tbMethod[m.Name()] = m
	}
	sorted := map[string]bool{}
	for _, typ := range []types.Type{types.NewPointer(testingPkg.Scope().Lookup("T").Type()), tb} {
		ms := types.NewMethodSet(typ)
		for i := range ms.Len() {
			name := ms.At(i).Obj().Name()
			if !token.IsExported(name) {
				continue
			}
			sorted[name] = true
			if !slices.Contains(messageMethods, name) && !slices.Contains(quietMethods, name) {
				t.Errorf("%s has the method %s, which TestOneClosing doesn't sort: list it in messageMethods if it fails a test, writes to its log or skips it, and in quietMethods if it does none of these.", typ, name)
			}
		}
	}
	for _, name := range slices.Concat(messageMethods, quietMethods) {
		if !sorted[name] {
			t.Errorf("TestOneClosing sorts the method %s, which neither *testing.T nor testing.TB has.", name)
		}
	}
	isMessage := func(fn *types.Func) bool {
		if !slices.Contains(messageMethods, fn.Name()) {
			return false
		}
		if fn.Pkg() != nil && fn.Pkg().Path() == "testing" {
			return true
		}
		// A method of an interface a testing value may be behind.
		sig := fn.Signature()
		m := tbMethod[fn.Name()]
		return sig.Recv() != nil && types.IsInterface(sig.Recv().Type()) && m != nil && types.Identical(sig, m.Signature())
	}
	isQuiet := func(fn *types.Func) bool {
		return fn.Pkg() != nil && fn.Pkg().Path() == "testing" && slices.Contains(quietMethods, fn.Name())
	}
	isTesting := func(typ types.Type) bool { return typ != nil && types.Implements(typ, tb) }
	// followed reports whether the argument i of a call is one the check
	// follows into its callee: the callee is a function the package
	// declares, whose body the check reads, and its parameter, as the
	// callee declares it, has the argument's own type. A parameter whose
	// declared type is a type parameter isn't followed, whatever a call
	// instantiates it with: the body takes the value as the type
	// parameter.
	followed := func(call *ast.CallExpr, i int, arg ast.Expr) bool {
		fun := ast.Unparen(call.Fun)
		switch f := fun.(type) {
		case *ast.IndexExpr:
			fun = f.X
		case *ast.IndexListExpr:
			fun = f.X
		}
		var obj types.Object
		methodExpr := false
		switch f := fun.(type) {
		case *ast.Ident:
			obj = s.info.Uses[f]
		case *ast.SelectorExpr:
			if sel := s.info.Selections[f]; sel != nil {
				obj, methodExpr = sel.Obj(), sel.Kind() == types.MethodExpr
			} else {
				obj = s.info.Uses[f.Sel]
			}
		}
		fn, ok := obj.(*types.Func)
		if !ok || fn.Pkg() != s.pkg {
			return false
		}
		sig := fn.Origin().Signature()
		if recv := sig.Recv(); recv != nil && types.IsInterface(recv.Type()) {
			return false
		}
		ps := sig.Params()
		var pt types.Type
		switch {
		case methodExpr && i == 0:
			// A method expression's first argument is its receiver.
			pt = sig.Recv().Type()
		case methodExpr:
			i--
			fallthrough
		default:
			switch {
			case sig.Variadic() && i >= ps.Len()-1:
				pt = ps.At(ps.Len() - 1).Type()
				if !call.Ellipsis.IsValid() {
					pt = pt.(*types.Slice).Elem()
				}
			case i < ps.Len():
				pt = ps.At(i).Type()
			}
		}
		return pt != nil && types.Identical(pt, s.info.TypeOf(arg))
	}
	found := map[string][]site{}
	inspect := func(name string, root ast.Node) {
		add := func(what, msg string, at token.Pos) {
			found[name] = append(found[name], site{what: what, msg: msg, at: s.fset.Position(at).String()})
		}
		var stack []ast.Node
		ast.Inspect(root, func(n ast.Node) bool {
			if n == nil {
				stack = stack[:len(stack)-1]
				return true
			}
			var parent, grand ast.Node
			if len(stack) > 0 {
				parent = stack[len(stack)-1]
			}
			if len(stack) > 1 {
				grand = stack[len(stack)-2]
			}
			stack = append(stack, n)
			// A message method, however it is reached.
			if sel, ok := n.(*ast.SelectorExpr); ok {
				if ms := s.info.Selections[sel]; ms != nil && ms.Kind() != types.FieldVal {
					if fn := ms.Obj().(*types.Func); isMessage(fn) {
						st := site{what: fn.Name(), at: s.fset.Position(sel.Sel.Pos()).String()}
						if call, ok := parent.(*ast.CallExpr); ok && ast.Unparen(call.Fun) == sel {
							st.msg, st.text = s.message(call)
						}
						found[name] = append(found[name], st)
					}
				}
			}
			e, ok := n.(ast.Expr)
			if !ok {
				return true
			}
			tv, ok := s.info.Types[e]
			if !ok || !tv.IsValue() || !isTesting(tv.Type) {
				return true
			}
			switch p := parent.(type) {
			case *ast.ParenExpr:
				// The parenthesized expression is the use.
			case *ast.SelectorExpr:
				if p.Sel == e {
					// A field's name: the selector is the use.
					return true
				}
				ms := s.info.Selections[p]
				if ms == nil || ms.Kind() == types.FieldVal {
					return true
				}
				fn := ms.Obj().(*types.Func)
				if recv := fn.Signature().Recv(); fn.Pkg() == s.pkg && recv != nil && !types.IsInterface(recv.Type()) {
					// A method the package declares, as T's, whose body
					// the check reads.
					return true
				}
				if !isMessage(fn) && !isQuiet(fn) {
					add("method "+fn.Name(), s.src(p), p.Sel.Pos())
				}
			case *ast.CallExpr:
				i := slices.Index(p.Args, e)
				switch {
				case i < 0:
					add("use", s.src(p), e.Pos())
				case s.info.Types[p.Fun].IsType():
					add("convert", s.src(p), e.Pos())
				case !followed(p, i, e):
					add("pass", s.src(p.Fun), e.Pos())
				}
			case *ast.AssignStmt:
				if !slices.Contains(p.Lhs, e) {
					add("assign", s.src(p), e.Pos())
				}
			case *ast.ValueSpec:
				add("assign", s.src(p), e.Pos())
			case *ast.ReturnStmt:
				add("return", s.src(p), e.Pos())
			case *ast.CompositeLit:
				add("compose", s.src(p), e.Pos())
			case *ast.KeyValueExpr:
				if _, ok := grand.(*ast.CompositeLit); ok && p.Value == e {
					add("compose", s.src(grand), e.Pos())
				} else {
					add("use", s.src(p), e.Pos())
				}
			default:
				add("use", s.src(parent), e.Pos())
			}
			return true
		})
	}
	for _, f := range s.files {
		for _, d := range f.Decls {
			switch d := d.(type) {
			case *ast.FuncDecl:
				if d.Body != nil {
					inspect(s.funcName(d), d.Body)
				}
			case *ast.GenDecl:
				if d.Tok != token.VAR {
					continue
				}
				for _, sp := range d.Specs {
					vs := sp.(*ast.ValueSpec)
					var names []string
					for _, id := range vs.Names {
						names = append(names, id.Name)
					}
					inspect("var "+strings.Join(names, ", "), vs)
				}
			}
		}
	}
	return found
}

// TestMessageSitesFollowed: messageSites follows a testing value into a
// function the package declares only where the parameter, as the
// function declares it, has the value's type: a function's, or a method's
// called through a method expression, whose first argument is its
// receiver. Passed to a parameter whose declared type is a type
// parameter, the value is a site, whatever the call instantiates it with.
func TestMessageSitesFollowed(t *testing.T) {
	t.Parallel()
	dir := tempPackage(t, map[string]string{"p.go": `package p

import "testing"

var held any

func keep[T any](x T) { held = x }

func take(t *testing.T) { t.Log("taken") }

type r struct{}

func (r) take(t *testing.T) { t.Log("taken by r") }

func generic(t *testing.T) { keep(t) }

func plain(t *testing.T) { take(t) }

func method(t *testing.T) { r.take(r{}, t) }
`})
	s, err := typeCheck(dir)
	if err != nil {
		t.Fatal(err)
	}
	got := map[string][]string{}
	for name, sites := range s.messageSites(t) {
		for _, st := range sites {
			got[name] = append(got[name], st.what+" "+st.msg)
		}
	}
	want := map[string][]string{
		"generic": {"pass keep"},
		"take":    {"Log taken"},
		"r.take":  {"Log taken by r"},
	}
	if !maps.EqualFunc(got, want, slices.Equal) {
		t.Errorf("the sites, by function, are %v, want %v", got, want)
	}
}

// TestFormatVerbs: formatVerb takes each format verb whole, as fmt's
// grammar has it, explicit argument indexes and * widths and precisions
// among them, so a message method's message that is format verbs alone
// holds no words of its own, and TestOneClosing refuses it.
func TestFormatVerbs(t *testing.T) {
	t.Parallel()
	for _, v := range []string{"%s", "%v", "%+v", "%#v", "%q", "%-8s", "% x", "%08b", "%6.2f", "%.3s", "%*d", "%-*d", "%.*s", "%[1]s", "%[2]q", "%[2]*d", "%[2]*[1]d", "%[3]*.[2]*[1]f", "%.[2]*d", "%6.2[1]f", "%%"} {
		if got := formatVerb.ReplaceAllString("a "+v+" b", "%"); got != "a % b" {
			t.Errorf("formatVerb makes %q of %q, want %q", got, "a "+v+" b", "a % b")
		}
	}
	dir := tempPackage(t, map[string]string{"p.go": `package p

import "testing"

func indexed(t *testing.T, msg, fix string) { t.Errorf("%[1]s\n%[2]s", msg, fix) }

func starred(t *testing.T, n int, msg string) { t.Errorf("%*d: %s", n, n, msg) }

func worded(t *testing.T, msg string) { t.Errorf("the case %[1]s fails", msg) }
`})
	s, err := typeCheck(dir)
	if err != nil {
		t.Fatal(err)
	}
	got := map[string]bool{}
	for name, sites := range s.messageSites(t) {
		for _, st := range sites {
			got[name] = st.text
		}
	}
	if want := map[string]bool{"indexed": false, "starred": false, "worded": true}; !maps.Equal(got, want) {
		t.Errorf("whether each function's message holds words of its own: %v, want %v", got, want)
	}
}

// message is a message method's message, as messageSites names it: its
// first argument's constant value, with its words single-spaced, or, where
// that has none, the argument's source, or "" for a call with none. text
// reports that the message is a constant that holds words past its
// format verbs.
func (s *source) message(call *ast.CallExpr) (msg string, text bool) {
	if len(call.Args) == 0 {
		return "", false
	}
	if tv := s.info.Types[call.Args[0]]; tv.Value != nil && tv.Value.Kind() == constant.String {
		v := constant.StringVal(tv.Value)
		return strings.Join(strings.Fields(v), " "), words(formatVerb.ReplaceAllString(v, " ")) > 0
	}
	return s.src(call.Args[0]), false
}

// src is a node's source, with its words single-spaced.
func (s *source) src(n ast.Node) string {
	var b strings.Builder
	if err := printer.Fprint(&b, s.fset, n); err != nil {
		panic(err)
	}
	return strings.Join(strings.Fields(b.String()), " ")
}

// The exported methods of *testing.T and testing.TB that fail a test,
// write to its log or skip it, and those that do none of these.
var (
	messageMethods = []string{"Attr", "Error", "Errorf", "Fail", "FailNow", "Fatal", "Fatalf", "Log", "Logf", "Output", "Skip", "SkipNow", "Skipf"}
	quietMethods   = []string{"ArtifactDir", "Chdir", "Cleanup", "Context", "Deadline", "Failed", "Helper", "Name", "Parallel", "Run", "Setenv", "Skipped", "TempDir"}
)

// A messageSite is a site a function lists: what it is, as a site names
// it, its message, and what it reports, which is no case's note.
type messageSite struct{ what, msg, reports string }

// messageSites are the sites of each function but report, each by what it
// is and its message, with what it reports. Their order is free.
var messageSites = map[string][]messageSite{
	"FileConverter.converter": {
		{"pass", "run", "the file converter's Run, given the converter's T, which records what Run reports through it: runConverter follows that with the converter's run, whose case's note gives it"},
	},
	"Converter.converter": {
		{"pass", "run", "the value converter's Run, given the converter's T, which records what Run reports through it: runConverter follows that with the converter's run, whose case's note gives it"},
	},
	"anInput.mark": {
		{"use", "out.t == nil", "whether the case's run, which has a T, ran its test, whose failure a variant/* line of the base's compares with the base's: no message"},
	},
	"anInput.setView": {
		{"compose", "inputState{ r: r, c: c, tb: tb, plan: p, root: p.root.new(from.view), origin: from, runs: map[*converter]*converterRun{}, reads: map[*converter]*converterRead{}, update: r.update, }", "the input's Go test, which the input's state keeps to make each converter's T: no message"},
	},
	"inputState.newT": {
		{"return", "return newT(tb, s.c.archive, test, isConverter, s.c.flaws, s.r.flaw)", "a test's or a converter's T on the input, which records what it reports: no message"},
	},
	"inputState.runConverter": {
		{"assign", "t := s.newT(s.tb, l.name, true)", "the converter's T on the input, which records what its Run reports: no message"},
		{"pass", "l.run", "the value converter's Run, given its T: the converter's run records what it reports, and its case's note gives it"},
		{"pass", "l.files", "the file converter's Run, given its T: the converter's run records what it reports, and its case's note gives it"},
	},
	"inputState.updateFate": {
		{"assign", "s.asUpdate.tb = s.tb", "the input's Go test, which the state an update would run keeps to make each converter's T: no message"},
	},
	"newT": {
		{"compose", "T{TB: tb, archive: archive, test: test, isConverter: isConverter, stated: stated, flaw: flaw, reads: map[string]bool{}}", "the Go test a T embeds, whose failure methods T overrides to record: no message"},
		{"assign", "t := &T{TB: tb, archive: archive, test: test, isConverter: isConverter, stated: stated, flaw: flaw, reads: map[string]bool{}}", "a T, which records what its test reports: no message"},
		{"return", "return t", "the T, with a suite's Context: no message"},
	},
	"runT": {
		{"compose", "called{t: t}", "the T of a test's run, which the call keeps for its note: no message"},
		{"Errorf", "A cleanup of %s's run panicked: %v", "a cleanup's panic, past which a Goexit through the testing.TB ends the case's Go test with no note"},
		{"Logf", "stack of the panic: %s", "the stack of that panic"},
	},
	"T.failRecords": {
		{"Errorf", "%s failed: %s", "the failures T recorded, where a Goexit T didn't make ends the case's Go test with no note"},
		{"Errorf", "%s failed, with no message.", "a failure with no message T recorded, on that path"},
		{"Errorf", "%s misused T: %s %s", "a misuse of T, on that path"},
		{"Logf", "%s wrote to stderr: %s", "what the test wrote to stderr, on that path, where no case writes stderr.txt"},
	},
	"T.Cleanup": {
		{"Errorf", "A cleanup of the converter %s on %s panicked: %v", "a converter's cleanup's panic, on the input's Go test, past every case of the input"},
		{"Logf", "stack of the panic: %s", "the stack of that panic"},
	},
	"T.Stdout": {
		{"compose", "tWriter{t, &t.stdout, \"a write to Stdout\"}", "the writer of the case's stdout.txt, which writes under T's lock: no message"},
	},
	"T.Stderr": {
		{"compose", "tWriter{t, &t.stderr, \"a write to Stderr\"}", "the writer of the case's stderr.txt, which writes under T's lock: no message"},
	},
	"runner.outcome": {
		{"use", "out.t == nil", "whether a case with no outcome had a test's run, which has a T, whose failure a note then reports: no message"},
		{"use", "out.t != nil", "whether a test's run, which has a T, made the call: no message"},
		{"use", "out.t != nil", "whether the converter's run, which has a T, failed with a text, which its fault quotes: no message"},
		{"use", "out.t != nil", "whether the converter's run, which has a T, failed with no text, which its fault says: no message"},
		{"use", "out.t != nil", "whether a test's run, which has a T, made the call: no message"},
	},
	"runner.outputs": {
		{"assign", "t := out.t", "the T of the test's run, whose files the case's outputs are: no message"},
		{"use", "t != nil", "whether a test's run, which has a T, made the call: no message"},
	},
	"runner.runArchive": {
		{"pass", "base.setView", "the archive's Go test, which the base's state keeps to make each converter's T: no message"},
	},
	"Suite.test": {
		{"pass", "run", "the suite's Run, which may fail the case's test through it: runCase follows that with failedTest's note"},
	},
	"run": {
		{"Logf", "The root-package check for %s runs in normal runs, so it runs after the update: go test ./...", "when the root-package check runs, in an update"},
	},
	"runChild": {
		{"Errorf", "hypercase: the test binary can't find its own file, to run it again as the child process that runs the package's cases: %v", "a test binary whose file os.Executable can't name, which no child can run"},
		{"Output", "", "the test's output, which the child's is written to: the child's run reports its own cases"},
		{"Errorf", "The child process that runs the package's cases ended before its run did: %s. Its output is above. Code that exits, as os.Exit does, or crashes, or panics in a goroutine or a subtest it starts, ends the child.", "a child process that ended with no verdict"},
		{"Error", "The package's cases ran in a child process, and failed. Its output is above.", "a child process whose run failed, whose output gives each case's note"},
		{"Errorf", "The package's cases passed in a child process, which exited, and a process it started still held its output %v later. Its output is above, up to then. Code that starts a process waits for it to end, or gives it output of its own.", "a child whose cases passed, which exited while a process it started held its output past childWait"},
		{"Errorf", "The package's cases passed in a child process, which then failed: %s. Its output is above. A failure after the cases, as a cleanup's, fails the child, and so does a crash.", "a child whose cases passed, and whose test then failed, where no test T.Testing gave failed, or that then ended with a status other than a failed test's"},
		{"Log", "The package's cases passed in a child process. Its tests that failed are those T.Testing gave cases that gaps mark.", "a child whose run passed, where tests T.Testing gave failed"},
	},
	"runInChild": {
		{"assign", "child.root, child.failed = t, 0", "the child's test, under which T.Testing gives its tests, and the count of those that failed: no message"},
		{"Fatalf", "hypercase: the child can't write its verdict: %v", "a verdict the child can't write, which its parent reports as no verdict"},
	},
	"childRoot": {
		{"return", "return child.root", "the child's test, for T.Testing: no message"},
	},
	"T.Testing": {
		{"assign", "root := childRoot()", "the child's test, under which Testing gives its test: no message"},
		{"use", "root == nil", "whether the package runs in a child, where Testing gives a test: no message"},
		{"assign", "ft = tt", "the test Testing gives f, whose verdict Testing reads once it ends: no message"},
		{"Errorf", "f panicked: %v", "a panic of f's, which fails the test Testing gave it, and so the case, whose note names the test"},
		{"Logf", "stack of the panic: %s", "the stack of that panic"},
		{"pass", "f", "f, given the test Testing gives: the case's failure names that test, whose messages are the child's output"},
		{"use", "ft == nil", "whether the child's flags kept the test Testing gives from running: no message"},
	},
	"checkRegistered": {
		{"Errorf", "%s %s %s, and the package registers no flaw of that name. Register the flaw, or remove it from %s.", "a flaw a registration names that the package doesn't register"},
		{"Errorf", "%s %s a flaw named %s, which the package registers with another description. Keep one declaration of %s, with one description: register it, and list it in %s.", "a flaw registered with two descriptions"},
	},
	"newRunner": {
		{"Errorf", "the package registered no decl.Project. Register the project, with its UpdateVar, from an init function.", "a package that registers no project"},
		{"Errorf", "%s is set to %q. Set it to 1 to run an update, or unset it.", "an update variable set to other than 1"},
		{"Errorf", "finding the package's directory: %v", "the package's directory, which can't be found"},
		{"Errorf", "finding the module root: %v", "the module root, which can't be found"},
		{"Errorf", "%v, so no run of it would compare the package's registry with what the package registers. The run writes nothing. Move the package to a directory go test ./... looks in, or make its directory a module of its own, with a go.mod.", "a package in a directory go test ./... skips"},
		{"Errorf", "reading the package's path from the top of its repository: %v", "the package's path from the top of its repository, which can't be read for symbolic links"},
		{"Errorf", "every reader would refuse the package's registry: %v. The run writes nothing. Run the package's tests by its real path.", "a package whose path from the top of its repository goes through a symbolic link, as registry.LinkError words it"},
		{"Errorf", "reading the path of %s from the top of its repository: %v", "the corpus root's path from the top of its repository, which can't be read"},
		{"Errorf", "every reader would refuse the package's registry: %v. The run writes nothing. Pass hypercase.Root the corpus root's real path, a directory of the package's repository.", "a corpus root whose path from the top of its repository goes through a symbolic link, as registry.RootError words it"},
		{"Errorf", "reading the package's test files: %v", "the package's test files, which can't be read"},
		{"Errorf", "every reader would refuse the package's registry: %v. The run writes nothing. Run hypercase.Test from a test file those patterns cover.", "a package none of whose files its registry's test file pattern matches, as registry.StaleError words it"},
		{"Errorf", "the package registers the root-package check for the module-root corpus, and is not the module's root package, %s. Register hypercase.RootPackage() in the module's root package, or pass this package's corpus root with hypercase.Root.", "a root-package check for the module-root corpus registered outside the root package"},
	},
	"runner.appliesToNoInput": {
		{"Errorf", "the suite %s applies to no input: %s no archive whose cases run. A suite that applies to no input checks nothing. Add an input it applies to.", "a suite with no archive whose cases run"},
		{"Errorf", "the suite %s applies to no input: its probe says no to every input of %s. A suite that applies to no input checks nothing. Add an input it applies to, or fix the probe.", "a suite whose probe says no to every input"},
	},
	"runner.checkArchive": {
		{"Errorf", "reading %s: %v", "an archive that can't be read, in the root-package check"},
		{"Errorf", "%s has problems of form, so none of its cases run, and no update writes its files: %s Fix the archive by hand.", "an archive's problems of form, in the root-package check"},
		{"Errorf", "%s: %s Write the input's description, in prose, as the archive's comment, the text before its first section.", "an archive with no description, in the root-package check"},
		{"Errorf", "%s: %s Write each variant's description, in prose, in its about section.", "a variant with no description, in the root-package check"},
		{"Errorf", "%s: %s states %s, and no registry under %s lists a flaw of that name. Declare the flaw, or correct the line.", "a flaws line naming no registered flaw, in the root-package check"},
		{"Errorf", "%s: %s states %s, and no registry under %s lists a property of that name. Declare the property, or correct the line.", "a properties line naming no registered property, in the root-package check"},
		{"Errorf", "%s: %s, line %d, names %s, and no corpus type of testdata/%s/ in a %s registry lists a perturbation named %s. List the perturbation, or remove the line.", "a gap naming no perturbation, in the root-package check"},
		{"Errorf", "%s: %s, line %d, names %s, and no %s registry has a test named %s over the corpus %s. Register the test, or remove the line.", "a gap naming no test, in the root-package check"},
		{"Errorf", "reading the files of %s in the harness directories: %v", "the files of an archive's cases in the harness directories of the corpus root's registries, which can't be read, in the root-package check"},
	},
	"runner.compareLangs": {
		{"Errorf", "%s: %s and %s commit different files. %s A test of one name is one test, which each language runs, so each of its cases commits the same files in every language. Fix the code of the language whose files are wrong, then run that language's update: %s's is %s, and %s's is %s.", "the cases of a test that two languages run, on one input, whose committed files differ between them, in the root-package check"},
		{"Errorf", "%s: %s and %s are different variants. %s A perturbation of one name is one perturbation, which each language runs, so it makes the same variant of each input in every language, or declines it alike. Fix the code of the language whose variant is wrong, then run that language's update: %s's is %s, and %s's is %s.", "the variants of a perturbation that two languages run, of one input, whose committed sections differ between them, in the root-package check"},
		{"Errorf", "%s: %s, line %d, marks %s, which is the same variant as %s: the gap is closed. Remove the line.", "a gap that marks a perturbation's variant that the variants of every other language that runs the perturbation match, a closed gap, in the root-package check"},
	},
	"runner.checkTestDescriptions": {
		{"Errorf", "the %s %s has no description. Add one: it says what the %s does, in prose.", "a test with no description"},
		{"Errorf", "the %s %s declares the output %s with no description. Add one: it says what the files hold, in prose.", "a test's output declared with no description"},
	},
	"runner.checkDescriptions": {
		{"Errorf", "the flaw %s has no description. Add one: it says what the fact about an input is, in prose.", "a flaw with no description"},
		{"Errorf", "the property %s has no description. Add one: it says what the fact about an input is, in prose.", "a property with no description"},
		{"Errorf", "the corpus type %s, of testdata/%s/, has no description. Add one: it says what the type's inputs are, in prose.", "a corpus type with no description"},
		{"Errorf", "the perturbation %s, of the corpus type %s, has no description. Add one: it says what the perturbation changes, in prose, and it describes each variant the perturbation makes.", "a perturbation with no description"},
		{"Errorf", "the converter %s declares the product file %s with no description. Add one: it says what the files hold, in prose.", "a converter's product file declared with no description"},
		{"Errorf", "the suite %s's classifier %s has no description. Add one: it says what the classifier's details mean, in prose.", "a classifier with no description"},
		{"Errorf", "the corpus check %s has no description. Add one: it says what the check asserts, in prose.", "a corpus check with no description"},
		{"Errorf", "the hypothesis %s has no description. Add one: it says what the hypothesis claims, in prose.", "a hypothesis with no description"},
		{"Errorf", "the cross-check %s has no description. Add one: it says what the cross-check's tests have in common, in prose.", "a cross-check with no description"},
		{"Errorf", "the hypothesis %s's predicate has no description. Add one: it says how the predicate classifies an input, in prose.", "a predicate with no description"},
	},
	"runner.findRepo": {
		{"Errorf", "the run finds no repository of the package: %v. A repository's registries are at its top, the nearest directory with a .git, so the run writes nothing. A module download is in no repository, so a run from one finds none. Run the package's tests in a git checkout of its repository.", "a package in no git repository, as root.NoRepoError words it"},
		{"Errorf", "finding the package's repository: %v", "the package's git repository, which can't be found"},
		{"Errorf", "the package's path from the top of its repository is %v, so no registry is named for it. The run writes nothing. Rename the package's directory.", "a package whose path from the top of its repository names no registry's file"},
		{"Errorf", "finding the repository of %s: %v", "the git repository of the corpus root, which can't be found"},
		{"Errorf", "%s is outside the package's repository, whose top is %s, from the module root, as where either is in a repository nested in the other's, and the package's registry is at the top of the package's repository, where no reader of the corpus root reads it. The run writes nothing. Pass hypercase.Root a corpus root in the package's repository.", "a corpus root outside the package's git repository"},
		{"Errorf", "finding %s in the package's repository: %v", "the corpus root's path from the top of the package's repository, which can't be read"},
		{"Errorf", "finding the repository of the module root: %v", "the git repository of the module root, which can't be found"},
		{"Errorf", "finding the module root in the package's repository: %v", "the module root's path from the top of the package's repository, which can't be read"},
	},
	"runner.findRoot": {
		{"Errorf", "the run can't find %s, which the package passes to hypercase.Root: it looked for the directory %s, from the module root, and none is there, so it writes nothing. Make the directory, or pass hypercase.Root the corpus root's path from the module root.", "the corpus root, whose directory isn't there"},
	},
	"runner.checkRegistry": {
		{"Errorf", "reading %s: %v", "the directory of the package's registry, which an update can't read"},
		{"Errorf", "%s is a temp file left by a write that was cut short. Delete it.", "a temp file of the package's registry a write left, in an update"},
		{"Errorf", "reading %s: %v", "the directory of the language's harness directories, which an update can't read"},
		{"Errorf", "%s is a temp file left by a write that was cut short. Delete it.", "the temp directory of the package's harness directory a first update left, in an update"},
		{"Errorf", "reading %s: %v", "the registry, which can't be read"},
		{"Errorf", "writing %s: %v", "the registry, which an update can't write"},
		{"Errorf", "%s is missing. It records what the package registers, for tools and for the root-package check. Run %s to write it.", "a missing registry"},
		{"Errorf", "%s differs from what the package registers (-committed +registered): %s Run %s to write it, and read the diff before committing.", "a registry that differs from what the package registers"},
	},
	"runner.checkRelations": {
		{"Errorf", "the file converter %s's product, %s, is a corpus type the package doesn't register. Register the corpus type, whose input view the converter's product is.", "a file converter's product, a corpus type the package doesn't register"},
		{"Log", "No case runs until the registrations agree.", "that no case runs until the registrations agree"},
	},
	"runner.checkStatements": {
		{"Errorf", "the %s %s declares the output %s with no Inputs. State where its files come from: decl.FromPositions, which takes its ranges from where the error points, through the project's Positions, or decl.AllInputs.", "an error.txt declared with no Inputs"},
		{"Errorf", "the %s %s declares the output %s with no Inputs, and the pattern matches %s. State decl.AllInputs, or change the pattern so it doesn't match %s and declare %s on its own, with decl.FromPositions or decl.AllInputs, and the rest with a decl.InputsFunc or decl.AllInputs.", "an output declared with no Inputs whose pattern matches error.txt"},
		{"Errorf", "the %s %s declares the output %s with no Inputs. State where its files come from: a decl.InputsFunc, which maps each file to the lines of the input view it comes from, or decl.AllInputs.", "an output declared with no Inputs"},
		{"Errorf", "the converter %s declares the product file %s with no Inputs. State where its files come from: a decl.InputsFunc, which maps each file to the lines of the converter's input view it comes from, or decl.AllInputs.", "a converter's product file declared with no Inputs"},
		{"Errorf", "the project has no Positions, and %s %s decl.FromPositions, which takes error.txt's ranges from it. Give the decl.Project its Positions, which finds where an error points, or state decl.AllInputs in place of decl.FromPositions.", "declarations that state FromPositions in a project with no Positions"},
	},
	"runner.checkHypothesisRelations": {
		{"Errorf", "the hypothesis %s classifies inputs by the property %s, and the package registers no property of that name. Register the property.", "a hypothesis whose property the package doesn't register, before any case runs"},
		{"Errorf", "the hypothesis %s classifies inputs by a property named %s, which the package registers with another description. Keep one declaration of %s, with one description: register it, and give it to the hypothesis.", "a hypothesis whose property the package registers with another description, before any case runs"},
	},
	"runner.checkPerturbationRelations": {
		{"Errorf", "the package owns the perturbation %s, of the corpus type %s, and registers no such corpus type. Register the corpus type, which lists the perturbation in its Perturbations.", "an owned perturbation of a corpus type the package doesn't register"},
		{"Errorf", "the package owns the perturbation %s, and the corpus type %s lists no perturbation of that name. List the perturbation in the type's Perturbations, or remove it from hypercase.Own.", "an owned perturbation its corpus type doesn't list"},
		{"Errorf", "the package owns a perturbation named %s that differs from the one the corpus type %s lists. Own the declaration the type lists: declare the perturbation once, and use that declaration in both places.", "an owned perturbation that differs from the one its corpus type lists"},
	},
	"runner.declined": {
		{"Skipf", "%s: %s declines the base: %s", "a variant its perturbation declines, with no note, which it skips: it fails nothing"},
	},
	"runner.listCorpora": {
		{"Errorf", "%s is a temp file left by a write that was cut short. %s.", "a temp file a write left in a corpus's directory, as walk.Inputs refuses it, in a normal run, before any case runs"},
		{"Errorf", "%s is no archive a run reads: %s. %s.", "an entry of a corpus's directory that is no input, as walk.Inputs refuses it, before any case runs"},
		{"Errorf", "reading %s: %v", "a corpus directory that can't be read, before any case runs"},
		{"Errorf", "reading %s: %v", "a corpus directory that can't be walked for symbolic links, before any case runs"},
		{"Errorf", "%s. Remove %s, or replace it with a copy of what it names, if it names anything.", "the symbolic links in place of testdata/ or of a corpus's directory, or in one, as walk.LinkReason words them, before any case runs"},
	},
	"runner.planCorpus": {
		{"Logf", "%s has problems of form, so none of its cases run, and no update writes their files. The root-package check reports them.", "an archive whose problems of form keep its cases from running, which the root-package check reports"},
		{"Errorf", "reading the files of %s: %v", "the files of an archive's cases in the harness directories the package reads, which can't be read"},
	},
	"runner.readArchives": {
		{"Errorf", "reading %s: %v", "an archive that can't be read"},
	},
	"runner.planPaths": {
		{"Errorf", "from the corpus type %s, of testdata/%s/, %s, which %s, is reached %s: %s There must be exactly one path to each type a test consumes. Remove a converter, or give the paths distinct product types.", "a type reached by more than one path, before any case runs"},
		{"Errorf", "%s fs.FS, which no corpus type is. A converter consumes a corpus type, for the raw trees, or a stage another converter reaches; only a suite runs over the raw input view, by naming a Corpus. Declare a decl.Type for the archives' directory, and consume it.", "a test that consumes fs.FS, before any case runs"},
		{"Errorf", "%s %s, which no registered corpus type reaches. Register the converter that produces it, or the corpus type.", "a type no corpus type reaches, before any case runs"},
		{"Log", "No case runs until each type a test consumes is reached by one path.", "that no case runs until each type has one path"},
	},
	"runner.refuseLinks": {
		{"Errorf", "reading %s: %v, so the update wrote nothing. Fix what failed, then run %s again.", "testdata/, which an update can't read for symbolic links, so it writes nothing"},
		{"Errorf", "%s, so the update wrote nothing. Remove %s, or replace it with a copy of what it names, if it names anything, then run %s again.", "the symbolic links under testdata/, or testdata/ itself as one, as walk.LinkReason words them, which an update writes nothing through"},
	},
	"runner.refuseRegistries": {
		{"Logf", "The update fails on none of the disagreements of the registries of %s: %s The module's update runs packages at once, and other packages' updates may yet write some of the registries. The normal run after it fails on each disagreement still there, and says how to end it: go test ./...", "the disagreements of the corpus root's registries, in an update, which fails on none of them"},
		{"Errorf", "the registries of %s disagree: %s %s", "a disagreement of the corpus root's registries, as registry.Declare words it, with how to end it, before any case runs"},
		{"Errorf", "reading the registries of %s: %v", "the corpus root's registries, which can't be read, before any case runs"},
		{"Logf", "The update fails on none of the registries the run refuses: %s The module's update runs packages at once, and other packages' updates may yet write some of them. The normal run after it fails on each still refused, and says how to end it: go test ./...", "the registries the corpus root's registry set refuses, in an update, which fails on none of them"},
		{"Errorf", "%s has git's conflict markers at byte %d. %s", "a registry of the repository a merge left git's conflict markers in, as conflict.Error words it, with how to end the conflict, before any case runs"},
		{"Errorf", "%s is a registry, and %v. Delete its harness directory, %s, or restore its package's tests.", "a registry of the repository whose package has no tests, before any case runs"},
		{"Errorf", "%s is a temp file left by a write that was cut short. Delete it.", "a temp file a write left among the repository's registries, of any package, in a normal run, before any case runs"},
		{"Errorf", "%s is a registry, and %v. Delete its harness directory, %s, and run its package's tests by the package's real path.", "a registry of the repository whose package's path goes through a symbolic link, before any case runs"},
		{"Errorf", "%s is a registry, and %v. Delete its harness directory, %s, and pass hypercase.Root, in its package, a corpus root in the package's repository.", "a registry of the repository whose package is in a repository nested in it, before any case runs"},
		{"Errorf", "%s is a registry, and %v. Delete its harness directory, %s, and pass hypercase.Root, in its package, the corpus root's real path, a directory of the package's repository.", "a registry of the repository whose corpus root registry.CheckRoot refuses, before any case runs"},
		{"Errorf", "%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it. Delete it, or run the update that writes its %s.", "a harness directory with no registry, before any case runs"},
		{"Errorf", "%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it. Fix the file, or delete its harness directory, %s.", "a registry.json no update writes, by its head, before any case runs"},
		{"Errorf", "%s can't be read: %v, so the run can't tell what corpus root it names, or the update that writes it. Fix the file, or delete it.", "a file of the repository's registries no update writes, by its place or its name, before any case runs"},
		{"Errorf", "%s can't be read: %v. Run %s to write it.", "the package's own registry, which the registry set refuses, before any case runs"},
		{"Errorf", "%s can't be read: %v. Run the update of the %s package in %s to write it.", "another package's registry, which the registry set refuses, before any case runs"},
	},
	"runner.requireRootCheck": {
		{"Errorf", "for %s, %v. %s", "a language of the corpus root's registries none of which records the root-package check, as registry.RootCheckError words it"},
	},
	"runner.rootCheck": {
		{"Errorf", "%s, each in a %s registry, register the root-package check for %s. It runs once per corpus root in each language. Register it in one package of the language.", "a root-package check registered twice in one language"},
		{"Errorf", "the converter %s is used by %s, and no package owns it, so its error is recorded nowhere. Own the converter in one of them: give it to hypercase.Own in place of hypercase.Use.", "a converter packages use and no package owns, in the root-package check"},
		{"Errorf", "%s, each in a %s registry, classify inputs by a predicate for the property %s. A corpus root has one predicate per property in each language, so an input's polarity is one fact in each. Give the predicate to one hypothesis, and let the others classify by statements.", "a property two packages' hypotheses of one language each give a predicate, in the root-package check"},
		{"Errorf", "%s is a temp file left by a write that was cut short. %s.", "a temp file a write left in a corpus's directory, as walk.Inputs refuses it, in the root-package check"},
		{"Errorf", "%s is no archive a run reads: %s. %s.", "an entry of a corpus's directory that is no input, as walk.Inputs refuses it, in the root-package check"},
		{"Errorf", "reading %s: %v", "a corpus's directory, which can't be read, in the root-package check"},
		{"Errorf", "reading %s: %v", "testdata/, which can't be read, in the root-package check"},
		{"Errorf", "%s. Remove %s, or replace it with a copy of what it names, if it names anything.", "the symbolic links under testdata/, or testdata/ itself as one, as walk.LinkReason words them, in the root-package check"},
		{"Errorf", "%s holds archives directly, and an archive belongs in a corpus's directory, testdata/<corpus>/. Move the archives into one, or delete them.", "archives directly under testdata/, in the root-package check"},
		{"Errorf", "%s holds archives, and no registry declares the directory: no corpus type has it as its Dir, and no suite names it as its Corpus. Declare a decl.Type with that Dir, or move or delete the archives.", "a directory of archives no registry declares, in the root-package check"},
	},
	"runner.runCase": {
		{"pass", "test.run", "the test's run, which may fail the case's test through it: failedTest follows that with a note"},
		{"assign", "tt := c.state.newT(t, test.name, false)", "the test's T on the case, which records what it reports: no message"},
		{"pass", "c.state.newT", "the case's Go test, which the test's T embeds: no message"},
		{"Logf", "stack of the panic: %s", "the stack of a panic, after report gives the panic's note: a log, it fails nothing"},
		{"use", "out.t != nil", "whether the case's test ran, without which its failure is the committed one for its variants' variant/* marks: no message"},
		{"use", "out.t != nil", "whether the test's run, which has a T, failed, whose failure the base's keeps for its variants' variant/* marks: no message"},
	},
	"runner.judgeCheck": {
		{"Errorf", "%s panicked: %v Fix the check. An update writes no findings.", "a corpus check, or a hypothesis's evaluation, that panicked"},
		{"Errorf", "%s fails: %v. An update writes no findings.", "a hypothesis that can't be evaluated"},
		{"Errorf", "%s can't read the inputs no %s test runs over: %s. An update writes no findings. %s.", "a hypothesis that looks for inputs no test of its language runs over in a directory with an entry that is no input, as walk.Inputs refuses it"},
		{"Errorf", "%s fails: %v An update writes no findings.", "a cross-check whose tests don't agree, or that names a test with no case"},
		{"Errorf", "the corpus check %s fails: %v The cases violate what the check requires. Fix the code or the corpus, or the check. An update writes no findings.", "a corpus check that failed"},
		{"Errorf", "%s gave an empty finding. Fix the check: a finding says something, on one line. An update writes no findings.", "a corpus check's empty finding"},
		{"Errorf", "%s gave a finding that holds a newline: %q. Fix the check: a finding is one line. An update writes no findings.", "a corpus check's finding with a newline"},
		{"Errorf", "reading %s: %v", "a corpus check's findings file, which can't be read"},
		{"Errorf", "writing %s: %v", "a corpus check's findings file, which an update can't write"},
		{"Errorf", "writing %s: %v", "a corpus check's findings file, which an update can't write"},
		{"Errorf", "%s, %s's findings, has no golden. Run %s to write it, and read it before committing.", "a corpus check's or a hypothesis's findings with no golden"},
		{"Errorf", "%s, %s's findings, differs (-golden +got): %s If the change is intended, run %s and read the diff before committing.", "a corpus check's or a hypothesis's findings that differ from their golden"},
	},
	"runner.runChecks": {
		{"Skipf", "%s can't read its cases yet: the run refuses registries of %s, and says why of each. The module's update runs packages at once, so other packages' updates may yet write some of them, and this update writes no findings for the check. An update runs it once the registries can be read, and until then a normal run fails on them.", "a corpus check or hypothesis whose corpus root's registry set is refused, in an update, which skips it"},
		{"Errorf", "%s can't read its cases: the run refuses registries of %s, and says why of each. No check runs, and an update writes no findings.", "a corpus check or hypothesis whose corpus root's registry set the run refuses"},
		{"Skipf", "%s can't read its cases yet: the registries of %s disagree, and the run says how. The module's update runs packages at once, so other packages' updates may yet write some of them, and this update writes no findings for the check. An update runs it once the registries agree, and until then a normal run fails on them.", "a corpus check or hypothesis whose corpus root's registries disagree, in an update, which skips it"},
		{"Errorf", "%s can't read its cases: the registries of %s disagree, and the run says how. No check runs, and an update writes no findings.", "a corpus check or hypothesis whose corpus root's registries disagree"},
		{"Errorf", "%s can't read its cases: %v Fix what the message names. No check runs, and an update writes no findings.", "a corpus check or hypothesis that can't read its cases"},
		{"Errorf", "%s can't read its cases: %s. No check runs, and an update writes no findings. %s.", "a corpus check or hypothesis whose corpus has an entry that is no input, as walk.Inputs refuses it"},
		{"Skipf", "the hypothesis %s classifies inputs by its predicate, and the cases of %s didn't run, so the predicate didn't classify them. A run that runs every case evaluates it.", "a hypothesis whose predicate's inputs' subtests didn't run, as under -run or -skip, which it skips: it fails nothing"},
		{"Skipf", "the hypothesis %s can't be evaluated yet: %v. The module's update runs packages at once, so another package's update may yet write the registry that settles it, and this update writes no findings for the hypothesis. An update evaluates it once the registries settle it, and until then a normal run fails on it.", "a hypothesis whose every fault a registry yet to be written may settle, in an update, which it skips: another package may write its registry later in the update"},
		{"Skipf", "the cross-check %s can't be checked yet: %v The module's update runs packages at once, so another package's update may yet write the files it compares, and this update writes no findings for the cross-check. An update checks it once those files settle, and until then a normal run fails on it.", "a cross-check whose every fault rests on a test another package registers, in an update, which it skips: that package may write the files it compares later in the update"},
	},
	"runner.runVariant": {
		{"pass", "c.setView", "the variant's Go test, which the variant's state keeps to make each converter's T: no message"},
		{"pass", "c.setView", "the variant's Go test, which the variant's state keeps to make each converter's T: no message"},
		{"pass", "c.setView", "the variant's Go test, which the variant's state keeps to make each converter's T: no message"},
		{"pass", "c.setView", "the variant's Go test, which the variant's state keeps to make each converter's T: no message"},
		{"Skipf", "%s: the perturbation %s failed on the base, and the package that owns it reports why.", "a variant whose perturbation failed on the base, which the perturbation's owner reports: it fails nothing"},
	},
	"runner.skipped": {
		{"Skipf", "%s: %s's probe says the input isn't for it: %s", "a case whose probe says the input isn't for it, with no note, which it skips: it fails nothing"},
	},
	"runner.stopped": {
		{"Skipf", "%s: converting stopped at %s, on %s's path, where %s holds no %s, the converter's outcome, which the cases past it read in a normal run.", "a case before which converting stopped at a converter with no committed outcome, which it skips: it fails nothing"},
		{"Skipf", "%s: the converter %s, on %s's path, has the committed outcome %q, in %s, %s, which records that converting stopped at %s.", "a case past a file converter whose committed outcome records that converting stopped at another converter, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where %s, %s, records the converter's outcome as %q.", "a case before which converting stopped at a file converter by its committed outcome, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where the converter has no product for the input: it returned no product and no error.", "a case before which converting stopped at a converter with no product and no error, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where the converter returned an error, so it has no product for the input, and %s, %s, records the error.", "a case before which converting stopped at a converter whose committed error matches, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where the converter returned an error, so it has no product for the input.", "a case before which converting stopped at a converter that returned an error no section records yet, as in an update, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where %s, %s, records the converter's error.", "a case before which converting stopped at a file converter by its committed error, which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where the converter has no product for the input: its run ended before it returned.", "a case before which converting stopped at a converter whose run ended through FailNow, which the converter's own case reports, and which it skips: it fails nothing"},
		{"Skipf", "%s: converting stopped at %s, on %s's path, where the converter panicked on the input.", "a case before which converting stopped at a converter that panicked, which the converter's own case reports, and which it skips: it fails nothing"},
	},
	"runner.staleFiles": {
		{"Errorf", "reading %s: %v", "the package's harness directory, which can't be read, before any case runs"},
		{"Errorf", "reading %s: %v", "the checks/ directory of the package's harness directory, which can't be read, before any case runs"},
		{"Errorf", "reading %s: %v", "a corpus's directory in the package's harness directory, which can't be read, before any case runs"},
		{"Errorf", "%s is a temp file left by a write that was cut short. Delete it.", "a temp file a write left in the package's harness directory, before any case runs"},
		{"Errorf", "%s is a file a harness directory has no place for: %s. Delete it, or run hypercase strip, which removes it.", "an entry of the package's harness directory that the layout has no place for, before any case runs"},
		{"Errorf", "%s is a perturbation's declined member, and its bytes aren't UTF-8: a declined member says, in text, why the perturbation declines the base. Delete it, or run hypercase strip, which removes it.", "a perturbation's declined member, in a packed file of the package's harness directory, whose bytes aren't UTF-8, before any case runs"},
		{"Errorf", "%s is a member a packed file has no place for: %s. Delete it, or run hypercase strip, which removes it.", "a member of a packed file of the package's harness directory that the layout has no place for, before any case runs"},
		{"Errorf", "%s is left by an update, and no update of the package writes it any longer: %s. Run %s to delete it.", "a stale entry of the package's harness directory, in a normal run, before any case runs"},
		{"Errorf", "taking the lock of %s to delete what no update writes: %v", "the corpus root's lock, which the update can't take to delete the stale entries of the package's harness directory"},
		{"Errorf", "deleting %s: %v", "a stale entry of the package's harness directory, which the update can't delete"},
		{"Errorf", "deleting the members of %s that no update writes: %v", "a packed file of the package's harness directory, which the update can't rewrite without its stale members"},
		{"Errorf", "deleting the directories it emptied in %s: %v", "the directories of the package's harness directory that the update emptied, which it can't delete"},
	},
	"runner.usedPaths": {
		{"Errorf", "the converter %s is used by %s on the path %s, and %s, which owns it, doesn't run it over testdata/%s/, so no package writes its cases of that corpus's inputs, which %s's cases past it are built through. A package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s runs %s over testdata/%s/ by that path, or %s doesn't reach %s from testdata/%s/. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If one holds already, a registry is stale. %s", "a converter used from a corpus its owner doesn't run it over, in the root-package check"},
		{"Errorf", "the converter %s is used by %s on the path %s, and %s, which owns it, runs it on the path %s, so no package writes the cases of %s that %s's cases past it are built through. A package that uses a converter reaches it from each corpus by the path the converter's owner does: either %s reaches %s from testdata/%s/ by %s's path, or %s by %s's. Making a way true may need other registrations to change, such as a converter that would then close a cycle or give a type a second path. If they reach it alike already, a registry is stale. %s", "a converter used by a path other than its owner's, in the root-package check"},
	},
	"runner.write": {
		{"Errorf", "taking the lock of %s to write the files of %s: %v", "the corpus root's lock, which the update can't take to write the files of an archive's cases"},
		{"Errorf", "reading %s again: %v", "an archive the update can't read again before it writes the files of its cases"},
		{"Errorf", "%s changed while the update ran: its bytes differ from those its cases ran on, so the update wrote nothing for it. Run %s again.", "an archive that changed while the update ran, for which it writes nothing"},
		{"Errorf", "writing the files of %s: %v", "the files of an archive's cases, which the update can't write in the package's harness directory"},
	},
}

// A text is a constant string, and where it is.
type text struct{ text, at string }

// closingWords returns the constant strings that make the advice of the
// package's closings, those of what their claims say, and those that make
// its notes' bodies, however an expression gives them: in a note's or a
// closing's literal or an assignment to its field, or in what is assigned
// to a variable, a field or a parameter they take, or what a function
// they call returns, followed to the constants, through every package
// whose source loadSource reads: this one, and each of the module that it
// imports. What a function of another module or the standard library
// returns is data to it, as what the corpus holds is.
func (s *source) closingWords(t *testing.T) (advice, claimed, bodies []text) {
	t.Helper()
	field := func(typeName, name string) *types.Var {
		st := s.pkg.Scope().Lookup(typeName).Type().Underlying().(*types.Struct)
		for f := range st.Fields() {
			if f.Name() == name {
				return f
			}
		}
		t.Fatalf("%s has no field %s", typeName, name)
		return nil
	}
	var objOf func(e ast.Expr) types.Object
	objOf = func(e ast.Expr) types.Object {
		var o types.Object
		switch e := ast.Unparen(e).(type) {
		case *ast.Ident:
			if o = s.info.Uses[e]; o == nil {
				o = s.info.Defs[e]
			}
		case *ast.SelectorExpr:
			if sel := s.info.Selections[e]; sel != nil {
				o = sel.Obj()
			} else {
				o = s.info.Uses[e.Sel]
			}
		case *ast.IndexExpr:
			// A generic function, instantiated.
			return objOf(e.X)
		case *ast.IndexListExpr:
			return objOf(e.X)
		}
		switch x := o.(type) {
		case *types.Func:
			return x.Origin()
		case *types.Var:
			return x.Origin()
		}
		return o
	}
	// What is assigned to each variable, field and parameter, the calls
	// of each function, and what it returns.
	assigned := map[types.Object][]ast.Expr{}
	calls := map[*types.Func][]*ast.CallExpr{}
	returns := map[*types.Func][]ast.Expr{}
	type param struct {
		fn *types.Func
		i  int
	}
	params := map[*types.Var]param{}
	for _, f := range slices.Concat(s.files, s.deps) {
		for _, d := range f.Decls {
			if fd, ok := d.(*ast.FuncDecl); ok {
				fn := s.info.Defs[fd.Name].(*types.Func)
				for i := range fn.Signature().Params().Len() {
					params[fn.Signature().Params().At(i)] = param{fn, i}
				}
				if fd.Body != nil {
					ast.Inspect(fd.Body, func(n ast.Node) bool {
						if _, ok := n.(*ast.FuncLit); ok {
							return false
						}
						if r, ok := n.(*ast.ReturnStmt); ok {
							returns[fn] = append(returns[fn], r.Results...)
						}
						return true
					})
				}
			}
		}
		ast.Inspect(f, func(n ast.Node) bool {
			switch n := n.(type) {
			case *ast.AssignStmt:
				if len(n.Lhs) == len(n.Rhs) {
					for i, l := range n.Lhs {
						if o := objOf(l); o != nil {
							assigned[o] = append(assigned[o], n.Rhs[i])
						}
					}
				}
			case *ast.ValueSpec:
				if len(n.Names) == len(n.Values) {
					for i, id := range n.Names {
						assigned[s.info.Defs[id]] = append(assigned[s.info.Defs[id]], n.Values[i])
					}
				}
			case *ast.CompositeLit:
				st, ok := s.info.TypeOf(n).Underlying().(*types.Struct)
				if !ok {
					return true
				}
				for i, el := range n.Elts {
					if kv, ok := el.(*ast.KeyValueExpr); ok {
						if o := s.info.Uses[kv.Key.(*ast.Ident)]; o != nil {
							assigned[o] = append(assigned[o], kv.Value)
						}
						continue
					}
					assigned[st.Field(i)] = append(assigned[st.Field(i)], el)
				}
			case *ast.CallExpr:
				if fn, ok := objOf(n.Fun).(*types.Func); ok && s.ours(fn.Pkg()) {
					calls[fn] = append(calls[fn], n)
				}
			}
			return true
		})
	}
	seen := map[types.Object]bool{}
	var flows func(o types.Object) []text
	var in func(e ast.Node) []text
	in = func(e ast.Node) []text {
		var out []text
		ast.Inspect(e, func(n ast.Node) bool {
			ex, ok := n.(ast.Expr)
			if !ok {
				return true
			}
			if tv, ok := s.info.Types[ex]; ok && tv.Value != nil {
				if tv.Value.Kind() == constant.String {
					out = append(out, text{constant.StringVal(tv.Value), s.fset.Position(ex.Pos()).String()})
				}
				return false
			}
			switch ex := ex.(type) {
			case *ast.SelectorExpr:
				if v, ok := objOf(ex).(*types.Var); ok && s.ours(v.Pkg()) {
					out = append(out, flows(v)...)
				}
				// A field's value is what is assigned to the field, and
				// not the rest of the value it is selected from.
				if sel := s.info.Selections[ex]; sel != nil && sel.Kind() == types.FieldVal {
					return false
				}
			case *ast.Ident:
				if v, ok := objOf(ex).(*types.Var); ok && s.ours(v.Pkg()) {
					out = append(out, flows(v)...)
				}
			case *ast.CallExpr:
				if fn, ok := objOf(ex.Fun).(*types.Func); ok && s.ours(fn.Pkg()) {
					out = append(out, flows(fn)...)
				}
			}
			return true
		})
		return out
	}
	flows = func(o types.Object) []text {
		if seen[o] {
			return nil
		}
		seen[o] = true
		var out []text
		for _, e := range assigned[o] {
			out = append(out, in(e)...)
		}
		if fn, ok := o.(*types.Func); ok {
			for _, e := range returns[fn] {
				out = append(out, in(e)...)
			}
		}
		if v, ok := o.(*types.Var); ok {
			if p, ok := params[v]; ok {
				for _, call := range calls[p.fn] {
					if p.i < len(call.Args) {
						out = append(out, in(call.Args[p.i])...)
					}
				}
			}
		}
		return out
	}
	advice = flows(field("closing", "advice"))
	// What claims say is the words of the functions that render them.
	for _, name := range []string{"staging.text", "staging.does", "staged"} {
		claimed = append(claimed, in(s.funcDecl(t, name).Body)...)
	}
	clear(seen)
	bodies = flows(field("note", "body"))
	// A constant reaches by more than one way, as a field's value and as
	// what a function returns: each is given once.
	once := func(ts []text) []text {
		had := map[text]bool{}
		return slices.DeleteFunc(ts, func(x text) bool {
			defer func() { had[x] = true }()
			return had[x]
		})
	}
	return once(advice), once(claimed), once(bodies)
}

// words counts a sentence's words that hold a letter.
func words(sn string) int {
	n := 0
	for _, w := range strings.Fields(sn) {
		if strings.IndexFunc(w, unicode.IsLetter) >= 0 {
			n++
		}
	}
	return n
}
