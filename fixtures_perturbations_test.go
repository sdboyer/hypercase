package hypercase_test

import (
	"bytes"
	"errors"
	"io/fs"
	"maps"
	"slices"
	"strings"

	"github.com/sdboyer/hypercase"
	"github.com/sdboyer/hypercase/archive"
	"github.com/sdboyer/hypercase/decl"
	"github.com/sdboyer/jenny"
)

// Step 7's declarations: perturbations over Script.

// steeredPerturbation returns a perturbation over Script that copies the base's
// input view and applies change to it. Its probe says no with decline's
// reason, and the base's tr/ tree steers how it goes wrong:
//
//	tr/probe        the probe says no with the reason it holds, and an
//	                empty one with no reason
//	tr/probe-panic  the probe panics with what it holds
//	tr/error        the jenny fails with what it holds
//	tr/panic        the jenny panics with what it holds
//	tr/same         the jenny makes the base's view, unchanged
//	tr/flat         the jenny adds a file outside any tree
//	tr/question     the jenny adds do/out/?.txt, whose name has a question
//	                mark
//	tr/temp         the jenny adds tr/.hypercase-tmp-p, whose name starts
//	                with the prefix of hypercase's temp files
//	tr/newline      the jenny adds do/out/a<newline>b.txt, whose name has
//	                a newline
//	tr/marker       the jenny adds do/out/m.txt, with a line shaped like a
//	                section marker
//	tr/nest         the jenny adds tr/nest/x, below the file tr/nest
func steeredPerturbation(name, description string, change func(files map[string][]byte), decline func(in fs.FS) (string, bool)) decl.Perturbation[Script] {
	return decl.Perturbation[Script]{
		Name:        name,
		Description: description,
		Probe: func(base Script) (string, bool) {
			if why, ok := steeredProbe(base, "tr"); !ok {
				return why, false
			}
			if decline != nil {
				return decline(base)
			}
			return "", true
		},
		Jenny: jenny.For[Script]().New(name, func(base Script) (jenny.Files, error) {
			paths, err := archive.Paths(base)
			if err != nil {
				return nil, err
			}
			files := map[string][]byte{}
			for _, p := range paths {
				if files[p], err = fs.ReadFile(base, p); err != nil {
					return nil, err
				}
			}
			if data, ok := files["tr/error"]; ok {
				return nil, errors.New(strings.TrimSuffix(string(data), "\n"))
			}
			if data, ok := files["tr/panic"]; ok {
				panic(strings.TrimSuffix(string(data), "\n"))
			}
			if _, ok := files["tr/same"]; !ok {
				change(files)
			}
			if _, ok := files["tr/flat"]; ok {
				files["flat"] = []byte("x\n")
			}
			if _, ok := files["tr/question"]; ok {
				files["do/out/?.txt"] = []byte("x\n")
			}
			if _, ok := files["tr/temp"]; ok {
				files["tr/.hypercase-tmp-p"] = []byte("x\n")
			}
			if _, ok := files["tr/newline"]; ok {
				files["do/out/a\nb.txt"] = []byte("x\n")
			}
			if _, ok := files["tr/marker"]; ok {
				files["do/out/m.txt"] = []byte("a\n-- x --\n")
			}
			if _, ok := files["tr/nest"]; ok {
				files["tr/nest/x"] = []byte("x\n")
			}
			var out jenny.Files
			for _, p := range slices.Sorted(maps.Keys(files)) {
				out = append(out, jenny.NewFile(p, files[p]))
			}
			return out, nil
		}),
	}
}

