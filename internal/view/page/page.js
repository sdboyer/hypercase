'use strict';
// hypercase view: renders the model in the script element #model, and the
// files of its cases, highlighted when the page was written, in #files.
// The matrix has a row for each input and a place across for each test;
// each input's axes, its variants and its paths, expand into rows, and
// each test's variants into places beside it, where an axis has more than
// one member.
// The side pane shows one case's files. Nothing is fetched. Given a base,
// the page starts from what changed since it: it shows the inputs and
// the tests with a changed hypercase, most significant first,
// as the model orders them, and those with none fold into one summary per
// axis; the side pane shows a changed case's diff.
// The page opens on the matrix. The other view, a switch away, is the
// to-do view: the model's lists of what to do about the revision, or the
// change, a case a line.
(function () {
  const M = JSON.parse(document.getElementById('model').textContent);
  const F = JSON.parse(document.getElementById('files').textContent);
  const X = M.matrix;
  const C = M.changes || null;

  // ---- helpers ----
  const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
  const esc = s => String(s).replace(/[&<>"']/g, c => ESC[c]);
  // linked is a segment of text, a link where its URL is a web page's.
  const linked = seg => /^https?:\/\//i.test(seg.url || '')
    ? `<a href="${esc(seg.url)}" target="_blank" rel="noopener">${esc(seg.text)}</a>`
    : esc(seg.text);
  const text = t => (t || []).map(linked).join('');
  const plain = t => (t || []).map(seg => seg.text).join('');
  // typeNodes are the type nodes, by ID: the model's, and those only the
  // base has.
  const typeNodes = new Map([...M.types, ...(M.changes ? M.changes.types : [])].map(t => [t.id, t]));
  // shortType names a type node: a raw input view by its corpus, and
  // otherwise by its type in each language, as the language writes it,
  // with the language where the node has more than one.
  const shortType = id => {
    if (!id) return 'untyped';
    const t = typeNodes.get(id);
    if (t.raw) return t.corpus ? `raw input of ${t.corpus}` : 'raw input';
    if (t.types.length === 1) return t.types[0].spelling;
    return t.types.map(lt => `${lt.spelling} in ${lt.lang}`).join(', ');
  };
  // typeTitle is a type node's type in each language by its full path, a
  // line each.
  const typeTitle = id => id ? typeNodes.get(id).types.map(lt => `${lt.lang}: ${lt.path}`).join('\n') : '';
  const plural = (n, one, many) => `${n} ${n === 1 ? one : (many || one + 's')}`;
  const data = (name, v) => `data-${name}="${esc(JSON.stringify(v))}"`;
  // dl lists pairs, each a framework word, or a key's HTML, and a value.
  const dl = pairs => '<dl>' + pairs.filter(p => p).map(([k, v]) => `<dt>${typeof k === 'string' ? fw(k) : k.html}</dt><dd>${v}</dd>`).join('') + '</dl>';
  // The page draws its three layers apart: fw is a word of hypercase's
  // own, a chip; nm is a name from the project, monospace; prose is the
  // project's prose. Whatever a click acts on takes the act color, from
  // whichever layer it comes, and nothing else does.
  const fw = (t, cls, title) => `<span class="fw${cls ? ' ' + cls : ''}"${title ? ` title="${esc(title)}"` : ''}>${esc(t)}</span>`;
  const nm = t => `<code>${esc(t)}</code>`;
  const prose = h => h ? `<span class="prose">${h}</span>` : '';
  // count is a number of a framework noun.
  const count = (n, one, many) => `${n} ${fw(n === 1 ? one : (many || one + 's'))}`;
  const pathPlain = morphisms => morphisms.length ? 'via ' + [...morphisms].reverse().join(' → ') : 'direct';
  const pathText = morphisms => morphisms.length ? fw('via') + ' ' + [...morphisms].reverse().map(nm).join(' → ') : fw('direct');

  // ---- indexes ----
  const decls = new Map(M.tests.map(c => [c.name, c]));
  const rows = new Map(); // input → row
  for (const c of M.corpora) for (const r of c.rows) rows.set(r.input, r);
  const corpora = new Map(M.corpora.map(c => [c.name, c]));
  // pairOf is each perturbation's variant's pair: how the variants a
  // perturbation of its name makes in each language that lists it compare.
  const pairOf = new Map();
  for (const c of M.corpora) for (const p of c.variantPairs) for (const i of p.inputs) pairOf.set(i, p);
  const testAt = new Map(X.tests.map((t, i) => [t, i]));
  // A test of the matrix is a test group's tests of one name, which each
  // language that has it runs, each language's test a lane of it. mkey
  // keys one by its group's type and its name, which no two share. tests
  // are every test of the matrix, with its test group and its key, and
  // laneOf gives each language's test its lane: the language, and the
  // name and the key of its test of the matrix, given a base those only
  // the base has among them. testIn names a test of the matrix in one
  // language, as a test's Name does, which a morphism's name on a path
  // takes in the language of the path's test.
  const mkey = (type, name) => type + '\u0000' + name;
  const testIn = (name, lang) => `${name}/${lang}`;
  const tests = [];
  X.testGroups.forEach((g, gi) => g.tests.forEach(t => tests.push({ g: gi, t, k: mkey(g.type, t.name) })));
  const laneOf = new Map();
  const lanes = (type, name, ls) => ls.forEach(l => laneOf.set(l.test, { lang: l.lang, name, k: mkey(type, name) }));
  X.testGroups.forEach(g => g.tests.forEach(t => lanes(g.type, t.name, t.langs)));
  if (C) C.testGroups.forEach(g => g.tests.forEach(to => lanes(g.type, to.name, to.langs)));
  // manyLangs records that the tests are in more than one language, so
  // the matrix names each test's languages.
  const manyLangs = new Set([...laneOf.values()].map(l => l.lang)).size > 1;
  const inputs = new Map(); // archive → {g, input}
  X.rows.forEach((g, gi) => g.inputs.forEach(i => inputs.set(i.archive, { g: gi, input: i })));
  const sections = new Map(M.archives.map(a => [a.path, new Map(a.sections.map(s => [s.name, s]))]));
  const caseOf = (c, test) => { const r = rows.get(c); return r ? r.cases.find(x => x.test === test) : undefined; };
  const hkey = (archive, test) => archive + '\u0000' + test;
  // ---- cross-checks ----
  // A cross-check says that the cases of each group of tests it pairs, of
  // each input, commit the same files: a registered one, of the tests it
  // gives, and one hypercase has built in, of a test of one name in each
  // language that runs it. So it states one relation for each group and
  // each input the group covers, between the hypercases of the group's
  // tests, with a standing. A built-in one over a perturbation's variants
  // relates each test's case of its own language's variant, so the cases
  // it relates are in rows of their own. CROSS has a cross-check's groups
  // each as a cross-check of its own, with the group's tests and inputs,
  // and the tests as the cross-check gives them, by name or by pattern, as
  // given; the page draws and counts a group as it would a cross-check of
  // those tests. crossCheckAt is the list of the relations, each group's by
  // a test of the group and the input of its case, and crossChecksOf the
  // groups that have a test, by the test.
  const CROSS = M.crossChecks.flatMap(cl => cl.groups.map(g => ({ ...cl, given: cl.tests, tests: g.tests, inputs: g.inputs })));
  const tkey = (test, input) => test + '\u0000' + input;
  const crossCheckAt = CROSS.map(cl => new Map(cl.inputs.flatMap(x => cl.tests.map((t, k) => [tkey(t, x.inputs[k]), x]))));
  const crossChecksOf = new Map();
  CROSS.forEach((cl, ci) => cl.tests.forEach(t => crossChecksOf.set(t, [...(crossChecksOf.get(t) || []), ci])));
  // LINK is the sign of a cross-check's standing. The matrix draws it in the
  // entry of each of the cross-check's tests, wherever the test stands. An
  // input a gap exempts from a built-in cross-check has no sign, nor has the
  // entry of a test whose case a gap marks, which it leaves out. MARKED says
  // why a built-in cross-check leaves out a case a gap marks.
  const LINK = { agrees: '=', differs: '≠', unpaired: '?' };
  const MARKED = 'a gap marks the case, or the variant of the case, which says its files are wrong, so it isn’t compared';
  const LINK_WORDS = { agrees: 'the tests commit the same files', differs: 'some file differs', unpaired: 'only some of the tests have a case', exempt: 'gaps leave fewer than two cases to compare: a gap marks a test’s case, or the variant of its case, which says its files are wrong, so it isn’t compared' };
  const linkMark = (standing, title, ci) => `<span class="lk lk-${standing}"${ci === undefined ? '' : ` data-ci="${ci}"`}${title ? ` title="${esc(title)}"` : ''}>${LINK[standing]}</span>`;
  const andList = xs => xs.length < 2 ? xs.join('') : xs.slice(0, -1).join(', ') + ' and ' + xs[xs.length - 1];
  // BUILT_IN says what a built-in cross-check compares, and crossName names
  // a cross-check, as built in where it is.
  const BUILT_IN = 'a test of one name is one test, which each language runs, so each of its cases commits the same files in every language that runs it';
  const crossName = cl => `${cl.builtIn ? 'built-in cross-check' : 'cross-check'} ${cl.name}`;
  // inputsOf names the inputs of an input's relation: the one input of its
  // tests' cases, or each language's variant, which a built-in cross-check
  // relates across rows. filesOf names the files that differ, the files of a
  // file morphism's product among them.
  const inputsOf = x => andList([...new Set(x.inputs)]);
  const filesOf = x => [...x.detail, ...x.product.map(p => `the product's ${p}`)];
  // markedOf is the tests whose case a gap marks, which a built-in
  // cross-check leaves out of an input's comparison. gapMarks says which
  // gaps mark the cases of the tests ts, each named by name: a case's own,
  // or its variant's, a perturbation's variant a gap marks.
  const markedOf = x => x.standing === 'exempt' ? x.detail : x.marked;
  const gapMarks = (x, ts, name) => {
    const own = ts.filter(t => !x.byVariant.includes(t)), byVariant = ts.filter(t => x.byVariant.includes(t));
    return [own.length ? `${fw('a gap marks the case under')} ${own.map(name).join(', ')}` : '', byVariant.length ? `${fw('a gap marks the variant of the case under')} ${byVariant.map(name).join(', ')}` : ''].filter(Boolean).join(' ');
  };
  // crossCheckStanding is a cross-check's standing over rows, of the cases of
  // the tests ts: a row of variants gives its variants, and an input's row
  // every variant of the input. Over one variant, it is the variant's own. Over
  // more, it is theirs together, which differs where one differs, is unpaired
  // where one is and none differs, and otherwise agrees. An input a gap exempts
  // counts for none, as does a case a gap marks. It is null where the
  // cross-check covers none of them, or exempts each it covers. partners are
  // the inputs of the relations' other cases that it compares, those of a
  // built-in cross-check over a perturbation's variants, that none of the rows
  // gives.
  function crossCheckStanding(rs, ci, ts) {
    const at = crossCheckAt[ci], cl = CROSS[ci];
    const ins = new Set(rs.flatMap(rowInputs));
    const got = [...new Set(ts.flatMap(t => [...ins].map(i => at.get(tkey(t, i))).filter(x => x && x.standing !== 'exempt' && !x.marked.includes(t))))];
    if (!got.length) return null;
    const n = st => got.filter(x => x.standing === st).length;
    const standing = n('differs') ? 'differs' : n('unpaired') ? 'unpaired' : 'agrees';
    let title;
    const compared = cl.tests.filter(t => !got[0].marked.includes(t)), out = got[0].marked.length ? `; a gap leaves out ${andList(got[0].marked)}` : '';
    if (got.length > 1) title = `of ${plural(got.length, 'variant')}: ${[n('agrees') && `${n('agrees')} agree`, n('differs') && `${n('differs')} differ`, n('unpaired') && `${n('unpaired')} unpaired`].filter(Boolean).join(', ')}`;
    else if (standing === 'agrees') title = `${andList(compared)} commit the same files for ${inputsOf(got[0])}` + out;
    else if (standing === 'differs') title = `${andList(compared.filter(t => !got[0].unwritten.includes(t)))} differ for ${inputsOf(got[0])}: ${filesOf(got[0]).join(', ')}` + (got[0].unwritten.length ? `; ${andList(got[0].unwritten)} ${got[0].unwritten.length === 1 ? 'has' : 'have'} no case` : '') + out;
    else title = `${andList(got[0].detail)} ${got[0].detail.length === 1 ? 'has' : 'have'} no case of ${inputsOf(got[0])}` + out;
    const partners = [...new Set(got.flatMap(x => x.inputs.filter((_, k) => !x.marked.includes(cl.tests[k]))))].filter(i => !ins.has(i));
    return { standing, partners, title: `${crossName(cl)}: ${title}` };
  }
  // crossCheckMarks is the relations an entry, en, is in, and their signs: for
  // each cross-check that names a lane's test of a display test the entry is
  // under, the test itself and not a variant of it, the cross-check's standing
  // over the rows whose cases the entry stands for, of the cases of those of
  // its tests the entry is under, but those of a language whose line in a split
  // entry stands for no case. A built-in cross-check's relation shows only
  // where it doesn't agree: an entry drawn once says its languages' cases are
  // alike. rel is the relations that show, each a cross-check, its standing and
  // its partners. Each has a sign: a built-in cross-check's in html, and
  // another's, in an entry drawn once, in html once for each name and standing,
  // and in a split one on the line of a language whose test it names under any
  // of the entry's display tests, which lines gives, by language.
  function crossCheckMarks(sp, en) {
    const none = new Set(en.sides && !en.once ? en.sides.filter(x => noCase(x.c)).map(x => x.lane.lang) : []);
    const ds = [...new Set(sp.dtests.filter(d => d.tv === null && !d.fold && !d.gone).flatMap(d => d.lanes.filter(l => !l.gone && !none.has(l.lang)).map(l => l.test)))];
    const cis = [...new Set(ds.flatMap(t => crossChecksOf.get(t) || []))].sort((a, b) => a - b);
    const rs = relRows(sp.rows, en.sides ? en.sides.map(x => x.c) : [en]);
    const marks = cis.map(ci => ({ ci, st: crossCheckStanding(rs, ci, ds.filter(t => CROSS[ci].tests.includes(t))) })).filter(x => x.st && !(CROSS[x.ci].builtIn && x.st.standing === 'agrees'));
    const sign = xs => linkMark(xs[0].st.standing, xs.map(x => x.st.title).join('\n'), xs.map(x => x.ci).join(' '));
    // The signs, each of its cross-checks, in the cross-checks' order.
    const shown = [], lines = new Map(), by = new Map();
    for (const x of marks) {
      if (CROSS[x.ci].builtIn) {
        shown.push([x]);
        continue;
      }
      const ls = ds.filter(t => CROSS[x.ci].tests.includes(t)).map(t => laneOf.get(t).lang);
      const s = en.sides && !en.once ? en.sides.find(y => ls.includes(y.lane.lang)) : null;
      if (s) {
        lines.set(s.lane.lang, (lines.get(s.lane.lang) || '') + sign([x]));
        continue;
      }
      const k = CROSS[x.ci].name + '\u0000' + x.st.standing;
      if (!by.has(k)) { by.set(k, []); shown.push(by.get(k)); }
      by.get(k).push(x);
    }
    const lks = h => h ? `<span class="lks">${h}</span>` : '';
    return { rel: marks.map(x => ({ ci: x.ci, standing: x.st.standing, partners: x.st.partners })), lines: new Map([...lines].map(([t, h]) => [t, lks(h)])), html: lks(shown.map(sign).join('')) };
  }
  const changes = new Map();
  const memberChanges = new Map(); // archive, test, input → member change
  if (C) for (const h of C.hypercases) {
    changes.set(hkey(h.archive, h.test), h);
    for (const m of h.members) memberChanges.set(hkey(h.archive, h.test) + '\u0000' + m.input, m);
  }
  // The cases the view opens, by the address the model gives: each case's,
  // at the head, and each variant's input view, by its input; and, given a
  // base, each change's, whose input or case only the base may have. And
  // the address of each, by what the view opens.
  const byAddress = new Map(), addresses = new Map();
  const address = (a, sel) => { if (!byAddress.has(a)) { byAddress.set(a, sel); addresses.set(JSON.stringify(sel), a); } };
  for (const r of rows.values()) {
    address(r.input, [r.archive, r.input, '']);
    for (const c of r.cases) address(c.address, [r.archive, r.input, c.test]);
  }
  if (C) for (const h of C.hypercases) for (const m of h.members) address(m.address, [h.archive, m.input, h.test]);
  const addressOf = sel => addresses.get(JSON.stringify(sel));
  // The axes each hypercase, input and test expands, those with more than
  // one member, as the model says, each by its letter: an input's
  // variants, v, its paths, p, and a test's variants, t. An axis of one
  // member opens nowhere: no handle, level control or click opens it.
  const AXIS = { variants: 'v', paths: 'p', testVariants: 't' };
  const letters = xs => new Set((xs || []).map(x => AXIS[x]));
  // A hypercase's axes, by its input and its test's key, are those of its
  // languages' parts.
  const expands = new Map();
  X.rows.forEach(g => g.inputs.forEach(i => i.hypercases.forEach((h, ti) => {
    const hk = hkey(i.archive, laneOf.get(X.tests[ti]).k);
    if (!expands.has(hk)) expands.set(hk, new Set());
    letters(h.expands).forEach(a => expands.get(hk).add(a));
  })));
  const inputAxes = new Map(X.rows.flatMap(g => g.inputs.map(i => [i.archive, letters(i.expands)])));
  const testAxes = new Map(tests.map(({ t, k }) => [k, letters(t.expands)]));
  const levelAxes = letters(X.expands);
  // expandable reports whether an axis of an input, v or p, or of a test,
  // t, opens anywhere.
  const expandable = (axis, k) => { const ax = (axis === 't' ? testAxes : inputAxes).get(k); return !!ax && ax.has(axis) || axis === 'v' && goneInputs.has(k) && goneInputs.get(k).variants.length > 1; };
  const gone = new Map(); // archive → variants only the base has
  if (C) for (const v of C.gone) { if (!gone.has(v.archive)) gone.set(v.archive, []); gone.get(v.archive).push(v); }
  // What the model says of each input and test a base has changed: its
  // place, its mark and its kind, a test's by its key; and the inputs and
  // the tests only the base has.
  const inputOrder = new Map(), testOrder = new Map();
  if (C) {
    for (const g of C.rows) for (const io of g.inputs) inputOrder.set(io.archive, io);
    for (const g of C.testGroups) for (const to of g.tests) testOrder.set(mkey(g.type, to.name), to);
  }
  const goneInputs = new Map(C ? C.inputs.map(i => [i.archive, i]) : []);
  // A hypercase of an input the head has, in which a variant only the
  // base has changed, has more than one member: the head's and that one.
  // It expands its variants, and so does its input. The level control
  // opens variants wherever an input's open, an input only the base has
  // included.
  for (const [archive, gvs] of gone) {
    if (!inputs.has(archive)) continue;
    for (const t of X.tests) {
      const hk = hkey(archive, t);
      if (!gvs.some(gv => memberChanges.has(hk + '\u0000' + gv.input))) continue;
      expands.get(hkey(archive, laneOf.get(t).k)).add('v');
      inputAxes.get(archive).add('v');
    }
  }
  if ([...inputAxes.keys(), ...goneInputs.keys()].some(k => expandable('v', k))) levelAxes.add('v');
  // The page names the two revisions it compares before and after, never
  // by a hash: revTitle says which revision each is, by the name it was
  // given, unless that is its commit's hash, its commit's subject and its
  // hash's first digits; revLabel says it in the header, the hash muted.
  const isHash = r => !!r.name && /^[0-9a-f]+$/i.test(r.name) && r.commit.startsWith(r.name.toLowerCase());
  const revTitle = r => r.commit ? [isHash(r) ? '' : r.name, r.subject, r.commit.slice(0, 12)].filter(Boolean).join(' · ') : 'the working tree';
  const revLabel = r => r.commit ? `${isHash(r) ? '' : nm(r.name) + ' '}${r.subject ? prose(esc(r.subject)) + ' ' : ''}<span class="hash">${esc(r.commit.slice(0, 12))}</span>` : fw('working tree');
  const REV = { before: C ? C.base : null, after: M.rev };
  const side = s => fw(s, 'rev', revTitle(REV[s]));
  // problemsAt says how many problems hypercase found with the corpus at a
  // revision, and which revision: in the working tree, or at the name it
  // was given, or its hash's first digits; its title says what they are.
  const PROBLEMS = 'What hypercase found wrong with the corpus as it read it. The view shows what it can of each.';
  const revAt = r => r.commit ? `at ${isHash(r) ? `<span class="hash">${esc(r.commit.slice(0, 12))}</span>` : nm(r.name)}` : 'in the working tree';
  const problemsAt = (r, n) => `${plural(n, 'problem')} with the corpus ${revAt(r)}`;
  // only shades an input, a test or a variant only one revision has, as a
  // diff shades a line, removed or added: its class and its title.
  const only = s => ({ cls: s === 'after' ? ' dl-add' : ' dl-del', title: ` title="only ${esc(revTitle(REV[s]))} has it"` });
  // Given a base, the inputs whose row group has more than one corpus:
  // the head's corpora of the group, and those of its inputs only the base
  // has.
  const manyCorpora = new Set();
  if (C) for (const ro of C.rows) {
    const cs = new Set(ro.group >= 0 ? X.rows[ro.group].corpora : []);
    for (const io of ro.inputs) if (io.gone) cs.add(goneInputs.get(io.archive).corpus);
    if (cs.size > 1) for (const io of ro.inputs) manyCorpora.add(io.archive);
  }
  // The kinds of a change, each drawn as a glyph readable without its
  // word, which its title and the legend give, shaded as a diff shades: a
  // variant that appeared as added, one that disappeared as removed, and
  // any other change as changed in both directions. The legend lists them
  // in this order, which is the model's order of significance.
  const KINDS = {
    'outcome changed': '≠', disappeared: '−', 'bytes changed': 'Δ', 'ranges changed': '↕', appeared: '+',
    'gap changed': '⚑', 'declined changed': '⊘', 'standing changed': '~',
  };
  const KIND_CLASS = k => 'k-' + k.split(' ')[0];
  // A count of one shows only where all says so, as the header's totals.
  const KIND_DL = k => k === 'appeared' ? 'dl-add' : k === 'disappeared' ? 'dl-del' : 'dl-chg';
  const glyph = (k, n, all) => `<span class="kg ${KIND_DL(k)} ${KIND_CLASS(k)}" title="${esc(n ? `${n} ${n === 1 ? 'variant' : 'variants'}: ${k}` : k)}">${KINDS[k] || '?'}${n > 1 || all && n ? n : ''}</span>`;
  const glyphs = (ks, counted, all) => ks.map(k => counted ? glyph(k.kind, k.n, all) : glyph(k)).join('');
  // The marks of a change: how its case stands at the head.
  const MARKS = { failed: 'failed: the run fails the case', gap: 'a known gap opened or moved, or a gap removed', passed: 'passed' };
  const markDot = (mark, titled = true) => `<i class="dot m-${mark}"${titled ? ` title="${esc(MARKS[mark] || mark)}"` : ''}></i>`;
  const KIND = { base: 'base', variant: 'hand-written variant', perturbation: 'perturbation' };
  const KIND_SHORT = { base: 'base', variant: 'hand-written', perturbation: 'perturbation' };
  // variantLabel names a variant by its kind and its name, since a
  // hand-written variant and a perturbation can share a name; variantName
  // by its name alone, beside its kind. A perturbation's variant's name
  // is name/lang, as a gap and strip --perturbation name it, since the
  // perturbations of two languages can share a name.
  const variantLabel = v => v.kind === 'base' ? 'base' : `${KIND_SHORT[v.kind] || v.kind} ${variantName(v)}`;
  const variantName = v => v.kind === 'base' ? 'base' : v.kind === 'perturbation' ? `${v.name}/${v.lang}` : v.name;
  // vlabel is a variant's label: its kind, and its name, which a click
  // opens where open, its data attribute, is given; the base, which has
  // no name, is its kind.
  const vlabel = (v, open) => v.kind === 'base' ? (open ? `<button class="fwact" ${open}>base</button>` : fw('base'))
    : `${fw(KIND_SHORT[v.kind] || v.kind)} ${open ? `<button class="link" ${open}>${nm(variantName(v))}</button>` : nm(variantName(v))}`;
  // typeHTML is a type node's name: a raw input view's corpus, or its type
  // in each language, as shortType gives it.
  const typeHTML = id => {
    const t = id ? typeNodes.get(id) : null;
    if (t && t.raw) return t.corpus ? `${fw('raw input')} ${nm(t.corpus)}` : fw('raw input');
    if (t && t.types.length > 1) return t.types.map(lt => `${nm(lt.spelling)} ${fw(lt.lang)}`).join(' ');
    return nm(shortType(id));
  };
  // A row of an input's variants is the base's, a hand-written variant's,
  // or a perturbation's, which has its variants of every language: rowKey
  // is a variant's row's key, which align names a row by. rowsOf groups an
  // input's variants, vs, and its variants only the base has, gvs, in rows,
  // by their keys, in the order of each row's first variant, the head's
  // first: each row its key and its parts, each part a variant, its index
  // in vs or, only the base having it, the base's variant, with its
  // language, a perturbation's, in the order of their languages, the
  // head's before the base's, then of their inputs.
  const rowKey = v => v.kind === 'base' ? 'base' : v.kind === 'perturbation' ? `perturbation/${v.name}` : `variant/${v.name}`;
  function rowsOf(vs, gvs) {
    const rows = new Map();
    const add = (v, p) => {
      const k = rowKey(v);
      if (!rows.has(k)) rows.set(k, { rk: k, parts: [] });
      rows.get(k).parts.push({ lang: v.kind === 'perturbation' ? v.lang : null, ...p });
    };
    vs.forEach((v, vi) => add(v, { v: vi }));
    for (const gv of gvs) add(gv, { gone: gv });
    const cmp = (x, y) => x < y ? -1 : x > y ? 1 : 0, input = p => p.gone ? p.gone.input : vs[p.v].input;
    for (const r of rows.values()) r.parts.sort((a, b) => cmp(a.lang || '', b.lang || '') || !!a.gone - !!b.gone || cmp(input(a), input(b)));
    return rows;
  }
  // partVariant is the variant of a part of row r; partLangs are the
  // languages of a row's parts, a perturbation's, whose tests alone run on
  // its variants, none for any other row; rowInputs are the variants the
  // head has of a row of an input's variants, every variant of an input's
  // row, and none of any other, by Variant.input; and rowMade reports
  // whether some variant the head has of a row exists.
  const partVariant = (r, p) => p.gone || r.input.variants[p.v];
  const partLangs = r => r.parts ? r.parts.map(p => p.lang).filter(Boolean) : [];
  const rowInputs = r => r.kind === 'variant' ? r.parts.filter(p => !p.gone).map(p => r.input.variants[p.v].input) : r.kind === 'input' ? r.input.variants.map(v => v.input) : [];
  const rowMade = r => r.parts.some(p => !p.gone && made(r.input.variants[p.v]));
  // rowLabel names a row's variants: a perturbation's of more than one
  // language by its kind and its name alone, and any other row's one
  // variant as variantLabel does.
  const rowLabel = r => r.parts.length > 1 ? `${KIND_SHORT.perturbation} ${partVariant(r, r.parts[0]).name}` : variantLabel(partVariant(r, r.parts[0]));
  // laneRow is the row a lane's entry is of, in row r: in a row of a
  // perturbation's variants of more than one language, its variant's of
  // the lane's language, a row only the base has where only the base has
  // that variant; r itself otherwise.
  function laneRow(r, lang) {
    if (!r.parts || r.parts.length < 2) return r;
    const p = r.parts.find(x => x.lang === lang);
    if (!p) return r;
    return p.gone ? { ...r, kind: 'gone', gone: p.gone, v: undefined } : { ...r, v: p.v };
  }
  // made reports whether a variant exists: not a perturbation that
  // declined the base, whose variant is missing, or that has no variant
  // and no recorded decline.
  const made = v => !v.declined && !v.missing && !v.unrecorded;
  // opens reports whether the panel shows a member's case, as the model
  // says: a case's, one the test's probe skipped, or a stopped one's that a
  // gap marks or that has files. A hypercase has no member, null, of a
  // variant another language's perturbation makes.
  const opens = m => !!m && !!m.opens;
  // declared reports whether a registry declares a test.
  const declared = test => { const c = decls.get(test); return !!c && !!c.kind; };
  // inputLabel names an input: by its archive's name, or by its address,
  // which names its corpus too, where its row group has more than one
  // corpus, whose names can repeat, given a base counting those of its
  // inputs only the base has.
  const inputLabel = input => { const f = inputs.get(input.archive); return (C ? manyCorpora.has(input.archive) : f && X.rows[f.g].corpora.length > 1) ? input.address : input.name; };
  // declinedText is a perturbation's reason for declining the base.
  const declinedText = reason => reason ? prose(esc(reason)) : fw('no reason', '', 'its declined section gives no reason');
  // noVariantN counts an input's, or an option's, perturbations that made
  // no variant, by why.
  const noVariantN = (declined, missing, unrecorded) => [declined && `${declined} declined`, missing && `${missing} missing`, unrecorded && `${unrecorded} without a variant`].filter(Boolean).join(', ');
  // pathExtent is the extent of a row group's path axis: the most paths
  // any test group has from it, the number of path rows under each
  // variant; 0 where no registry records paths, before format 7.
  const pathExtent = g => Math.max(0, ...X.rows[g].reach.map(r => (r.paths || []).length));
  const sameMorphisms = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);
  const reached = (g, ci) => X.rows[g].reach[ci];

  // ---- state, kept in the location's hash ----
  // ui and ut show the inputs and the tests with no change, and uv each
  // input's variants with none, where a base is given.
  // sel is the case the modal shows, as [archive, input, test], test ""
  // for a variant's input view; l and r the stages its handles are at, by
  // ID, null for the path's last two; dm the diff the reader picked for
  // its panes, '' for none yet.
  // view is the view the page shows, todo or matrix; tp are the to-do
  // items whose prose shows, by key, and tw the to-do lists whose
  // explanation does.
  const S = { view: 'matrix', mode: 'expand', click: 'expand', vo: new Set(), po: new Set(), to: new Set(), align: '', sel: null, l: null, r: null, dm: '', pop: null, ui: false, ut: false, uv: new Set(), tp: new Set(), tw: new Set() };
  let act = null; // a click the hash asks the page to make once, as it loads
  // The hash is a query: view, matrix where the page shows the matrix;
  // case, the modal's case by its address, l and r its handles' stages, dm
  // its diff, and m the matrix's state, as JSON, in the matrix view. Each is encoded as a URI
  // component, so an address's # is %23.
  const Q = (() => { try { return new URLSearchParams(location.hash.slice(1)); } catch (e) { return new URLSearchParams(); } })();
  if (Q.get('view') === 'todo') S.view = 'todo';
  // m is the matrix's state, which the to-do view neither writes nor
  // reads.
  try {
    const h = S.view === 'matrix' ? JSON.parse(Q.get('m') || 'null') : null;
    if (h) {
      if (C) { S.ui = h.ui === true; S.ut = h.ut === true; if (Array.isArray(h.uv)) S.uv = new Set(h.uv.filter(a => inputOrder.has(a))); }
      if (h.mode === 'expand' || h.mode === 'align') S.mode = h.mode;
      if (['expand', 'drill'].includes(h.click)) S.click = h.click;
      // An axis is kept open only where it opens: for an input or a test
      // the revision has, whose axis has more than one member.
      for (const [k, axis] of [['vo', 'v'], ['po', 'p'], ['to', 't']]) if (Array.isArray(h[k])) S[k] = new Set(h[k].filter(x => expandable(axis, x)));
      if (typeof h.align === 'string') S.align = h.align;
      if (Array.isArray(h.pop)) S.pop = h.pop;
      if (h.act && Array.isArray(h.act.hypercase)) act = h.act;
    }
  } catch (e) { /* a hash this page didn't write */ }
  // isShown reports whether a selection names what the panel shows: an
  // input's variant that is a member of a test's hypercase whose case the
  // panel shows, or, with no test, a variant that exists.
  const isShown = sel => {
    if (Array.isArray(sel) && sel.length === 3 && memberChanges.has(hkey(sel[0], sel[2]) + '\u0000' + sel[1])) return true;
    const f = Array.isArray(sel) && sel.length === 3 && inputs.get(sel[0]);
    const vi = f ? f.input.variants.findIndex(v => v.input === sel[1]) : -1;
    if (vi < 0) return false;
    if (sel[2] === '') return made(f.input.variants[vi]);
    if (!testAt.has(sel[2])) return false;
    return opens(f.input.hypercases[testAt.get(sel[2])].members[vi]) && !!caseOf(sel[1], sel[2]);
  };
  if (Q.get('case')) {
    S.sel = byAddress.get(Q.get('case')) || null;
    S.l = Q.get('l'); S.r = Q.get('r'); S.dm = Q.get('dm') || '';
  }
  if (!isShown(S.sel)) S.sel = null;
  const remember = () => {
    const h = { mode: S.mode, click: S.click, vo: [...S.vo], po: [...S.po], to: [...S.to], align: S.align, pop: S.pop };
    if (C) Object.assign(h, { ui: S.ui, ut: S.ut, uv: [...S.uv] });
    const q = [];
    if (S.view === 'todo') q.push('view=todo');
    // Only a case the model gives an address goes in the link.
    if (S.sel && addressOf(S.sel)) {
      q.push('case=' + encodeURIComponent(addressOf(S.sel)));
      if (S.l) q.push('l=' + encodeURIComponent(S.l));
      if (S.r) q.push('r=' + encodeURIComponent(S.r));
      if (S.dm) q.push('dm=' + encodeURIComponent(S.dm));
    }
    if (S.view === 'matrix') q.push('m=' + encodeURIComponent(JSON.stringify(h)));
    try { history.replaceState(null, '', '#' + q.join('&')); } catch (e) { /* history this page can't write */ }
  };

  // ---- the page's header: the revision and its overview ----
  function renderTop() {
    let nInputs = 0, hc = 0, withCases = 0, cases = 0, na = 0, failed = 0, gaps = 0;
    for (const g of X.rows) for (const i of g.inputs) {
      nInputs++;
      // A known gap that marks a perturbation's variant itself counts
      // once, apart from its cases.
      for (const v of i.variants) {
        const r = rows.get(v.input);
        if (r && r.gap && !r.gapClosed && !r.gapUnrecorded) gaps++;
      }
      // A hypercase is an input's and a test's, whichever languages run
      // the test: reached where some language's part is, and with cases
      // where some part has one. Cases count in each language.
      const of = new Map(); // a test's key → whether reached, whether with cases
      i.hypercases.forEach((h, ti) => {
        const k = laneOf.get(X.tests[ti]).k, o = of.get(k) || { reached: false, cases: false };
        of.set(k, o);
        if (h.unreached) return;
        o.reached = true; o.cases = o.cases || !!h.cases;
        cases += h.cases; na += h.na;
        failed += h.failed; gaps += h.gaps;
      });
      for (const o of of.values()) if (o.reached) { hc++; if (o.cases) withCases++; }
    }
    if (C) {
      // Given a base, the header says what changed: the hypercases, by
      // mark and by kind, as the model counts them, what folds, the corpus
      // checks' findings, and the problems with the corpus at the base.
      const changed = C.marks.reduce((n, m) => n + m.n, 0);
      const byMark = C.marks.map(m => `${markDot(m.mark)}${m.n} ${fw(m.mark, m.mark === 'failed' ? 'bad' : m.mark === 'gap' ? 'gap' : '')}`).join(' ');
      const byKind = glyphs(C.kinds, true, true);
      // What folds: the inputs and the tests with no change, those the
      // change reaches, unchanged, then those it doesn't, unreached.
      const axes = o => [o.inputs && count(o.inputs, 'input'), o.tests && count(o.tests, 'test')].filter(Boolean).join(` ${fw('and')} `);
      const why = [C.unreached.inputs && 'no test with a change reaches these inputs', C.unreached.tests && 'these tests reach no input with a change'].filter(Boolean).join(', and ') + ', at either revision';
      const folded = [[C.unchanged, fw('unchanged')], [C.unreached, fw('unreached', '', why)]]
        .filter(([o]) => o.inputs || o.tests).map(([o, w]) => `${axes(o)} ${w}`);
      document.getElementById('top').innerHTML =
        `<h1>hypercase view</h1><span class="revs">${side('before')} ${revLabel(C.base)} → ${side('after')} ${revLabel(M.rev)}</span>` +
        `<span>${fw('corpus root')} ${nm(M.root)}</span><span>${fw('registry format')} ${M.format}</span>` +
        `<span class="stat">${count(changed, 'hypercase')} ${fw('changed')}${changed ? ` · ${byMark} · ${byKind}` : ''}</span>` +
        (folded.length ? `<span class="stat">${folded.join(' · ')}</span>` : '') +
        (C.findings.length ? `<button class="link" ${data('pop', ['findings'])}>${C.findings.length === 1 ? 'a check’s' : C.findings.length + ' checks’'} findings changed</button>` : '') +
        (C.unplaced.length ? `<button class="link" ${data('pop', ['unplaced'])}>${plural(C.unplaced.length, 'changed case')} in no hypercase</button>` : '') +
        (C.problems.length ? `<button class="link" ${data('pop', ['problems', 'base'])} title="${esc(PROBLEMS + '\n' + revTitle(C.base))}">${problemsAt(C.base, C.problems.length)}</button>` : '') +
        (M.problems.length ? `<button class="link" ${data('pop', ['problems'])} title="${esc(PROBLEMS + '\n' + revTitle(M.rev))}">${problemsAt(M.rev, M.problems.length)}</button>` : '');
      return;
    }
    document.getElementById('top').innerHTML =
      `<h1>hypercase view</h1><span class="revs">${revLabel(M.rev)}</span>` +
      `<span>${fw('corpus root')} ${nm(M.root)}</span><span>${fw('registry format')} ${M.format}</span>` +
      `<span class="stat">${count(nInputs, 'input')} × ${count(tests.length, 'test')} · ${count(hc, 'hypercase')} · ${withCases} ${fw('with cases')} · ${count(cases, 'case')}${na ? ` · ${na} ${fw('n/a')}` : ''}` +
      ` · ${failed ? `<b class="bad">${failed}</b> ${fw('failed', 'bad')}` : `0 ${fw('failed')}`} · ${count(gaps, 'known gap')}</span>` +
      (M.problems.length ? `<button class="link" ${data('pop', ['problems'])} title="${esc(PROBLEMS + '\n' + revTitle(M.rev))}">${problemsAt(M.rev, M.problems.length)}</button>` : '');
  }

  // ---- the controls: modes, what a click does, and the level controls ----
  function seg(name, value, options) {
    return `<span class="toggle">${options.map(([v, label, title]) =>
      `<button class="${v === value ? 'on' : ''}" data-set="${esc(name)}" data-v="${esc(v)}"${title ? ` title="${esc(title)}"` : ''}>${label}</button>`).join('')}</span>`;
  }
  // alignOptions are the rows of variants align can show, with how many
  // inputs have each and how: an input made a row's variant where it made
  // one of its languages' variants, and otherwise declined, is missing it or
  // has no variant, by the first of those its languages' variants are;
  // under the changes view, the inputs that have a row only at the base,
  // those only the base has included. Each is named as its rows are, a
  // perturbation's of more than one language by its name alone.
  function alignOptions() {
    const opts = new Map();
    const opt = r => {
      if (!opts.has(r.rk)) opts.set(r.rk, { k: r.rk, v: null, langs: new Set(), made: 0, declined: 0, missing: 0, unrecorded: 0, gone: 0 });
      const o = opts.get(r.rk);
      for (const p of r.parts) { o.v = o.v || p.gone || p.vv; if (p.lang) o.langs.add(p.lang); }
      return o;
    };
    for (const g of X.rows) for (const i of g.inputs) for (const r of rowsOf(i.variants, []).values()) {
      const vs = r.parts.map(p => i.variants[p.v]), o = opt({ ...r, parts: r.parts.map(p => ({ ...p, vv: i.variants[p.v] })) });
      if (vs.some(made)) o.made++; else if (vs.some(v => v.declined)) o.declined++; else if (vs.some(v => v.missing)) o.missing++; else o.unrecorded++;
    }
    if (C) for (const [archive, gvs] of [...gone, ...C.inputs.map(gi => [gi.archive, gi.variants])]) {
      const head = inputs.has(archive) ? rowsOf(inputs.get(archive).input.variants, []) : new Map();
      for (const r of rowsOf([], gvs).values()) { const o = opt(r); if (!head.has(r.rk)) o.gone++; }
    }
    const order = { base: 0, variant: 1, perturbation: 2 };
    return [...opts.values()].map(o => ({ ...o, label: o.v.kind === 'base' ? 'base' : `${KIND[o.v.kind]} ${o.langs.size > 1 ? o.v.name : variantName(o.v)}` }))
      .sort((a, b) => order[a.v.kind] - order[b.v.kind] || (a.k < b.k ? -1 : 1));
  }
  function renderControls() {
    let html = `<span class="ctl">${fw('view')} ${seg('view', S.view, [['matrix', 'matrix', 'every input against every test'], ['todo', 'to do', 'what to do, a case a line']])}</span>`;
    if (S.view !== 'matrix') { document.getElementById('controls').innerHTML = html; return; }
    html += `<span class="ctl">${fw('rows')} ${seg('mode', S.mode, [['expand', 'inputs', 'expand inputs'], ['align', 'align', 'align a variant']])}</span>`;
    if (S.mode === 'align') {
      html += `<label>${fw('variant')} <select data-f="align"><option value="">pick one</option>` + alignOptions().map(o =>
        `<option value="${esc(o.k)}"${o.k === S.align ? ' selected' : ''}>${esc(o.label)} (${o.made}${o.declined || o.missing || o.unrecorded ? `, ${noVariantN(o.declined, o.missing, o.unrecorded)}` : ''}${o.gone ? `, ${o.gone} only before` : ''})</option>`).join('') + '</select></label>';
    } else {
      html += `<span class="ctl">${fw('a click on a hypercase')} ${seg('click', S.click, [
        ['expand', 'expand', 'Opens or closes the input’s variants and paths, for every test, and the test’s variants, for every input.'],
        ['drill', 'cases', 'As a pivot table does: headers expand, and a click on a hypercase lists its cases.'],
      ])}</span>`;
      // A level control is there for each axis that opens somewhere.
      const level = (axis, label) => levelAxes.has(axis[0]) ? `<span class="level">${fw(label)} <button data-level="${axis}" data-v="1">expand all</button><button data-level="${axis}" data-v="0">collapse all</button></span>` : '';
      html += level('vo', 'variants') + level('po', 'paths') + level('to', 'test variants');
    }
    document.getElementById('controls').innerHTML = html;
  }

  // ---- the layout: the rows and the display tests the matrix shows ----
  // openAxes returns the axes open for one hypercase, of an input and a
  // test by its key: of those it expands, those open for its input, its
  // variants and its paths, and for its test, its variants. An input's
  // axis is open or closed for every hypercase of the input at once, and a
  // test's for every hypercase of the test: the header's handle, the level
  // control and a click on any one of their entries all open and close the
  // same thing. An axis of one member is never open, even where it is open
  // for others: an input can have two paths to one test's group and one to
  // another's.
  function openAxes(archive, k) {
    const ex = expands.get(hkey(archive, k));
    return { v: ex.has('v') && S.vo.has(archive), p: ex.has('p') && S.po.has(archive), t: ex.has('t') && S.to.has(k) };
  }
  // A display test is what the matrix shows across: a test, or, where a
  // test's variants are open, its total and each of its variants. Each has
  // the test's name, test, its key, k, and its lanes, its test in each
  // language: the model's, or, given a base, as the model lays them out,
  // each only the base has gone, and each only the head has new.
  // Each is in a group, tg, of groups,
  // the groups of tests the matrix shows: the model's, or, given a base,
  // those with a test the page shows, as the model orders them, each with
  // its tests that changed, and with those that didn't where ut shows
  // them, then a fold of the tests with no change, where there are any. A
  // test only the base has, in every language, shows on its own, gone.
  // testShown reports whether the matrix shows a test's display test,
  // as the model lays it out: given a base, one that changed or that only
  // one revision has in some language, or, where ut shows them, any.
  const testShown = to => !!(to.mark || to.langs.some(l => l.gone || l.new) || S.ut);
  function displayTests() {
    const out = [], groups = [];
    const push = (tg, gi, type, t, lanes, order) => {
      const k = mkey(type, t.name), d = { tg, g: gi, test: t.name, name: t.name, k, mt: t, lanes, order };
      if (S.to.has(k)) {
        out.push({ ...d, tv: null, total: true });
        t.variants.forEach((v, vi) => out.push({ ...d, tv: vi }));
      } else out.push({ ...d, tv: null });
    };
    if (!C) {
      X.testGroups.forEach((g, gi) => groups.push({ type: g.type, g: gi }));
      for (const { g, t } of tests) push(g, g, X.testGroups[g].type, t, t.langs.map(l => ({ lang: l.lang, test: l.test })), null);
      return { dtests: out, groups };
    }
    for (const co of C.testGroups) {
      const shown = co.tests.filter(testShown);
      if (!shown.length) continue;
      const tg = groups.length;
      groups.push({ type: co.type, g: co.group, order: co });
      for (const to of shown) {
        const lanes = to.langs.map(l => ({ lang: l.lang, test: l.test, gone: !!l.gone, new: !!l.new }));
        if (to.gone) out.push({ tg, g: -1, test: to.name, name: to.name, k: mkey(co.type, to.name), lanes, order: to, tv: null, gone: true });
        else push(tg, co.group, co.type, X.testGroups[co.group].tests.find(t => t.name === to.name), lanes, to);
      }
    }
    if (C.unchanged.tests || C.unreached.tests) {
      groups.push({ fold: true });
      out.push({ tg: groups.length - 1, g: -1, test: '', name: '', tv: null, fold: true });
    }
    return { dtests: out, groups };
  }
  // A row is a row group's header; an input; a row of its variants, as
  // rowsOf groups them; a path; or, in alignment, one row of an input's
  // variants. A row of variants is a variant's, its kind, its key, rk, its
  // parts, and v, the index of its first part the head has; or, where only
  // the base has each of its parts, gone, its first part's variant. Given a
  // base, the row groups and their inputs are those the model orders, the
  // inputs that changed and, where ui shows them, those that didn't; an
  // input only the base has is a row, goneinput, and its rows of variants
  // only the base has; an input's rows of variants are those with a
  // variant that changed, then a row, vfold, that folds those with none,
  // which follow it where uv shows them; and a last row, ifold, folds the
  // inputs with no change, where there are any. dtests are the display
  // tests the matrix shows.
  const variantRowOf = (at, r) => {
    const h = r.parts.find(p => !p.gone);
    return h ? { kind: 'variant', ...at, v: h.v, p: null, rk: r.rk, parts: r.parts } : { kind: 'gone', ...at, gone: r.parts[0].gone, rk: r.rk, parts: r.parts };
  };
  // changedRows are the keys of an input's rows of variants with a variant
  // that changed, in the model's order of their first such variant: vs and
  // gvs are its variants and those only the base has.
  const changedRows = (io, vs, gvs) => [...new Set(io.variants.map(c => vs.find(v => v.input === c) || gvs.find(v => v.input === c)).filter(Boolean).map(rowKey))];
  function displayRows(dtests) {
    const out = [];
    const groups = C ? C.rows.map(ro => ({ g: ro.group, type: ro.type, ins: ro.inputs.filter(io => io.mark || io.gone || io.new || S.ui) }))
      : X.rows.map((g, gi) => ({ g: gi, type: g.type, ins: g.inputs.map(i => ({ archive: i.archive })) }));
    for (const grp of groups) {
      const gi = grp.g;
      if (!grp.ins.length) continue;
      out.push({ kind: 'group', g: gi, type: grp.type, ins: grp.ins });
      for (const io of grp.ins) {
        if (io.gone) {
          // An input only the base has stands in for itself, its variants
          // the base's.
          const gin = goneInputs.get(io.archive);
          const input = { archive: gin.archive, corpus: gin.corpus, name: gin.name, address: gin.address, variants: gin.variants };
          const vOpen = expandable('v', io.archive) && S.vo.has(io.archive);
          const all = rowsOf([], gin.variants), at = { g: gi, input, gi: gin };
          if (S.mode === 'align') {
            if (all.has(S.align)) out.push({ ...variantRowOf(at, all.get(S.align)), aligned: true });
            continue;
          }
          out.push({ kind: 'goneinput', g: gi, input, gi: gin, v: null, p: null, vOpen });
          if (!vOpen) continue;
          const ks = changedRows(io, [], gin.variants);
          for (const k of ks) out.push(variantRowOf(at, all.get(k)));
          if (io.unchanged || io.unreached) {
            out.push({ kind: 'vfold', g: gi, input, gi: gin, v: null, p: null, n: io.unchanged, u: io.unreached });
            if (S.uv.has(io.archive)) for (const r of all.values()) if (!ks.includes(r.rk)) out.push(variantRowOf(at, r));
          }
          continue;
        }
        const input = inputs.get(io.archive).input;
        const gvs = C ? gone.get(input.archive) || [] : [];
        const all = rowsOf(input.variants, gvs), at = { g: gi, input };
        if (S.mode === 'align') {
          if (all.has(S.align)) out.push({ ...variantRowOf(at, all.get(S.align)), aligned: true });
          continue;
        }
        // An input's rows are those some hypercase of it opens: its paths
        // under the input, for one that opens its paths and not its
        // variants; its variants, for one that opens them; and their
        // paths under each variant, for one that opens both.
        const np = pathExtent(gi);
        const axs = [...new Set(dtests.filter(d => !d.fold && !d.gone).map(d => d.k))].map(k => openAxes(input.archive, k));
        const vOpen = axs.some(a => a.v), pOnly = np > 0 && axs.some(a => a.p && !a.v), pUnder = np > 0 && axs.some(a => a.p && a.v);
        out.push({ kind: 'input', g: gi, input, v: null, p: null, vOpen, pOnly });
        if (pOnly) for (let p = 0; p < np; p++) out.push({ kind: 'path', g: gi, input, v: null, p, np });
        if (!vOpen) continue;
        // A row of variants has paths under it where some variant the head
        // has of it exists.
        const variantRow = r => {
          const row = variantRowOf(at, r);
          row.paths = pUnder && row.kind === 'variant' && rowMade(row);
          out.push(row);
          if (row.paths) for (let p = 0; p < np; p++) out.push({ kind: 'path', g: gi, input, v: row.v, p, np, rk: row.rk, parts: row.parts });
        };
        if (!C) { for (const r of all.values()) variantRow(r); continue; }
        const ks = changedRows(io, input.variants, gvs);
        for (const k of ks) variantRow(all.get(k));
        if (io.unchanged || io.unreached) {
          out.push({ kind: 'vfold', g: gi, input, v: null, p: null, n: io.unchanged, u: io.unreached });
          if (S.uv.has(input.archive)) for (const r of all.values()) if (!ks.includes(r.rk)) variantRow(r);
        }
      }
    }
    if (C && (C.unchanged.inputs || C.unreached.inputs)) out.push({ kind: 'ifold', g: -1, n: C.unchanged.inputs, u: C.unreached.inputs });
    return out;
  }

  // ---- what an entry holds ----
  // An entry is what the matrix shows in one row under one display test:
  // what each of the test's lanes shows there, which the page draws once
  // where the lanes agree, and each apart where they don't. A lane's
  // display test, ld, is the display test with the lane's test, language
  // and name: the test of the matrix's.
  const laneDtest = (d, lane) => ({ ...d, test: lane.test, name: d.name, lang: lane.lang, gone: !!d.gone || !!lane.gone });
  // lanesAt are a display test's lanes that run on a row's variants: in a
  // row of a perturbation's variants, those of their languages, each of
  // which runs on the variant the perturbation of its language makes.
  const lanesAt = (row, dtest) => { const ls = partLangs(row); return dtest.lanes.filter(l => !ls.length || ls.includes(l.lang)); };
  // What has no change shows as one entry along its row.
  const blankKey = row => ['blank', row.input.archive, row.kind, row.v, row.p, row.gone && row.gone.input].join('\u0000');
  // goneEntry returns what a lane shows in a row of an input only the base
  // has, or where only the base has the lane's test: the change of its
  // hypercase, or of the hypercase's member, where it has one.
  function goneEntry(row, dtest) {
    const hk = hkey(row.input.archive, dtest.test);
    const blank = { kind: 'blank', key: blankKey(row) };
    if (row.kind === 'input' || row.kind === 'goneinput') {
      const ch = changes.get(hk);
      return ch ? { kind: 'gtotal', change: ch, key: '' } : blank;
    }
    if (row.kind === 'variant' || row.kind === 'gone') {
      const c = row.kind === 'gone' ? row.gone.input : row.input.variants[row.v].input;
      const m = memberChanges.get(hk + '\u0000' + c);
      return m ? { kind: 'gmember', m, input: c, key: '' } : blank;
    }
    return blank;
  }
  // entryFor returns what one row shows under one display test. Where rows
  // or display tests show for another hypercase's open axis, one whose axis
  // is closed shows as one entry over them: each of its entries there shows
  // what the row or display test it folds into shows, keyed so the merge rule makes
  // them one. A hypercase shows its paths under its input where it opens
  // its paths and not its variants, and under each variant where it opens
  // both; it folds over the other's rows. One that shows its paths under
  // its input shows the variants' rows below them as one empty entry, so
  // its total doesn't show twice, unless they continue its input's entry
  // down every path row, as an unreached hypercase's do. Each lane's entry
  // is found so, and combine makes them one.
  // sub marks a subtotal, subRow one over a row axis's members and subTest
  // one over a test axis's. height is the entry's height, heightOf the row
  // it stands for; a fold has none, nor has an unreached hypercase's entry,
  // as neither stands for an address the test reaches.
  function entryFor(row, dtest) {
    const flat = c => Object.assign(c, { sub: false, subRow: false, subTest: false });
    // A fold shows nothing, as one entry along its row, or down the fold of
    // tests.
    if (row.kind === 'ifold') return flat({ kind: 'fold', key: 'fold\u0000rows' });
    if (dtest.fold) return flat({ kind: 'fold', key: 'fold\u0000cols' });
    // An input's fold of its variants with no change is a fold under a
    // hypercase that opens its variants; under one that doesn't, it
    // continues the hypercase's entry, as the variants' rows do.
    if (row.kind === 'vfold' && (row.gi || dtest.gone || openAxes(row.input.archive, dtest.k).v)) return flat({ kind: 'fold', key: 'fold\u0000' + row.input.archive });
    // In a row of an input only the base has, or under a test only the
    // base has, each lane shows its change.
    const side = (d, lane, f) => { const ld = laneDtest(d, lane); return { lane, ld, c: f(ld) }; };
    if (row.gi || dtest.gone) {
      const sides = lanesAt(row, dtest).map(lane => side(dtest, lane, ld => { const lr = laneRow(row, ld.lang); return Object.assign(goneEntry(lr, ld), { lr }); })).filter(x => x.c.kind !== 'blank');
      return flat(Object.assign(sides.length ? combine(row, dtest, row, sides) : { kind: 'blank', key: blankKey(row) }, { height: heightOf(row) }));
    }
    const input = row.input;
    const ax = openAxes(input.archive, dtest.k);
    let r = row, away = false;
    if (!row.aligned) {
      const inputRow = { kind: 'input', g: r.g, input, v: null, p: null };
      if (r.kind === 'path' && r.v === null) {
        if (!ax.p || ax.v) r = inputRow;
      } else if (r.kind === 'variant' || r.kind === 'gone' || r.kind === 'path' || r.kind === 'vfold') {
        if (!ax.v) { r = inputRow; away = ax.p && pathExtent(row.g) > 0; }
        else if (r.kind === 'path' && !ax.p) r = { kind: 'variant', g: r.g, input, v: r.v, p: null, rk: r.rk, parts: r.parts };
      }
    }
    const k = (dtest.total || dtest.tv !== null) && !ax.t ? { ...dtest, tv: null, total: false } : dtest;
    // A lane only the base has shows its change, where the head has the
    // test in another language, in the row it folds into, as the test's
    // other lanes do. Each lane's entry is of its row, lr, laneRow's.
    const laneEntry = ld => {
      const lr = laneRow(r, ld.lang);
      const c = Object.assign(ld.gone ? goneEntry(lr, ld) : entryAt(lr, ld), { lr });
      if (away && !ld.gone) {
        const np = pathExtent(row.g);
        const down = Array.from({ length: np }, (_, p) => entryAt({ kind: 'path', g: row.g, input, v: null, p, np }, ld).key);
        if (!c.key || down.some(x => x !== c.key)) return { kind: 'away', h: c.h, key: ['away', input.archive, dtest.k, k.tv, !!k.total].join('\u0000') };
      }
      if (!c.key) c.key = ['fold', input.archive, dtest.k, lr.kind, lr.v, lr.p, lr.gone && lr.gone.input, k.tv, !!k.total].join('\u0000');
      return c;
    };
    const lanes = lanesAt(r, dtest);
    // A perturbation's variants of languages the test has no lane in run
    // no case of the test. Such rows merge along and down.
    if (!lanes.length) return flat({ kind: 'nolang', langs: partLangs(r), key: ['nolang', input.archive, r.rk].join('\u0000'), height: heightOf(r) });
    let sides = lanes.map(lane => side(k, lane, laneEntry));
    // A lane only the base has shows only where its hypercase changed.
    const changed = sides.filter(x => !(x.lane.gone && x.c.kind === 'blank'));
    if (changed.length) sides = changed;
    const c = combine(row, dtest, r, sides);
    const s = subtotal(row, dtest, r, k, ax);
    c.subRow = s.row; c.subTest = s.dtest; c.sub = s.row || s.dtest;
    if (c.kind !== 'unreached') c.height = heightOf(r);
    return c;
  }
  // heightOf is the height of the entries that stand for a row r: how many
  // derivation steps they are from their base address, where the input's
  // base meets their test. That is the model's height of the row's
  // variant, a perturbation's of each language alike, and none for an
  // input's row, or a path's under it, which stand for the base address.
  // A path, like a language, adds none.
  const heightOf = r => r.kind === 'gone' ? r.gone.height : r.v === null || r.v === undefined ? 0 : r.input.variants[r.v].height;
  // relRow is the row whose cases a row's entry stands for, as a
  // cross-check relates them: a path's row's input's or variant's.
  const relRow = r => r.kind !== 'path' ? r : { ...r, kind: r.v === null ? 'input' : 'variant' };
  // noCase reports whether an entry stands for no case of its test: one of a
  // path its hypercase doesn't take, or one whose hypercase's total and paths
  // are above it.
  const noCase = c => c.kind === 'nottaken' || c.kind === 'away';
  // relRows are the rows whose cases the entries cs of rows rs stand for, each
  // row's relRow: none where each entry stands for no case.
  const relRows = (rs, cs) => cs.some(c => !noCase(c)) ? rs.map(relRow) : [];
  // langRel is what the built-in cross-checks of the lanes' tests find of
  // their cases in rows rs: apart, where one of their relations differs or
  // is unpaired, or a gap leaves out a lane's case; gapped, the lanes'
  // tests a gap leaves out of a relation, and marked, those it leaves out
  // of every relation they are in.
  function langRel(rs, sides) {
    const ts = sides.map(x => x.lane.test);
    const ins = new Set(rs.flatMap(rowInputs));
    const n = new Map(), out = new Map(); // a test → the relations it is in, and those that leave it out
    let apart = false;
    for (const ci of new Set(ts.flatMap(t => crossChecksOf.get(t) || []))) {
      if (!CROSS[ci].builtIn) continue;
      for (const x of new Set(ts.flatMap(t => [...ins].map(i => crossCheckAt[ci].get(tkey(t, i))).filter(Boolean)))) {
        if (x.standing === 'differs' || x.standing === 'unpaired') apart = true;
        for (const t of ts.filter(y => CROSS[ci].tests.includes(y))) {
          n.set(t, (n.get(t) || 0) + 1);
          if (markedOf(x).includes(t)) out.set(t, (out.get(t) || 0) + 1);
        }
      }
    }
    const gapped = new Set(out.keys());
    return { apart: apart || gapped.size > 0, gapped, marked: new Set([...gapped].filter(t => out.get(t) === n.get(t))) };
  }
  // ownSigns is the signs the cross-checks a lane's language registers give the
  // lane's entry, x, in rows rs: each one's name and standing, as an entry
  // drawn once shows them.
  const ownSigns = (rs, x) => [...new Set((crossChecksOf.get(x.lane.test) || []).filter(ci => !CROSS[ci].builtIn).flatMap(ci => {
    const st = crossCheckStanding(rs, ci, [x.lane.test]);
    return st ? [CROSS[ci].name + '\u0000' + st.standing] : [];
  }))].sort().join('\u0001');
  // combine makes one entry of a row's lanes' entries, sides: once, as the
  // first lane's, where every lane's draws alike, has the same ownSigns, and a
  // click on each opens a case alike, and the built-in cross-checks find their
  // cases alike in the rows that r, the row the entries fold into, stands for;
  // and each lane's apart, split, where they don't. Its key is theirs where
  // they share one, and theirs together, each with its lane's language, where
  // they don't; none where a lane's entry has none.
  function combine(row, dtest, r, sides) {
    if (sides.length === 1) return { ...sides[0].c, sides, once: true };
    const span = { row, rows: [row], dtests: [dtest], langs: [sides.map(x => x.lane.lang)] };
    const rs = relRows([r], sides.map(x => x.c));
    const faces = sides.map(x => { const e = entryHTML(row, x.ld, x.c, span); return e.cls + '\u0000' + e.body + '\u0000' + (selectsCase(row, x.c) !== null) + '\u0000' + ownSigns(rs, x); });
    const once = faces.every(f => f === faces[0]) && !langRel(rs, sides).apart;
    const keys = sides.map(x => x.c.key);
    const key = keys.some(x => !x) ? '' : once && keys.every(x => x === keys[0]) ? keys[0] : ['langs', once, ...sides.map(x => x.lane.lang + '\u0002' + x.c.key)].join('\u0001');
    return once ? { ...sides[0].c, sides, once, key } : { kind: 'split', sides, once, key };
  }
  // subtotal reports whether a hypercase's entry is a subtotal: the entry,
  // above or before the members an axis it opens shows, that holds its
  // counts over them. By a row axis, row, that is its entry in an input's
  // row, over its variants, or over its paths where they show under the
  // input, and in a variant's row, over the variant's paths; by a test
  // axis, dtest, its entry under a test's total, before the test's
  // variants. r and k are the row and the display test the entry folds
  // into, and ax the hypercase's open axes. This is the one place the page
  // decides where a subtotal is: a row's header takes the subtotal's tint
  // where an entry of its row is one by a row axis, and a test's total's
  // header where an entry under it is one by its test axis.
  function subtotal(row, dtest, r, k, ax) {
    const byRow = r === row && (row.kind === 'input' ? (row.vOpen && ax.v) || (row.pOnly && ax.p && !ax.v) : row.kind === 'variant' && row.paths && ax.p);
    return { row: !!byRow, dtest: k === dtest && dtest.total && ax.t };
  }
  // entryAt returns what one row holds under a lane's display test: a
  // hypercase's total, one member, or why it holds nothing, with its merge
  // key.
  function entryAt(row, dtest) {
    const input = row.input;
    const h = input.hypercases[testAt.get(dtest.test)];
    if (row.kind === 'gone') {
      const m = memberChanges.get(hkey(input.archive, dtest.test) + '\u0000' + row.gone.input);
      if (h.unreached && !m) return { kind: 'unreached', h, key: h.key };
      return { kind: 'gone', h, m, key: '' };
    }
    if (h.unreached) {
      // A hypercase the head doesn't reach, whose cases the base had, is
      // where those cases went.
      const hk = hkey(input.archive, dtest.test);
      const ch = C && (row.v === null ? changes.get(hk) : memberChanges.get(hk + '\u0000' + input.variants[row.v].input));
      // It shows as one with its own path rows.
      if (ch) return { kind: 'lost', h, change: ch, key: ['lost', input.archive, row.v, dtest.k, dtest.tv].join('\u0000') };
      return { kind: 'unreached', h, key: h.key };
    }
    if (row.kind === 'path') {
      // A path row stands, in each test group, for the group's path at
      // its place; where the group has fewer paths, the rows from its last
      // path on show as one entry. A path of another corpus of the type is
      // none of this input's.
      const reach = reached(row.g, dtest.g);
      const n = (reach.paths || []).length;
      const q = Math.min(row.p, Math.max(n, 1) - 1);
      const morphisms = n ? reach.paths[q] : null;
      // takes reports whether a hypercase takes the path: a reach names its
      // morphisms by name, and a hypercase in the language of its test.
      const takes = (hc, lang) => (hc.paths || []).some(p => sameMorphisms(p.morphisms, morphisms.map(x => testIn(x, lang))));
      let c;
      // A hypercase with no path known from its corpus, as one a case of a
      // test that doesn't run over the corpus reaches, holds its cases in
      // each path row.
      if (morphisms && h.paths && h.paths.length && !takes(h, dtest.lang)) {
        // other: another test of the group takes the path from this input;
        // lang: the test does, in another language.
        const takers = X.testGroups[dtest.g].tests.flatMap(t => t.langs.filter(l => takes(input.hypercases[testAt.get(l.test)], l.lang)).map(() => t.name));
        const other = takers.some(x => x !== dtest.name), lang = takers.includes(dtest.name);
        c = { kind: 'nottaken', h, morphisms, other, lang, key: ['nottaken', input.archive, row.v, q, dtest.g, other, lang].join('\u0000') };
      } else c = held(row, dtest, h);
      // An entry with a key of its own merges by it, with the rows above
      // too; one without, a case's or a total's, merges only with its own
      // path's rows, or, where no path from its corpus is known, with
      // every path row.
      if (!c.key && h.paths && !h.paths.length) c.key = ['nopath', input.archive, row.v, dtest.k, dtest.tv].join('\u0000');
      else if (!c.key && n < row.np && row.p >= Math.max(n, 1) - 1) c.key = ['paths', input.archive, row.v, dtest.g, q, dtest.k, dtest.tv].join('\u0000');
      return c;
    }
    return held(row, dtest, h);
  }
  // held returns what an input's or a variant's row holds under a display test.
  function held(row, dtest, h) {
    const input = row.input;
    if (row.v !== null) {
      const v = input.variants[row.v];
      const m = h.members[row.v];
      const c = { kind: 'member', h, v, m, key: m.key || '' };
      if (C) {
        c.change = memberChanges.get(hkey(input.archive, dtest.test) + '\u0000' + v.input);
        if (c.change) c.key = '';
      }
      return c;
    }
    const c = { kind: 'total', h, key: h.key || '' };
    if (C) {
      c.change = changes.get(hkey(input.archive, dtest.test));
      if (c.change) c.key = '';
    }
    return c;
  }
  // why says, in words, why a merged entry holds nothing: its standing and
  // its reason, and, for a type it can't reach, the types its tests take.
  // ld is its lane's display test.
  function why(c, span, ld) {
    const h = c.h;
    if (c.kind === 'unreached') {
      const g = X.rows[span.row.g];
      if (h.unreached === 'type') return `${fw('unreached')} ${typeHTML(g.type)} ↛ ${[...new Set(span.dtests.map(dtest => X.testGroups[dtest.g].type))].map(typeHTML).join(', ')}`;
      return `${fw('unreached')} ${nm(span.row.input.corpus)} ↛ ${[...new Set(span.dtests.map(dtest => dtest.name))].map(nm).join(', ')}`;
    }
    const m = c.kind === 'member' ? c.m : firstMember(c);
    if (!m) return '';
    switch (m.standing) {
      case 'stopped': return `${fw('stopped at')} <button class="link" ${data('stopped', m.reason)}>${nm(m.reason)}</button>`;
      case 'na': return `${fw('n/a')} ${prose(esc(m.reason))}`;
      case 'declined': return `${fw('declined')} ${declinedText(m.reason)}`;
      case 'missing': case 'unrecorded': return noVariantWhy(m.standing);
      case 'nooutcome': {
        const v = c.kind === 'member' ? c.v : c.row.input.variants[c.h.members.indexOf(m)];
        return fw('no outcome') + (m.reason ? ` ${fw('known gap')} ${prose(text(caseOf(v.input, ld.test).gap))}` : '');
      }
    }
    return '';
  }
  // unreachedWhy says, as plain text, why a hypercase is unreached.
  function unreachedWhy(c, span) {
    if (c.h.unreached === 'type') return `no chain of morphisms goes from ${shortType(X.rows[span.row.g].type)} to ${[...new Set(span.dtests.map(dtest => shortType(X.testGroups[dtest.g].type)))].join(', ')}`;
    return `${new Set(span.dtests.map(dtest => dtest.name)).size === 1 ? 'this test doesn’t' : 'these tests don’t'} run over ${span.row.input.corpus}`;
  }
  function firstMember(c) {
    return c.h.members.find((m, i) => m && made(c.row.input.variants[i]));
  }
  // noVariantWhy says what a perturbation that made no variant, and whose
  // decline the archive doesn't record, is: missing, or of a decline no
  // archive records, as for one no package owns.
  function noVariantWhy(standing) {
    if (standing === 'missing') return fw('missing', '', 'the archive holds neither its variant nor a declined section; an update makes one');
    return fw('no variant', '', 'no package owns it, so no archive records whether it declined the base');
  }
  // caseBody is a case's mark and its outcome: the test's verdict, the
  // codes of the error it wrote and the verdict's detail, which a matrix
  // entry shortens. A case that ran nothing has no mark. Its html draws the
  // mark's dot unless nodot, as for a change, which draws its own mark.
  function caseBody(kase, short, ran, nodot) {
    let mark = 'passed';
    if (!ran) mark = 'nocase';
    else if (kase.knownGap) mark = 'gap';
    else if (kase.fails) mark = 'failed';
    const codes = (kase.codes || []).join(' ');
    // The detail of an outcome that says stopped is a morphism's name; any
    // other's is the project's prose, which a matrix entry shortens.
    let detail = '';
    if (kase.detail && kase.state === 'stopped') detail = ' ' + nm(kase.detail);
    else if (kase.detail) detail = short ? ` <span class="det prose" title="${esc(kase.detail)}">${esc(kase.detail)}</span>` : ' ' + prose(esc(kase.detail));
    return { mark, html: `${nodot ? '' : '<span class="dot"></span>'}${fw(kase.state, 's-' + kase.state)}${codes ? ' ' + nm(codes) : ''}${detail}` };
  }
  // entryTitle names what an entry spans: its inputs, their variants, and its
  // tests, each with the languages whose lines its entry shows in any row it
  // spans, which span.langs gives, by display test, and, of one input and one
  // test, the paths of its row group's reach that its lane's hypercase, ld's,
  // takes, each morphism by its name, where the reach records any.
  function entryTitle(span, c, ld) {
    const list = (xs, one) => xs.length === 1 ? xs[0] : `${plural(xs.length, one)} (${xs.join(', ')})`;
    const ins = [...new Map(span.rows.map(r => [r.input.archive, inputLabel(r.input)])).values()];
    const vs = [...new Set(span.rows.filter(r => r.rk).map(rowLabel))];
    const ranIn = b => span.langs[b].length ? ` in ${andList(span.langs[b])}` : '';
    const ts = [...new Set(span.dtests.map((dtest, b) => dtest.name + ranIn(b)))];
    let t = `${list(ins, 'input')}${vs.length ? ' · ' + list(vs, 'variant') : ''} × ${list(ts, 'test')}`;
    if (ins.length === 1 && ts.length === 1 && ld && c.h && c.h.paths && c.h.paths.length) {
      const ps = (reached(span.row.g, ld.g).paths || []).filter(q => c.h.paths.some(p => sameMorphisms(p.morphisms, q.map(x => testIn(x, ld.lang)))));
      if (ps.length) t += ` (${ps.map(pathPlain).join('; ')})`;
    }
    return t;
  }
  // entryHTML returns what a lane, of the display test ld, shows: its class
  // and body, and its title, which pre begins in place of the entry's.
  function entryHTML(row, ld, c, span, pre) {
    if (c.kind === 'fold') return { cls: 'fold', body: '', title: 'no change' };
    const dtest = ld;
    const title = pre === undefined ? entryTitle(span, c, ld) : pre;
    // Given a base, what has no change reads muted, as an unchanged
    // hypercase does.
    const quiet = x => C ? { ...x, cls: x.cls + ' dim', body: `<span class="cb">${x.body}</span>` } : x;
    switch (c.kind) {
      case 'unreached': return quiet({ cls: 'u', body: `<span class="whytext">${why(c, span, ld)}</span>`, title: title + ': unreached: ' + unreachedWhy(c, span) });
      case 'nolang': {
        const ls = c.langs.join(' or ');
        return quiet({ cls: 'abs st-nolang', body: fw(`no ${ls} test`), title: title + (c.langs.length === 1 ? `: only tests in ${ls} run on a variant a perturbation in ${ls} makes, and this test has none in ${ls}` : `: only tests in a perturbation’s language run on the variant it makes, and this test has none in ${ls}`) });
      }
      case 'away': return { cls: 'away', body: '', title: title + ': its total and its paths are above' };
      case 'nottaken': {
        // Who takes the path: another test of the group, the test in
        // another language, or both.
        const by = [c.other && ['another test’s', 'another test of the group takes this path from the input'], c.lang && ['another language’s', 'the test takes this path from the input in another language']].filter(Boolean);
        return quiet(by.length
          ? { cls: 'abs st-nottaken', body: `${pathText(c.morphisms)} ${by.map(x => fw(x[0])).join(', ')}`, title: `${title}: ${by.map(x => x[1]).join(', and ')}` }
          : { cls: 'abs st-nottaken', body: `${pathText(c.morphisms)} ${fw('not a path of')} ${nm(row.input.corpus)}`, title: title + ': no test of the group takes this path from the input; a test takes it from another corpus of the type' });
      }
      case 'blank': return { cls: 'blank', body: '', title: title + ': no change' };
      case 'lost': {
        const m = c.change;
        const body = row.v === null ? `${totalChange(m)} ${fw('unreached now')}` : memberChange(m);
        return { cls: 'gone changed', body, title: title + `: before, this test reached the input, and after, it doesn’t · ` + (row.v === null ? totalWords(m) : changeText(m)) };
      }
      case 'gone': {
        const m = c.m;
        if (!m) return { cls: 'gone', body: '', title };
        const none = ['declined', 'missing', 'unrecorded'].includes(m.from);
        return { cls: 'gone changed', body: memberChange(m), title: title + (none ? ': only before has this perturbation, which made no variant there' : ': only before has this variant') + ' · ' + changeText(m) };
      }
      case 'gtotal': return { cls: 'gone changed', body: totalChange(c.change), title: title + (row.gi ? ': only before has this input' : ': only before has this test') + ' · ' + totalWords(c.change) };
      case 'gmember': return { cls: 'gone changed', body: memberChange(c.m), title: title + (row.gi ? ': only before has this input' : ': only before has this test') + ' · ' + changeText(c.m) };
      case 'member': {
        const m = c.m;
        let body, cls;
        if (m.standing === 'case') {
          const kase = caseOf(c.v.input, dtest.test);
          const b = caseBody(kase, true, true);
          body = b.html; cls = `case m-${b.mark}`;
        } else {
          body = why(c, span, ld); cls = `abs st-${m.standing}`;
        }
        if (c.change) return { cls: cls.replace(/\bm-\S+/, '') + ' changed', body: memberChange(c.change), title: title + ' · ' + changeText(c.change) };
        if (C) { body = `<span class="cb">${body}</span>`; cls += ' dim'; }
        return { cls, body, title };
      }
      case 'total': {
        const h = c.h;
        let body, cls;
        if (h.cases) {
          body = `<span class="dot"></span><span class="n">${h.cases}</span>${h.na ? `<span class="nac">· ${h.na} ${fw('n/a')}</span>` : ''}`;
          cls = `agg m-${h.mark}`;
        } else if (h.standing) {
          // Its variants that exist hold no case for one reason, which it
          // gives; it shows apart where the page opens them.
          body = why({ ...c, row }, span, ld); cls = `abs st-${h.standing}`;
        } else {
          const n = {};
          h.members.forEach((m, i) => { if (m && made(row.input.variants[i])) n[m.standing] = (n[m.standing] || 0) + 1; });
          body = Object.entries(n).map(([s, k]) => `${k} ${fw(standText(s))}`).join(' · ');
          cls = 'agg none';
        }
        if (c.change) return { cls: 'agg changed', body: totalChange(c.change), title: title + totalTitle(h) + ' · ' + totalWords(c.change) };
        if (C) { body = `<span class="cb">${body}</span>`; cls += ' dim'; }
        return { cls, body, title: title + totalTitle(h) };
      }
    }
    return { cls: '', body: '', title };
  }
  // faceHTML returns what an entry shows, given its signs, lk: its class,
  // its body and its title. An entry drawn once shows its first lane's,
  // its title naming the languages it stands for. A split one shows each
  // lane's on a line of its own, after the lane's language, which opens
  // the lane's case where laneCase gives one, and with the words not
  // compared where a gap leaves the lane's case out; its title says why
  // its lanes show apart.
  function faceHTML(r, en, sp, lk) {
    if (!en.sides) return entryHTML(r, sp.dtests[0], en, sp);
    const langs = en.sides.map(x => x.lane.lang);
    if (en.once) {
      const x = en.sides[0], e = entryHTML(r, x.ld, x.c, sp);
      return sp.langs.some(ls => ls.length > 1) ? { ...e, title: `${e.title} · the same in each` } : e;
    }
    // What the built-in cross-checks find is of the lanes whose lines
    // stand for cases, as an entry's signs are.
    const cased = en.sides.filter(x => !noCase(x.c));
    const rs = relRows(sp.rows, en.sides.map(x => x.c)), rel = langRel(rs, cased);
    const lines = en.sides.map(x => {
      const e = entryHTML(r, x.ld, x.c, sp, x.lane.lang);
      const cs = laneCase(r, x);
      const lang = cs !== null ? `<button class="fwact" ${data('open', [r.input.archive, cs, x.ld.test])} title="its case in ${esc(x.lane.lang)}">${esc(x.lane.lang)}</button>` : fw(x.lane.lang, 'lang');
      const out = rel.marked.has(x.ld.test) ? ' ' + fw('not compared', '', MARKED) : '';
      return { e, html: `<div class="side ${e.cls}" title="${esc(e.title)}">${lang} ${e.body}${out}${lk.lines.get(x.lane.lang) || ''}</div>` };
    });
    // Why: what the built-in cross-checks found where the lanes' cases differ
    // or some have none, the lanes whose case a gap leaves out, that the
    // cross-checks each language registers mark its case otherwise, or else
    // that the lanes show otherwise, as a change in one language alone does.
    const ts = cased.map(x => x.ld.test);
    const found = [...new Set(ts.flatMap(t => crossChecksOf.get(t) || []))].filter(ci => CROSS[ci].builtIn)
      .map(ci => crossCheckStanding(rs, ci, ts.filter(t => CROSS[ci].tests.includes(t)))).filter(st => st && st.standing !== 'agrees').map(st => st.title);
    const out = cased.filter(x => rel.gapped.has(x.ld.test)).map(x => x.lane.lang);
    if (out.length) found.push(`the built-in cross-check leaves out ${andList(out)}, as a gap marks ${out.length === 1 ? 'its case' : 'each one’s case'}, or its variant`);
    if (new Set(cased.map(x => ownSigns(rs, x))).size > 1) found.push('the cross-checks each language registers mark its case otherwise');
    if (!found.length) found.push(`${andList(langs)} differ here`);
    const x0 = en.sides[0];
    const changed = lines.some(l => /\bchanged\b/.test(l.e.cls));
    return { cls: 'split' + (changed ? ' changed' : ''), body: lines.map(l => l.html).join(''), title: `${entryTitle(sp, x0.c, x0.ld)} · ${found.join('; ')}\n${lines.map(l => l.e.title).join('\n')}` };
  }
  const STAND = { case: 'case', na: 'n/a', stopped: 'stopped', nooutcome: 'no outcome', declined: 'declined', missing: 'missing', unrecorded: 'no variant', none: 'absent', unreached: 'unreached' };
  const standText = s => STAND[s] || s;
  function totalHTML(h) {
    return count(h.cases, 'case') + (h.gaps ? ` · ${h.gaps} ${fw(h.gaps === 1 ? 'known gap' : 'known gaps', 'gap')}` : '') + (h.failed ? ` · ${h.failed} ${fw('failed', 'bad')}` : '') + (h.na ? ` · ${h.na} ${fw('n/a')} ${fw('not counted')}` : '');
  }
  function totalTitle(h) {
    return `: ${plural(h.cases, 'case')}` + (h.gaps ? ` · ${plural(h.gaps, 'known gap')}` : '') + (h.failed ? ` · ${h.failed} failed` : '') + (h.na ? ` · ${h.na} n/a, not counted` : '');
  }
  // totalChange draws a hypercase's change: its mark, and its members'
  // kinds, each with how many members have it; totalWords says it, with
  // how many of its members are a case at the head alone, at the base
  // alone, at both and at neither.
  const totalChange = ch => `${markDot(ch.mark)}${glyphs(ch.kinds, true)}`;
  function totalWords(ch) {
    const t = [ch.added && `${ch.added} added`, ch.removed && `${ch.removed} removed`, ch.changed && `${ch.changed} changed`, ch.other && `${plural(ch.other, 'variant')} no case at either revision`].filter(Boolean).join(', ');
    return `${MARKS[ch.mark]}: ${ch.kinds.map(k => `${k.n} ${k.kind}`).join(', ')}${t ? ` (cases: ${t})` : ''}`;
  }
  // outcomeHTML is an outcome as an entry shows it, from its file on one
  // line: the verdict as a chip, and its detail, a stopped one's morphism
  // as a name; then the codes of the error it wrote, as names. It leaves
  // out the reads, which a case's reads entry gives.
  function outcomeHTML(o) {
    const [first, ...rest] = o.split('; ');
    const at = first.indexOf(' '), state = at < 0 ? first : first.slice(0, at), detail = at < 0 ? '' : first.slice(at + 1);
    const d = !detail ? '' : state === 'stopped' ? ' ' + nm(detail) : ` <span class="det prose" title="${esc(detail)}">${esc(detail)}</span>`;
    const codes = rest.filter(x => x.startsWith('codes ')).map(x => ' ' + nm(x.slice(6))).join('');
    return fw(state, 's-' + state) + d + codes;
  }
  // memberChange draws a member's change: its mark, its kinds, and its
  // outcome: the base's to the head's where they differ, the base's alone,
  // struck, where only the base has one, or else its standings.
  function memberChange(m) {
    let what;
    if (m.fromOutcome && m.toOutcome && m.fromOutcome !== m.toOutcome) what = `${outcomeHTML(m.fromOutcome)} → ${outcomeHTML(m.toOutcome)}`;
    else if (m.toOutcome) what = outcomeHTML(m.toOutcome);
    else if (m.fromOutcome) what = `<s class="was">${outcomeHTML(m.fromOutcome)}</s>`;
    else what = m.from === m.to ? fw(standText(m.to)) : `${fw(standText(m.from))} → ${fw(standText(m.to))}`;
    return `${markDot(m.mark)}${glyphs(m.kinds)} ${what}`;
  }
  // changeText says what changed of a member, as plain text; changeHTML
  // as HTML, with a gap's links. A gap on a case that ran
  // nothing isn't a known gap: it is misplaced, a problem with the archive;
  // one on a case whose test passed marks a closed gap.
  const changeText = m => changeWords(m, false);
  const changeHTML = m => changeWords(m, true);
  // bare leaves out the change's mark and its files, as a case's view
  // shows its mark in words and its files in its panes.
  function changeWords(m, html, bare) {
    const w = (t, cls, title) => html ? fw(t, cls, title) : t; // a framework word
    const n = t => html ? nm(t) : t; // a name, or an outcome as its file spells it
    const gap = g => html ? prose(text(g)) : plain(g);
    const sep = html ? ' ' : ': ';
    const names = xs => xs.length ? xs.map(n).join(', ') : w('nothing');
    const reason = x => x ? (html ? prose(esc(x)) : x) : w(html ? 'no reason' : 'no reason given');
    const kind = (misplaced, closed) => misplaced ? 'misplaced gap' : closed ? 'closed gap' : 'known gap';
    const problem = misplaced => !misplaced ? '' : html ? `, <button class="link" ${data('pop', ['problems'])}>a problem with the archive</button>` : ', a problem with the archive';
    const out = [];
    if (m.from !== m.to) out.push(`${w(standText(m.from))} → ${w(standText(m.to))}`);
    if (m.fromOutcome !== m.toOutcome && m.fromOutcome && m.toOutcome) out.push(`${n(m.fromOutcome)} → ${n(m.toOutcome)}`);
    const shared = s => !s ? '' : html ? ' <span class="what">the base’s variant/* line</span>' : ' (the base’s variant/* line)';
    if (m.gap) out.push(!plain(m.fromGap) ? `${w(kind(m.toMisplaced, m.toClosed) + ' added')}${problem(m.toMisplaced)}${sep}${gap(m.toGap)}${shared(m.toShared)}` : !plain(m.toGap) ? `${w(kind(m.fromMisplaced, m.fromClosed) + ' removed')}${sep}${gap(m.fromGap)}${shared(m.fromShared)}` : `${w(kind(m.toMisplaced, m.toClosed) + ' now')}${problem(m.toMisplaced)}${sep}${gap(m.toGap)}${shared(m.toShared)}`);
    if (m.declined) out.push(m.fromDeclined === m.toDeclined ? w('the bytes of its declined section') : `${w(html ? 'declined' : 'declined, for')} ${reason(m.fromDeclined)} → ${reason(m.toDeclined)}`);
    if (m.files.length && !bare) out.push(`${w('files')} ${m.files.map(f => html ? `<code class="${DL(f.how)}" title="${esc(f.how)}">${esc(f.path)}</code>` : `${f.path} ${f.how}`).join(', ')}`);
    if (m.inputs) out.push(html ? `<span class="${DL(m.inputs)}" title="${esc(m.inputs)}">${w('its inputs file')}</span>` : `its inputs file ${m.inputs}`);
    if (bare) return out.length ? out.join('; ') : w('its files', '', 'the panes show how');
    return `${html ? markDot(m.mark) + w(MARKS[m.mark], m.mark === 'failed' ? 'bad' : m.mark === 'gap' ? 'gap' : '') : MARKS[m.mark] + ': ' + m.kinds.join(', ')}${out.length ? (html ? ' ' : ' · ') + out.join('; ') : ''}`;
  }
  // fromHTML says what a member was at the base: its standing and its
  // outcome, or the reason it declined the base.
  const fromHTML = m => m.from === 'declined' ? `${fw('declined')} ${declinedText(m.fromDeclined)}`
    : `${fw(standText(m.from))}${m.fromOutcome ? ' ' + nm(m.fromOutcome) : ''}`;

  // ---- the matrix ----
  // raised is the attributes that draw an entry's height, h, by its
  // shading, as the style sheet gives it, and the order, z, it paints in:
  // none for height 0, which lies flat.
  const raised = (h, z) => h ? ` data-h="${h}"${z ? ` style="z-index:${z}"` : ''}` : '';
  let layout = null; // the rows, display tests and entries last rendered
  function renderMatrix() {
    const { dtests: dtests, groups: tgroups } = displayTests();
    const drows = displayRows(dtests);
    const anyTV = dtests.some(c => c.tv !== null);
    const grid = drows.map(r => r.kind === 'group' ? null : dtests.map(c => entryFor(r, c)));
    // subtotals reports whether a display test holds a subtotal by its axis.
    const subtotals = j => grid.some(row => row && row[j].subTest);
    // One merge rule: under a display test, a run of entries with the same
    // key and the same height shows as one, and, next to each other, runs
    // with the same key over the same rows show as one. A display test's
    // runs depend on its entries alone, so no neighbour's rows cut a
    // hypercase's entry in two. run is the number of rows in the run an
    // entry starts, or 0 for one that continues the entry above.
    const same = (a, b) => a.key === b.key && a.height === b.height;
    const run = drows.map(() => dtests.map(() => 0));
    for (let j = 0; j < dtests.length; j++) for (let i = 0; i < drows.length; i++) {
      if (!grid[i]) continue;
      const k = grid[i][j].key;
      if (k && grid[i - 1] && same(grid[i - 1][j], grid[i][j])) continue;
      let n = 1;
      if (k) while (grid[i + n] && same(grid[i + n][j], grid[i][j])) n++;
      run[i][j] = n;
    }
    const span = drows.map(() => dtests.map(() => null));
    const covered = drows.map(() => dtests.map(() => false));
    for (let i = 0; i < drows.length; i++) {
      if (!grid[i]) continue;
      for (let j = 0; j < dtests.length; j++) {
        if (covered[i][j] || !run[i][j]) continue;
        const k = grid[i][j].key, hgt = run[i][j];
        let w = 1;
        if (k) while (j + w < dtests.length && !covered[i][j + w] && same(grid[i][j + w], grid[i][j]) && run[i][j + w] === hgt) w++;
        for (let a = i; a < i + hgt; a++) for (let b = j; b < j + w; b++) covered[a][b] = true;
        // The languages of each display test's entry are those of its
        // lines in any row it spans, in the order of the test's languages.
        const langs = dtests.slice(j, j + w).map((d, b) => [...new Set((d.lanes || []).map(l => l.lang))]
          .filter(l => grid.slice(i, i + hgt).some(row => (row[j + b].sides || []).some(x => x.lane.lang === l))));
        span[i][j] = { rs: hgt, cs: w, row: drows[i], rows: drows.slice(i, i + hgt), dtests: dtests.slice(j, j + w), langs };
      }
    }
    // over is the order the raised entries paint in, by row and display
    // test, from 1: an entry paints over each neighbour lower than it, and
    // over each of its height left of it or above it, so the shadow it
    // casts down and right lies on a lower neighbour, and under a level
    // one, whichever row a neighbour starts in. Flat entries paint under
    // them all, and the row headers and the head over them all, from zHead.
    const over = new Map(), owner = drows.map(() => dtests.map(() => null));
    span.forEach((row, i) => row.forEach((sp, j) => { if (sp) for (let a = i; a < i + sp.rs; a++) for (let b = j; b < j + sp.cs; b++) owner[a][b] = `${i},${j}`; }));
    const heightAt = at => { const [i, j] = at.split(',').map(Number); return grid[i][j].height || 0; };
    const before = []; // [a, b]: a paints before b
    span.forEach((row, i) => row.forEach((sp, j) => {
      if (!sp) return;
      const at = `${i},${j}`, h = heightAt(at);
      // Its neighbours right of it, below it, and at its lower right.
      const next = new Set([
        ...Array.from({ length: sp.rs }, (_, a) => owner[i + a][j + sp.cs]),
        ...Array.from({ length: sp.cs }, (_, b) => i + sp.rs < drows.length ? owner[i + sp.rs][j + b] : null),
        i + sp.rs < drows.length ? owner[i + sp.rs][j + sp.cs] : null,
      ].filter(Boolean));
      for (const n of next) {
        const hn = heightAt(n);
        if (h || hn) before.push(hn < h ? [n, at] : [at, n]);
      }
      if (h) over.set(at, 1);
    }));
    for (let moved = true; moved;) {
      moved = false;
      for (const [a, b] of before) if (over.has(a) && over.has(b) && over.get(b) <= over.get(a)) { over.set(b, over.get(a) + 1); moved = true; }
    }
    const zHead = Math.max(0, ...over.values()) + 1;
    // rel is the relations each entry is in, by the entry's row and
    // display test, for the pointer to find, and variantRows the rows of
    // each variant the matrix shows in a row of variants, by its input, where
    // a relation's partners are.
    layout = { dtests, drows, grid, span, tgroups, rel: new Map(), variantRows: new Map() };
    drows.forEach((r, i) => {
      for (const k of r.kind === 'variant' ? rowInputs(r) : []) layout.variantRows.set(k, [...(layout.variantRows.get(k) || []), i]);
    });

    let html = `<table class="hx" style="--z-head:${zHead}"><thead><tr>`;
    const hrows = anyTV ? 3 : 2;
    html += `<th class="corner" rowspan="${hrows}">${fw('inputs')} ╲ ${fw('tests')}</th>`;
    tgroups.forEach((g, ci) => {
      if (g.fold) { html += `<th class="cgroup fold" rowspan="${hrows}">${foldHandle('ut', C.unchanged.tests, C.unreached.tests, 'test')}</th>`; return; }
      const n = dtests.filter(c => c.tg === ci).length;
      html += `<th class="cgroup${g.g < 0 ? only('before').cls : ''}" colspan="${n}" title="${esc(typeTitle(g.type))}${g.g < 0 ? ': only before has it' : ''}"><span class="tname">${typeHTML(g.type)}</span></th>`;
    });
    html += '</tr><tr>';
    // The tests the matrix shows, each once, in its order. Where the tests
    // are in more than one language, each names its languages, one only
    // one revision has shaded so.
    const shownTests = [...new Map(dtests.filter(c => !c.fold).map(c => [c.k, c])).values()];
    const langChips = dtest => !manyLangs ? '' : ' ' + dtest.lanes.map(l => {
      const o = l.gone ? only('before') : l.new ? only('after') : null;
      return fw(l.lang, 'lang' + (o ? o.cls : ''), o ? `only ${revTitle(REV[l.gone ? 'before' : 'after'])} has it` : '');
    }).join(' ');
    for (const dtest of shownTests) {
      const to = dtest.order;
      const dot = to && to.mark ? markDot(to.mark) : '';
      if (dtest.gone) {
        html += `<th class="test gone${only('before').cls}"${only('before').title} rowspan="${anyTV ? 2 : 1}">${dot}${nm(dtest.test)}${langChips(dtest)}</th>`;
        continue;
      }
      const t = dtest.mt, head = dtest.lanes.filter(l => !l.gone);
      // The test's kind is that of its first language a registry lists it in.
      const c = head.map(l => decls.get(l.test)).find(x => x && x.kind) || {};
      const open = S.to.has(dtest.k), shown = open;
      const tag = c.kind === 'morphism' ? ' ' + fw('morphism') : '';
      // A test's variants have a handle where they have more than one
      // member.
      const toggle = expandable('t', dtest.k) ? `<div><button class="ax${open ? ' open' : ''}" data-act="to" ${data('k', dtest.k)} title="the test’s variants">${open ? '▾' : '▸'} ${plural(t.variants.length, 'variant')}</button></div>` : '';
      const added = to && to.new ? only('after') : { cls: '', title: '' };
      // Each cross-check that names one of the test's languages' tests is
      // under its name, with how many inputs have each standing, a built-in
      // one's marked so, and another's language where the test has more
      // than one. The cross-check's name opens the cross-check.
      const cis = [...new Set(head.flatMap(l => crossChecksOf.get(l.test) || []))].sort((a, b) => a - b);
      const lines = cis.map(ci => {
        const cl = CROSS[ci];
        const n = st => cl.inputs.filter(x => x.standing === st).length;
        const counts = ['agrees', 'differs', 'unpaired'].filter(st => n(st)).map(st => `${linkMark(st, LINK_WORDS[st])} ${n(st)}`).join(' ');
        const built = cl.builtIn ? ' ' + fw('built in', '', BUILT_IN) : head.length > 1 ? ' ' + [...new Set(cl.tests.map(x => laneOf.get(x).lang))].map(l => fw(l, 'lang')).join(' ') : '';
        return `<div class="crosscheck" data-ci="${ci}" title="${esc(`${crossName(cl)}: ${andList(cl.tests)} commit the same files for each input`)}">${fw('cross-check')} <button class="name" ${data('pop', ['crosscheck', ci])}>${esc(cl.name)}</button>${built} <span class="lkn">${counts}</span></div>`;
      }).join('');
      const lk = cis.length ? ` data-lk="${cis.join(' ')}"` : '';
      const name = `${dot}<button class="name" ${data('pop', ['test', dtest.k])}>${esc(t.name)}</button>${tag}${langChips(dtest)}${toggle}${lines}`;
      html += shown
        ? `<th class="test${added.cls}"${added.title}${lk} colspan="${1 + t.variants.length}">${name}</th>`
        : `<th class="test${added.cls}"${added.title}${lk} rowspan="${anyTV ? 2 : 1}">${name}</th>`;
    }
    html += '</tr>';
    if (anyTV) {
      html += '<tr>';
      for (const dtest of shownTests) {
        if (dtest.gone || !S.to.has(dtest.k)) continue;
        const t = dtest.mt;
        const j = dtests.findIndex(c => c.k === dtest.k && c.total);
        html += `<th class="tv${subtotals(j) ? ' total' : ''}" title="every variant of ${esc(t.name)}">${fw('total')}</th>` + t.variants.map(v => `<th class="tv">${v === t.name ? fw('base') : nm(v)}</th>`).join('');
      }
      html += '</tr>';
    }
    html += '</thead><tbody>';
    // The variants whose rows show, by input, those only the base has
    // among them.
    const shownInputs = new Set(drows.flatMap(x => x.kind === 'variant' || x.kind === 'gone' ? x.parts.map(p => partVariant(x, p).input) : []));
    // An input's row and the rows open under it are one group. depth is
    // how far a row is under its input, as its header's indent has it: a
    // variant's row, or a path's under the input, 1, and a path's under a
    // variant, 2. inner reports whether the line under a row is inside a
    // group: the row below it is under the same input.
    const depth = r => r.aligned || !['variant', 'gone', 'vfold', 'path'].includes(r.kind) ? 0 : r.kind === 'path' && r.v !== null ? 2 : 1;
    const inner = i => i + 1 < drows.length && depth(drows[i + 1]) > 0;
    drows.forEach((r, i) => {
      if (r.kind === 'group') { html += groupRow(r, dtests, tgroups); return; }
      html += `<tr class="r-${r.kind}${grid[i].some(c => c.subRow) ? ' total' : ''}${inner(i) ? ' within' : ''}">${rowHeader(r)}`;
      dtests.forEach((dtest, j) => {
        const sp = span[i][j];
        if (!sp) return;
        const c = grid[i][j];
        // An entry under a test of a cross-check carries the cross-check's sign for
        // its rows, whatever stands beside it.
        const lk = crossCheckMarks(sp, c);
        const { cls, body, title } = faceHTML(r, c, sp, lk);
        // The panel's case is outlined in the entry a click on which shows
        // it, or, where the input's variants are closed or its variant's
        // row doesn't show, in the input's: in an entry of its test, drawn
        // once for its languages or with its own language's line.
        const sel = S.sel && r.input && S.sel[0] === r.input.archive && c.sides && c.sides.some(x => {
          if (S.sel[2] !== x.ld.test) return false;
          const cs = selectsCase(r, x.c);
          return cs !== null ? S.sel[1] === cs : x.c.kind === 'total' && r.kind === 'input' && (!openAxes(r.input.archive, dtest.k).v || !shownInputs.has(S.sel[1]));
        }) ? ' sel' : '';
        const acts = !!clickAction(r, dtest, c, sp.dtests);
        // A total's tint gives way to an unreached or absent entry's look.
        const sub = c.sub && !/^(u|abs)\b/.test(cls) ? ' sub' : '';
        if (lk.rel.length) layout.rel.set(`${i},${j}`, lk.rel);
        // An entry is indented as its row's header is, and the line under
        // it is the one under the last row it covers.
        const grp = `${depth(r) ? ` child${depth(r)}` : ''}${inner(i + sp.rs - 1) ? ' within' : ''}`;
        // The entry's signs stand at its right, centered against the whole
        // entry, each line of a split one included.
        const inside = lk.html ? `<div class="lkw"><div class="lkb">${body}</div>${lk.html}</div>` : body;
        html += `<td class="c ${cls}${sub}${sel}${acts ? ' act' : ''}${grp}"${sp.rs > 1 ? ` rowspan="${sp.rs}"` : ''}${sp.cs > 1 ? ` colspan="${sp.cs}"` : ''} data-rc="${i},${j}"${lk.rel.length ? ` data-lk="${lk.rel.map(x => x.ci).join(' ')}"` : ''}${acts ? ' tabindex="0"' : ''}${raised(c.height, over.get(`${i},${j}`))} title="${esc(title)}">${inside}</td>`;
      });
      html += '</tr>';
    });
    html += '</tbody></table>';
    if (C && !C.hypercases.length) html = `<p class="hint">No hypercase changed from ${side('before')} to ${side('after')}. The inputs and the tests fold below; each fold opens.</p>` + html;
    if (S.mode === 'align' && !S.align) html = '<p class="hint">Pick a variant above: its row in every input that has it shows, aligned.</p>' + html;
    document.getElementById('matrix').innerHTML = html;
  }

  // groupRow is a row group's header: its type, its corpora and how many
  // inputs it shows, and, under each group of tests, the paths from its
  // type to the group's. A group of inputs only the base has, of a type
  // the head has none of, shows no paths.
  function groupRow(r, dtests, tgroups) {
    const g = r.g >= 0 ? X.rows[r.g] : null;
    // In alignment, it counts the inputs it shows that have the variant:
    // given a base, those the model lays out in it, and their variants
    // only the base has.
    const aligned = vs => vs.some(v => rowKey(v) === S.align);
    const has = io => goneInputs.has(io.archive) ? aligned(goneInputs.get(io.archive).variants) : aligned(inputs.get(io.archive).input.variants) || aligned(gone.get(io.archive) || []);
    const ins = C ? r.ins : g.inputs;
    const n = S.mode === 'align' && S.align ? `${ins.filter(has).length} ${fw('of')} ${count(ins.length, 'input')}` : count(ins.length, 'input');
    const corpora = g ? ` <span class="corpora" title="${esc(g.corpora.join(', '))}">${g.corpora.map(nm).join(', ')}</span>` : '';
    let html = `<tr class="r-group"><th class="rh grp${g ? '' : only('before').cls}" title="${esc(typeTitle(r.type))}${g ? '' : ': only before has it'}"><span class="tname">${typeHTML(r.type)}</span>${corpora} · ${n}</th>`;
    tgroups.forEach((tg, ci) => {
      const ofGroup = dtests.filter(c => c.tg === ci), w = ofGroup.length;
      if (tg.fold || !g || tg.g < 0) { html += `<td class="reach none${tg.fold ? ' fold' : ''}" colspan="${w}"></td>`; return; }
      const rc = g.reach[tg.g];
      let body;
      if (rc.paths === null) body = rc.byType ? fw('paths not recorded', '', 'a test here records no path from these corpora') : '';
      else if (!rc.paths.length) body = rc.byType ? fw('no test runs over it') : '';
      else body = fw(plural(rc.paths.length, 'path'), '', `the path axis: the paths from ${shortType(g.type)} to ${shortType(tg.type)}`) + ' ' + rc.paths.map(p => `<span class="path">${pathText(p)}</span>`).join(' ');
      // The head's paths show over its tests alone, and a test only the
      // base has in the group, which takes none of them, shows none.
      for (let a = 0, b; a < w; a = b) {
        for (b = a; b < w && !!ofGroup[b].gone === !!ofGroup[a].gone; b++);
        html += ofGroup[a].gone ? `<td class="reach none" colspan="${b - a}"></td>` : `<td class="reach${rc.byType ? '' : ' none'}" colspan="${b - a}">${body}</td>`;
      }
    });
    return html + '</tr>';
  }

  // foldHandle is the handle of a fold: the inputs with no change, ui; the
  // tests, ut; or an input's rows of variants, uv, of the archive k, which
  // it counts by their variants. n counts those the change reaches,
  // unchanged, and u those it doesn't, unreached, as the model counts them.
  function foldHandle(f, n, u, one, k) {
    const open = k === undefined ? S[f] : S.uv.has(k);
    const words = n && u ? `${plural(n, one)} unchanged · ${u} unreached` : n ? `${plural(n, one)} unchanged` : `${plural(u, one)} unreached`;
    const why = u ? '; ' + UNREACHED[one] : '';
    const folds = one === 'variant' ? 'rows of variants' : one + 's';
    return `<button class="ax${open ? ' open' : ''}" data-fold="${f}"${k === undefined ? '' : ' ' + data('k', k)} title="${esc(`${open ? 'hide' : 'show'} the ${folds} with no change` + why)}">${open ? '▾' : '▸'} ${words}</button>`;
  }
  // UNREACHED says, of each fold, what its unreached members are.
  const UNREACHED = {
    input: 'no test with a change reaches the unreached ones, at either revision',
    test: 'the unreached ones reach no input with a change, at either revision',
    variant: 'no test with a change reaches the input at a revision that has the unreached ones',
  };

  // rowPairMark is the sign of the pair of a row of a perturbation's
  // variants of more than one language, after the perturbation's name in
  // the row's header: = where its languages' variants are the same, ≠
  // where some section differs, and ? where some language's variant isn't
  // written. Its title names the variants, and the sections that differ,
  // and the variants a gap marks, which the pair leaves out. A pair that
  // gaps leave fewer than two variants to compare has no sign, but the
  // words not compared, titled with the variants the gaps mark. A row of
  // variants of no pair, as one only the base has, has none.
  function rowPairMark(r) {
    const input = r.input;
    const h = r.parts.find(x => !x.gone && pairOf.has(input.variants[x.v].input));
    const p = h ? pairOf.get(input.variants[h.v].input) : null;
    if (!p) return '';
    const name = i => { const o = input.variants.find(w => w.input === i); return o ? variantName(o) : i; };
    const marked = p.standing === 'exempt' ? p.detail : p.marked;
    const wrong = `${andList(marked.map(name))}, which says ${marked.length === 1 ? 'that variant is' : 'those variants are'} wrong`;
    const ONE = 'a perturbation of one name makes the same variant in every language';
    if (p.standing === 'exempt') return ' ' + fw('not compared', 'vp', `${ONE}, but a gap marks ${wrong}, so the variants aren’t compared`);
    if (!LINK[p.standing]) return '';
    const unwritten = p.standing === 'unpaired' ? p.detail : p.unwritten;
    const compared = p.inputs.filter(i => !marked.includes(i)), written = compared.filter(i => !unwritten.includes(i)), none = compared.filter(i => unwritten.includes(i));
    const lacks = xs => `${andList(xs.map(name))} ${xs.length === 1 ? 'has' : 'have'} no variant written`;
    let words;
    if (p.standing === 'agrees') words = `${andList(written.map(name))} are the same`;
    else if (p.standing === 'differs') words = `${andList(written.map(name))} differ in ${p.detail.join(', ')}` + (none.length ? `; ${lacks(none)}` : '');
    else words = (written.length > 1 ? `${andList(written.map(name))} are the same; ` : '') + lacks(none);
    if (marked.length) words += `; ${andList(marked.map(name))} ${marked.length === 1 ? 'isn’t compared: a gap marks it, which says it is' : 'aren’t compared: a gap marks them, which says they are'} wrong`;
    return ` <span class="lk lk-${p.standing} vp" title="${esc(`${ONE}: ${words}`)}">${LINK[p.standing]}</span>`;
  }
  // gapChip says, in words, with the gap's text, that a gap marks a
  // perturbation's variant itself, its row, row: a known gap, a closed one,
  // or one that marks nothing the archive records.
  const gapChip = row => !row || !row.gap ? ''
    : row.gapClosed ? ' ' + fw('closed gap', 'bad', `a gap marks the variant, and the other languages’ variants are the same as it, so the gap is closed, and the run fails until it is removed: ${plain(row.gap)}`)
    : row.gapUnrecorded ? ' ' + fw('unrecorded gap', '', `a gap marks the variant, and the archive records none of it, so an update writes it as though no gap marked it: ${plain(row.gap)}`)
    : ' ' + fw('known gap', 'gap', `a gap marks the variant: ${plain(row.gap)}`);
  // flawsChip lists the flaws the variants of a row state, by their rows.
  const flawsChip = rs => {
    const states = [...new Set(rs.flatMap(row => row ? row.flaws.map(p => p.name) : []))];
    return states.length ? ` <span class="stated-flaws" title="the flaws it states: ${esc(states.join(', '))}">${states.map(nm).join(', ')}</span>` : '';
  };
  // perturbationHeader heads a row of a perturbation's variants of more
  // than one language: the perturbation's name, its pair's sign, once, and
  // each language, which opens the input of the variant the perturbation
  // of that language makes, where it made one, followed by the gap that
  // marks that variant; then the flaws the variants state. A language only
  // the base has the variant of is shaded so, where the head has another's,
  // and the row is muted where the head made no variant of it.
  function perturbationHeader(r) {
    const input = r.input;
    const head = r.aligned ? (r.gi ? nm(inputLabel(input)) : `<button class="name" ${data('pop', ['input', input.archive])}>${esc(inputLabel(input))}</button>`) + ' ' : '';
    const ps = r.parts.map(p => ({ p, v: partVariant(r, p), row: p.gone ? null : rows.get(input.variants[p.v].input) }));
    const NONE = { declined: 'it declined the base', missing: 'its variant is missing', unrecorded: 'it has no variant and no recorded decline' };
    const langs = ps.map(({ p, v, row }) => {
      if (p.gone) return fw(p.lang, 'lang' + (r.kind === 'gone' ? '' : only('before').cls), `${variantLabel(v)}: only ${revTitle(REV.before)} has it`);
      const chip = made(v) ? `<button class="fwact" ${data('open', [input.archive, v.input, ''])} title="${esc(variantLabel(v))}: its input">${esc(p.lang)}</button>`
        : fw(p.lang, 'lang', `${variantLabel(v)}: ${NONE[v.declined ? 'declined' : v.missing ? 'missing' : 'unrecorded']}`);
      return chip + gapChip(row);
    }).join(' ');
    const name = `<span class="vname" title="${esc(rowLabel(r))}">${fw(KIND_SHORT.perturbation)} ${nm(ps[0].v.name)}</span>`;
    const gone = r.kind === 'gone' ? `${only('before').cls}"${only('before').title}` : '"';
    const muted = r.kind === 'gone' || r.parts.some(p => !p.gone && made(input.variants[p.v])) ? '' : ' declined';
    return `<th class="rh ${r.aligned ? 'lvl0' : 'lvl1'}${r.kind === 'gone' ? ' gone' : ''}${muted}${gone}>${head}${name}${r.kind === 'gone' ? '' : rowPairMark(r)} ${langs}${flawsChip(ps.map(x => x.row))}</th>`;
  }
  function rowHeader(r) {
    const input = r.input;
    if (r.kind === 'ifold') return `<th class="rh lvl0 fold">${foldHandle('ui', r.n, r.u, 'input')}</th>`;
    if (r.kind === 'vfold') return `<th class="rh lvl1 fold">${foldHandle('uv', r.n, r.u, 'variant', input.archive)}</th>`;
    const io = C && (r.kind === 'input' || r.kind === 'goneinput') ? inputOrder.get(input.archive) : null;
    const dot = io && io.mark ? markDot(io.mark) : '';
    if (r.kind === 'goneinput') {
      const n = r.gi.variants.length;
      const handle = expandable('v', input.archive) ? `<span class="axes"><button class="ax${r.vOpen ? ' open' : ''}" data-act="vo" ${data('k', input.archive)} title="its variants before: those that changed, then a fold of the rest">${r.vOpen ? '▾' : '▸'} ${plural(n, 'variant')}</button></span>` : '';
      return `<th class="rh lvl0 gone${only('before').cls}"${only('before').title}>${dot}${nm(inputLabel(input))}${handle}</th>`;
    }
    if (r.kind === 'input') {
      const nv = input.variants.length, nd = input.variants.filter(v => v.declined).length, nmiss = input.variants.filter(v => v.missing).length, nu = input.variants.filter(v => v.unrecorded).length;
      const np = pathExtent(r.g);
      const vo = S.vo.has(input.archive), po = S.po.has(input.archive);
      // Each of the input's axes has a handle where it has more than one
      // member.
      const ng = C ? (gone.get(input.archive) || []).length : 0;
      const handles = (expandable('v', input.archive) ? `<button class="ax${vo ? ' open' : ''}" data-act="vo" ${data('k', input.archive)} title="the input’s variants: the base, its hand-written variants and its perturbations${ng ? ', and those only before' : ''}">${vo ? '▾' : '▸'} ${plural(nv, 'variant')}${nd || nmiss || nu ? ` · ${noVariantN(nd, nmiss, nu)}` : ''}${ng ? ` · ${ng} only before` : ''}</button>` : '') +
        (expandable('p', input.archive) ? `<button class="ax${po ? ' open' : ''}" data-act="po" ${data('k', input.archive)} title="the paths from the input’s type to each type a group of tests consumes, at most ${np}; a group it has one path to shows none">${po ? '▾' : '▸'} ${plural(np, 'path')}</button>` : '');
      const added = io && io.new ? only('after') : { cls: '', title: '' };
      return `<th class="rh lvl0${added.cls}"${added.title}>${dot}<button class="name" ${data('pop', ['input', input.archive])} title="${esc(inputLabel(input))}">${esc(inputLabel(input))}</button>` +
        (handles ? `<span class="axes">${handles}</span>` : '') + '</th>';
    }
    if (r.kind === 'path') return `<th class="rh ${r.v === null ? 'lvl1' : 'lvl2'}">${fw(`path ${r.p + 1} of ${r.np}`)}</th>`;
    if (r.parts.length > 1) return perturbationHeader(r);
    if (r.kind === 'gone') return `<th class="rh ${r.aligned ? 'lvl0' : 'lvl1'} gone${only('before').cls}"${only('before').title}>${r.aligned ? (r.gi ? nm(inputLabel(input)) : `<button class="name" ${data('pop', ['input', input.archive])}>${esc(inputLabel(input))}</button>`) + ' ' : ''}<span class="vname" title="${esc(variantLabel(r.gone))}">${vlabel(r.gone)}</span></th>`;
    const v = input.variants[r.v];
    const row = rows.get(v.input);
    const head = r.aligned ? `<button class="name" ${data('pop', ['input', input.archive])}>${esc(inputLabel(input))}</button> ` : '';
    const name = `<span class="vname" title="${esc(variantLabel(v))}${made(v) ? ': its input' : ''}">${vlabel(v, made(v) ? data('open', [input.archive, v.input, '']) : '')}</span>`;
    return `<th class="rh ${r.aligned ? 'lvl0' : 'lvl1'}${made(v) ? '' : ' declined'}">${head}${name}${gapChip(row)}${flawsChip([row])}</th>`;
  }

  // renderLegend lists what the matrix draws, one entry a line, in
  // groups: the result, of a hypercase or after a change; what changed;
  // and what the matrix shows.
  function renderLegend() {
    // Each item has its key, its term and its words in that order, the
    // term empty where it has none, so its words line up with the others'.
    const item = (key, term, what) => `<li><span class="key">${key}</span><span class="term">${term ? fw(term) : ''}</span>${what ? ` <span class="what">${esc(what)}</span>` : ''}</li>`;
    const group = (title, items) => `<div class="lg"><h4>${esc(title)}</h4><ul>${items.join('')}</ul></div>`;
    // A mark's dot has no title here: its words are beside it, and its
    // title, from MARKS, is a change's.
    const dot = m => markDot(m, false);
    const marks = C
      ? group('result after the change', ['failed', 'gap', 'passed'].map(m => item(dot(m), m, { failed: 'a case fails', gap: 'a known gap opened or moved, or a gap removed', passed: 'no case fails' }[m])))
      : group('result', [item(dot('failed'), 'failed', 'a case fails'), item(dot('gap'), 'gap', 'a known gap: a gap marks a case whose test fails'), item(dot('passed'), 'passed', 'every case passes')]);
    const deltas = C ? [group('what changed', [
      item('<span class="kg dl-add">name</span>', '', 'added, or only after'),
      item('<span class="kg dl-del">name</span>', '', 'removed, or only before'),
      item('<span class="kg dl-chg">name</span>', '', 'changed'),
      ...Object.keys(KINDS).map(k => item(glyph(k), '', k)),
      item('<span class="kg dl-chg">Δ3</span>', '', 'in 3 variants'),
    ])] : [];
    // An entry shows a test's languages apart where some test has more
    // than one, at either revision.
    const langsOf = new Map();
    for (const l of laneOf.values()) langsOf.set(l.k, new Set([...(langsOf.get(l.k) || []), l.lang]));
    const langs = [...new Set([...langsOf.values()].flatMap(ls => ls.size > 1 ? [...ls] : []))];
    const shows = group('what the matrix shows', [
      item('<b>n</b>', 'cases', 'the number of cases'),
      item('', 'n/a', 'skipped by the test’s probe, not counted'),
      item('<span class="u-key">why</span>', 'unreached', 'why no test reaches the input'),
      item('<b class="sub-key">n</b>', 'total', 'the total of the entries below it or beside it'),
      item(`<span class="raised-key"${raised(1)}></span>`, '', 'a step up from the page for each derivation step from the input’s base: lighter, lit from above, and casting a shadow down and right onto lower entries; a variant’s entries are a step up'),
      ...(C ? [item('<span class="cb">n</span>', 'unchanged', 'nothing changed')] : []),
      ...(langs.length ? [
        item(fw(langs[0], 'lang'), '', `a line of each of a test’s languages, as ${andList(langs)}, where their cases of the input differ, a gap marks one, or the cross-checks each language registers mark them otherwise; where they agree, the entry shows once`),
        item(fw('not compared'), '', 'a gap marks the language’s case, or its variant, so the built-in cross-check leaves it out'),
      ] : []),
    ]);
    // The signs of a cross-check show where the revision has one, and what
    // built in means where it has a built-in one.
    const links = CROSS.length ? group('in the entries of a cross-check’s tests', [
      ...['agrees', 'differs', 'unpaired'].map(st => item(linkMark(st), st, LINK_WORDS[st] + ' for the input')),
      item('<span class="lk-key"></span>', 'outlined', 'with the pointer on an entry, the entries the cross-check relates to it, in the sign’s color'),
      ...(CROSS.some(cl => cl.builtIn) ? [item(fw('built in'), '', 'hypercase’s own cross-check of a test’s languages: ' + BUILT_IN)] : []),
    ]) : '';
    // The sign of a perturbation's variants in more than one language shows
    // where some corpus has a pair of variants, and not compared where gaps
    // leave some pair fewer than two variants to compare.
    const PAIR_WORDS = { agrees: 'its languages’ variants are the same', differs: 'some section differs between its languages’ variants', unpaired: 'some language’s variant isn’t written', exempt: 'a gap marks some of its languages’ variants, which says they are wrong, and leaves fewer than two to compare' };
    const exempt = [...pairOf.values()].some(p => p.standing === 'exempt');
    const pairs = pairOf.size ? group('after a perturbation’s name, in its row of each language’s variant', [...['agrees', 'differs', 'unpaired'].map(st => item(linkMark(st), st, PAIR_WORDS[st])), ...(exempt ? [item(fw('not compared'), 'exempt', PAIR_WORDS.exempt)] : [])]) : '';
    document.getElementById('legend').innerHTML = marks + deltas.join('') + shows + links + pairs;
  }

  // ---- the to-do view: what to do about the revision, or the change ----
  // The model's lists, in its order, each a section of its groups, a case
  // a line. A case's line opens it in the modal at the handles the model
  // gives it, and a disclosure shows its prose. The page orders, groups
  // and counts nothing itself: the model's Todo does.
  const T = M.todo || { lists: [] };
  const todoBy = new Map(); // a to-do case's address → the case
  for (const l of T.lists) for (const g of l.groups || []) for (const c of g.cases) if (c.address) todoBy.set(c.address, c);
  // In the to-do view, a link to a case of the lists that names no handles
  // opens it at its line's.
  if (S.view === 'todo' && S.sel && !Q.get('l') && !Q.get('r') && todoBy.has(addressOf(S.sel))) {
    const c = todoBy.get(addressOf(S.sel));
    S.l = c.l || null; S.r = c.r || null;
  }
  // TODO names each list, in framework words, and says what to do about
  // it, which shows on demand.
  const TODO = {
    approve: ['to approve', 'What changed since before. Each case opens with the left pane on what its test received and the right on its output, to judge the one against the other.'],
    unplaced: ['changed, in no hypercase', 'Cases the report ranks as changed that no hypercase places: of an input neither revision has, or under a test their corpus doesn’t reach. No case opens; each shows the files that changed.'],
    findings: ['findings to approve', 'The corpus checks whose committed findings changed since before.'],
    failed: ['failing', 'The run fails these cases as they are committed. Fix the code, or record a known gap in the archive’s gaps.'],
    closed: ['closed gaps', 'A gap marks each, and its test passed, or, for a perturbation’s variant, the other languages’ variants are the same as it, so the gap is closed. The run fails until the gap is removed.'],
    misplaced: ['misplaced gaps', 'Each case ran nothing, so no gap belongs on it, and the run refuses the gap.'],
    nooutcome: ['no outcome', 'An update writes these, unless their test is gone.'],
    problems: ['problems with the corpus', PROBLEMS],
    gaps: ['known gaps', 'Each case’s test fails, and a gap marks it, or a gap marks a perturbation’s variant itself, by the issue the gap names.'],
  };
  // openTodo opens a to-do case in the modal at its handles.
  function openTodo(c) {
    const sel = byAddress.get(c.address);
    if (!sel) return;
    S.sel = sel; S.l = c.l || null; S.r = c.r || null;
    render();
  }
  // changeOf is the member change of an item of the approve list.
  const changeOf = c => memberChanges.get(hkey(c.archive, c.test || c.tests[0]) + '\u0000' + c.input);
  const issueHTML = s => s ? linked(s) : '';
  const shade = (cls, h) => `<span class="sh ${cls}">${h}</span>`;
  // stateHTML is what a case's line says of it in its list and group:
  // only what the line's place doesn't say already.
  function stateHTML(l, g, c) {
    const kase = c.test ? caseOf(c.input, c.test) : null;
    const codes = () => kase && kase.codes.length ? kase.codes.map(nm).join(' ') : '';
    switch (l.kind) {
      case 'approve': {
        const mc = changeOf(c);
        if (!mc) return '';
        switch (g.kind) {
          case 'appeared': return mc.toOutcome ? outcomeHTML(mc.toOutcome) : fw(standText(mc.to));
          case 'disappeared': return mc.fromOutcome ? outcomeHTML(mc.fromOutcome) : fw(standText(mc.from));
          case 'outcome changed': return `${shade('dl-del', outcomeHTML(mc.fromOutcome))} <span class="arrow">→</span> ${shade('dl-add', outcomeHTML(mc.toOutcome))}`;
          case 'bytes changed': case 'ranges changed':
            return mc.files.map(f => `<code class="${DL(f.how)}" title="${esc(f.how)}">${esc(f.path)}</code>`).join(' ') +
              (mc.inputs ? ` <span class="${DL(mc.inputs)}">${fw('its inputs file')}</span>` : '');
          case 'gap changed': {
            const was = plain(mc.fromGap), now = plain(mc.toGap);
            return !was ? fw('gap added', 'dl-add') : !now ? fw('gap removed', 'dl-del') : fw('gap reworded', 'dl-chg');
          }
          case 'declined changed': return fw('declined', 'dl-chg');
          default: return `${shade('dl-del', fw(standText(mc.from)))} <span class="arrow">→</span> ${shade('dl-add', fw(standText(mc.to)))}`;
        }
      }
      case 'failed': case 'gaps': return codes();
      case 'closed': return issueHTML(c.issue);
      case 'misplaced': return kase && kase.state === 'stopped' ? `${fw('stopped', 's-stopped')} at ${nm(kase.detail)}` : kase ? fw(kase.state, 's-' + kase.state) : '';
      default: return '';
    }
  }
  // proseHTML is what a case's disclosure shows: the change in words, its
  // outcome in words, or its gap; or "" where it has nothing to
  // show.
  function proseHTML(l, c) {
    const kase = c.test ? caseOf(c.input, c.test) : null;
    switch (l.kind) {
      case 'approve': { const mc = changeOf(c); return mc ? changeWords(mc, true, true) + (c.tests ? ` <span class="what">under ${c.tests.map(nm).join(', ')}</span>` : '') : ''; }
      case 'failed': return kase ? outcomeWords(kase, c.standing === 'case', c.test) : '';
      case 'closed': case 'gaps': {
        // An item with no test is a perturbation's variant, whose row has
        // the gap.
        const gap = c.test ? kase && kase.gap : (rows.get(c.input) || {}).gap;
        return gap ? prose(text(gap)) : '';
      }
      case 'misplaced': return kase ? `${prose(text(kase.gap))}<div class="where">${fw('at')} ${nm(c.where)}</div>` : '';
      default: return '';
    }
  }
  // disclosure is a line's button that shows or hides its prose.
  const disclosure = (key, open) => `<button class="tdisc" data-tp="${esc(key)}" aria-expanded="${open}" title="${open ? 'hide' : 'show'} what it says">${open ? '▾' : '▸'}</button>`;
  function caseLine(l, g, c) {
    const key = c.key, p = proseHTML(l, c), open = !!p && S.tp.has(key);
    const at = S.sel && c.address && addressOf(S.sel) === c.address;
    const name = c.address ? `<button class="name" data-todo="${esc(c.address)}">${esc(c.name)}</button>` : nm(c.name);
    // A perturbation's variant is named with its language, as variantName
    // names it.
    const variant = c.kind === 'base' ? fw('base') : `${fw(KIND_SHORT[c.kind] || c.kind)} ${nm(c.lang ? `${c.variant}/${c.lang}` : c.variant)}`;
    const test = c.test ? nm(c.test) : c.tests ? fw(plural(c.tests.length, 'test')) : '';
    return `<div class="it${c.address ? ' act' : ''}${at ? ' sel' : ''}${open ? ' open' : ''}"${c.address ? ` data-todo="${esc(c.address)}"` : ''}>` +
      `<span class="c-d">${p ? disclosure(key, open) : ''}</span><span class="c-in">${name}</span><span class="c-v">${variant}</span><span class="c-t">${test}</span><span class="c-s">${stateHTML(l, g, c)}</span></div>` +
      (open ? `<div class="tprose"><div class="tpi">${p}</div></div>` : '');
  }
  // groupHead names a group, where its list has more than one kind of
  // group: a kind of change, shaded as the delta it is; an outcome's
  // state; or the issue its gaps name.
  // The failing list's failed group, and the no outcome list's group of
  // cases with no outcome, which the list's title names, have none.
  function groupHead(l, g) {
    if (l.kind === 'failed' && g.kind === 'failed' || l.kind === 'nooutcome' && g.kind === 'nooutcome') return '';
    const n = ` <span class="tn">${g.cases.length}</span>`;
    switch (l.kind) {
      case 'approve': return `<h3 class="tgh">${fw(g.kind, KIND_DL(g.kind))}${n}</h3>`;
      case 'failed': return `<h3 class="tgh">${fw(g.kind === 'skipped' ? 'skipped with no probe' : g.kind, 's-' + g.kind)}${n}</h3>`;
      case 'nooutcome': return `<h3 class="tgh">${fw('variant missing')}${n}</h3>`;
      case 'gaps': return `<h3 class="tgh">${g.issue ? issueHTML(g.issue) : fw('no issue')}${n}</h3>`;
      default: return '';
    }
  }
  function listHTML(l) {
    const [title, why] = TODO[l.kind] || [l.kind, ''];
    const wopen = S.tw.has(l.kind);
    let body = '';
    if (l.kind === 'problems') body = `<div class="titems tp">` + l.problems.map((p, i) => {
      const key = 'problem ' + i, open = S.tp.has(key);
      return `<div class="it${open ? ' open' : ''}"><span class="c-d">${disclosure(key, open)}</span><span class="c-in">${p.where ? nm(p.where) : fw('the corpus root')}</span><span class="c-s msg">${open ? '' : esc(p.msg)}</span></div>` + (open ? `<div class="tprose"><div class="tpi">${esc(p.msg)}</div></div>` : '');
    }).join('') + '</div>';
    else if (l.kind === 'findings') body = `<div class="titems tf">` + l.findings.map(f => {
      const key = 'findings ' + f.package + ' ' + f.check, open = S.tp.has(key), d = plain(f.description);
      return `<div class="it${open ? ' open' : ''}"><span class="c-d">${d ? disclosure(key, open) : ''}</span><span class="c-in">${nm(f.check)}</span><span class="c-v">${nm(f.package)}</span><span class="c-s">` +
        f.appeared.map(x => `<code class="dl-add">${esc(x)}</code>`).join(' ') + ' ' + f.disappeared.map(x => `<code class="dl-del">${esc(x)}</code>`).join(' ') + '</span></div>' +
        (open ? `<div class="tprose"><div class="tpi">${prose(text(f.description))}</div></div>` : '');
    }).join('') + '</div>';
    else if (l.kind === 'unplaced') body = `<div class="titems tf">` + l.unplaced.map(c =>
      `<div class="it"><span class="c-d"></span><span class="c-in">${nm(c.input)}</span><span class="c-v">${nm(c.test)}</span><span class="c-s">${fw(c.rank, KIND_DL(c.rank))} ` +
      c.files.map(f => `<code class="${DL(f.how)}" title="${esc(f.how)}">${esc(f.path)}</code>`).join(' ') +
      (c.inputs ? ` <span class="${DL(c.inputs)}">${fw('its inputs file')}</span>` : '') + '</span></div>').join('') + '</div>';
    else body = `<div class="titems">${(l.groups || []).map(g => groupHead(l, g) + g.cases.map(c => caseLine(l, g, c)).join('')).join('')}</div>`;
    return `<section class="tl tl-${esc(l.kind)}" id="tl-${esc(l.kind)}" aria-label="${esc(title)}">` +
      `<h2 class="th"><span class="tt">${esc(title)}</span> <span class="tn">${l.n}</span> <button class="twhy" data-tw="${esc(l.kind)}" aria-expanded="${wopen}" title="${wopen ? 'hide' : 'show'} what it means">?</button></h2>` +
      (wopen ? `<p class="tw what">${esc(why)}</p>` : '') + body + '</section>';
  }
  // renderTodo draws the lists, and beside them an index of them, each
  // with its count, and the legend of the shading.
  function renderTodo() {
    const el = document.getElementById('todo');
    if (!T.lists.length) {
      el.innerHTML = `<p class="tnone">${fw('nothing to do')} <span class="what">${C ? 'Nothing changed since before, and the run fails nothing.' : 'The run fails nothing, and no gap marks a case.'}</span></p>`;
      return;
    }
    const legend = `<div class="tlegend"><h4>${fw('shading')}</h4><ul>` +
      [['dl-add', 'added, or new'], ['dl-del', 'removed'], ['dl-chg', 'changed']].map(([cls, w]) => `<li><span class="sh ${cls}">${nm('name')}</span> <span class="what">${w}</span></li>`).join('') + '</ul></div>';
    el.innerHTML = `<nav class="tindex" aria-label="the lists">` +
      T.lists.map(l => `<button class="tj" data-tj="${esc(l.kind)}"><span>${esc((TODO[l.kind] || [l.kind])[0])}</span><span class="tn">${l.n}</span></button>`).join('') + legend + '</nav>' +
      `<div class="tlists">${T.lists.map(listHTML).join('')}</div>`;
  }

  // ---- popovers: what the headers declare, an entry's cases, problems ----
  const STATEMENT = { func: 'from a function', positions: 'from Positions', all: 'all inputs', none: 'no source of ranges' };
  function inputPop(archive) {
    const f = inputs.get(archive);
    if (!f) return '';
    const input = f.input;
    const base = rows.get(input.variants[0].input);
    return `<h3>${nm(inputLabel(input))} ${fw('input')}</h3>${base && plain(base.description) ? `<p>${prose(text(base.description))}</p>` : ''}` +
      dl([['archive', nm(archive)], ['corpus', `${nm(input.corpus)} ${typeHTML(X.rows[f.g].type)}`]]) +
      `<h4>${fw('variants')}</h4><table><tr><th>${fw('variant')}</th><th>${fw('kind')}</th><th>${fw('states')}</th></tr>` + input.variants.map(v => {
        const r = rows.get(v.input);
        const flaws = r ? r.flaws.map(p => nm(p.name) + (p.how ? ' ' + fw(p.how) : '')).join(', ') : '';
        const tr = v.kind === 'perturbation' ? ((corpora.get(input.corpus) || {}).perturbations || []).find(x => x.name === v.name && x.lang === v.lang) : null;
        const decl = tr ? `${plain(tr.description) ? `<div>${prose(text(tr.description))}</div>` : ''}<div>${fw('gives')} ${tr.gives.map(nm).join(', ') || fw('nothing')} ${fw('keeps')} ${tr.keeps.map(nm).join(', ') || fw('nothing')}${tr.probe ? ' ' + fw('has a probe') : ''}</div>` : '';
        return `<tr><td>${v.kind === 'base' ? fw('base') : nm(variantName(v))}</td><td>${fw(KIND[v.kind])}</td><td>${v.declined ? `${fw('declined')} ${declinedText(v.declined.reason)}` : v.missing || v.unrecorded ? noVariantWhy(v.missing ? 'missing' : 'unrecorded') : flaws}${r && r.kind !== 'base' && plain(r.description) ? `<div>${prose(text(r.description))}</div>` : ''}${decl}</td></tr>`;
      }).join('') + '</table>';
  }
  // testPop says what a test is and what its registries declare of it, in
  // each language that has it, a section a language where it has more
  // than one.
  function testPop(k) {
    const m = tests.find(x => x.k === k);
    if (!m) return '';
    const cs = m.t.langs.map(l => decls.get(l.test));
    const c = cs.find(x => x.kind) || cs[0];
    return `<h3>${nm(m.t.name)} ${c.kind === 'morphism' ? fw('morphism', '', 'makes the input of later tests') : c.kind ? fw('test') : fw('no registry lists it')}</h3>` +
      (cs.length === 1 ? testDecl(c) : dl([['languages', cs.map(x => fw(x.lang, 'lang')).join(' ')]]) + cs.map(x => `<h4>${fw(x.lang, 'lang')}</h4>${testDecl(x)}`).join(''));
  }
  // testDecl says what a language's test's registry declares of it.
  function testDecl(c) {
    const name = c.name;
    const declared = !!c.kind;
    const consumers = M.tests.filter(x => (x.paths || []).some(p => p.morphisms.includes(name))).map(x => x.name);
    let probe = '';
    if (c.kind === 'morphism') probe = fw('none', '', 'a morphism has none');
    else probe = c.probe ? fw('yes', '', 'a case it says isn’t for the test is n/a') : fw('none');
    // The reasons the probe gave, each with how many cases it skipped for
    // it.
    const reasons = new Map();
    for (const cp of M.corpora) for (const r of cp.rows) for (const x of r.cases) {
      if (x.test === name && x.present && x.state === 'skipped') reasons.set(x.detail, (reasons.get(x.detail) || 0) + 1);
    }
    if (reasons.size) probe += `<div>${fw('skipped')} ` + [...reasons].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).map(([d, n]) => `${d ? prose(esc(d)) : fw('with no reason')} (${n})`).join(', ') + '</div>';
    const outs = (os, prefix) => os.length ? `<table><tr><th>${fw('pattern')}</th><th>${fw('description')}</th><th>${fw('inputs')}</th></tr>` + os.map(o =>
      `<tr><td>${nm(prefix + o.pattern)}</td><td>${prose(text(o.description))}</td><td>${fw(STATEMENT[o.inputs] || o.inputs)}</td></tr>`).join('') + '</table>' : `<p>${fw('none')}</p>`;
    return (plain(c.description) ? `<p>${prose(text(c.description))}</p>` : '') +
      dl([
        declared && ['owner', c.owner ? nm(c.owner) : fw('none')],
        declared && c.kind === 'morphism' && c.users.length && ['used by', c.users.map(nm).join(', ')],
        declared && ['consumes', c.kind === 'morphism' ? `${typeHTML(c.from)} ${fw('making')} ${typeHTML(c.to)}` : typeHTML(c.consumes)],
        declared && ['paths', c.corpora.length ? c.corpora.map(cp => {
          const ps = (c.paths || []).filter(p => p.corpus === cp);
          return `<div>${nm(cp)} ${ps.map(p => pathText(p.morphisms)).join('; ')}</div>`;
        }).join('') : fw('none', '', 'it runs over no corpus')],
        declared && ['probe', probe],
        c.classifier && ['classifier', `${nm(c.classifier.name)} ${prose(text(c.classifier.description))}`],
        consumers.length && ['input for', consumers.map(nm).join(', ')],
        ['variants', `1 ${fw('base', '', 'the test itself: no format records a mutant')}`],
      ]) +
      (declared ? `<h4>${fw('outputs')}</h4>${outs(c.outputs, '')}` : '') +
      (c.file ? `<h4>${fw('product')}</h4>${outs(c.productFiles, c.productDir)}` : '');
  }
  // drillPop lists the members of an input's hypercases under one or more
  // tests, each a language's, those of one merged entry: each case, and
  // why each other member is none.
  function drillPop(archive, tests) {
    const f = inputs.get(archive);
    if (!tests.length) return '';
    let html = '';
    for (const test of tests) {
      // An input or a test only the base has lists its hypercase's changes
      // alone.
      if (!f || !testAt.has(test)) { html += C ? changesPop(archive, test) : ''; continue; }
      const h = f.input.hypercases[testAt.get(test)], lane = laneOf.get(test);
      html += `<h3>${nm(inputLabel(f.input))} × ${nm(lane.name)}${manyLangs ? ' ' + fw(lane.lang, 'lang') : ''}</h3><p>${h.unreached ? fw('unreached') : totalHTML(h)}</p><ul class="drill">`;
      // Given a base, the members that changed come first, each with its
      // change, in words, in the order the input's rows show them, the
      // model's, then the members with none.
      const mc = c => C ? memberChanges.get(hkey(archive, test) + '\u0000' + c) : null;
      const items = [];
      f.input.variants.forEach((v, i) => {
        const m = h.members[i], ch = mc(v.input);
        if (!m) return;
        const since = ch ? `<div class="since">${changeHTML(ch)}</div>` : '';
        const badge = ch ? `${markDot(ch.mark)}${glyphs(ch.kinds)} ` : '';
        const open = opens(m) || ch ? data('open', [archive, v.input, test]) : '';
        if (m.standing === 'case') {
          const b = caseBody(caseOf(v.input, test), false, true, !!ch);
          items.push({ ch, c: v.input, html: `<li class="${ch ? '' : 'm-' + b.mark}">${badge}${vlabel(v, open)} ${b.html}${since}</li>` });
          return;
        }
        const why = m.standing === 'stopped' ? `${fw('stopped at')} ${nm(m.reason)}` : m.standing === 'declined' ? `${fw('declined')} ${declinedText(m.reason)}` :
          m.standing === 'missing' || m.standing === 'unrecorded' ? noVariantWhy(m.standing) : m.standing === 'nooutcome' && m.reason ? `${fw('no outcome')} ${fw('known gap')} ${prose(text(caseOf(v.input, test).gap))}` :
          fw(standText(m.standing)) + (m.reason ? ' ' + prose(esc(m.reason)) : '');
        items.push({ ch, c: v.input, html: `<li class="${ch ? '' : 'muted'}">${badge}${vlabel(v, open)} ${why}${since}</li>` });
      });
      if (C) for (const gv of gone.get(archive) || []) {
        const ch = mc(gv.input);
        if (ch) items.push({ ch, c: gv.input, html: `<li>${markDot(ch.mark)}${glyphs(ch.kinds)} <span class="${only('before').cls.trim()}"${only('before').title}>${vlabel(gv, data('open', [archive, gv.input, test]))}</span> ${fromHTML(ch)}<div class="since">${changeHTML(ch)}</div></li>` });
      }
      if (C) {
        const order = inputOrder.get(archive).variants, at = x => x.ch ? order.indexOf(x.c) : order.length;
        items.sort((a, b) => at(a) - at(b));
      }
      html += items.map(x => x.html).join('') + '</ul>';
    }
    return html;
  }
  // changesPop lists a hypercase's changes, where its input or its test
  // is only the base's: each member that changed, with its change, which
  // opens its diff.
  function changesPop(archive, test) {
    const h = changes.get(hkey(archive, test));
    if (!h) return '';
    const gin = goneInputs.get(archive), f = inputs.get(archive);
    const name = gin ? inputLabel(gin) : f ? inputLabel(f.input) : archive;
    // Its members in the order the input's rows show them, the model's.
    const order = inputOrder.get(archive).variants;
    const lane = laneOf.get(test);
    return `<h3>${nm(name)} × ${nm(lane.name)}${manyLangs ? ' ' + fw(lane.lang, 'lang') : ''}</h3><p>${totalChange(h)} ${esc(totalWords(h))}</p><ul class="drill">` +
      [...h.members].sort((a, b) => order.indexOf(a.input) - order.indexOf(b.input)).map(m => `<li>${markDot(m.mark)}${glyphs(m.kinds)} ${vlabel(m, data('open', [archive, m.input, test]))} ${fromHTML(m)}<div class="since">${changeHTML(m)}</div></li>`).join('') + '</ul>';
  }
  // crossCheckPop says what a cross-check relates and compares, how many inputs
  // have each standing, and which inputs differ or are unpaired, each with the
  // files that differ or the tests that have no case, an input of a built-in
  // cross-check that differs where some tests have none with both, and, of a
  // built-in one, which inputs a gap exempts, with the tests whose gaps exempt
  // them, and of those that differ or are unpaired, the tests whose case a gap
  // marks, which it leaves out, each with the gap that marks it, the case's own
  // or its variant's. A test's name beside an input opens its case, of its own
  // language's variant where a built-in cross-check relates variants across
  // rows.
  function crossCheckPop(i) {
    const cl = CROSS[i];
    if (!cl) return '';
    const of = st => cl.inputs.filter(x => x.standing === st);
    const counts = ['agrees', 'differs', 'unpaired'].map(st => `${linkMark(st)} ${of(st).length} ${fw(st, '', LINK_WORDS[st])}`).join(' · ') +
      (cl.builtIn ? ` · ${of('exempt').length} ${fw('exempt', '', LINK_WORDS.exempt)}` : '');
    const kase = (x, t) => { const k = cl.tests.indexOf(t), r = rows.get(x.inputs[k]); return r && caseOf(x.inputs[k], t) ? `<button class="link" ${data('open', [r.archive, x.inputs[k], t])}>${esc(t)}</button>` : nm(t); };
    const cases = x => cl.tests.map(t => kase(x, t)).join(' ');
    const marks = x => x.marked.length ? ' ' + gapMarks(x, x.marked, t => kase(x, t)) : '';
    const list = (st, line) => of(st).length ? `<h4>${fw(st)}</h4><ul class="drill">` + of(st).map(line).join('') + '</ul>' : '';
    return `<h3>${nm(cl.name)} ${fw('cross-check', '', 'tests whose cases of each input commit the same files')}${cl.builtIn ? ' ' + fw('built in', '', BUILT_IN) : ''}</h3>` +
      (cl.builtIn ? `<p class="what">hypercase has it built in: ${esc(BUILT_IN)}. A normal run fails where they differ, leaving out each case a gap marks, or whose variant a gap marks.</p>` : plain(cl.description) ? `<p>${prose(text(cl.description))}</p>` : '') +
      dl([
        cl.builtIn ? null : ['owner', nm(cl.package)],
        ...(cl.given[0].includes('*') ? [['patterns', cl.given.map(nm).join(', ')]] : []),
        ['tests', cl.tests.map(nm).join(', ')],
        ['compares', cl.files.length ? cl.files.map(nm).join(', ') : fw('every file', '', cl.builtIn ? 'each file a case commits, its outcome, its inputs file and a file morphism’s product among them' : 'each file a case commits, its outcome and its inputs file among them')],
        ['inputs', counts],
      ]) +
      list('differs', x => `<li>${linkMark('differs')} ${nm(inputsOf(x))} ${fw('in')} ${filesOf(x).map(nm).join(', ')}${x.unwritten.length ? ` ${fw('no case under')} ${x.unwritten.map(nm).join(', ')}` : ''}${marks(x)}<div class="since">${cases(x)}</div></li>`) +
      list('unpaired', x => `<li>${linkMark('unpaired')} ${nm(inputsOf(x))} ${fw('no case under')} ${x.detail.map(nm).join(', ')}${marks(x)}</li>`) +
      list('exempt', x => `<li>${nm(inputsOf(x))} ${gapMarks(x, x.detail, t => kase(x, t))}</li>`);
  }
  // findingsPop lists the corpus checks whose findings changed, each with
  // its findings only at the base and only at the head.
  function findingsPop() {
    return `<h3>${fw('findings changed')}</h3>` + C.findings.map(f =>
      `<h4>${nm(f.check)} ${fw('of')} ${nm(f.package)}</h4>${plain(f.description) ? `<p>${prose(text(f.description))}</p>` : ''}<pre class="diff">` +
      f.disappeared.map(x => `<span class="d-del">- ${esc(x)}</span>`).join('') + f.appeared.map(x => `<span class="d-add">+ ${esc(x)}</span>`).join('') + '</pre>').join('');
  }
  // unplacedPop lists the report's changes of cases in no hypercase.
  function unplacedPop() {
    return `<h3>${fw('changed cases in no hypercase', '', 'cases the report ranks that are in no hypercase of the matrix')}</h3><ul>` +
      C.unplaced.map(c => `<li>${glyph(c.rank)} ${nm(c.input)} × ${nm(c.test)} ${fw(c.rank)}${c.files.length ? ' ' + c.files.map(f => nm(f.path)).join(', ') : ''}</li>`).join('') + '</ul>';
  }
  // problemsPop lists the problems hypercase found with the corpus at the
  // head, or, with at, at the base.
  function problemsPop(at) {
    const r = at === 'base' && C ? C.base : M.rev, ps = at === 'base' && C ? C.problems : M.problems;
    return `<h3>${problemsAt(r, ps.length)}</h3><p class="note">${esc(PROBLEMS)}</p><ul>` +
      ps.map(p => `<li>${p.where ? nm(p.where) + ' ' : ''}${esc(p.msg)}</li>`).join('') + '</ul>';
  }
  const POPS = {
    input: k => inputPop(k[0]), test: k => testPop(k[0]), drill: k => drillPop(k[0], k.slice(1)), problems: k => problemsPop(k[0]),
    findings: () => C ? findingsPop() : '', unplaced: () => C ? unplacedPop() : '', crosscheck: k => crossCheckPop(k[0]),
  };
  function openPop(key, anchor) {
    const pop = document.getElementById('pop');
    const body = POPS[key[0]] ? POPS[key[0]](key.slice(1)) : '';
    if (!body || !anchor) return;
    pop.innerHTML = body;
    if (pop.matches(':popover-open')) pop.hidePopover();
    S.pop = key;
    remember();
    // Measure the popover at the page's corner, so the last one's place
    // doesn't cap its width.
    pop.style.left = pop.style.top = '0px';
    // The anchor as source puts the popover next after it in the tab
    // order, and Escape returns the focus to what had it as the popover
    // opened: the anchor, which takes it first where it doesn't have it,
    // as for a popover the hash names as the page loads.
    if (!anchor.contains(document.activeElement)) anchor.focus({ preventScroll: true });
    pop.showPopover({ source: anchor });
    // An anchor out of view, as one a reloaded page's hash names can be,
    // comes into view, so the popover, which doesn't scroll with the page,
    // opens next to it.
    if (anchor.closest('#matrix-pane')) scrollToEntry(anchor);
    else anchor.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const r = anchor.getBoundingClientRect();
    const w = pop.offsetWidth, hgt = pop.offsetHeight;
    pop.style.left = Math.max(8, Math.min(r.left, innerWidth - w - 8)) + 'px';
    const top = r.bottom + 4 + hgt > innerHeight ? r.top - hgt - 4 : r.bottom + 4;
    pop.style.top = Math.max(8, Math.min(top, innerHeight - hgt - 8)) + 'px';
  }

  // ---- the case view: one case's stages, in a modal ----
  const plainMark = (archive, section) => {
    const s = sections.get(archive) && sections.get(archive).get(section);
    const f = (F[archive] || {})[section];
    return s && f && f.plain ? ' ' + fw('not highlighted', '', `${f.plain}, so the file shows as plain text`) : '';
  };
  // codeHTML is a section's file as the page shows it, or why it shows
  // none; marks, where given, mark its lines: classes by line number, from
  // 1, and runs of lines another revision or stage has that it lacks, each
  // shown before the line it comes before.
  function codeHTML(archive, section, marks) {
    const s = sections.get(archive) && sections.get(archive).get(section);
    const f = (F[archive] || {})[section];
    if (!s) return `<p>${fw('no such section')}</p>`;
    // A section the loader drops is left out, but for an inputs file a
    // case lists among its files, which the page holds.
    if (s.dropped && !f) return `<p>${fw('left out')} <button class="link" ${data('pop', ['problems'])}>a problem</button></p>`;
    if (s.base64) return `<p>${fw(`${atob(s.data).length} bytes, not UTF-8`)}</p>`;
    if (!f) return `<p>${fw('not shown')}</p>`;
    if (!marks) return f.html;
    const t = document.createElement('template');
    t.innerHTML = f.html;
    const code = t.content.querySelector('code') || t.content;
    const lines = [...t.content.querySelectorAll('.line')];
    lines.forEach((l, i) => {
      l.dataset.n = i + 1;
      const cls = marks.lines.get(i + 1);
      if (cls) l.classList.add(...cls);
    });
    // A run before a line one past the last goes at the end.
    for (const [at, texts] of [...marks.removed].sort((a, b) => b[0] - a[0])) {
      const frag = document.createElement('template');
      frag.innerHTML = texts.map(x => `<span class="line rm"><span class="ln">−</span><span class="cl">${esc(x)}\n</span></span>`).join('');
      const before = lines[at - 1];
      if (before) before.before(frag.content); else code.append(frag.content);
    }
    return t.innerHTML;
  }
  // newMarks are a file's marks, none yet.
  const newMarks = () => ({ lines: new Map(), removed: new Map() });
  const markLine = (marks, n, cls) => { if (!marks.lines.has(n)) marks.lines.set(n, []); marks.lines.get(n).push(cls); };
  // markDiff marks a line diff on its later file: its added lines, and the
  // earlier file's lines it lacks.
  const markDiff = (marks, d) => {
    for (const [a, b] of d.added) for (let n = a; n <= b; n++) markLine(marks, n, 'd-add');
    for (const r of d.removed) marks.removed.set(r.at, [...(marks.removed.get(r.at) || []), ...r.lines]);
  };
  // diffHTML is a changed file of a case whose input only the base has,
  // or of a case only the base has: its diff from the base, what changed in its reverse
  // map, and the input lines it comes from, as the report shows them.
  const lineHTML = l => `<span class="d-${esc(l.kind)}">${esc(l.text)}</span>`;
  const statHTML = x => x.unaligned ? fw('partly unaligned') : `<span class="add">+${x.added}</span> <span class="del">−${x.removed}</span>`;
  // DL is the class that shades what a diff added, removed, or changed in
  // both directions, as a summary.
  const DL = how => how === 'added' ? 'dl-add' : how === 'removed' ? 'dl-del' : 'dl-chg';
  function diffHTML(fc) {
    const ranged = fc.how === 'ranges changed';
    let html = `<details open class="fdiff"><summary><code class="${DL(fc.how)}" title="${esc(fc.how)}">${esc(fc.path)}</code>${ranged ? ' ' + fw('ranges changed') : ' ' + statHTML(fc)}</summary>`;
    if (!ranged) html += `<pre class="diff">${fc.diff.map(lineHTML).join('')}</pre>`;
    if (fc.ranges.length) html += `<div class="from">${fw('its reverse map')}</div><pre class="diff">${fc.ranges.map(lineHTML).join('')}</pre>`;
    return html + '</details>';
  }
  const CLOSE = '<button class="link close" data-close="1" title="close (Esc)">×</button>';
  // goneCaseHTML is the view of a change whose input the head doesn't have,
  // or whose case it doesn't: what changed, and the files' diffs, with no
  // stages, which the head has none of.
  function goneCaseHTML(archive, inputName, test, mc) {
    const gin = goneInputs.get(archive), f = inputs.get(archive);
    const name = gin ? inputLabel(gin) : f ? inputLabel(f.input) : archive;
    // A case of the to-do lists steps through them from here too.
    const sel = [archive, inputName, test], listed = inLists(sel);
    return `<div class="chead">${CLOSE}${listed ? compassHTML(sel) : ''}` + dims([
      inputLine(name, mc), ['test', testLine(test)],
      ['outcome', mc.fromOutcome ? `<s class="was">${outcomeHTML(mc.fromOutcome)}</s> <span class="what">before; after, no case</span>` : `${fw(standText(mc.from))} <span class="what">before; after, no case</span>`],
      [{ html: `${fw('since')} ${side('before')}` }, changeWords(mc, true, true)],
    ]) + '</div><div class="gonebody">' +
      (mc.files.length ? mc.files.map(diffHTML).join('') : `<p>${fw('no file changed')}</p>`) + '</div>' +
      (listed ? keysHTML(sel) : '');
  }

  const stageIn = (row, id) => row && (row.stages || []).find(s => s.id === id);
  // pathOf returns the stages of the case the view shows: its first
  // path, or, for a variant's input view, the input and the variant's.
  function pathOf(row, test) {
    if (!row) return [];
    if (!test) return (row.stages || []).filter(s => s.kind === 'input' || s.kind === 'variant');
    const c = caseOf(row.input, test), ids = c && c.paths && c.paths.length ? c.paths[0] : [];
    return ids.map(id => stageIn(row, id)).filter(Boolean);
  }
  // handles returns the stages the two handles are at: the reader's,
  // where the path has them in order, or else the path's last two.
  function handles(path) {
    const n = path.length;
    let l = path.findIndex(s => s.id === S.l), r = path.findIndex(s => s.id === S.r);
    if (r < 0) r = n - 1;
    if (l < 0 || l >= r) l = Math.max(0, r - 1);
    return { l, r };
  }
  // stageWord names a stage's kind: its framework word. A file
  // morphism's stage is its case's, its product and its own files.
  function stageWord(row, s) {
    switch (s.kind) {
      case 'input': return fw('input');
      case 'variant': return fw(KIND_SHORT[row.kind] || row.kind);
      case 'morphism': return fw(decls.get(s.test).file ? 'file morphism' : 'value morphism');
      default: return fw('test');
    }
  }
  // stageState is the verdict of a morphism's or a test's stage's case.
  function stageState(row, s) {
    if (!s.test) return '';
    const c = caseOf(row.input, s.test);
    return c && c.present ? ' ' + fw(c.state, 's-' + c.state) : ' ' + fw('no outcome');
  }
  // railHTML is the case's path: each stage a node, the two handles below
  // it, each on a track of its own, so each moves alone.
  function railHTML(row, path, h) {
    const n = path.length;
    const nodes = path.map((s, i) => {
      const cls = ['node', 'k-' + s.kind, s.opaque ? 'opaque' : '', i === h.l ? 'at-l' : '', i === h.r ? 'at-r' : ''].filter(Boolean).join(' ');
      const err = s.error ? ' ' + fw('error', 'bad', 'its case wrote an error.txt') : '';
      const name = s.name && s.kind !== 'variant' ? ' ' + nm(s.name) : s.kind === 'variant' ? ' ' + nm(row.name) : '';
      const what = s.opaque && !s.files.length ? ' ' + fw('wrote no files', '', 'its product is a Go value, and its case wrote no file of its own') : ` <span class="nfiles">${plural(s.files.length, 'file')}</span>`;
      return `<button class="${cls}" data-node="${i}" title="${esc(s.id)}">${stageWord(row, s)}${name}${stageState(row, s)}${err}${what}</button>`;
    }).join('');
    const track = side => Array.from({ length: n }, (_, i) => {
      const at = h[side] === i;
      const on = at ? `<span class="handle h-${side}" role="slider" tabindex="0" aria-label="${side === 'l' ? 'left' : 'right'} pane’s stage" aria-valuemin="1" aria-valuemax="${n}" aria-valuenow="${i + 1}" aria-valuetext="${esc(path[i].id)}" data-handle="${side}">${side.toUpperCase()}</span>` : '';
      return `<span class="slot" data-slot="${side}" data-i="${i}" title="${side === 'l' ? 'show it left' : 'show it right'}">${on}</span>`;
    }).join('');
    return `<div class="rail" style="--n:${n}">${nodes}<div class="track t-l">${track('l')}</div><div class="track t-r">${track('r')}</div></div>`;
  }
  // diffModes are the diffs a pair of stages offers: since the base, given
  // one, and the left stage's files to the right's, where the right stage
  // has the left's layout.
  function diffModes(L, R) {
    const modes = [];
    if (C) modes.push(['since', 'since before', 'each file’s diff since the before revision']);
    if (L !== R && R.same.some(d => d.stage === L.id)) modes.push(['lr', 'left → right', 'the left stage’s files to the right’s, path by path']);
    modes.push(['none', 'none', 'no diff']);
    return modes;
  }
  // paneHTML is one pane: a stage's files, each marked with its diff and,
  // on the left, with the lines the right's files come from.
  function paneHTML(row, s, sideName, opts) {
    const { mode, pairs, lr } = opts;
    const head = `<div class="phead">${stageWord(row, s)}${s.name ? ' ' + nm(s.kind === 'variant' ? row.name : s.name) : ''}${stageState(row, s)} <span class="nfiles">${plural(s.files.length, 'file')}</span></div>`;
    if (s.opaque && !s.files.length) return head + `<p class="hint">${fw('wrote no files', '', 'its product is a Go value no archive commits, and its case wrote no file of its own')}</p>`;
    const { removed: removedHere, lost: lostHere, both } = shownFiles(s, sideName, opts);
    // The files on the left that a file on the right comes from are named
    // as the left pane names them.
    const lBoth = pairs ? shownFiles(pairs.L, 'l', opts).both : false;
    const files = s.files.map((f, i) => {
      const marks = newMarks();
      let chips = '';
      // The diff the reader picked shades the file's name as a diff shades
      // a line: added, removed, or changed.
      let delta = '';
      if (mode === 'since' && f.since) {
        markDiff(marks, f.since.diff);
        delta = ` class="${DL(f.since.how)}" title="${esc(f.since.how)} since before"`;
      }
      if (mode === 'lr' && lr && sideName === 'r') {
        const fd = lr.files.find(x => x.path === f.path && !!x.product === !!f.product);
        if (fd) { markDiff(marks, fd.diff); delta = ` class="${DL(fd.how)}" title="${fd.how === 'changed' ? 'differs from' : fd.how === 'added' ? 'only on the right, not in' : 'only in'} the left stage"`; }
      }
      let attrs = '';
      if (sideName === 'l' && pairs) {
        const m = pairs.lMarks[i];
        for (const n of m.lines) markLine(marks, n, 'pl');
        if (m.whole || m.at) chips += ' ' + fw(m.at ? 'same input' : 'whole file', 'pair', m.at ? 'a file on the right comes from lines of the morphism’s input that this file comes from too' : 'a file on the right comes from the whole file');
        else if (m.lines.size) chips += ' ' + fw(plural(m.lines.size, 'line'), 'pair', 'lines files on the right come from');
        attrs = ` data-lf="${i}"${m.whole || m.at ? ' data-whole="1"' : ''}`;
      } else if (pairs) {
        const src = pairs.toL[i];
        if (src.length) chips += ` <span class="from" title="${esc(sourceWords(pairs.L, src, lBoth))}">${fw('◂', 'pair')} ${src.length === 1 ? sourceChip(lBoth, pairs.L.files[src[0].file]) : `${src.length} ${fw('files')}`}</span>`;
        attrs = ` data-rf="${i}"`;
      }
      // An output's declaration describes it, in the project's words, on a
      // line of its own under its name.
      const desc = f.description && f.description.length ? `<span class="sdesc">${prose(text(f.description))}</span>` : '';
      return { product: !!f.product, html: `<details open class="sf"${attrs}><summary tabindex="0"><code${delta}>${esc(f.path)}</code>${chips}${plainMark(row.archive, f.section)}${desc}</summary>${codeHTML(row.archive, f.section, marks)}</details>` };
    });
    const gone = removedHere.map(fd => ({ product: !!fd.product, html: `<details open class="sf gone"><summary><code class="dl-del" title="only the left stage has this path">${esc(fd.path)}</code></summary></details>` }));
    // A file the stage had before and lacks now shows, under since, as its
    // removed lines.
    const lost = lostHere.map(g => {
      const rm = g.diff.removed.flatMap(r => r.lines);
      return { product: !!g.product, html: `<details open class="sf gone"><summary><code class="dl-del" title="removed since before">${esc(g.path)}</code></summary>${rm.length ? `<pre class="diff">${rm.map(x => `<span class="d-del">${esc(x)}</span>`).join('')}</pre>` : ''}</details>` };
    });
    // Where the pane names its groups, its product's files come first,
    // each group's files the stage has, then those it lacks.
    const items = [...files, ...gone, ...lost];
    const ordered = both ? [...items.filter(x => x.product), ...items.filter(x => !x.product)] : items;
    const group = (x, i) => !both || (i && ordered[i - 1].product === x.product) ? '' : `<div class="sgroup">${x.product ? fw('product', '', `the morphism’s product, under ${decls.get(s.test).productDir}, which the tests past it read`) : fw('outputs', '', 'what the morphism’s case wrote of its own')}</div>`;
    return head + (ordered.map((x, i) => group(x, i) + x.html).join('') || `<p class="hint">${fw('no files')}</p>`);
  }
  // shownFiles are the files the pane of a stage s on the side sideName
  // shows besides its own, under the diff opts gives: removed, on the right
  // under left → right, those only the left stage has, and lost, under
  // since, those it had before and lacks now. both says whether the pane
  // names each group before its first file, as it does where s is a file
  // morphism's stage that has both its product's files and its case's
  // own, counting those it shows besides its own.
  function shownFiles(s, sideName, { mode, lr }) {
    const removed = sideName === 'r' && lr ? lr.files.filter(fd => fd.how === 'removed') : [];
    const lost = mode === 'since' && s.gone ? s.gone : [];
    const all = [...s.files, ...removed, ...lost];
    return { removed, lost, both: all.some(f => f.product) && all.some(f => !f.product) };
  }
  // fileName names a file of a stage by its path and, where both says the
  // stage's pane names its groups, by which it is, as a product's file and
  // an output can share a path; sourceChip names it so, by its path's last
  // element, and sourceWords names so the files of the stage L that src
  // gives.
  const fileName = (both, f) => both ? `${f.product ? 'the product’s' : 'the output'} ${f.path}` : f.path;
  const pathTail = p => p.slice(p.lastIndexOf('/') + 1);
  const sourceChip = (both, f) => nm(pathTail(f.path)) + (both ? ' ' + fw(f.product ? 'product' : 'output') : '');
  const sourceWords = (L, src, both) => 'comes from ' + src.map(s => fileName(both, L.files[s.file]) + (s.lines && s.lines.length ? ':' + s.lines.map(([a, b]) => a === b ? a : `${a}-${b}`).join(',') : s.at ? ` (where both come from ${s.at})` : ' (whole)')).join(', ');
  // pairsOf are the files of R and the lines of L's that they come from,
  // as the model composes them.
  function pairsOf(L, R) {
    const toL = R.files.map(f => (f.from && f.from[L.id]) || []);
    const lMarks = L.files.map(() => ({ whole: false, at: false, lines: new Set() }));
    for (const src of toL) for (const s of src) {
      const m = lMarks[s.file];
      if (s.lines && s.lines.length) { for (const [a, b] of s.lines) for (let n = a; n <= b; n++) m.lines.add(n); }
      else if (s.at) m.at = true;
      else m.whole = true;
    }
    return { L, R, toL, lMarks };
  }
  // dims are the lines of a case's title block, one dimension a line: a
  // framework word, and what the case has of it, in words.
  const dims = lines => '<div class="dims">' + lines.filter(Boolean).map(([k, v, cls]) => `<div class="dim${cls ? ' ' + cls : ''}"><span class="lab">${typeof k === 'string' ? fw(k) : k.html}</span><span class="val">${v}</span></div>`).join('') + '</div>';
  // testLine names a case's test: its name, and its language where the
  // tests are in more than one.
  const testLine = test => { const l = laneOf.get(test); return l ? nm(l.name) + (manyLangs ? ' ' + fw(l.lang, 'lang') : '') : nm(test); };
  // inputLine names a case's input, and its variant unless it is the base.
  const inputLine = (name, v) => ['input', `<b class="title">${nm(name)}</b>${v.kind === 'base' ? '' : ` ${fw(KIND[v.kind])} ${nm(variantName(v))}`}`, 'd-input'];
  // outcomeWords says a case's outcome in words: the test's verdict, the
  // codes of the error it wrote, and its detail, and what the run makes
  // of it.
  function outcomeWords(kase, ran, test) {
    if (!kase.present) return fw('no outcome', '', 'the archive commits no outcome for it');
    const st = fw(kase.state, 's-' + kase.state);
    let words = kase.state === 'stopped' ? `${st} at ${nm(kase.detail)}, so it ran nothing`
      : kase.state === 'skipped' && !ran ? `${st} by ${nm(test)}’s probe${kase.detail ? `: ${prose(esc(kase.detail))}` : ''}, so it ran nothing`
      : `${st}${kase.detail ? ' ' + prose(esc(kase.detail)) : ''}`;
    if (kase.codes.length) words += ` · ${fw('codes')} ${kase.codes.map(nm).join(' ')}`;
    if (kase.state === 'skipped' && ran) words += ` · the ${decls.get(test).kind === 'morphism' ? 'morphism' : 'suite'} has no probe, so the run runs it and fails the outcome`;
    else if (kase.closed) words += ' · its test passed, so its gap is closed, and the run fails it until the gap is removed';
    else if (kase.fails) words += ' · the run fails it';
    else if (kase.knownGap) words += ` · ${fw('a known gap', 'gap')}`;
    return words;
  }
  // caseHead is the case's title block: its input and variant, its test,
  // its outcome, its gap, the flaws its input states that its test read,
  // and how it changed since before, each on a line of its own.
  function caseHead(archive, row, kase, test, v, f) {
    const mc = C ? memberChanges.get(hkey(archive, test) + '\u0000' + row.input) : null;
    if (!test) return dims([inputLine(inputLabel(f.input), v), ['view', fw('input view', '', 'the files the variant gives its tests')]]);
    const h = f.input.hypercases[testAt.get(test)];
    const ran = h.members[f.input.variants.indexOf(v)].standing === 'case';
    const problem = `<button class="link" ${data('pop', ['problems'])}>a problem with the archive</button>`;
    return dims([
      inputLine(inputLabel(f.input), v),
      ['test', testLine(test)],
      ['outcome', outcomeWords(kase, ran, test)],
      crossCheckLines(archive, row.input, test),
      kase.gap && (kase.misplaced
        ? ['misplaced gap', `${prose(text(kase.gap))} <span class="what">The case ran nothing, so no gap belongs on it, and the run refuses this one: ${problem}.</span>`, 'd-problem']
        : [kase.closed ? 'closed gap' : 'known gap', prose(text(kase.gap)) + (kase.shared ? ' <span class="what">the base’s variant/* line, which marks each hand-written variant’s case whose failure is the base’s</span>' : '')]),
      ran && ['reads', kase.reads.length ? kase.reads.map(nm).join(', ') : '<span class="what">none of the flaws the input states</span>'],
      h.paths && h.paths.length > 1 && ['paths', `${h.paths.map(p => pathText(p.morphisms)).join('; ')} <span class="what">the rail shows the first</span>`],
      mc && [{ html: `${fw('since')} ${side('before')}` }, changeWords(mc, true, true)],
    ]);
  }
  // crossCheckLines is the section of a case's cross-checks, one section
  // whether it has one cross-check or several: a line for each cross-check that
  // names the case's test and covers its input, with the cross-check's standing
  // for the input and the cross-check's other tests. Each of those that has a
  // case of the input, or, where a built-in cross-check relates variants across
  // rows, of its own language's variant, which the line names, opens it. A
  // built-in cross-check leaves out each case a gap marks, or whose variant a
  // gap marks, and names those tests after the line's standing, each with the
  // gap that marks it, the case's own or its variant's: the line of a case it
  // leaves out has no sign, but the words not compared, as has each line of an
  // input a gap exempts. It is null for a case of no cross-check. An input of a
  // built-in cross-check that differs where some tests have no case names those
  // tests after the files.
  function crossCheckLines(archive, input, test) {
    const lines = (crossChecksOf.get(test) || []).map(ci => {
      const cl = CROSS[ci], x = crossCheckAt[ci].get(tkey(test, input));
      if (!x) return '';
      const at = t => x.inputs[cl.tests.indexOf(t)];
      const link = t => (caseOf(at(t), t) ? `<button class="link" ${data('open', [archive, at(t), t])}>${esc(t)}</button>` : nm(t)) + (at(t) === input ? '' : ` ${fw('of')} ${nm(at(t))}`);
      const marked = markedOf(x), out = x.standing === 'exempt' || marked.includes(test);
      const others = cl.tests.filter(t => t !== test && !marked.includes(t));
      const has = others.filter(t => !x.detail.includes(t));
      const compared = others.filter(t => !x.unwritten.includes(t));
      const gaps = marked.length ? ' ' + gapMarks(x, marked, t => t === test ? nm(t) : link(t)) : '';
      const says = out ? fw('not compared', '', marked.includes(test) ? MARKED : LINK_WORDS.exempt)
        : x.standing === 'agrees' ? `${fw('the same files as')} ${others.map(link).join(', ')}`
        : x.standing === 'differs' ? `${filesOf(x).map(nm).join(', ')} ${fw(compared.length === 1 ? 'differs from' : 'differs among this test and')} ${compared.map(link).join(', ')}` + (x.unwritten.length ? ` ${fw('no case under')} ${x.unwritten.map(nm).join(', ')}` : '')
        : `${fw('no case under')} ${x.detail.map(nm).join(', ')}` + (has.length ? ` ${fw('a case under')} ${has.map(link).join(', ')}` : '');
      const sign = out ? '' : linkMark(x.standing, LINK_WORDS[x.standing], ci) + ' ';
      return `<span class="cl">${sign}<button class="name" ${data('pop', ['crosscheck', ci])}>${esc(cl.name)}</button>${cl.builtIn ? ' ' + fw('built in', '', BUILT_IN) : ''} ${says}${gaps}</span>`;
    }).filter(Boolean);
    return lines.length ? ['cross-checks', lines.join('')] : null;
  }
  // compassHTML is the four nearest cases the view opens, each a button,
  // which the arrow keys press too.
  // In the to-do view, they are the to-do cases before it and after it,
  // up and down, where the case is one.
  function compassHTML(sel) {
    const n = nearest(sel);
    const todo = inLists(sel);
    const label = a => { const s = byAddress.get(a); if (!s) return a; const f = inputs.get(s[0]); const v = f && f.input.variants.find(x => x.input === s[1]); return `${f ? inputLabel(f.input) : s[0]} · ${v ? variantLabel(v) : s[1]} × ${s[2]}`; };
    // Given a base, the matrix's neighbours are only cases that changed.
    const none = todo ? 'no case' : C ? 'no changed case' : 'no case';
    const b = (i, glyph, where) => n[i] ? `<button class="go g${i}" data-go="${esc(n[i])}" title="${esc(where + ': ' + label(n[i]))}">${glyph}</button>` : `<span class="go g${i} none" title="${none} ${where}">${glyph}</span>`;
    if (todo) return `<nav class="compass todo" aria-label="the cases before and after in the to-do lists">${b(0, '↑', 'before it to do')}${b(1, '↓', 'after it to do')}</nav>`;
    return `<nav class="compass" aria-label="${C ? 'nearest changed cases' : 'nearest cases'}">${b(0, '↑', 'above')}${b(2, '←', 'before')}${b(3, '→', 'after')}${b(1, '↓', 'below')}</nav>`;
  }
  // keysHTML says which keys a case's modal answers to.
  const keysHTML = sel => `<p class="keys">${fw('keys')} ${inLists(sel) ? '↑↓ the cases before and after it to do' : C ? '←↑↓→ the nearest cases that changed' : '←↑↓→ the nearest cases'}, outside the panes · a focused handle moves with ← → · Esc closes</p>`;
  // inLists reports whether a case steps through the to-do lists: in the
  // to-do view, where it is one of their cases.
  const inLists = sel => S.view === 'todo' && !!sel && todoBy.has(addressOf(sel));
  // nearest returns the addresses of the four cases the compass and the
  // arrow keys open from a case, up, down, left and right, each "" for
  // none: for a case of the to-do lists, in the to-do view, the to-do
  // cases before it and after it, as the model orders them; else its
  // neighbours, as the model finds them.
  function nearest(sel) {
    if (inLists(sel)) { const c = todoBy.get(addressOf(sel)); return [c.prev || '', c.next || '', '', '']; }
    const kase = sel[2] ? caseOf(sel[1], sel[2]) : null;
    return (kase && kase.neighbours) || ['', '', '', ''];
  }
  // goTo opens a case by its address: in the to-do view, a to-do case at
  // the handles the model gives it.
  function goTo(address) {
    const c = S.view === 'todo' ? todoBy.get(address) : null;
    if (c) { openTodo(c); return; }
    const sel = byAddress.get(address);
    if (sel) openCase(sel);
  }
  // caseView is the modal's content for a selection: its head, its rail,
  // and its two panes.
  function caseView(archive, inputName, test) {
    const f = inputs.get(archive);
    const row = rows.get(inputName);
    const kase = test ? caseOf(inputName, test) : null;
    const v = f && f.input.variants.find(x => x.input === inputName);
    const mc = C && test ? memberChanges.get(hkey(archive, test) + '\u0000' + inputName) : null;
    if ((!row || !v || test && (!kase || !testAt.has(test))) && mc) return goneCaseHTML(archive, inputName, test, mc);
    if (!row || !v || test && (!kase || !testAt.has(test))) return `<div class="chead">${CLOSE}<p>${fw('no such case')}</p></div>`;
    const path = pathOf(row, test);
    const head = `<div class="chead">${CLOSE}${compassHTML([archive, inputName, test])}${caseHead(archive, row, kase, test, v, f)}</div>`;
    if (!path.length) return head + `<p class="hint">${fw('no stages', '', 'the model gives this case none')}</p>`;
    const h = handles(path);
    const L = path[h.l], R = path[h.r];
    const modes = diffModes(L, R);
    // The panes show the diff the reader picked where the pair offers it,
    // and else the first it offers, which leaves the pick for the next.
    const dm = modes.some(m => m[0] === S.dm) ? S.dm : modes[0][0];
    const lr = dm === 'lr' ? R.same.find(d => d.stage === L.id) : null;
    const one = L === R;
    const pairs = one ? null : pairsOf(L, R);
    const bar = `<div class="cbar"><span class="ctl">${fw('diff')} ${seg('dm', dm, modes)}</span>` +
      (one ? '' : `<span class="hint">${pairs.toL.some(x => x.length) ? `${fw('◂', 'pair')} marks a file on the right by the files on the left it comes from; point at one to see its lines` : `no file on the right comes from the left stage’s`}</span>`) + '</div>';
    const panes = one ? `<div class="panes one"><section class="pane" data-pane="l">${paneHTML(row, L, 'l', { mode: dm })}</section></div>`
      : `<div class="panes"><section class="pane" data-pane="l">${paneHTML(row, L, 'l', { mode: dm, pairs, lr })}</section><section class="pane" data-pane="r">${paneHTML(row, R, 'r', { mode: dm, pairs, lr })}</section></div>`;
    const keys = keysHTML(S.sel);
    // The title block, the rail on a band of its own, and the panes in a
    // frame whose toolbar picks their diff.
    return head + railHTML(row, path, h) + `<div class="frame">${bar}${panes}</div>` + keys;
  }
  // The modal shows S.sel's case; renderCase rebuilds it only when what it
  // shows changes, so a matrix action keeps the files the reader opened,
  // closed and scrolled. It returns whether it opened the modal.
  let shownKey = null;
  let casePairs = null; // the pairs the panes show, for pointing
  // pin is the line on the left whose files on the right a click marks, as
  // [side, file, line], or null; dragged records that a handle's drag just
  // ended, so its click moves nothing.
  let pin = null, dragged = false;
  function renderCase() {
    if (!S.sel) {
      shownKey = null;
      if (dlg.open) dlg.close();
      return false;
    }
    const key = JSON.stringify([S.sel, S.l, S.r, S.dm]);
    if (key === shownKey && dlg.open) return false;
    const fresh = !shownKey || JSON.stringify(JSON.parse(shownKey)[0]) !== JSON.stringify(S.sel);
    shownKey = key;
    pin = null;
    const had = dlg.contains(document.activeElement) && document.activeElement !== dlg;
    document.getElementById('case-body').innerHTML = caseView(...S.sel);
    if (had && !dlg.contains(document.activeElement)) dlg.focus({ preventScroll: true });
    const row = rows.get(S.sel[1]);
    const path = pathOf(row, S.sel[2]);
    const h = path.length ? handles(path) : null;
    casePairs = h && h.l !== h.r ? pairsOf(path[h.l], path[h.r]) : null;
    if (fresh) document.querySelectorAll('#case .pane').forEach(p => { p.scrollTop = 0; });
    const opened = !dlg.open;
    if (opened) dlg.showModal();
    return opened;
  }
  // pointAt marks, for a file on the right, the lines and files on the left
  // it comes from, and for a line on the left, the files on the right that
  // come from it; with nothing, it marks none.
  function pointAt(rf, lf, line) {
    document.querySelectorAll('#case .hot').forEach(x => x.classList.remove('hot'));
    document.querySelectorAll('#case .panes').forEach(x => x.classList.toggle('pointing', rf !== null || lf !== null));
    if (!casePairs) return;
    const lpane = document.querySelector('#case [data-pane="l"]'), rpane = document.querySelector('#case [data-pane="r"]');
    if (rf !== null) {
      const box = rpane.querySelector(`[data-rf="${rf}"]`);
      if (box) box.classList.add('hot');
      let first = null;
      for (const s of casePairs.toL[rf] || []) {
        const lbox = lpane.querySelector(`[data-lf="${s.file}"]`);
        if (!lbox) continue;
        if (s.lines && s.lines.length) for (const [a, b] of s.lines) for (let n = a; n <= b; n++) { const el = lbox.querySelector(`.line[data-n="${n}"]`); if (el) { el.classList.add('hot'); first = first || el; } }
        else { lbox.classList.add('hot'); first = first || lbox; }
      }
      // The left pane alone scrolls to the first, as little as shows it:
      // where the panes stack and scroll as one, it doesn't scroll, so
      // the file under the pointer stays there.
      if (first) {
        const b = lpane.getBoundingClientRect(), f = first.getBoundingClientRect();
        if (f.top < b.top) lpane.scrollTop += f.top - b.top;
        else if (f.bottom > b.bottom) lpane.scrollTop += Math.min(f.bottom - b.bottom, f.top - b.top);
      }
      return;
    }
    if (lf !== null) {
      const lbox = lpane.querySelector(`[data-lf="${lf}"]`);
      if (lbox && line) { const el = lbox.querySelector(`.line[data-n="${line}"]`); if (el) el.classList.add('hot'); } else if (lbox) lbox.classList.add('hot');
      casePairs.toL.forEach((src, i) => {
        if (src.some(s => s.file === lf && (!line || !s.lines || !s.lines.length || s.lines.some(([a, b]) => a <= line && line <= b)))) {
          const box = rpane.querySelector(`[data-rf="${i}"]`);
          if (box) box.classList.add('hot');
        }
      });
    }
  }
  // moveHandle puts a handle at a stage of the path, keeping the left
  // handle before the right.
  function moveHandle(which, i) {
    const row = rows.get(S.sel[1]);
    const path = pathOf(row, S.sel[2]);
    const h = handles(path);
    if (which === 'l') h.l = Math.max(0, Math.min(i, h.r - 1));
    else h.r = Math.min(path.length - 1, Math.max(i, h.l + 1));
    S.l = path[h.l].id; S.r = path[h.r].id;
    renderCase();
    remember();
    const el = document.querySelector(`#case [data-handle="${which}"]`);
    if (el) el.focus({ preventScroll: true });
  }
  // openCase shows a case, by its address, in the modal, its handles at
  // the path's last two stages.
  function openCase(sel) {
    S.sel = sel; S.l = S.r = null;
    render();
    const td = document.querySelector('#matrix td.sel');
    if (td) scrollToEntry(td);
  }
  // closeCase closes the modal, and gives the focus to what stands for its
  // case in the matrix: its variant's name, its case's entry, or its input's
  // name, or else the matrix's first input's name, or, with none, its
  // first test's; and the matrix scrolls to it.
  function closeCase() {
    if (!S.sel) return;
    if (S.view === 'todo') {
      // In the to-do view, the focus goes to the case's line, where it has
      // one.
      const address = addressOf(S.sel);
      S.sel = null; S.l = S.r = null;
      render();
      // Else, as a case a link opened, to the first line, or with none,
      // to the view's switch.
      const lines = [...document.querySelectorAll('#todo button[data-todo]')];
      const back = lines.find(x => x.dataset.todo === address) || lines[0] || document.querySelector('[data-set="view"][data-v="todo"]');
      if (back) { back.focus({ preventScroll: true }); back.scrollIntoView({ block: 'nearest' }); }
      return;
    }
    const key = JSON.stringify(S.sel), input = JSON.stringify(['input', S.sel[0]]);
    const back = [...document.querySelectorAll('#matrix [data-open]')].find(x => x.dataset.open === key) ||
      document.querySelector('#matrix td.sel[tabindex]') ||
      [...document.querySelectorAll('#matrix [data-pop]')].find(x => x.dataset.pop === input) ||
      document.querySelector('#matrix th.rh button.name') || document.querySelector('#matrix button.name');
    const f = back ? focusOf(back) : null;
    S.sel = null; S.l = S.r = null;
    render();
    if (f) refocus(f);
    if (document.activeElement && document.activeElement.closest('#matrix')) scrollToEntry(document.activeElement);
  }

  function render() {
    const f = focusOf(document.activeElement);
    // A render replaces what an open popover is about, and the element it
    // is next to, so it closes, as a pointer's click outside it closes it;
    // a keyboard's click doesn't.
    const pop = document.getElementById('pop');
    if (pop.matches(':popover-open')) { pop.hidePopover(); S.pop = null; }
    // A variant align no longer offers, as one only the base has once the
    // view shows the state, is none.
    if (S.align && !alignOptions().some(o => o.k === S.align)) S.align = '';
    renderTop();
    renderControls();
    document.getElementById('app').dataset.view = S.view;
    if (S.view === 'todo') renderTodo();
    else { renderMatrix(); renderLegend(); }
    renderCase();
    remember();
    if (f && !document.getElementById('case').open) refocus(f);
  }
  // focusOf names the focused element by what it stands for, not by the
  // element, which a render replaces: its part of the page, its entry's
  // row and display test, and its data attributes.
  const ROOTS = '#top, #controls, #todo, #matrix, #legend, #case';
  const rowId = r => JSON.stringify([r.kind, r.g, r.input ? r.input.archive : null, r.v, r.p, r.gone ? r.gone.input : null]);
  const dtestId = c => JSON.stringify([c.fold ? '' : c.k, c.tv]);
  function focusOf(el) {
    const root = el && el.closest && el.closest(ROOTS);
    if (!root) return null;
    const attrs = [...el.attributes].filter(a => a.name.startsWith('data-') && a.name !== 'data-rc');
    const sel = attrs.length ? el.tagName.toLowerCase() + attrs.map(a => `[${a.name}="${CSS.escape(a.value)}"]`).join('') : null;
    const td = layout && root.id === 'matrix' ? el.closest('td[data-rc]') : null;
    if (td) {
      const [i, j] = td.dataset.rc.split(',').map(Number);
      return { root: root.id, row: rowId(layout.drows[i]), dtest: dtestId(layout.dtests[j]), sel: td === el ? null : sel };
    }
    return sel ? { root: root.id, sel } : null;
  }
  // refocus gives the focus back to what a render replaced. An entry whose
  // row the render removed gives it to the entry of its variant's row, or
  // its input's, and one whose display test it removed to its test's.
  function refocus(f) {
    let el = null;
    if (f.row) {
      const [, g, archive, v] = JSON.parse(f.row);
      const input = { archive };
      const ids = [f.row];
      if (v !== null) ids.push(rowId({ kind: 'variant', g, input, v, p: null }));
      ids.push(rowId({ kind: 'input', g, input, v: null, p: null }));
      const r = ids.map(id => layout.drows.find(x => x.kind !== 'group' && rowId(x) === id)).find(Boolean);
      const dtest = [f.dtest, dtestId({ k: JSON.parse(f.dtest)[0], tv: null })].map(id => layout.dtests.find(x => dtestId(x) === id)).find(Boolean);
      const td = r && dtest ? entryElement(r, dtest) : null;
      el = td && f.sel ? td.querySelector(f.sel) || td : td;
    } else el = document.getElementById(f.root).querySelector(f.sel);
    if (el && el !== document.activeElement) el.focus({ preventScroll: true });
  }

  // ---- what clicks do ----
  // selectsCase returns the case whose panel a click on a member's entry
  // shows, in row r, or null where it shows none: a member's that changed,
  // wherever it is, or that the panel opens. An entry of a lane is of its
  // lane's row, c.lr, where it has one.
  function selectsCase(row, c) {
    const r = c.lr || row;
    if (c.kind === 'member') return opens(c.m) || c.change ? c.v.input : null;
    if (c.kind === 'gmember') return c.input;
    if (c.kind === 'gone') return c.m ? r.gone.input : null;
    if (c.kind === 'lost' && r.v !== null) return r.input.variants[r.v].input;
    return null;
  }
  // laneCase returns the case a split entry's line of a lane, x, opens, in
  // row r, or null where it opens none: the case selectsCase gives, or, of a
  // total, the case oneCase gives of it alone, with the axes its hypercase
  // expands. So the line opens its lane's case as a click on the entry
  // would, were the lane the entry's only one.
  function laneCase(r, x) {
    const cs = selectsCase(r, x.c);
    if (cs !== null || x.c.kind !== 'total') return cs;
    const one = oneCase(r, [x], () => x.c.h.expands);
    return one && one.input;
  }
  // entryAxes are the axes the hypercases of an entry's display tests,
  // dtests, expand, in row r, each with its display test's key: the
  // input's variants and paths, and each test's variants.
  function entryAxes(r, dtests) {
    const keys = [...new Set(dtests.filter(d => !d.fold).map(d => d.k))];
    return keys.flatMap(k => [...expands.get(hkey(r.input.archive, k))].map(a => ({ a, k })));
  }
  // oneCase returns the case a click on an entry opens, of its lanes'
  // totals, totals, in row r, with its input and test, or null where it
  // opens none: none where a total changed; otherwise, where the panel opens
  // one member of theirs alone, its case, as the click switch allows it.
  // Under drill, that member is a case, or a variant the probe skipped, and
  // every other member stopped or made no variant; under expand, axes gives
  // the entry no axis to expand.
  function oneCase(r, totals, axes) {
    if (totals.some(x => x.c.change)) return null;
    const opening = totals.flatMap(x => x.c.h.members.map((m, i) => opens(m) ? { x, i } : null).filter(Boolean));
    if (opening.length !== 1) return null;
    const [o] = opening;
    const allows = S.click === 'drill'
      ? ['case', 'na'].includes(o.x.c.h.members[o.i].standing) && totals.every(x => x.c.h.members.every(m => !m || opens(m) || ['stopped', 'declined', 'missing', 'unrecorded'].includes(m.standing)))
      : !axes().length;
    return allows ? { input: r.input.variants[o.i].input, test: o.x.ld.test } : null;
  }
  // clickAction returns what a click on an entry does, or null where it
  // does nothing; dtests are the entry's display tests, more than one where
  // it merges entries of several tests. An entry it returns an action for takes
  // the keyboard's focus and shows a pointer. An entry drawn once acts as
  // its first lane's does, and a member's opens that lane's case; a split
  // one's lines each open their own lane's, so only a total's acts, on
  // its lanes.
  function clickAction(r, dtest, en, dtests) {
    if (!en.sides) return null;
    const archive = r.input.archive;
    // The entry's lanes' tests, in its display tests, that run on its row's
    // variant.
    const names = [...new Set(dtests.filter(d => !d.fold).flatMap(d => lanesAt(r, d).map(l => l.test)))];
    const drill = () => openPop(['drill', archive, ...names], entryElement(r, dtest));
    if (en.once) {
      const x = en.sides[0], cs = selectsCase(r, x.c);
      if (cs !== null) return () => openCase([archive, cs, x.ld.test]);
    }
    const sides = en.once ? en.sides.slice(0, 1) : en.sides.filter(x => ['total', 'gtotal', 'lost'].includes(x.c.kind));
    if (sides.some(x => x.c.kind === 'gtotal' || x.c.kind === 'lost')) return drill;
    const totals = sides.filter(x => x.c.kind === 'total');
    if (!totals.length) return null;
    // A click opens the one case oneCase gives, where it gives one.
    const one = oneCase(r, totals, () => entryAxes(r, dtests));
    if (one) return () => openCase([archive, one.input, one.test]);
    return manyAction(archive, totals, entryAxes(r, dtests), drill);
  }
  // laneAction returns what a link's click on a hypercase does, or null where
  // it does nothing, where the hypercase's lane's entry, x, is one of those of
  // row r's entry under display test dtest: what a click on the entry does,
  // were the lane its only one. It opens the case laneCase gives, which the
  // lane's line opens where the entry is split; otherwise a total lists its
  // hypercase's members alone, or opens or closes the axes the test's
  // hypercases expand, as a click on the entry does.
  function laneAction(r, dtest, x) {
    const archive = r.input.archive;
    const drill = () => openPop(['drill', archive, x.ld.test], entryElement(r, dtest));
    const cs = laneCase(r, x);
    if (cs !== null) return () => openCase([archive, cs, x.ld.test]);
    if (x.c.kind === 'gtotal' || x.c.kind === 'lost') return drill;
    return x.c.kind === 'total' ? manyAction(archive, [x], entryAxes(r, [dtest]), drill) : null;
  }
  // manyAction returns what a click on an entry of the input archive does where
  // it opens no one case of the entry's lanes' totals, totals, or null where it
  // does nothing; axes are the axes the entry's hypercases expand, and drill
  // lists their members.
  function manyAction(archive, totals, axes, drill) {
    // Under drill, it lists the hypercases' members, as it does where one
    // changed, to show the changes.
    if (S.click === 'drill') return drill;
    // Under expand, it opens or closes the axes the entry's hypercases
    // expand, those with more than one member, as the handles in the
    // headers do: the input's variants and paths, for every test, and each
    // test's variants, for every input. With no axis to expand, a
    // hypercase that changed lists its members, as the other switch does.
    const open = (a, k) => a === 't' ? S.to.has(k) : (a === 'v' ? S.vo : S.po).has(archive);
    if (!axes.length && totals.some(x => x.c.change)) return drill;
    if (!axes.length) return null;
    return () => {
      // It opens those axes, or, where they are all open, closes them.
      const shut = axes.every(x => open(x.a, x.k));
      for (const { a, k } of axes) {
        const set = { v: S.vo, p: S.po, t: S.to }[a], key = a === 't' ? k : archive;
        if (shut) set.delete(key); else set.add(key);
      }
      render();
    };
  }
  function entryElement(r, dtest) {
    if (!layout) return null;
    const i = layout.drows.indexOf(r), j = layout.dtests.indexOf(dtest);
    for (let a = i; a >= 0; a--) for (let b = j; b >= 0; b--) {
      const sp = layout.span[a] && layout.span[a][b];
      if (sp && a + sp.rs > i && b + sp.cs > j) return document.querySelector(`td[data-rc="${a},${b}"]`);
    }
    return null;
  }
  // flashStopped marks the morphism's entries in the rows a stopped entry
  // spans. A case's outcome names the morphism it stopped at by its name,
  // and the morphism is the one of that name in the language of the
  // case's test: the test of that name with a lane in one of the entry's
  // languages.
  function flashStopped(td, morphism) {
    const [i, j] = td.dataset.rc.split(',').map(Number);
    const sp = layout.span[i][j];
    document.querySelectorAll('td.flash').forEach(x => x.classList.remove('flash'));
    const langs = new Set(sp.dtests.filter(d => !d.fold).flatMap(d => d.lanes.map(l => l.lang)));
    const at = layout.dtests.filter(c => c.test === morphism && c.tv === null && !c.fold && !c.gone && c.lanes.some(l => langs.has(l.lang)));
    let first = null;
    sp.rows.forEach(r => at.forEach(dtest => {
      const el = entryElement(r, dtest);
      if (el) { el.classList.add('flash'); first = first || el; }
    }));
    if (first) scrollToEntry(first);
  }
  // scrollToEntry scrolls the matrix to an element of it. The row headers
  // and the test headers stick, so an entry under them is out of view,
  // though scrollIntoView counts it as in view.
  // A row header sticks at the left alone and a test header at the top
  // alone, so each is under the other's sticky part on that axis only.
  // The padding goes once used, so the browser's own scrolling of a
  // focused header doesn't count it hidden under itself.
  function scrollToEntry(el) {
    const pane = document.getElementById('matrix-pane'), box = pane.getBoundingClientRect();
    const rh = document.querySelector('#matrix th.rh'), head = document.querySelector('#matrix thead');
    pane.style.scrollPaddingLeft = (rh && !el.closest('th.rh') ? rh.getBoundingClientRect().right - box.left : 0) + 'px';
    pane.style.scrollPaddingTop = (head && !el.closest('thead') ? head.getBoundingClientRect().bottom - box.top : 0) + 'px';
    el.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    pane.style.scrollPaddingLeft = pane.style.scrollPaddingTop = '';
  }

  document.addEventListener('click', e => {
    if (e.target.closest('a')) return;
    const t = e.target;
    const set = t.closest('[data-set]');
    if (set) {
      S[set.dataset.set] = set.dataset.v;
      if (set.dataset.set === 'mode' && S.mode === 'align' && !S.align) {
        const o = alignOptions().find(x => x.v.kind === 'perturbation') || alignOptions()[0];
        if (o) S.align = o.k;
      }
      render();
      return;
    }
    // In the to-do view: a disclosure shows or hides an item's prose, or a
    // list's explanation; an entry of the index scrolls to its list; and a
    // case's line opens it.
    const tp = t.closest('[data-tp]');
    if (tp) { const k = tp.dataset.tp; if (S.tp.has(k)) S.tp.delete(k); else S.tp.add(k); renderTodo(); refocus({ root: 'todo', sel: `button[data-tp="${CSS.escape(k)}"]` }); return; }
    const tw = t.closest('[data-tw]');
    if (tw) { const k = tw.dataset.tw; if (S.tw.has(k)) S.tw.delete(k); else S.tw.add(k); renderTodo(); refocus({ root: 'todo', sel: `button[data-tw="${CSS.escape(k)}"]` }); return; }
    const tj = t.closest('[data-tj]');
    if (tj) { const el = document.getElementById('tl-' + tj.dataset.tj); if (el) el.scrollIntoView({ block: 'start' }); return; }
    const td0 = t.closest('#todo [data-todo]');
    if (td0) { const c = todoBy.get(td0.dataset.todo); if (c) openTodo(c); return; }
    const fo = t.closest('[data-fold]');
    if (fo) {
      if (fo.dataset.fold === 'uv') { const k = JSON.parse(fo.dataset.k); if (S.uv.has(k)) S.uv.delete(k); else S.uv.add(k); } else S[fo.dataset.fold] = !S[fo.dataset.fold];
      render();
      return;
    }
    const lv = t.closest('[data-level]');
    if (lv) {
      const set = S[lv.dataset.level], axis = { vo: 'v', po: 'p', to: 't' }[lv.dataset.level];
      set.clear();
      // It opens the axis of each input or test where it has more than
      // one member.
      if (lv.dataset.v === '1') for (const k of axis === 't' ? tests.map(x => x.k) : [...X.rows.flatMap(g => g.inputs.map(i => i.archive)), ...goneInputs.keys()]) if (expandable(axis, k)) set.add(k);
      render();
      return;
    }
    const a = t.closest('[data-act]');
    if (a) {
      const k = JSON.parse(a.dataset.k), set = S[a.dataset.act];
      if (set.has(k)) set.delete(k); else set.add(k);
      render();
      return;
    }
    const p = t.closest('[data-pop]');
    if (p) { openPop(JSON.parse(p.dataset.pop), p); return; }
    const o = t.closest('[data-open]');
    if (o) { document.getElementById('pop').hidePopover(); openCase(JSON.parse(o.dataset.open)); return; }
    if (t.closest('[data-close]')) { closeCase(); return; }
    // In the modal: a neighbour's button opens it; a slot of a handle's
    // track moves the handle there, and a stage's node moves the handle
    // nearer it, the left one where it is before the left handle, the
    // right one where it is after the right.
    const go = t.closest('[data-go]');
    if (go) { goTo(go.dataset.go); return; }
    if (t.closest('[data-handle]') || dragged) { dragged = false; return; }
    const slot = t.closest('[data-slot]');
    if (slot) { moveHandle(slot.dataset.slot, Number(slot.dataset.i)); return; }
    const node = t.closest('[data-node]');
    if (node) {
      const i = Number(node.dataset.node), path = pathOf(rows.get(S.sel[1]), S.sel[2]), h = handles(path);
      moveHandle(i < h.l || (i < h.r && i - h.l <= h.r - i) ? 'l' : 'r', i);
      return;
    }
    // A line of a left file pairs only where the pane has a right one.
    const ln = t.closest('#case [data-pane="l"] [data-lf] .line[data-n]');
    if (ln) {
      const at = ['l', Number(ln.closest('[data-lf]').dataset.lf), Number(ln.dataset.n)];
      pin = pin && pin.join() === at.join() ? null : at;
      pointAt(null, pin ? pin[1] : null, pin ? pin[2] : null);
      return;
    }
    const stopped = t.closest('[data-stopped]');
    if (stopped) { flashStopped(stopped.closest('td'), JSON.parse(stopped.dataset.stopped)); return; }
    const td = t.closest('td[data-rc]');
    if (td && layout) {
      const [i, j] = td.dataset.rc.split(',').map(Number);
      const f = clickAction(layout.drows[i], layout.dtests[j], layout.grid[i][j], layout.span[i][j].dtests);
      if (f) f();
    }
  });
  // An entry a click acts on takes the keyboard's focus, and Enter or Space
  // acts on it as a click does.
  document.addEventListener('keydown', e => {
    const td = e.target.closest && e.target.closest('td[data-rc]');
    if (!td || e.target !== td || (e.key !== 'Enter' && e.key !== ' ')) return;
    e.preventDefault();
    td.click();
  });
  document.addEventListener('input', e => {
    if (e.target.dataset.f === 'align') { S.align = e.target.value; render(); }
  });
  document.getElementById('pop').addEventListener('toggle', e => { if (e.newState === 'closed') { S.pop = null; remember(); } });
  // The modal closes on Escape, as a dialog does, and on a click outside
  // its box. A dialog's close event comes after the close, as a task of
  // its own, so one the page's own close sent can come after a click
  // that opened the next case, which it leaves open.
  const dlg = document.getElementById('case');
  dlg.addEventListener('close', () => { if (S.sel && !dlg.open) closeCase(); });
  dlg.addEventListener('click', e => {
    if (e.target !== dlg) return;
    const r = dlg.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) closeCase();
  });
  // In the modal, a focused handle moves with the arrow keys before and
  // after, and Home and End; anywhere else, the arrow keys open the
  // nearest case that way.
  document.addEventListener('keydown', e => {
    if (!dlg.open || !S.sel) return;
    const hd = e.target.closest && e.target.closest('[data-handle]');
    if (hd && ['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) {
      e.preventDefault();
      const path = pathOf(rows.get(S.sel[1]), S.sel[2]), at = handles(path)[hd.dataset.handle];
      moveHandle(hd.dataset.handle, e.key === 'Home' ? 0 : e.key === 'End' ? path.length - 1 : at + (e.key === 'ArrowLeft' ? -1 : 1));
      return;
    }
    // In a pane, the arrow keys scroll it.
    if (e.target.closest && e.target.closest('select, input, textarea, #case .pane')) return;
    const dir = { ArrowUp: 0, ArrowDown: 1, ArrowLeft: 2, ArrowRight: 3 }[e.key];
    if (dir === undefined || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    const to = nearest(S.sel)[dir];
    if (!to || !byAddress.has(to)) return;
    e.preventDefault();
    goTo(to);
  });
  // A handle drags along its track: it follows the pointer from slot to
  // slot, and lands where the pointer lets go.
  document.addEventListener('pointerdown', e => {
    const hd = e.target.closest && e.target.closest('#case [data-handle]');
    dragged = false;
    if (!hd || e.button !== 0) return;
    e.preventDefault();
    const which = hd.dataset.handle;
    const slots = [...document.querySelectorAll(`#case [data-slot="${which}"]`)];
    const from = Number(hd.closest('[data-slot]').dataset.i);
    let at = from;
    hd.setPointerCapture(e.pointerId);
    hd.classList.add('dragging');
    const move = ev => {
      const i = slots.findIndex(x => { const r = x.getBoundingClientRect(); return ev.clientX >= r.left && ev.clientX < r.right; });
      if (i < 0 || i === at) return;
      at = i;
      hd.style.transform = `translateX(${slots[i].getBoundingClientRect().left - slots[from].getBoundingClientRect().left}px)`;
    };
    const up = () => {
      hd.removeEventListener('pointermove', move); hd.removeEventListener('pointerup', up); hd.removeEventListener('pointercancel', up);
      dragged = at !== from;
      moveHandle(which, at);
    };
    hd.addEventListener('pointermove', move); hd.addEventListener('pointerup', up); hd.addEventListener('pointercancel', up);
  });
  // Pointing at a file on the right, or focusing it, marks the lines and
  // files on the left it comes from, until a click on a line on the left
  // pins that line's files on the right, and a second click unpins it.
  let pointed = null;
  const point = el => {
    if (pin) return;
    const rf = el && el.closest && el.closest('#case [data-rf]');
    const k = rf ? Number(rf.dataset.rf) : null;
    if (k === pointed) return;
    pointed = k;
    pointAt(k, null, null);
  };
  document.addEventListener('mouseover', e => point(e.target));
  document.addEventListener('focusin', e => { if (dlg.contains(e.target)) point(e.target); });
  // relate outlines the relations of the matrix's entry or test under the
  // pointer, or with the keyboard's focus. From an entry, that is the entries
  // of its cross-checks' tests in the entry's rows, and in the rows of its
  // relations' partners, the variants a built-in cross-check relates across
  // rows, and those tests' headers; from a test's header, the cross-check's
  // tests and every entry in a relation of the cross-check. A sign, or a
  // cross-check's line in a header, gives its own cross-check alone, and
  // anything else in the entry or header every cross-check of it. An entry is
  // outlined only for a relation whose sign it shows, in the color of the
  // relation's standing, as the sign is. The line tells the cross-checks of the
  // entry or header apart: solid for the first, dashed for the second, dotted
  // for the third, and so on around.
  const RELATED = ['lk-on', 'lk-on-agrees', 'lk-on-differs', 'lk-on-unpaired', 'lk-n1', 'lk-n2'];
  let relAt = null, relOne = null;
  const relate = el => {
    const at = el && el.closest ? el.closest('#matrix [data-lk]') : null;
    const one = at ? el.closest('[data-ci]') : null;
    if (at === relAt && one === relOne) return;
    relAt = at; relOne = one;
    document.querySelectorAll('#matrix .lk-on').forEach(x => x.classList.remove(...RELATED));
    if (!at) return;
    const mine = at.dataset.lk.split(' ');
    const cis = one && at.contains(one) ? one.dataset.ci.split(' ') : mine;
    const rowsOf = td => { const i = Number(td.dataset.rc.split(',')[0]); return [i, i + td.rowSpan]; };
    const relOf = (td, ci) => layout.rel.get(td.dataset.rc).find(r => String(r.ci) === ci);
    // The rows each of the entry's relations covers: its own, and its
    // partners'.
    const spans = at.tagName === 'TD' ? ci => [rowsOf(at), ...relOf(at, ci).partners.flatMap(p => layout.variantRows.get(p) || []).map(i => [i, i + 1])] : null;
    for (const x of document.querySelectorAll('#matrix [data-lk]')) {
      const of = x.dataset.lk.split(' ');
      const ci = cis.find(c => of.includes(c));
      if (ci === undefined) continue;
      const entry = x.tagName === 'TD';
      if (spans && entry) { const [a, b] = rowsOf(x); if (!spans(ci).some(([c, d]) => a < d && b > c)) continue; }
      const n = mine.indexOf(ci) % 3;
      x.classList.add('lk-on', ...(n ? ['lk-n' + n] : []));
      if (entry) x.classList.add('lk-on-' + relOf(x, ci).standing);
    }
  };
  document.addEventListener('mouseover', e => relate(e.target));
  document.addEventListener('focusin', e => relate(e.target));

  // The chips in a split entry's gutter are as wide as the widest of the
  // languages' chips, and no narrower than 40px.
  {
    const probe = document.createElement('div');
    probe.style.cssText = 'position: absolute; visibility: hidden';
    probe.innerHTML = [...new Set([...laneOf.values()].map(l => l.lang))].map(l => fw(l, 'lang')).join('');
    document.body.append(probe);
    const w = Math.max(40, ...[...probe.children].map(e => Math.ceil(e.getBoundingClientRect().width)));
    probe.remove();
    document.documentElement.style.setProperty('--lang-w', w + 'px');
  }
  render();
  // inputRow and displayTest are an input's row and the display test of a
  // language's test, an input or a test only the base has included, where
  // the matrix shows them.
  const inputRow = archive => layout.drows.find(x => (x.kind === 'input' || x.kind === 'goneinput') && x.input.archive === archive);
  const displayTest = test => layout.dtests.find(x => x.tv === null && !x.fold && x.lanes.some(l => l.test === test));
  // A link's click is on a hypercase's language's part of its entry in its
  // input's row, which align mode doesn't show, so there it clicks nothing.
  if (act && S.mode !== 'align' && S.view === 'matrix') {
    const [archive, test] = act.hypercase;
    // Given a base, a link's click on a hypercase of an input or a test
    // with no change opens its fold first.
    const ui = C && !inputRow(archive) && inputOrder.has(archive), ut = C && !displayTest(test) && laneOf.has(test) && testOrder.has(laneOf.get(test).k);
    if (ui) S.ui = true;
    if (ut) S.ut = true;
    if (ui || ut) render();
    const r = inputRow(archive), dtest = displayTest(test);
    const en = r && dtest ? layout.grid[layout.drows.indexOf(r)][layout.dtests.indexOf(dtest)] : null;
    const x = en && en.sides && en.sides.find(y => y.ld.test === test);
    const f = x && laneAction(r, dtest, x);
    if (f) f();
  }
  if (S.pop) {
    const key = JSON.stringify(S.pop);
    let anchor = [...document.querySelectorAll('[data-pop]')].find(x => x.dataset.pop === key);
    if (!anchor && S.pop[0] === 'drill') {
      const r = inputRow(S.pop[1]);
      const dtest = displayTest(S.pop[2]);
      anchor = r && dtest ? entryElement(r, dtest) : null;
    }
    openPop(S.pop, anchor);
    if (!document.getElementById('pop').matches(':popover-open')) { S.pop = null; remember(); }
  }
})();
