'use strict';
// hypercase view: renders the model in the script element #model, and the
// files of its cases, highlighted when the page was written, in #files.
// The matrix has a row for each input and a column for each test; each
// input's axes, its variants and its paths, expand into rows, and each
// test's variants into columns. The side pane shows one case's files.
// Nothing is fetched.
(function () {
  const M = JSON.parse(document.getElementById('model').textContent);
  const F = JSON.parse(document.getElementById('files').textContent);
  const X = M.matrix;
  const C = M.changes || null;

  // ---- helpers ----
  const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
  const esc = s => String(s).replace(/[&<>"']/g, c => ESC[c]);
  const text = t => (t || []).map(seg => /^https?:\/\//i.test(seg.url || '')
    ? `<a href="${esc(seg.url)}" target="_blank" rel="noopener">${esc(seg.text)}</a>`
    : esc(seg.text)).join('');
  const plain = t => (t || []).map(seg => seg.text).join('');
  // shortType names a type node: a raw input view by its corpus, and a Go
  // type with each package path in it cut to its last element, but where
  // two of the named types the model's types spell with their paths would
  // then read alike: each of those keeps the fewest last elements of its
  // path that tell it from the others. A registry spells a named type by
  // its package's path, as time.Time or example.com/sheet.Graph, behind
  // any pointers and slices and in a generic type's arguments, where a
  // dot in the path's last element is escaped as %2e; and spells a map's,
  // an array's, a channel's or a function's types by their packages'
  // names alone, which stay as they are.
  const NAMED = /(?:[\p{L}\p{N}_.~%+-]+\/)*[\p{L}\p{N}_.~%+-]*\.[\p{L}_][\p{L}\p{Nd}_]*/gu; // a named type and what qualifies it
  // namedIn returns a type's named types, each with whether it is spelled
  // by its package's path.
  const namedIn = t => {
    const out = [];
    const open = []; // the brackets open where the scan is: true for a generic type's arguments
    let at = 0;
    for (const m of t.matchAll(NAMED)) {
      for (let i = at; i < m.index; i++) { if (t[i] === '[') open.push(false); else if (t[i] === ']') open.pop(); }
      const path = /^(?:\*|\[\])*$/.test(t.slice(0, m.index)) || open.includes(true);
      out.push({ q: path ? m[0].replace(/%2e/gi, '.') : m[0], start: m.index, end: m.index + m[0].length, path });
      at = m.index + m[0].length;
      if (t[at] === '[') { open.push(true); at++; }
    }
    return out;
  };
  const cutTo = (q, k) => { const e = q.split('/'); return e.slice(Math.max(0, e.length - 1 - k)).join('/'); };
  const shortOf = new Map(); // a named type → its short name
  const alike = new Map(); // a named type cut to its name → the named types it names
  for (const t of X.order) {
    if (t.startsWith('raw:')) continue;
    for (const { q, path } of namedIn(t)) {
      if (!path) continue;
      const c = cutTo(q, 0);
      if (!alike.has(c)) alike.set(c, new Set());
      alike.get(c).add(q);
    }
  }
  for (const set of alike.values()) {
    const qs = [...set];
    for (const q of qs) {
      const others = qs.filter(o => o !== q);
      let k = 0;
      while (cutTo(q, k) !== q && others.some(o => cutTo(o, k) === cutTo(q, k))) k++;
      shortOf.set(q, cutTo(q, k));
    }
  }
  const shortType = t => {
    if (!t) return 'no type';
    if (t.startsWith('raw:')) return `raw input of ${t.slice(4)}`;
    let out = '', at = 0;
    for (const n of namedIn(t)) {
      out += t.slice(at, n.start) + (n.path ? shortOf.get(n.q) || cutTo(n.q, 0) : n.q);
      at = n.end;
    }
    return out + t.slice(at);
  };
  const plural = (n, one, many) => `${n} ${n === 1 ? one : (many || one + 's')}`;
  const data = (name, v) => `data-${name}="${esc(JSON.stringify(v))}"`;
  const dl = pairs => '<dl>' + pairs.filter(p => p).map(([k, v]) => `<dt>${esc(k)}</dt><dd>${v}</dd>`).join('') + '</dl>';
  const pathText = lifts => lifts.length ? 'via ' + [...lifts].reverse().map(esc).join(' → ') : 'direct';

  // ---- indexes ----
  const cols = new Map(M.columns.map(c => [c.name, c]));
  const rows = new Map(); // case → row
  for (const c of M.corpora) for (const r of c.rows) rows.set(r.case, r);
  const corpora = new Map(M.corpora.map(c => [c.name, c]));
  const testAt = new Map(X.tests.map((t, i) => [t, i]));
  const tests = []; // every test, with its column group
  X.columns.forEach((g, gi) => g.tests.forEach(t => tests.push({ g: gi, t })));
  const inputs = new Map(); // archive → {g, input}
  X.rows.forEach((g, gi) => g.inputs.forEach(i => inputs.set(i.archive, { g: gi, input: i })));
  const sections = new Map(M.archives.map(a => [a.path, new Map(a.sections.map(s => [s.name, s]))]));
  const cellOf = (c, test) => { const r = rows.get(c); return r ? r.cells.find(x => x.column === test) : undefined; };
  const hkey = (archive, test) => archive + '\u0000' + test;
  const changes = new Map();
  const memberChanges = new Map(); // archive, test, case → member change
  if (C) for (const h of C.hypercases) {
    changes.set(hkey(h.archive, h.test), h);
    for (const m of h.members) memberChanges.set(hkey(h.archive, h.test) + '\u0000' + m.case, m);
  }
  const gone = new Map(); // archive → variants only the base has
  if (C) for (const v of C.gone) { if (!gone.has(v.archive)) gone.set(v.archive, []); gone.get(v.archive).push(v); }
  const KIND = { base: 'base', variant: 'hand-written variant', transform: 'perturbation' };
  const KIND_SHORT = { base: 'base', variant: 'hand-written', transform: 'perturbation' };
  // variantLabel names a variant by its kind and its name, since a
  // hand-written variant and a perturbation can share a name; variantName
  // by its name alone, beside its kind.
  const variantLabel = v => v.kind === 'base' ? 'base' : `${KIND_SHORT[v.kind] || v.kind} ${v.name}`;
  const variantName = v => v.kind === 'base' ? 'base' : v.name;
  const alignKey = v => v.kind === 'base' ? 'base' : v.kind + '/' + v.name;
  // made reports whether a variant exists: not a perturbation that
  // declined the base, whose variant is missing, or that has no variant
  // and no recorded decline.
  const made = v => !v.declined && !v.missing && !v.unrecorded;
  // opens reports whether the panel shows a member's cell, as the model
  // says: a case's, one the test's probe skipped, or a stopped one's that a
  // gaps line marks or that holds files.
  const opens = m => !!m.opens;
  // declared reports whether one registry alone declares a test, so its
  // cases have expectations.
  const declared = test => { const c = cols.get(test); return !!c && !!c.kind && !c.conflict; };
  // inputLabel names an input: by its archive's name, and its corpus too
  // where its row group holds more than one corpus, whose names can repeat.
  const inputLabel = input => X.rows[inputs.get(input.archive).g].corpora.length > 1 ? `${input.corpus}/${input.name}` : input.name;
  // declinedText is a perturbation's reason for declining the base.
  const declinedText = reason => reason ? `<span class="why">${esc(reason)}</span>` : '<span class="why muted">its declined section gives no reason</span>';
  // noVariantN counts an input's, or an option's, perturbations that made
  // no variant, by why.
  const noVariantN = (declined, missing, unrecorded) => [declined && `${declined} declined`, missing && `${missing} missing`, unrecorded && `${unrecorded} without a variant`].filter(Boolean).join(', ');
  // pathExtent is the extent of a row group's path axis: the most paths
  // any column group has from it, the number of path rows under each
  // variant; 0 where no registry records paths, before format 7.
  const pathExtent = g => Math.max(0, ...X.rows[g].reach.map(r => (r.paths || []).length));
  const sameLifts = (a, b) => a.length === b.length && a.every((x, i) => x === b[i]);
  const reached = (g, ci) => X.rows[g].reach[ci];

  // ---- state, kept in the location's hash ----
  const S = { view: 'state', mode: 'expand', click: 'all', vo: new Set(), po: new Set(), to: new Set(), ho: new Map(), align: '', sel: null, pop: null };
  let act = null; // a click the hash asks the page to make once, as it loads
  try {
    const h = JSON.parse(decodeURIComponent(location.hash.slice(1)) || 'null');
    if (h) {
      if (h.view === 'state' || (h.view === 'changes' && C)) S.view = h.view;
      if (h.mode === 'expand' || h.mode === 'align') S.mode = h.mode;
      if (['all', 'multi', 'drill'].includes(h.click)) S.click = h.click;
      for (const k of ['vo', 'po', 'to']) if (Array.isArray(h[k])) S[k] = new Set(h[k]);
      if (Array.isArray(h.ho)) for (const x of h.ho) if (Array.isArray(x) && x.length === 3) S.ho.set(hkey(x[0], x[1]), String(x[2]));
      if (typeof h.align === 'string') S.align = h.align;
      if (Array.isArray(h.sel)) S.sel = h.sel;
      if (Array.isArray(h.pop)) S.pop = h.pop;
      if (h.act && Array.isArray(h.act.cell)) act = h.act;
    }
  } catch (e) { /* a hash this page didn't write */ }
  // isShown reports whether a selection names what the panel shows: an
  // input's variant that is a member of a test's hypercase whose cell the
  // panel shows, or, with no test, a variant that exists.
  const isShown = sel => {
    const f = Array.isArray(sel) && sel.length === 3 && inputs.get(sel[0]);
    const vi = f ? f.input.variants.findIndex(v => v.case === sel[1]) : -1;
    if (vi < 0) return false;
    if (sel[2] === '') return made(f.input.variants[vi]);
    if (!testAt.has(sel[2])) return false;
    return opens(f.input.hypercases[testAt.get(sel[2])].members[vi]) && !!cellOf(sel[1], sel[2]);
  };
  if (!isShown(S.sel)) S.sel = null;
  const remember = () => {
    const h = { view: S.view, mode: S.mode, click: S.click, vo: [...S.vo], po: [...S.po], to: [...S.to], ho: [...S.ho].map(([k, o]) => [...k.split('\u0000'), o]), align: S.align, sel: S.sel, pop: S.pop };
    try { history.replaceState(null, '', '#' + encodeURIComponent(JSON.stringify(h))); } catch (e) { /* history this page can't write */ }
  };

  // ---- the page's header: the revision and its overview ----
  function renderTop() {
    const commit = r => r.commit ? ` <code>${esc(r.commit.slice(0, 12))}</code>` : '';
    let nInputs = 0, hc = 0, withCases = 0, cases = 0, na = 0, unmet = 0, frozen = 0;
    for (const g of X.rows) for (const i of g.inputs) {
      nInputs++;
      for (const h of i.hypercases) {
        if (h.unreached) continue;
        hc++; cases += h.cases; na += h.na;
        if (h.cases) withCases++;
        unmet += h.unmet; frozen += h.frozen;
      }
    }
    let since = '';
    if (C) {
      let a = 0, d = 0, g = 0;
      for (const h of C.hypercases) { const t = tally(h); a += t.add; d += t.del; g += t.chg; }
      since = `<span class="stat">since ${esc(C.base.name)}${commit(C.base)}: ${plural(C.hypercases.length, 'hypercase')} changed, <b class="add">+${a}</b> <b class="del">−${d}</b> <b class="chg">~${g}</b> cases</span>`;
    }
    document.getElementById('top').innerHTML =
      `<h1>hypercase view</h1><span>${esc(M.rev.name)}${commit(M.rev)}</span>` +
      `<span class="muted">corpus root <code>${esc(M.root)}</code> · registry format ${M.format}</span>` +
      `<span class="stat">${plural(nInputs, 'input')} × ${plural(X.tests.length, 'test')}: ${plural(hc, 'hypercase')}, ${withCases} with cases · ${plural(cases, 'case')}${na ? ` · ${na} n/a` : ''}` +
      ` · ${unmet ? `<b class="bad">${unmet} unmet</b>` : '0 unmet'} · ${frozen} frozen</span>` + since +
      (M.problems.length ? `<button class="link" ${data('pop', ['problems'])}>${plural(M.problems.length, 'problem')}</button>` : '');
  }

  // ---- the controls: modes, what a click does, and the level controls ----
  function seg(name, value, options) {
    return `<span class="toggle">${options.map(([v, label, title]) =>
      `<button class="${v === value ? 'on' : ''}" data-set="${esc(name)}" data-v="${esc(v)}"${title ? ` title="${esc(title)}"` : ''}>${label}</button>`).join('')}</span>`;
  }
  // alignOptions are the variants align can show, with how many inputs
  // have each and how; under the changes view, the variants only the base
  // has among them.
  function alignOptions() {
    const opts = new Map();
    const opt = v => {
      const k = alignKey(v);
      if (!opts.has(k)) opts.set(k, { k, v, made: 0, declined: 0, missing: 0, unrecorded: 0, gone: 0 });
      return opts.get(k);
    };
    for (const g of X.rows) for (const i of g.inputs) for (const v of i.variants) {
      const o = opt(v);
      if (v.declined) o.declined++; else if (v.missing) o.missing++; else if (v.unrecorded) o.unrecorded++; else o.made++;
    }
    if (C && S.view === 'changes') for (const gv of C.gone) opt(gv).gone++;
    const order = { base: 0, variant: 1, transform: 2 };
    return [...opts.values()].sort((a, b) => order[a.v.kind] - order[b.v.kind] || (a.k < b.k ? -1 : 1));
  }
  function renderControls() {
    let html = '';
    if (C) html += `<span class="ctl">show ${seg('view', S.view, [['state', 'state'], ['changes', `changes since ${esc(C.base.name)}`]])}</span>`;
    html += `<span class="ctl">rows ${seg('mode', S.mode, [['expand', 'expand inputs'], ['align', 'align a variant']])}</span>`;
    if (S.mode === 'align') {
      html += `<label>variant <select data-f="align"><option value="">pick one</option>` + alignOptions().map(o =>
        `<option value="${esc(o.k)}"${o.k === S.align ? ' selected' : ''}>${esc(o.v.kind === 'base' ? 'base' : `${KIND[o.v.kind]} ${o.v.name}`)} (${o.made}${o.declined || o.missing || o.unrecorded ? `, ${noVariantN(o.declined, o.missing, o.unrecorded)}` : ''}${o.gone ? `, ${o.gone} only ${esc(C.base.name)}` : ''})</option>`).join('') + '</select></label>';
    } else {
      html += `<span class="ctl">a click on a cell ${seg('click', S.click, [
        ['all', '(i) expands all its axes', 'Expands every axis of the hypercase: the input’s variants and paths, the test’s variants.'],
        ['multi', '(ii) expands axes with more than one member', 'Expands only the hypercase’s axes that have more than one member.'],
        ['drill', '(iii) drills through to its cases', 'As a pivot table does: headers expand, and a click on a cell lists its cases.'],
      ])}</span>`;
      const level = (axis, label) => `<span class="level">${label} <button data-level="${axis}" data-v="1">expand all</button><button data-level="${axis}" data-v="0">collapse all</button></span>`;
      html += level('vo', 'variants') + level('po', 'paths') + level('to', 'test variants');
    }
    document.getElementById('controls').innerHTML = html;
  }

  // ---- the layout: the columns and rows the matrix shows ----
  // openAxes returns the axes open for one hypercase: those its input's
  // or its test's header opens, and those a click on the hypercase opened
  // for it alone.
  function openAxes(archive, test) {
    const o = S.ho.get(hkey(archive, test)) || '';
    return { v: S.vo.has(archive) || o.includes('v'), p: S.po.has(archive) || o.includes('p'), t: S.to.has(test) || o.includes('t') };
  }
  // ofAxis reports whether a hypercase's key is of an input's axis, its
  // variants or paths, or of a test's, its variants.
  const ofAxis = (hk, axis, k) => axis === 't' ? hk.endsWith('\u0000' + k) : hk.startsWith(k + '\u0000');
  // axisShown reports whether some hypercase opens an axis of an input or
  // a test, so its rows or columns show.
  function axisShown(axis, k) {
    if ({ v: S.vo, p: S.po, t: S.to }[axis].has(k)) return true;
    for (const [hk, o] of S.ho) if (o.includes(axis) && ofAxis(hk, axis, k)) return true;
    return false;
  }
  // closeAxis closes an axis of an input or a test where clicks opened it
  // for one hypercase, or, with no k, every one's.
  function closeAxis(axis, k) {
    for (const [hk, o] of [...S.ho]) {
      if (!o.includes(axis) || (k !== undefined && !ofAxis(hk, axis, k))) continue;
      const n = o.replace(axis, '');
      if (n) S.ho.set(hk, n); else S.ho.delete(hk);
    }
  }
  // A column is a test, or, where a hypercase opens its variant axis, its
  // total and each of its variants.
  function displayColumns() {
    const out = [];
    for (const { g, t } of tests) {
      if (axisShown('t', t.name)) {
        out.push({ g, test: t.name, tv: null, total: true });
        t.variants.forEach((v, vi) => out.push({ g, test: t.name, tv: vi }));
      } else out.push({ g, test: t.name, tv: null });
    }
    return out;
  }
  // A row is a row group's header; an input, which is the total of its
  // variants where they are open; a variant; a path; a variant only the
  // base has; or, in alignment, one variant of an input.
  function displayRows() {
    const out = [];
    X.rows.forEach((g, gi) => {
      out.push({ kind: 'group', g: gi });
      for (const input of g.inputs) {
        if (S.mode === 'align') {
          const vi = input.variants.findIndex(v => alignKey(v) === S.align);
          if (vi >= 0) out.push({ kind: 'variant', g: gi, input, v: vi, p: null, aligned: true });
          else if (C && S.view === 'changes') {
            const gv = (gone.get(input.archive) || []).find(x => alignKey(x) === S.align);
            if (gv) out.push({ kind: 'gone', g: gi, input, gone: gv, aligned: true });
          }
          continue;
        }
        const np = pathExtent(gi);
        const vOpen = axisShown('v', input.archive), pOpen = np > 0 && axisShown('p', input.archive);
        out.push({ kind: 'input', g: gi, input, v: null, p: null, total: vOpen || pOpen, vOpen, pOpen });
        if (vOpen) {
          input.variants.forEach((v, vi) => {
            out.push({ kind: 'variant', g: gi, input, v: vi, p: null, total: pOpen && made(v) });
            if (pOpen && made(v)) for (let p = 0; p < np; p++) out.push({ kind: 'path', g: gi, input, v: vi, p, np });
          });
          if (C && S.view === 'changes') for (const gv of gone.get(input.archive) || []) out.push({ kind: 'gone', g: gi, input, gone: gv });
        } else if (pOpen) {
          for (let p = 0; p < np; p++) out.push({ kind: 'path', g: gi, input, v: null, p, np });
        }
      }
    });
    return out;
  }

  // ---- what a cell holds ----
  // tally counts a hypercase's changes: cases added, removed and changed.
  function tally(hc) {
    const t = { add: 0, del: 0, chg: 0, other: 0 };
    for (const m of hc.members) {
      if (m.to === 'case' && m.from !== 'case') t.add++;
      else if (m.from === 'case' && m.to !== 'case') t.del++;
      else if (m.from === 'case' && m.to === 'case') t.chg++;
      else t.other++;
    }
    return t;
  }
  // cellFor returns what one row shows under one column. Where rows or
  // columns show for another hypercase's open axis, one whose axis is
  // closed shows as one cell over them: each of its cells there holds what
  // the row or column it folds into holds, keyed so the merge rule makes
  // them one. sub marks a total of an axis the hypercase opens.
  function cellFor(row, col) {
    const input = row.input;
    const ax = openAxes(input.archive, col.test);
    let r = row;
    if (!row.aligned) {
      if (r.kind === 'path' && !ax.p) r = r.v === null ? { kind: 'input', g: r.g, input, v: null, p: null } : { kind: 'variant', g: r.g, input, v: r.v, p: null };
      if (r.kind !== 'input' && !ax.v) r = { kind: 'input', g: r.g, input, v: null, p: null };
    }
    const k = (col.total || col.tv !== null) && !ax.t ? { g: col.g, test: col.test, tv: null } : col;
    const c = cellAt(r, k);
    if (!c.key) c.key = ['fold', input.archive, col.test, r.kind, r.v, r.p, k.tv, !!k.total].join('\u0000');
    c.sub = (k === col && col.total && ax.t) || (r === row && ((row.kind === 'input' && ((row.vOpen && ax.v) || (row.pOpen && ax.p))) || (row.kind === 'variant' && row.total && ax.p)));
    return c;
  }
  // cellAt returns what one row holds under one column: a hypercase's
  // total, one member, or why it holds nothing, with its merge key.
  function cellAt(row, col) {
    const input = row.input;
    const h = input.hypercases[testAt.get(col.test)];
    if (row.kind === 'gone') {
      const m = memberChanges.get(hkey(input.archive, col.test) + '\u0000' + row.gone.case);
      if (h.unreached && !m) return { kind: 'unreached', h, key: h.key };
      return { kind: 'gone', h, m, key: '' };
    }
    if (h.unreached) {
      // A hypercase the head doesn't reach, whose cases the base had, is
      // where those cases went.
      const hk = hkey(input.archive, col.test);
      const ch = C && S.view === 'changes' && (row.v === null ? changes.get(hk) : memberChanges.get(hk + '\u0000' + input.variants[row.v].case));
      // It shows as one with its own path rows.
      if (ch) return { kind: 'lost', h, change: ch, key: ['lost', input.archive, row.v, col.test, col.tv].join('\u0000') };
      return { kind: 'unreached', h, key: h.key };
    }
    if (row.kind === 'path') {
      // A path row stands, in each column group, for the group's path at
      // its place; where the group has fewer paths, the rows from its last
      // path on show as one cell. A path of another corpus of the type is
      // none of this input's.
      const reach = reached(row.g, col.g);
      const n = (reach.paths || []).length;
      const q = Math.min(row.p, Math.max(n, 1) - 1);
      const lifts = n ? reach.paths[q] : null;
      let c;
      // A hypercase with no path known from its corpus, as one a cell of a
      // test that doesn't run over the corpus reaches, holds its cases in
      // each path row.
      if (lifts && h.paths && h.paths.length && !h.paths.some(p => sameLifts(p.lifts, lifts))) {
        // other: another test of the group takes the path from this input.
        const other = X.columns[col.g].tests.some(t => (input.hypercases[testAt.get(t.name)].paths || []).some(p => sameLifts(p.lifts, lifts)));
        c = { kind: 'nottaken', h, lifts, other, key: ['nottaken', input.archive, row.v, q, col.g, other].join('\u0000') };
      } else c = held(row, col, h);
      // A cell with a key of its own merges by it, with the rows above
      // too; one without, a case's or a total's, merges only with its own
      // path's rows, or, where no path from its corpus is known, with
      // every path row.
      if (!c.key && h.paths && !h.paths.length) c.key = ['nopath', input.archive, row.v, col.test, col.tv].join('\u0000');
      else if (!c.key && n < row.np && row.p >= Math.max(n, 1) - 1) c.key = ['paths', input.archive, row.v, col.g, q, col.test, col.tv].join('\u0000');
      return c;
    }
    return held(row, col, h);
  }
  // held returns what an input's or a variant's row holds under a column.
  function held(row, col, h) {
    const input = row.input;
    if (row.v !== null) {
      const v = input.variants[row.v];
      const m = h.members[row.v];
      const c = { kind: 'member', h, v, m, key: m.key || '' };
      if (C && S.view === 'changes') {
        c.change = memberChanges.get(hkey(input.archive, col.test) + '\u0000' + v.case);
        if (c.change) c.key = '';
      }
      return c;
    }
    const c = { kind: 'total', h, key: h.key || '' };
    if (C && S.view === 'changes') {
      c.change = changes.get(hkey(input.archive, col.test));
      if (c.change) c.key = '';
    }
    return c;
  }
  // why says, in words, why a merged cell holds nothing: its standing and
  // its reason, and, for a type it can't reach, the types its columns take.
  function why(c, span) {
    const h = c.h;
    if (c.kind === 'unreached') {
      const g = X.rows[span.row.g];
      const types = [...new Set(span.cols.map(col => X.columns[col.g].type))].map(shortType);
      if (h.unreached === 'type') return `unreached: no chain of lifts goes from ${esc(shortType(g.type))} to ${types.map(t => `<code>${esc(t)}</code>`).join(', ')}`;
      return `unreached: ${new Set(span.cols.map(col => col.test)).size === 1 ? 'this test doesn’t' : 'these tests don’t'} run over ${esc(span.row.input.corpus)}`;
    }
    const m = c.kind === 'member' ? c.m : firstMember(c);
    if (!m) return '';
    switch (m.standing) {
      case 'stopped': return `lifting stopped at <button class="link" ${data('stopped', m.reason)}>${esc(m.reason)}</button>`;
      case 'na': return `n/a <span class="why">${esc(m.reason)}</span>`;
      case 'declined': return `declined: ${declinedText(m.reason)}`;
      case 'missing': case 'unrecorded': return noVariantWhy(m.standing, span.row.input.corpus, c.v.name);
      case 'nooutcome': {
        const v = c.kind === 'member' ? c.v : c.row.input.variants[c.h.members.indexOf(m)];
        return 'no outcome' + (m.reason ? `: known gap <span class="why">${text(cellOf(v.case, span.cols[0].test).gap)}</span>` : '');
      }
    }
    return '';
  }
  function firstMember(c) {
    return c.h.members.find((m, i) => made(c.row.input.variants[i]));
  }
  // noVariantWhy says what a perturbation that made no variant, and whose
  // decline the archive doesn't record, is: missing, or of a decline no
  // archive records, as for one whose owner's registry is from before
  // format 10.
  function noVariantWhy(standing, corpus, name) {
    if (standing === 'missing') return 'missing: <span class="why muted">the archive holds neither its variant nor a declined section; an update makes one</span>';
    const tr = ((corpora.get(corpus) || {}).transforms || []).find(x => x.name === name);
    return 'no variant: <span class="why muted">' + (tr && tr.owner
      ? `no archive records whether it declined the base: the registry of <code>${esc(tr.owner)}</code>, which owns it, is from before format 10`
      : 'no package owns it, so no archive records whether it declined the base') + '</span>';
  }
  const SHORT = { accepted: 'accepted', rejected: 'rejected', panicked: 'panicked', unknown: '?' };
  // caseBody is a cell's mark and its outcome: its state, its codes and
  // its detail, which a matrix cell shortens. A cell that ran nothing has
  // no case, so no mark.
  function caseBody(cell, short, ran) {
    let mark = 'met';
    if (!ran) mark = 'nocase';
    else if (cell.frozen) mark = 'frozen';
    else if (cell.unmet || cell.state === 'panicked') mark = 'unmet';
    else if (cell.state === 'unknown' || !declared(cell.column)) mark = 'unknown';
    const codes = (cell.codes || []).join(' ');
    // As its outcome file spells it, a rejected outcome's detail follows a
    // semicolon, so it reads apart from a code.
    const sep = cell.state === 'rejected' ? ';' : '';
    const detail = cell.detail ? (short ? `${sep} <span class="det" title="${esc(cell.detail)}">${esc(cell.detail)}</span>` : sep + ' ' + esc(cell.detail)) : '';
    return { mark, html: `<span class="dot"></span><code class="o s-${esc(cell.state)}">${esc(SHORT[cell.state] || cell.state)}${codes ? ' ' + esc(codes) : ''}${detail}</code>` };
  }
  // cellTitle names what a cell spans: its inputs, their variants, and its
  // tests.
  function cellTitle(span, c) {
    const list = (xs, one) => xs.length === 1 ? xs[0] : `${plural(xs.length, one)} (${xs.join(', ')})`;
    const ins = [...new Map(span.rows.map(r => [r.input.archive, inputLabel(r.input)])).values()];
    const vs = [...new Set(span.rows.map(r => r.kind === 'gone' ? variantLabel(r.gone) : r.v !== null ? variantLabel(r.input.variants[r.v]) : null).filter(x => x !== null))];
    const ts = [...new Set(span.cols.map(col => col.test))];
    let t = `${list(ins, 'input')}${vs.length ? ' · ' + list(vs, 'variant') : ''} × ${list(ts, 'test')}`;
    if (ins.length === 1 && ts.length === 1 && c.h.paths && c.h.paths.length) t += ` (${c.h.paths.map(p => pathText(p.lifts)).join('; ')})`;
    return t;
  }
  // cellHTML returns a cell's class and body, and its title.
  function cellHTML(row, col, c, span) {
    const title = cellTitle(span, c);
    switch (c.kind) {
      case 'unreached': return { cls: 'u', body: `<span class="whytext">${why(c, span)}</span>`, title };
      case 'nottaken': return c.other
        ? { cls: 'abs st-nottaken', body: `${pathText(c.lifts)}: another test’s path`, title: title + ': another test of the group takes this path from the input' }
        : { cls: 'abs st-nottaken', body: `${pathText(c.lifts)}: not a path of ${esc(row.input.corpus)}`, title: title + ': no test of the group takes this path from the input; a test takes it from another corpus of the type' };
      case 'lost': {
        const m = c.change;
        const body = row.v === null
          ? `${tally(m).del ? `<span class="del">−${tally(m).del}</span> ` : ''}<span class="muted">unreached now</span>`
          : `${changeBadge(m)}<span class="muted">${fromHTML(m)}</span>`;
        return { cls: 'gone changed', body, title: title + `: ${C.base.name} reached this test from the input, and this revision doesn’t` };
      }
      case 'gone': {
        const m = c.m;
        if (!m) return { cls: 'gone', body: '', title };
        const none = ['declined', 'missing', 'unrecorded'].includes(m.from);
        return { cls: 'gone', body: `${changeBadge(m)}<span class="muted">${fromHTML(m)}</span>`, title: title + ': only ' + C.base.name + (none ? ' has this perturbation, which made no variant there' : ' has this variant') };
      }
      case 'member': {
        const m = c.m;
        let body, cls;
        if (m.standing === 'case') {
          const cell = cellOf(c.v.case, col.test);
          const b = caseBody(cell, true, true);
          body = b.html; cls = `case m-${b.mark}`;
        } else {
          body = why(c, span); cls = `abs st-${m.standing}`;
        }
        if (c.change) { body = changeBadge(c.change) + body; cls += ' changed'; }
        else if (C && S.view === 'changes') { body = `<span class="cb">${body}</span>`; cls += ' dim'; }
        return { cls, body, title };
      }
      case 'total': {
        const h = c.h;
        let body, cls;
        if (h.cases) {
          body = `<span class="dot"></span><span class="n">${h.cases}</span>${h.na ? `<span class="nac">· ${h.na} n/a</span>` : ''}`;
          cls = `agg m-${h.mark}`;
        } else if (h.standing) {
          // Its variants that exist hold no case for one reason, which it
          // gives; it shows apart where the page opens them.
          body = why({ ...c, row }, span); cls = `abs st-${h.standing}`;
        } else {
          const n = {};
          h.members.forEach((m, i) => { if (made(row.input.variants[i])) n[m.standing] = (n[m.standing] || 0) + 1; });
          body = `<span class="muted">no case:</span><span class="nac">${Object.entries(n).map(([s, k]) => `${k} ${esc(standText(s))}`).join(' · ')}</span>`;
          cls = 'agg none';
        }
        if (c.change) {
          const t = tally(c.change);
          const parts = [];
          if (t.add) parts.push(`<span class="add">+${t.add}</span>`);
          if (t.del) parts.push(`<span class="del">−${t.del}</span>`);
          if (t.chg) parts.push(`<span class="chg">~${t.chg}</span>`);
          if (!parts.length) parts.push(`<span class="muted">${plural(t.other, 'variant')} changed</span>`);
          body = parts.join(' ');
          cls = 'agg changed';
          if (parts.length && t.other) return { cls, body, title: title + totalTitle(h) + ` · ${plural(t.other, 'variant')} that ${t.other === 1 ? 'is' : 'are'} no case at either revision changed` };
        } else if (C && S.view === 'changes') { body = `<span class="cb">${body}</span>`; cls += ' dim'; }
        return { cls, body, title: title + totalTitle(h) };
      }
    }
    return { cls: '', body: '', title };
  }
  const STAND = { case: 'case', na: 'n/a', stopped: 'stopped', nooutcome: 'no outcome', declined: 'declined', missing: 'missing', unrecorded: 'no variant', none: 'absent', unreached: 'unreached' };
  const standText = s => STAND[s] || s;
  function totalTitle(h) {
    return `: ${plural(h.cases, 'case')}` + (h.frozen ? ` · ${h.frozen} frozen` : '') + (h.unmet ? ` · ${h.unmet} unmet` : '') + (h.na ? ` · ${h.na} n/a, not counted` : '');
  }
  function changeBadge(m) {
    const cls = m.to === 'case' && m.from !== 'case' ? 'add' : m.from === 'case' && m.to !== 'case' ? 'del' : 'chg';
    const sym = { add: '+', del: '−', chg: '~' }[cls];
    return `<span class="${cls}" title="${esc(changeText(m))}">${sym}</span> `;
  }
  // changeText says what changed of a member, as plain text; changeHTML
  // as HTML, with a gaps line's links. A gaps line on a cell that ran
  // nothing, which the run fails, isn't a known gap.
  const changeText = m => changeWords(m, false);
  const changeHTML = m => changeWords(m, true);
  function changeWords(m, html) {
    const e = html ? esc : String;
    const gap = g => html ? text(g) : plain(g);
    const ranNothing = s => s === 'na' || s === 'stopped';
    const kind = s => ranNothing(s) ? 'gaps line' : 'known gap';
    const fails = s => ranNothing(s) ? ', which the run fails, as the cell ran nothing' : '';
    const out = [];
    if (m.from !== m.to) out.push(e(`${standText(m.from)} → ${standText(m.to)}`));
    if (m.fromOutcome !== m.toOutcome && m.fromOutcome && m.toOutcome) out.push(e(`${m.fromOutcome} → ${m.toOutcome}`));
    if (m.expected) out.push(e(`expected to err for ${m.fromExpected.join(', ') || 'nothing'} → ${m.toExpected.join(', ') || 'nothing'}`));
    if (m.gap) out.push(!plain(m.fromGap) ? `${kind(m.to)} added${fails(m.to)}: ${gap(m.toGap)}` : !plain(m.toGap) ? `${kind(m.from)} removed: ${gap(m.fromGap)}` : `${kind(m.to)} now${fails(m.to)}: ${gap(m.toGap)}`);
    if (m.declined) out.push(m.fromDeclined === m.toDeclined ? 'the bytes of its declined section' : e(`declined, for ${m.fromDeclined || 'no reason given'} → ${m.toDeclined || 'no reason given'}`));
    if (m.files.length) out.push(e('bytes of ' + m.files.join(', ')));
    if (m.inputs) out.push('its inputs file');
    return out.join('; ');
  }
  // fromHTML says what a member was at the base: its standing and its
  // outcome, or the reason it declined the base.
  const fromHTML = m => m.from === 'declined' ? `declined: ${declinedText(m.fromDeclined)}`
    : `${esc(standText(m.from))}${m.fromOutcome ? ` <code>${esc(m.fromOutcome)}</code>` : ''}`;

  // ---- the matrix ----
  let layout = null; // the rows, columns and cells last rendered
  function renderMatrix() {
    const dcols = displayColumns();
    const drows = displayRows();
    const anyTV = dcols.some(c => c.tv !== null);
    const grid = drows.map(r => r.kind === 'group' ? null : dcols.map(c => cellFor(r, c)));
    // One merge rule: next to each other, cells with the same key show as
    // one, rectangle by rectangle, from the top left.
    const span = drows.map(() => dcols.map(() => null));
    const covered = drows.map(() => dcols.map(() => false));
    for (let i = 0; i < drows.length; i++) {
      if (!grid[i]) continue;
      for (let j = 0; j < dcols.length; j++) {
        if (covered[i][j]) continue;
        const k = grid[i][j].key;
        let w = 1, hgt = 1;
        if (k) {
          while (j + w < dcols.length && !covered[i][j + w] && grid[i][j + w].key === k) w++;
          for (;;) {
            const n = i + hgt;
            if (n >= drows.length || !grid[n]) break;
            let ok = true;
            for (let x = j; x < j + w; x++) if (covered[n][x] || grid[n][x].key !== k) { ok = false; break; }
            if (!ok) break;
            hgt++;
          }
        }
        for (let a = i; a < i + hgt; a++) for (let b = j; b < j + w; b++) covered[a][b] = true;
        span[i][j] = { rs: hgt, cs: w, row: drows[i], rows: drows.slice(i, i + hgt), cols: dcols.slice(j, j + w) };
      }
    }
    layout = { dcols, drows, grid, span };

    let html = '<table class="hx"><thead><tr>';
    html += `<th class="corner" rowspan="${anyTV ? 3 : 2}"><span class="muted">inputs ╲ tests</span></th>`;
    X.columns.forEach((g, gi) => {
      const n = dcols.filter(c => c.g === gi).length;
      html += `<th class="cgroup" colspan="${n}" title="${esc(g.type)}"><span class="tname">${esc(shortType(g.type))}</span></th>`;
    });
    html += '</tr><tr>';
    for (const { t } of tests) {
      const c = cols.get(t.name) || {};
      const open = S.to.has(t.name), shown = axisShown('t', t.name);
      const tag = c.kind === 'lift' ? '<span class="tag">lift</span>' : '';
      const toggle = `<button class="ax${open ? ' open' : ''}" data-act="to" ${data('k', t.name)} title="the test’s variants: its base, and no mutant, which no format records">${open ? '▾' : '▸'} ${plural(t.variants.length, 'variant')}</button>`;
      html += shown
        ? `<th class="test" colspan="${1 + t.variants.length}"><button class="name" ${data('pop', ['test', t.name])}>${esc(t.name)}</button>${tag}<div>${toggle}</div></th>`
        : `<th class="test" rowspan="${anyTV ? 2 : 1}"><button class="name" ${data('pop', ['test', t.name])}>${esc(t.name)}</button>${tag}<div>${toggle}</div></th>`;
    }
    html += '</tr>';
    if (anyTV) {
      html += '<tr>';
      for (const { t } of tests) {
        if (!axisShown('t', t.name)) continue;
        html += `<th class="tv total" title="every variant of ${esc(t.name)}">total</th>` + t.variants.map(v => `<th class="tv">${v === t.name ? 'base' : esc(v)}</th>`).join('');
      }
      html += '</tr>';
    }
    html += '</thead><tbody>';
    drows.forEach((r, i) => {
      if (r.kind === 'group') { html += groupRow(r, dcols); return; }
      html += `<tr class="r-${r.kind}${r.total ? ' total' : ''}">${rowHeader(r)}`;
      dcols.forEach((col, j) => {
        const sp = span[i][j];
        if (!sp) return;
        const c = grid[i][j];
        const { cls, body, title } = cellHTML(r, col, c, sp);
        // The panel's case is outlined in its variant's row, or, where the
        // input's variants are closed, in the input's.
        const sel = S.sel && S.sel[2] === col.test && (c.kind === 'member' ? opens(c.m) && S.sel[1] === c.v.case
          : c.kind === 'total' && r.kind === 'input' && S.sel[0] === r.input.archive && !openAxes(r.input.archive, col.test).v) ? ' sel' : '';
        const acts = !!clickAction(r, col, c, sp.cols);
        // A total's tint gives way to an unreached or absent cell's look.
        const sub = c.sub && !/^(u|abs)\b/.test(cls) ? ' sub' : '';
        html += `<td class="c ${cls}${sub}${sel}${acts ? ' act' : ''}"${sp.rs > 1 ? ` rowspan="${sp.rs}"` : ''}${sp.cs > 1 ? ` colspan="${sp.cs}"` : ''} data-rc="${i},${j}"${acts ? ' tabindex="0"' : ''} title="${esc(title)}">${body}</td>`;
      });
      html += '</tr>';
    });
    html += '</tbody></table>';
    if (C && S.view === 'changes' && (C.inputs.length || C.tests.length)) {
      html += '<p class="removed">' +
        (C.inputs.length ? `Inputs only ${esc(C.base.name)} has: ${C.inputs.map(a => `<code>${esc(a)}</code>`).join(', ')}. ` : '') +
        (C.tests.length ? `Tests only ${esc(C.base.name)} has: ${C.tests.map(t => `<code>${esc(t)}</code>`).join(', ')}.` : '') + '</p>';
    }
    if (S.mode === 'align' && !S.align) html = '<p class="hint">Pick a variant above: its row in every input that has it shows, aligned.</p>' + html;
    document.getElementById('matrix').innerHTML = html;
  }

  function groupRow(r, dcols) {
    const g = X.rows[r.g];
    const has = i => i.variants.some(v => alignKey(v) === S.align) || (C && S.view === 'changes' && (gone.get(i.archive) || []).some(v => alignKey(v) === S.align));
    const n = S.mode === 'align' && S.align ? `${g.inputs.filter(has).length} of ${g.inputs.length} inputs` : plural(g.inputs.length, 'input');
    let html = `<tr class="r-group"><th class="rh grp" title="${esc(g.type)}"><span class="tname">${esc(shortType(g.type))}</span> <span class="muted"><span class="corpora" title="${esc(g.corpora.join(', '))}">${g.corpora.map(esc).join(', ')}</span> · ${n}</span></th>`;
    X.columns.forEach((cg, ci) => {
      const w = dcols.filter(c => c.g === ci).length;
      const rc = g.reach[ci];
      let body;
      if (rc.paths === null) body = rc.byType ? '<span class="muted">paths not recorded before registry format 7</span>' : '';
      else if (!rc.paths.length) body = rc.byType ? '<span class="muted">no test runs over it</span>' : '';
      else body = `<span class="ext" title="the path axis: the paths from ${esc(shortType(g.type))} to ${esc(shortType(cg.type))}">${plural(rc.paths.length, 'path')}</span> ` + rc.paths.map(p => `<span class="path">${pathText(p)}</span>`).join(' ');
      html += `<td class="reach${rc.byType ? '' : ' none'}" colspan="${w}">${body}</td>`;
    });
    return html + '</tr>';
  }

  function rowHeader(r) {
    const input = r.input;
    if (r.kind === 'input') {
      const nv = input.variants.length, nd = input.variants.filter(v => v.declined).length, nm = input.variants.filter(v => v.missing).length, nu = input.variants.filter(v => v.unrecorded).length;
      const np = pathExtent(r.g);
      const vo = S.vo.has(input.archive), po = np > 0 && S.po.has(input.archive);
      return `<th class="rh lvl0"><button class="name" ${data('pop', ['input', input.archive])} title="${esc(inputLabel(input))}">${esc(inputLabel(input))}</button>` +
        `<span class="axes"><button class="ax${vo ? ' open' : ''}" data-act="vo" ${data('k', input.archive)} title="the input’s variants: the base, its hand-written variants and its perturbations">${vo ? '▾' : '▸'} ${plural(nv, 'variant')}${nd || nm || nu ? ` <span class="muted">(${noVariantN(nd, nm, nu)})</span>` : ''}</button>` +
        (np ? `<button class="ax${po ? ' open' : ''}" data-act="po" ${data('k', input.archive)} title="the paths from the input’s type to each column group’s, at most ${np}">${po ? '▾' : '▸'} ${plural(np, 'path')}</button>` : '') + '</span></th>';
    }
    if (r.kind === 'path') return `<th class="rh ${r.v === null ? 'lvl1' : 'lvl2'}"><span class="muted">path ${r.p + 1} of ${r.np}</span></th>`;
    if (r.kind === 'gone') return `<th class="rh ${r.aligned ? 'lvl0' : 'lvl1'} gone">${r.aligned ? `<button class="name" ${data('pop', ['input', input.archive])}>${esc(inputLabel(input))}</button> ` : ''}<span class="kind">${esc(KIND_SHORT[r.gone.kind] || r.gone.kind)}</span> <span class="vname" title="${esc(variantName(r.gone))}">${esc(variantName(r.gone))}</span> <span class="del vname" title="only ${esc(C.base.name)} has it">only ${esc(C.base.name)}</span></th>`;
    const v = input.variants[r.v];
    const row = rows.get(v.case);
    const states = row ? row.properties.map(p => p.name).join(', ') : '';
    const head = r.aligned ? `<button class="name" ${data('pop', ['input', input.archive])}>${esc(inputLabel(input))}</button> ` : '';
    const label = `<span class="kind">${esc(KIND_SHORT[v.kind])}</span> ${v.kind === 'base' ? '' : esc(v.name)}`;
    const name = made(v) && row ? `<button class="link plain vname" ${data('open', [input.archive, v.case, ''])} title="${esc(variantLabel(v))}: its input">${label}</button>` : `<span class="vname" title="${esc(variantLabel(v))}">${label}</span>`;
    return `<th class="rh ${r.aligned ? 'lvl0' : 'lvl1'}${made(v) ? '' : ' declined'}">${head}${name}` +
      (states ? ` <span class="props" title="the properties it states: ${esc(states)}">${esc(states)}</span>` : '') + '</th>';
  }

  function renderLegend() {
    document.getElementById('legend').innerHTML = S.view === 'changes'
      ? '<span><b class="add">+n</b> cases added</span><span><b class="del">−n</b> removed</span><span><b class="chg">~n</b> changed</span><span>dimmed: unchanged</span>'
      : '<span><i class="dot m-met"></i> as expected</span><span><i class="dot m-frozen"></i> frozen by a known gap</span><span><i class="dot m-unmet"></i> unmet</span><span><i class="dot m-unknown"></i> no expectation known</span>' +
        '<span><b>n</b> cases</span><span><b>n/a</b> skipped by the test’s probe, not counted</span><span><i class="sw u"></i> unreached</span>' +
        '<span>a row or column with a total holds its members below it or beside it</span>';
  }

  // ---- popovers: what the headers declare, a cell's cases, problems ----
  const STATEMENT = { func: 'from a function', positions: 'from Positions', all: 'all inputs', none: 'no source of ranges', '': 'not recorded before registry format 8' };
  function inputPop(archive) {
    const f = inputs.get(archive);
    if (!f) return '';
    const input = f.input;
    const base = rows.get(input.variants[0].case);
    return `<h3>${esc(inputLabel(input))} <span class="badge">input</span></h3><p>${text(base && base.description)}</p>` +
      dl([['archive', `<code>${esc(archive)}</code>`], ['corpus', `${esc(input.corpus)} <span class="muted">${esc(shortType(X.rows[f.g].type))}</span>`]]) +
      '<h4>Variants</h4><table><tr><th>variant</th><th>kind</th><th>states</th></tr>' + input.variants.map(v => {
        const r = rows.get(v.case);
        const props = r ? r.properties.map(p => esc(p.name) + (p.how ? ` <span class="muted">${esc(p.how)}</span>` : '')).join(', ') : '';
        const tr = v.kind === 'transform' ? ((corpora.get(input.corpus) || {}).transforms || []).find(x => x.name === v.name) : null;
        const decl = tr ? `<div class="muted">${text(tr.description)}</div><div class="muted">gives ${tr.gives.map(esc).join(', ') || 'nothing'}; keeps ${tr.keeps.map(esc).join(', ') || 'nothing'}${tr.probe ? '; has a probe' : ''}</div>` : '';
        return `<tr><td>${esc(variantName(v))}</td><td>${esc(KIND[v.kind])}</td><td>${v.declined ? `declined: ${declinedText(v.declined.reason)}` : v.missing || v.unrecorded ? noVariantWhy(v.missing ? 'missing' : 'unrecorded', input.corpus, v.name) : props}${r && r.kind !== 'base' && r.description ? `<div class="muted">${text(r.description)}</div>` : ''}${decl}</td></tr>`;
      }).join('') + '</table>';
  }
  function testPop(name) {
    const c = cols.get(name);
    if (!c) return '';
    const declared = c.kind && !c.conflict;
    const consumers = M.columns.filter(x => (x.paths || []).some(p => p.lifts.includes(name))).map(x => x.name);
    let probe = '';
    if (c.kind === 'lift') probe = 'a lift has none';
    else if (c.probe === null || c.probe === undefined) probe = '<span class="muted">not recorded before registry format 10</span>';
    else probe = c.probe ? 'yes: a case it says isn’t for the test is n/a' : 'none';
    // The reasons the probe gave, each with how many cases it skipped for
    // it.
    const reasons = new Map();
    for (const cp of M.corpora) for (const r of cp.rows) for (const x of r.cells) {
      if (x.column === name && x.present && x.state === 'skipped') reasons.set(x.detail, (reasons.get(x.detail) || 0) + 1);
    }
    if (reasons.size) probe += '<div class="muted">skipped ' + [...reasons].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1)).map(([d, n]) => `${d ? esc(d) : 'with no reason'} (${n})`).join(', ') + '</div>';
    const outs = (os, prefix) => os.length ? '<table><tr><th>pattern</th><th>description</th><th>inputs</th></tr>' + os.map(o =>
      `<tr><td><code>${esc(prefix + o.pattern)}</code></td><td>${text(o.description)}</td><td>${esc(STATEMENT[o.inputs] || o.inputs)}</td></tr>`).join('') + '</table>' : '<p class="muted">none</p>';
    return `<h3>${esc(c.name)} <span class="badge">${c.kind === 'lift' ? 'lift: makes the input of later tests' : c.kind ? 'test' : 'no registry lists it'}</span></h3>` +
      (c.conflict ? `<p>${c.registries.map(r => `<code>${esc(r)}</code>`).join(' and ')} each claim it, so the view shows neither one’s declaration.</p>` : '') +
      `<p>${text(c.description)}</p>` +
      dl([
        declared && ['owner', c.owner ? `<code>${esc(c.owner)}</code>` : '<span class="muted">none</span>'],
        declared && c.kind === 'lift' && c.users.length && ['used by', c.users.map(u => `<code>${esc(u)}</code>`).join(' ')],
        declared && ['consumes', c.kind === 'lift' ? `<code>${esc(shortType(c.from))}</code>, making <code>${esc(shortType(c.to))}</code>` : `<code>${esc(shortType(c.consumes))}</code>`],
        declared && ['paths', c.corpora.length ? c.corpora.map(cp => {
          const ps = (c.paths || []).filter(p => p.corpus === cp);
          return `<div><code>${esc(cp)}</code> ${ps.length ? ps.map(p => pathText(p.lifts)).join('; ') : '<span class="muted">not recorded before registry format 7</span>'}</div>`;
        }).join('') : '<span class="muted">none: it runs over no corpus</span>'],
        declared && ['rejects', c.rejects.length ? c.rejects.map(r => `<b>${esc(r)}</b>`).join(', ') + '<div class="muted">A case that states one of these is expected to err here.</div>' : '<span class="muted">nothing</span>'],
        declared && ['probe', probe],
        c.classifier && ['classifier', `<b>${esc(c.classifier.name)}</b>: ${text(c.classifier.description)}`],
        consumers.length && ['input for', consumers.map(esc).join(', ')],
        ['variants', '1, the test itself: no format records a mutant'],
      ]) +
      (declared ? `<h4>Outputs</h4>${outs(c.outputs, '')}` : '') +
      (c.bytes ? `<h4>Product</h4>${outs(c.productFiles, 'via/' + c.name + '/')}` : '');
  }
  // drillPop lists the members of an input's hypercases under one or more
  // tests, those of one merged cell: each case, and why each other
  // variant is none.
  function drillPop(archive, tests) {
    const f = inputs.get(archive);
    if (!f || !tests.length || !tests.every(t => testAt.has(t))) return '';
    let html = '';
    for (const test of tests) {
      const h = f.input.hypercases[testAt.get(test)];
      html += `<h3>${esc(inputLabel(f.input))} × ${esc(test)}</h3><p class="muted">${h.unreached ? 'unreached' : totalTitle(h).slice(2)}</p><ul class="drill">`;
      // In the changes view, each member shows its change, in words, and
      // the variants only the base has are listed after.
      const mc = c => C && S.view === 'changes' ? memberChanges.get(hkey(archive, test) + '\u0000' + c) : null;
      const since = ch => ch ? `<div class="since">${changeHTML(ch)}</div>` : '';
      f.input.variants.forEach((v, i) => {
        const m = h.members[i], ch = mc(v.case);
        const badge = ch ? changeBadge(ch) : '';
        if (m.standing === 'case') {
          const b = caseBody(cellOf(v.case, test), false, true);
          html += `<li class="m-${b.mark}">${badge}<button class="link plain" ${data('open', [archive, v.case, test])}>${esc(variantLabel(v))}</button> ${b.html}${since(ch)}</li>`;
          return;
        }
        const label = opens(m) ? `<button class="link plain" ${data('open', [archive, v.case, test])}>${esc(variantLabel(v))}</button>` : esc(variantLabel(v));
        const why = m.standing === 'stopped' ? `lifting stopped at ${esc(m.reason)}` : m.standing === 'declined' ? `declined: ${declinedText(m.reason)}` :
          m.standing === 'missing' || m.standing === 'unrecorded' ? noVariantWhy(m.standing, f.input.corpus, v.name) : m.standing === 'nooutcome' && m.reason ? `no outcome: known gap ${text(cellOf(v.case, test).gap)}` :
          standText(m.standing) + (m.reason ? `, ${esc(m.reason)}` : '');
        html += `<li class="${ch ? '' : 'muted'}">${badge}${label}: ${why}${since(ch)}</li>`;
      });
      if (C && S.view === 'changes') for (const gv of gone.get(archive) || []) {
        const ch = mc(gv.case);
        if (ch) html += `<li>${changeBadge(ch)}${esc(variantLabel(gv))}: <span class="muted">only ${esc(C.base.name)} has it, ${fromHTML(ch)}</span>${since(ch)}</li>`;
      }
      html += '</ul>';
    }
    return html;
  }
  function problemsPop() {
    return '<h3>Problems</h3><p class="muted">What the loader found that it can’t show as it is.</p><ul>' +
      M.problems.map(p => `<li>${p.where ? `<code>${esc(p.where)}</code>: ` : ''}${esc(p.msg)}</li>`).join('') + '</ul>';
  }
  const POPS = { input: k => inputPop(k[0]), test: k => testPop(k[0]), drill: k => drillPop(k[0], k.slice(1)), problems: () => problemsPop() };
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
    if (anchor.closest('#matrix-pane')) scrollToCell(anchor);
    else anchor.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    const r = anchor.getBoundingClientRect();
    const w = pop.offsetWidth, hgt = pop.offsetHeight;
    pop.style.left = Math.max(8, Math.min(r.left, innerWidth - w - 8)) + 'px';
    const top = r.bottom + 4 + hgt > innerHeight ? r.top - hgt - 4 : r.bottom + 4;
    pop.style.top = Math.max(8, Math.min(top, innerHeight - hgt - 8)) + 'px';
  }

  // ---- the side pane: one case's files ----
  function fileHTML(archive, section, label, extra, closed) {
    const s = sections.get(archive) && sections.get(archive).get(section);
    let body;
    if (!s) body = '<p class="muted">The archive holds no such section.</p>';
    else if (s.dropped) body = `<p class="muted">The loader leaves the section out, as <button class="link" ${data('pop', ['problems'])}>a problem</button> says.</p>`;
    else if (s.base64) body = `<p class="muted">${atob(s.data).length} bytes that aren’t UTF-8, not shown.</p>`;
    else body = (F[archive] || {})[section] || '<p class="muted">not shown</p>';
    return `<details${closed ? '' : ' open'}><summary><code>${esc(label)}</code>${extra || ''}</summary>${body}</details>`;
  }
  // inputHTML is a variant's input view: each file, marked where the
  // variant's own replaces the base's, and the base's paths it deletes.
  function inputHTML(archive, v, row) {
    let html = `<h4>Input <span class="muted">${plural(v.input.length, 'file')}</span></h4>`;
    const own = row.prefix;
    // Many files start closed, so the case's error and outputs show too.
    html += v.input.map(x => fileHTML(archive, x.section, x.path, own && x.section.startsWith(own) ? ` <span class="badge">the ${esc(KIND[v.kind])}’s</span>` : '', v.input.length > 4)).join('');
    if (v.deleted.length) html += `<p class="muted">Deleted from the base: ${v.deleted.map(p => `<code>${esc(p)}</code>`).join(', ')}</p>`;
    return html;
  }
  const CLOSE = '<button class="link close" data-close="1" title="close">×</button>';
  // variantHTML is a variant's panel, with no test: its input view, where
  // a run of each test it reaches starts, before any lift on the test's
  // path.
  function variantHTML(archive, caseName) {
    const f = inputs.get(archive);
    const v = f && f.input.variants.find(x => x.case === caseName);
    const row = rows.get(caseName);
    if (!v || !row || !made(v)) return `<div class="casehead">${CLOSE}<p class="muted">No such variant.</p></div>`;
    return `<div class="casehead">${CLOSE}<h3>${esc(inputLabel(f.input))} <span class="muted">·</span> ${esc(variantLabel(v))}</h3>` +
      `<p class="muted">${esc(KIND[v.kind])}: its input view, where each test it reaches starts, before any lift on the test’s path</p></div>` + inputHTML(archive, v, row);
  }
  function caseHTML(archive, caseName, test) {
    if (test === '') return variantHTML(archive, caseName);
    const f = inputs.get(archive);
    const row = rows.get(caseName);
    const cell = cellOf(caseName, test);
    const v = f && f.input.variants.find(x => x.case === caseName);
    if (!row || !cell || !v || !testAt.has(test)) return `<div class="casehead">${CLOSE}<p class="muted">No such case.</p></div>`;
    const h = f.input.hypercases[testAt.get(test)];
    const mc = C ? memberChanges.get(hkey(archive, test) + '\u0000' + caseName) : null;
    // A cell that ran nothing, one the probe skipped or one where lifting
    // stopped, has no case to freeze: the run fails a gaps line that marks
    // it, and each file an earlier run left beside it, but for a bytes
    // lift's product where lifting stopped before the lift and a gaps line
    // marks the cell, which the run keeps. A column with no probe skips
    // nothing, so the model counts a case there whose outcome says skipped:
    // the run runs the test, fails the outcome, and compares each file.
    const ran = h.members[f.input.variants.indexOf(v)].standing === 'case';
    const b = caseBody(cell, false, ran);
    let expectation;
    if (cell.state === 'skipped' && !ran) expectation = '<span class="muted">none: the test’s probe skipped it, so it is n/a, and not counted</span>';
    else if (cell.state === 'blocked') expectation = `<span class="muted">none: lifting stopped at ${esc(cell.detail)}, a lift on its path, so the test didn’t run</span>`;
    else if (!declared(test)) expectation = '<span class="muted">none: no registry alone declares the test</span>';
    else if (cell.expected.length) expectation = `expected to err: it states ${cell.expected.map(n => `<b>${esc(n)}</b>`).join(', ')}, which ${esc(test)} rejects`;
    else expectation = '<span class="muted">expected to pass</span>';
    if (cell.state === 'skipped' && ran) expectation += `${cell.unmet ? ' <b class="bad">unmet</b>' : ''}<div class="muted">Its outcome says a probe skipped it, but ${cols.get(test).kind === 'lift' ? 'a lift has none' : 'the suite has none'}, so the run runs the test and fails the outcome.</div>`;
    else if (cell.state === 'panicked' && !cell.frozen) expectation += ' <b class="bad">panicked: never expected</b>';
    else if (cell.unmet) expectation += ` <b class="bad">unmet: it ${cell.expected.length ? 'didn’t err' : 'erred'}</b>`;
    let html = `<div class="casehead">${CLOSE}` +
      `<h3>${esc(inputLabel(f.input))} <span class="muted">·</span> ${esc(variantLabel(v))} <span class="muted">×</span> ${esc(test)}</h3>` +
      `<p class="m-${b.mark}">${b.html}</p>` +
      dl([
        ['expectation', expectation],
        cell.gap && ran && ['known gap', `${b.mark === 'frozen' ? '<span class="frozen">frozen</span> ' : ''}${text(cell.gap)}`],
        cell.gap && !ran && ['gaps line', `${text(cell.gap)}<div class="muted">The cell ran nothing, so the run fails this line.</div>`],
        h.paths && h.paths.length && ['path', h.paths.map(p => pathText(p.lifts)).join('; ')],
        mc && S.view === 'changes' && [`since ${C.base.name}`, changeHTML(mc)],
      ]) + '</div>';
    const out = row.prefix + 'out/' + test + '/';
    const via = row.prefix + 'via/' + test + '/';
    const changed = new Set(mc && S.view === 'changes' ? mc.files : []);
    if (mc && S.view === 'changes' && mc.inputs) changed.add(out + 'inputs');
    const mark = s => changed.has(s) ? ` <span class="chg">changed since ${esc(C.base.name)}</span>` : '';
    html += inputHTML(archive, v, row);
    const maps = new Map((cell.inputs || []).map(m => [m.path, m]));
    const shown = new Set();
    const lines = m => {
      if (m.all) return 'all of its input';
      if (!m.ranges.length) return 'no input line';
      return m.ranges.map(r => `<code>${esc(r.section)}${r.start ? `:${r.start}-${r.end}` : ''}</code>${r.bad ? ` <span class="muted">(${esc(r.bad)})</span>` : ''}`).join(', ');
    };
    const from = p => {
      shown.add(p);
      const m = maps.get(p);
      return m ? `<div class="from">comes from ${lines(m)}</div>` : '';
    };
    if (!ran) {
      const kept = cell.state === 'blocked' && cell.gap ? cell.product : [];
      const failed = cell.product.filter(x => !kept.includes(x));
      if (cell.files.length || failed.length) {
        html += '<h4>Files left beside it <span class="muted">the test didn’t run, so the run fails each</span></h4>' +
          cell.files.map(x => fileHTML(archive, out + x, out + x, mark(out + x)) + from(x)).join('') +
          failed.map(x => fileHTML(archive, via + x, via + x, mark(via + x)) + from('via/' + test + '/' + x)).join('');
      }
      if (kept.length) {
        html += '<h4>Product kept beside it <span class="muted">a gaps line marks the cell, so the run keeps it</span></h4>' +
          kept.map(x => fileHTML(archive, via + x, via + x, mark(via + x)) + from('via/' + test + '/' + x)).join('');
      }
    } else {
      if (cell.files.includes('error.txt')) html += '<h4>Error</h4>' + fileHTML(archive, out + 'error.txt', out + 'error.txt', mark(out + 'error.txt')) + from('error.txt');
      const outputs = cell.files.filter(x => x !== 'error.txt');
      if (outputs.length || cell.product.length) {
        html += '<h4>Outputs</h4>' + outputs.map(x => fileHTML(archive, out + x, out + x, mark(out + x)) + from(x)).join('') +
          cell.product.map(x => fileHTML(archive, via + x, via + x, mark(via + x)) + from('via/' + test + '/' + x)).join('');
      }
      if (!cell.files.length && !cell.product.length) html += '<p class="muted">The case wrote no files.</p>';
    }
    const unmatched = (cell.inputs || []).filter(m => !shown.has(m.path));
    if (unmatched.length) html += '<h4>Inputs entries for no file</h4>' + unmatched.map(m => `<div class="from"><code>${esc(m.path)}</code> comes from ${lines(m)}</div>`).join('');
    // A range can name a section the panel shows nowhere above, such as a
    // lift's product the test reads: it shows here, so its lines can be
    // looked up.
    const above = new Set([...v.input.map(x => x.section), ...cell.files.map(x => out + x), ...cell.product.map(x => via + x)]);
    const cited = [...new Set((cell.inputs || []).flatMap(m => m.ranges.filter(r => !r.bad).map(r => r.section)))].filter(x => !above.has(x));
    if (cited.length) html += `<h4>Other sections the ranges name <span class="muted">${plural(cited.length, 'file')}</span></h4>` + cited.map(x => fileHTML(archive, x, x, '', cited.length > 4)).join('');
    return html;
  }
  // renderPanel rebuilds the panel only when its case or the view
  // changes, so a matrix action keeps the files the reader opened or
  // closed and scrolled; a new case shows from its head.
  let panelOf = { sel: undefined, view: undefined };
  // reveal records that a reader selected a case, which render brings
  // into view where the panel is below the matrix.
  let reveal = false;
  // It returns whether it shows a case it didn't show before.
  function renderPanel() {
    const has = !!S.sel;
    document.body.classList.toggle('with-panel', has);
    const sel = JSON.stringify(S.sel);
    if (sel === panelOf.sel && S.view === panelOf.view) return false;
    const fresh = sel !== panelOf.sel;
    if (fresh) document.getElementById('detail-pane').scrollTop = 0;
    panelOf = { sel, view: S.view };
    document.getElementById('detail').innerHTML = has ? caseHTML(...S.sel) : '';
    return fresh && has;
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
    renderMatrix();
    renderLegend();
    const opened = renderPanel();
    remember();
    if (f) refocus(f);
    // Beside the matrix, the panel narrows it, so its case's cell comes
    // into view; below it, on a narrow page, the panel comes into view,
    // and does again whenever a reader selects its case.
    const sel = opened && document.querySelector('#matrix td.sel');
    if (sel) scrollToCell(sel);
    const detail = document.getElementById('detail');
    if ((opened || reveal) && S.sel && detail.getBoundingClientRect().top >= document.getElementById('matrix-pane').getBoundingClientRect().bottom) detail.scrollIntoView({ block: 'start' });
    reveal = false;
  }
  // focusOf names the focused element by what it stands for, not by the
  // element, which a render replaces: its part of the page, its cell's
  // row and column, and its data attributes.
  const ROOTS = '#top, #controls, #matrix, #legend, #detail';
  const rowId = r => JSON.stringify([r.kind, r.g, r.input ? r.input.archive : null, r.v, r.p, r.gone ? r.gone.case : null]);
  const colId = c => JSON.stringify([c.test, c.tv]);
  function focusOf(el) {
    const root = el && el.closest && el.closest(ROOTS);
    if (!root) return null;
    const attrs = [...el.attributes].filter(a => a.name.startsWith('data-') && a.name !== 'data-rc');
    const sel = attrs.length ? el.tagName.toLowerCase() + attrs.map(a => `[${a.name}="${CSS.escape(a.value)}"]`).join('') : null;
    const td = layout && root.id === 'matrix' ? el.closest('td[data-rc]') : null;
    if (td) {
      const [i, j] = td.dataset.rc.split(',').map(Number);
      return { root: root.id, row: rowId(layout.drows[i]), col: colId(layout.dcols[j]), sel: td === el ? null : sel };
    }
    return sel ? { root: root.id, sel } : null;
  }
  // refocus gives the focus back to what a render replaced. A cell whose
  // row the render removed gives it to the cell of its variant's row, or
  // its input's, and one whose column it removed to its test's.
  function refocus(f) {
    let el = null;
    if (f.row) {
      const [, g, archive, v] = JSON.parse(f.row);
      const input = { archive };
      const ids = [f.row];
      if (v !== null) ids.push(rowId({ kind: 'variant', g, input, v, p: null }));
      ids.push(rowId({ kind: 'input', g, input, v: null, p: null }));
      const r = ids.map(id => layout.drows.find(x => x.kind !== 'group' && rowId(x) === id)).find(Boolean);
      const col = [f.col, colId({ test: JSON.parse(f.col)[0], tv: null })].map(id => layout.dcols.find(x => colId(x) === id)).find(Boolean);
      const td = r && col ? cellElement(r, col) : null;
      el = td && f.sel ? td.querySelector(f.sel) || td : td;
    } else el = document.getElementById(f.root).querySelector(f.sel);
    if (el && el !== document.activeElement) el.focus({ preventScroll: true });
  }

  // ---- what clicks do ----
  const toggle = (set, k) => { if (set.has(k)) set.delete(k); else set.add(k); };
  // axesOf returns, for each hypercase of an input under some columns, its
  // axes, each with how many members it has: the input's variants, its
  // paths under the test's group, and the test's variants.
  function axesOf(input, g, cols) {
    return [...new Map(cols.map(x => [x.test, x])).values()].map(x => ({
      test: x.test,
      axes: [['v', input.variants.length], ['p', (reached(g, x.g).paths || []).length], ['t', tests.find(y => y.t.name === x.test).t.variants.length]],
    }));
  }
  // clickAction returns what a click on a cell does, or null where it does
  // nothing; cols are the columns of the cell, more than one where it
  // merges cells of several tests. A cell it returns an action for takes
  // the keyboard's focus and shows a pointer.
  function clickAction(r, col, c, cols) {
    if (c.kind === 'member') return opens(c.m) ? () => { S.sel = [r.input.archive, c.v.case, col.test]; reveal = true; render(); } : null;
    if (c.kind !== 'total') return null;
    const archive = r.input.archive;
    const names = [...new Set(cols.map(x => x.test))];
    // only is the hypercase's one member whose cell the panel shows, where
    // it has one.
    const open = c.h.members.filter(opens).length;
    const only = c.h.members.findIndex(opens);
    const openOnly = () => { S.sel = [archive, r.input.variants[only].case, col.test]; reveal = true; render(); };
    if (S.click === 'drill') {
      // A hypercase whose only cell to open is its one case, or its one
      // variant the probe skipped, every other variant stopped or making
      // none, opens it; one that changed lists its members, to show the
      // changes.
      const lone = open === 1 && ['case', 'na'].includes(c.h.members[only].standing) &&
        c.h.members.every(m => opens(m) || ['stopped', 'declined', 'missing', 'unrecorded'].includes(m.standing));
      if (lone && !c.change) return openOnly;
      return () => openPop(['drill', archive, ...names], cellElement(r, col));
    }
    // A click opens the axes of the cell's hypercases alone.
    const hs = axesOf(r.input, r.g, cols).map(x => ({ test: x.test, want: x.axes.filter(([, n]) => S.click === 'all' ? n >= 1 : n > 1).map(([a]) => a) }));
    // With no axis to expand, a hypercase that changed lists its members,
    // as the third switch does, to show the changes, and one that didn't
    // opens its one member's cell, where the panel shows it.
    if (!hs.some(x => x.want.length) && c.change) return () => openPop(['drill', archive, ...names], cellElement(r, col));
    if (!hs.some(x => x.want.length)) return open === 1 ? openOnly : null;
    return () => {
      const shut = hs.every(x => x.want.every(a => openAxes(archive, x.test)[a]));
      for (const x of hs) {
        const k = hkey(archive, x.test);
        let o = S.ho.get(k) || '';
        for (const a of x.want) o = shut ? o.replace(a, '') : o.includes(a) ? o : o + a;
        if (o) S.ho.set(k, o); else S.ho.delete(k);
      }
      render();
    };
  }
  function cellElement(r, col) {
    if (!layout) return null;
    const i = layout.drows.indexOf(r), j = layout.dcols.indexOf(col);
    for (let a = i; a >= 0; a--) for (let b = j; b >= 0; b--) {
      const sp = layout.span[a] && layout.span[a][b];
      if (sp && a + sp.rs > i && b + sp.cs > j) return document.querySelector(`td[data-rc="${a},${b}"]`);
    }
    return null;
  }
  // flashStopped marks the lift's cells in the rows a stopped cell spans.
  function flashStopped(td, lift) {
    const [i, j] = td.dataset.rc.split(',').map(Number);
    const sp = layout.span[i][j];
    document.querySelectorAll('td.flash').forEach(x => x.classList.remove('flash'));
    let first = null;
    sp.rows.forEach(r => {
      const col = layout.dcols.find(c => c.test === lift && c.tv === null);
      if (!col) return;
      const el = cellElement(r, col);
      if (el) { el.classList.add('flash'); first = first || el; }
    });
    if (first) scrollToCell(first);
  }
  // scrollToCell scrolls the matrix to an element of it. The row headers
  // and the column headers stick, so a cell under them is out of view,
  // though scrollIntoView counts it as in view.
  // A row header sticks at the left alone and a column header at the top
  // alone, so each is under the other's sticky part on that axis only.
  // The padding goes once used, so the browser's own scrolling of a
  // focused header doesn't count it hidden under itself.
  function scrollToCell(el) {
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
        const o = alignOptions().find(x => x.v.kind === 'transform') || alignOptions()[0];
        if (o) S.align = o.k;
      }
      render();
      return;
    }
    const lv = t.closest('[data-level]');
    if (lv) {
      const set = S[lv.dataset.level];
      set.clear();
      if (lv.dataset.v !== '1') closeAxis({ vo: 'v', po: 'p', to: 't' }[lv.dataset.level]);
      if (lv.dataset.v === '1') {
        if (lv.dataset.level === 'to') for (const x of X.tests) set.add(x);
        else for (const g of X.rows) for (const i of g.inputs) set.add(i.archive);
      }
      render();
      return;
    }
    const a = t.closest('[data-act]');
    if (a) {
      const k = JSON.parse(a.dataset.k);
      // A header that closes its axis closes it where clicks opened it too.
      if (S[a.dataset.act].has(k)) closeAxis({ vo: 'v', po: 'p', to: 't' }[a.dataset.act], k);
      toggle(S[a.dataset.act], k);
      render();
      return;
    }
    const p = t.closest('[data-pop]');
    if (p) { openPop(JSON.parse(p.dataset.pop), p); return; }
    const o = t.closest('[data-open]');
    if (o) { S.sel = JSON.parse(o.dataset.open); reveal = true; document.getElementById('pop').hidePopover(); render(); return; }
    if (t.closest('[data-close]')) {
      // The focus goes back to what stands for the panel in the matrix:
      // its variant's name, its case's cell, or its input's name, or else
      // the matrix's first input's name, or, with none, its first test's;
      // and the matrix scrolls to it.
      const key = JSON.stringify(S.sel), input = JSON.stringify(['input', S.sel[0]]);
      const back = [...document.querySelectorAll('#matrix [data-open]')].find(x => x.dataset.open === key) ||
        document.querySelector('#matrix td.sel[tabindex]') ||
        [...document.querySelectorAll('#matrix [data-pop]')].find(x => x.dataset.pop === input) ||
        document.querySelector('#matrix th.rh button.name') || document.querySelector('#matrix button.name');
      const f = back ? focusOf(back) : null;
      S.sel = null;
      render();
      if (f) refocus(f);
      if (document.activeElement && document.activeElement.closest('#matrix')) scrollToCell(document.activeElement);
      return;
    }
    const stopped = t.closest('[data-stopped]');
    if (stopped) { flashStopped(stopped.closest('td'), JSON.parse(stopped.dataset.stopped)); return; }
    const td = t.closest('td[data-rc]');
    if (td && layout) {
      const [i, j] = td.dataset.rc.split(',').map(Number);
      const f = clickAction(layout.drows[i], layout.dcols[j], layout.grid[i][j], layout.span[i][j].cols);
      if (f) f();
    }
  });
  // A cell a click acts on takes the keyboard's focus, and Enter or Space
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

  render();
  if (act) {
    const [archive, test] = act.cell;
    const r = layout.drows.find(x => x.kind === 'input' && x.input.archive === archive);
    const col = layout.dcols.find(x => x.test === test && x.tv === null);
    const td = r && col ? cellElement(r, col) : null;
    if (td) td.click();
  }
  if (S.pop) {
    const key = JSON.stringify(S.pop);
    let anchor = [...document.querySelectorAll('[data-pop]')].find(x => x.dataset.pop === key);
    if (!anchor && S.pop[0] === 'drill') {
      const r = layout.drows.find(x => x.kind === 'input' && x.input.archive === S.pop[1]);
      const col = layout.dcols.find(x => x.test === S.pop[2] && x.tv === null);
      anchor = r && col ? cellElement(r, col) : null;
    }
    openPop(S.pop, anchor);
    if (!document.getElementById('pop').matches(':popover-open')) { S.pop = null; remember(); }
  }
})();