var (
	// looped makes echo and resolve err, as on a cycle, and gives circular.
	looped = func() decl.Perturbation[Script] {
		tr := steeredPerturbation("looped", "Adds do/error and resolve/error, so echo and resolve err as on a cycle.",
			func(files map[string][]byte) {
				files["do/error"] = []byte("A1 -> A1: cycle\n")
				files["resolve/error"] = []byte("A1 -> A1: cycle\n")
			},
			func(in fs.FS) (string, bool) {
				if _, err := fs.Stat(in, "do/error"); err == nil {
					return "the base's do/ tree already errs", false
				}
				return "", true
			})
		tr.Gives = []decl.Flaw{circular}
		return tr
	}()
	// upper changes what echo prints, and keeps circular and dangling.
	upper = func() decl.Perturbation[Script] {
		tr := steeredPerturbation("upper", "Uppercases every file under do/out/.",
			func(files map[string][]byte) {
				for p, data := range files {
					if strings.HasPrefix(p, "do/out/") {
						files[p] = bytes.ToUpper(data)
					}
				}
			},
			func(in fs.FS) (string, bool) {
				if matches, _ := fs.Glob(in, "do/out/*"); len(matches) == 0 {
					return "the base's do/ tree has no output", false
				}
				return "", true
			})
		tr.Keeps = []decl.Flaw{circular, dangling}
		return tr
	}()
	// upperTwice is upper with its jenny's code changed: it uppercases
	// every file under do/out/, and doubles it. Its declaration is upper's.
	upperTwice = func() decl.Perturbation[Script] {
		tr := steeredPerturbation("upper", upper.Description,
			func(files map[string][]byte) {
				for p, data := range files {
					if strings.HasPrefix(p, "do/out/") {
						files[p] = bytes.Repeat(bytes.ToUpper(data), 2)
					}
				}
			}, nil)
		tr.Probe, tr.Keeps = upper.Probe, upper.Keeps
		return tr
	}()
	// poke adds a file, for the ways a perturbation goes wrong.
	poke = steeredPerturbation("poke", "Adds do/out/p.txt.", func(files map[string][]byte) { files["do/out/p.txt"] = []byte("poked\n") }, nil)
	// trim removes a file, so its variants have a delete section, and adds
	// one, so it makes a variant of any base.
	trim = func() decl.Perturbation[Script] {
		tr := steeredPerturbation("trim", "Removes do/out/values.txt, and adds do/out/k.txt.",
			func(files map[string][]byte) {
				delete(files, "do/out/values.txt")
				files["do/out/k.txt"] = []byte("kept\n")
			}, nil)
		tr.Keeps = []decl.Flaw{circular}
		return tr
	}()

	perturbationFormat = decl.Format[Script]{Dir: "script", Description: scriptFormat.Description, Perturbations: []decl.Perturbation[Script]{upper, looped}}
	pokeFormat         = decl.Format[Script]{Dir: "script", Description: scriptFormat.Description, Perturbations: []decl.Perturbation[Script]{poke}}
)

func withPerturbationName(tr decl.Perturbation[Script], name string) decl.Perturbation[Script] {
	tr.Name = name
	return tr
}

// formatWith is the script type with the given perturbations.
func formatWith(trs ...decl.Perturbation[Script]) decl.Format[Script] {
	return decl.Format[Script]{Dir: "script", Description: scriptFormat.Description, Perturbations: trs}
}

var sheetsFlaws = []any{circular, dangling, malformed}

func perturbations(items ...any) {
	hypercase.Register(append([]any{project, rootPkg}, append(sheetsFlaws, items...)...)...)
}

var echoJudged = withJudge(echo, circular, dangling)

// perturbationRegistrations are step 7's declaration sets, by name.
var perturbationRegistrations = map[string]func(){
	"variants":      func() { perturbations(scriptFormat, own(echoJudged)) },
	"variants-b":    func() { hypercase.Register(append([]any{project, scriptFormat, own(shout)}, sheetsFlaws...)...) },
	"perturbations": func() { perturbations(perturbationFormat, own(echoJudged, looped, upper)) },
	// tr-nested is perturbations, with echo's outputs one directory down.
	"tr-nested": func() {
		perturbations(perturbationFormat, own(withOutputs(echoJudged, append(steeredOutputs("do"),
			decl.Output{Pattern: "*/*", Description: "A file one directory down.", Inputs: steeredInputs("do")})...), looped, upper))
	},
	"tr-ladder": func() { perturbations(perturbationFormat, own(parse, resolve, looped, upper)) },
	// The input stops before evaluate's hypercase of looped's variant: resolve
	// errs on it.
	"tr-ladder-eval": func() { perturbations(perturbationFormat, own(parse, resolve, evaluate, looped, upper)) },
	"tr-unowned":     func() { perturbations(perturbationFormat, own(echoJudged)) },
	// tr-owns-looped leaves upper to another package.
	"tr-owns-looped": func() { perturbations(perturbationFormat, own(echoJudged, looped)) },
	// tr-unowned-noroot is tr-unowned without the root-package check.
	"tr-unowned-noroot": func() {
		hypercase.Register(append([]any{project, perturbationFormat, own(echoJudged)}, sheetsFlaws...)...)
	},
	"tr-b": func() {
		hypercase.Register(append([]any{project, perturbationFormat, own(withName(echoJudged, "copy"))}, sheetsFlaws...)...)
	},
	"tr-b-probe": func() {
		hypercase.Register(append([]any{project, perturbationFormat, own(withName(withProbe(echoJudged), "copy"))}, sheetsFlaws...)...)
	},
	"tr-b-keep": func() {
		hypercase.Register(append([]any{project, perturbationFormat, own(withName(withProbe(echoJudged), "copy"), withName(echoJudged, "keep"))}, sheetsFlaws...)...)
	},
	"tr-b-owns": func() {
		hypercase.Register(append([]any{project, perturbationFormat, own(withName(echoJudged, "copy"), upper)}, sheetsFlaws...)...)
	},
	"tr-b-differs": func() {
		hypercase.Register(append([]any{project, formatWith(looped), own(withName(echoJudged, "copy"))}, sheetsFlaws...)...)
	},
	"tr-flaws": func() {
		// looped gives nothing, so its variant's error is unexpected, and
		// upper gives circular, which echo rejects and still passes.
		lp, up := looped, upper
		lp.Gives = nil
		up.Gives, up.Keeps = []decl.Flaw{circular}, []decl.Flaw{dangling}
		perturbations(formatWith(up, lp), own(echoJudged, lp, up))
	},
	"tr-jenny": func() { perturbations(formatWith(upperTwice, looped), own(echoJudged, looped, upperTwice)) },
	"tr-b-jenny": func() {
		hypercase.Register(append([]any{project, formatWith(upperTwice, looped), own(withName(echoJudged, "copy"))}, sheetsFlaws...)...)
	},
	"poke": func() { perturbations(pokeFormat, own(echoJudged, poke)) },
	"trim": func() { perturbations(formatWith(trim), own(echoJudged, trim)) },
	"poke-b": func() {
		hypercase.Register(append([]any{project, pokeFormat, own(withName(echoJudged, "copy"))}, sheetsFlaws...)...)
	},

	// Refusals at registration.
	"tr-bare":               func() { perturbations(perturbationFormat, looped) },
	"tr-use":                func() { perturbations(perturbationFormat, hypercase.Use(looped)) },
	"tr-own-twice":          func() { perturbations(perturbationFormat, own(looped, looped)) },
	"tr-bad-name":           func() { perturbations(formatWith(withPerturbationName(looped, "Looped"))) },
	"tr-two-names":          func() { perturbations(formatWith(looped, withPerturbationName(upper, "looped"))) },
	"tr-no-jenny":           func() { tr := looped; tr.Jenny = jenny.Jenny[Script]{}; perturbations(formatWith(tr)) },
	"tr-gives-keeps":        func() { tr := looped; tr.Keeps = []decl.Flaw{circular}; perturbations(formatWith(tr)) },
	"tr-gives-twice":        func() { tr := looped; tr.Gives = []decl.Flaw{circular, circular}; perturbations(formatWith(tr)) },
	"tr-keeps-twice":        func() { tr := upper; tr.Keeps = []decl.Flaw{dangling, dangling}; perturbations(formatWith(tr)) },
	"suite-variant":         func() { perturbations(scriptFormat, own(withName(echo, "variant"))) },
	"suite-perturbation":    func() { perturbations(scriptFormat, own(withName(echo, "perturbation"))) },
	"morphism-variant":      func() { l := parse; l.Name = "variant"; perturbations(scriptFormat, own(l)) },
	"morphism-perturbation": func() { l := parse; l.Name = "perturbation"; perturbations(scriptFormat, own(l)) },

	// Refusals once initialization is over.
	"tr-own-unlisted": func() { perturbations(formatWith(looped), own(echoJudged, looped, upper)) },
	"tr-own-no-type":  func() { perturbations(otherFormat, own(steered[Other]("echo", "do"), looped)) },
	"tr-own-differs": func() {
		tr := looped
		tr.Description = "Another description."
		perturbations(perturbationFormat, own(echoJudged, tr, upper))
	},
	"tr-unregistered-gives": func() {
		hypercase.Register(project, rootPkg, dangling, formatWith(looped), own(withJudge(echo, dangling), looped))
	},
	"tr-unregistered-keeps": func() {
		hypercase.Register(project, rootPkg, dangling, formatWith(upper), own(withJudge(echo, dangling), upper))
	},
	"tr-other-description": func() {
		hypercase.Register(project, rootPkg, loop, dangling, formatWith(upper), own(withJudge(echo, loop), upper))
	},
	"tr-other-gives": func() {
		hypercase.Register(project, rootPkg, loop, dangling, formatWith(looped), own(withJudge(echo, loop), looped))
	},
	"tr-no-description": func() {
		tr := looped
		tr.Description = " "
		perturbations(formatWith(tr), own(echoJudged, tr))
	},
}
