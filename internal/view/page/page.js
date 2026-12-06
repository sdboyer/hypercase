'use strict';
// hypercase view: renders the model in the script element #model, which is
// the page's whole input. Graph, matrix and the selected detail are each
// rendered from it; nothing is fetched.
(function () {
  const M = JSON.parse(document.getElementById('model').textContent);

  // ---- helpers ----
  const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
  const esc = s => String(s).replace(/[&<>"']/g, c => ESC[c]);
  const text = t => (t || []).map(seg => /^https?:\/\//i.test(seg.url || '')
    ? `<a href="${esc(seg.url)}" target="_blank" rel="noopener">${esc(seg.text)}</a>`
    : esc(seg.text)).join('');
  const plain = t => (t || []).map(seg => seg.text).join('');
  const shortType = t => {
    if (!t) return '';
    const star = t.startsWith('*') ? '*' : '';
    const s = t.replace(/^\*/, '');
    return star + s.slice(s.lastIndexOf('/') + 1);
  };
  const push = (map, k, v) => { if (!map.has(k)) map.set(k, []); map.get(k).push(v); };
  const sel = (kind, ...keys) => `data-sel="${esc(JSON.stringify([kind, ...keys]))}"`;
  const lines = data => {
    if (!data) return [];
    const ls = data.split('\n');
    if (ls[ls.length - 1] === '') ls.pop();
    return ls;
  };

  // ---- indexes ----
  const cols = new Map(M.columns.map(c => [c.name, c]));
  const types = new Map(M.types.map(t => [t.id, t]));
  const props = new Map(M.properties.map(p => [p.name, p]));
  const pkgs = new Map(M.packages.map((p, i) => [p.dir, Object.assign({ index: i }, p)]));
  const corpora = new Map(M.corpora.map(c => [c.name, c]));
  const sections = new Map(M.archives.map(a => [a.path, new Map(a.sections.map(s => [s.name, s]))]));
  const rows = new Map(); // case → {corpus, row}
  for (const c of M.corpora) for (const r of c.rows) rows.set(r.case, { corpus: c, row: r });
  const suitesOn = new Map(); // type id → suites
  const liftsFrom = new Map(), liftsTo = new Map();
  for (const c of M.columns) {
    if (c.kind === 'suite' && c.consumes) push(suitesOn, c.consumes, c);
    if (c.kind === 'lift' && c.from) { push(liftsFrom, c.from, c); push(liftsTo, c.to, c); }
  }
  const corpusOfType = new Map(M.corpora.filter(c => c.type).map(c => [c.type, c]));

  // A package's colour, and the colour of what no package owns.
  const colour = dir => {
    const p = pkgs.get(dir);
    return p ? `hsl(${Math.round((p.index * 137.508) % 360)} 55% 48%)` : 'var(--shared)';
  };
  const pkgName = dir => dir === '.' ? '. (the module root)' : dir;
  const pkgChip = dir => dir
    ? `<span class="chip" style="border-left:4px solid ${colour(dir)}" ${sel('package', dir)}>${esc(pkgName(dir))}</span>`
    : '<span class="muted">none</span>';
  const propChip = name => `<span class="chip prop" ${sel('property', name)}>${esc(name)}</span>`;
  const colChip = name => `<span class="chip" style="border-left:4px solid ${colour((cols.get(name) || {}).owner)}" ${sel('column', name)}>${esc(name)}</span>`;
  const chipList = (names, chip, limit, more) => {
    if (!names || !names.length) return '';
    const shown = names.slice(0, limit).map(chip).join('');
    const rest = names.length > limit ? `<span class="chip more" ${more}>+${names.length - limit}</span>` : '';
    return `<div class="chips">${shown}${rest}</div>`;
  };

  // ---- header ----
  function renderHeader() {
    const commit = M.rev.commit ? ` <code>${esc(M.rev.commit.slice(0, 12))}</code>` : '';
    const notes = [];
    if (!M.outcomes) notes.push('outcome files (format 5), so every cell’s state is unknown');
    if (!M.paths) notes.push('paths (format 7), so no column shows the lifts it reads past');
    if (!M.ranges) notes.push('inputs files (format 8), so no cell has ranges');
    document.getElementById('top').innerHTML =
      `<h1>hypercase view</h1><span>${esc(M.rev.name)}${commit}</span>` +
      `<span>corpus root <code>${esc(M.root)}</code></span><span>registry format ${M.format}</span>` +
      (M.problems.length ? `<button class="link" ${sel('problems')}>${M.problems.length} problem${M.problems.length === 1 ? '' : 's'}</button>` : '<span class="note">no problems</span>') +
      (notes.length ? `<span class="note">The registries predate ${notes.join('; ')}.</span>` : '');
  }

  // ---- graph ----
  // Types are laid out in columns by depth, each with the suites that
  // consume it below it; lifts are edges between them, drawn once the
  // columns are laid out.
  const PERTURBATION_LIMIT = 6, CHIP_LIMIT = 3;
  // rejectChips shows what a column rejects in the graph: each property,
  // or, past CHIP_LIMIT, how many, which its detail lists.
  const rejectChips = c => c.rejects.length > CHIP_LIMIT
    ? `<div class="chips"><span class="chip more" ${sel('column', c.name)}>rejects ${c.rejects.length}</span></div>`
    : chipList(c.rejects, propChip, CHIP_LIMIT, '');
  function renderGraph() {
    const g = document.getElementById('graph');
    const byDepth = new Map();
    for (const t of M.types) push(byDepth, t.depth, t);
    let html = '';
    for (const depth of [...byDepth.keys()].sort((a, b) => a - b)) {
      html += '<div class="gcol">';
      for (const t of byDepth.get(depth)) {
        const corpus = corpusOfType.get(t.id);
        const trs = corpus ? corpus.perturbations : [];
        const trChips = trs.length > PERTURBATION_LIMIT
          ? `<div class="chips"><span class="chip more" ${sel('perturbations', corpus.name)}>${trs.length} perturbations</span></div>`
          : chipList(trs.map(tr => tr.name), n => `<span class="chip" style="border-left:4px solid ${colour(trs.find(tr => tr.name === n).owner)}" ${sel('perturbation', corpus.name, n)}>${esc(n)}</span>`, PERTURBATION_LIMIT, '');
        html += `<div class="tgroup"><div class="node type${t.corpus ? ' corpus' : ''}" data-g="type:${esc(t.id)}" ${sel('type', t.id)}>` +
          `<div class="name">${esc(t.raw ? 'raw input view' : shortType(t.goType))}</div>` +
          (t.corpus ? `<div class="sub">testdata/${esc(t.corpus)}/</div>` : `<div class="sub">${esc(t.goType)}</div>`) +
          trChips + '</div>';
        for (const s of suitesOn.get(t.id) || []) {
          html += `<div class="node suite" data-g="col:${esc(s.name)}" style="border-left-color:${colour(s.owner)}" ${sel('column', s.name)}>` +
            `<div class="name">${esc(s.name)}</div>` + rejectChips(s) + '</div>';
        }
        html += '</div>';
      }
      html += '</div>';
    }
    let labels = '';
    for (const c of M.columns) {
      if (c.kind !== 'lift' || !c.from) continue;
      labels += `<div class="lift-label" data-g="col:${esc(c.name)}" style="border-left-color:${colour(c.owner)}" ${sel('column', c.name)}>` +
        `${esc(c.name)}${c.bytes ? ' <span class="muted">(bytes)</span>' : ''}` + rejectChips(c) + '</div>';
    }
    g.innerHTML = html + labels + '<svg class="edges"></svg>';
    drawEdges();
  }

  function drawEdges() {
    const g = document.getElementById('graph');
    const svg = g.querySelector('svg.edges');
    const box = g.getBoundingClientRect();
    svg.setAttribute('width', g.scrollWidth);
    svg.setAttribute('height', g.scrollHeight);
    const rect = id => {
      const el = g.querySelector(`[data-g="type:${CSS.escape(id)}"]`);
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { l: r.left - box.left, r: r.right - box.left, y: r.top - box.top + Math.min(r.height / 2, 16) };
    };
    let paths = '';
    const placed = []; // the labels placed, to keep them apart
    for (const c of M.columns) {
      if (c.kind !== 'lift' || !c.from) continue;
      const a = rect(c.from), b = rect(c.to);
      const label = g.querySelector(`.lift-label[data-g="col:${CSS.escape(c.name)}"]`);
      if (!a || !b) { if (label) label.style.display = 'none'; continue; }
      let d, mx, my;
      if (b.l > a.r) {
        const x1 = a.r, y1 = a.y, x2 = b.l, y2 = b.y;
        const k = (x2 - x1) / 2;
        d = `M${x1},${y1} C${x1 + k},${y1} ${x2 - k},${y2} ${x2},${y2}`;
        mx = (x1 + x2) / 2; my = (y1 + y2) / 2;
      } else {
        // A lift back to its own column, or to an earlier one: a loop above.
        const x1 = a.l + 30, y1 = a.y - 12, x2 = b.l + 60, y2 = b.y - 12;
        d = `M${x1},${y1} C${x1},${y1 - 60} ${x2},${y2 - 60} ${x2},${y2}`;
        mx = (x1 + x2) / 2; my = Math.min(y1, y2) - 50;
      }
      paths += `<path d="${d}" data-g="col:${esc(c.name)}" marker-end="url(#arrow)"></path>` +
        `<path class="hit" d="${d}" ${sel('column', c.name)}></path>`;
      if (label) placed.push({ label, mx, my, h: label.offsetHeight });
    }
    // Labels in one gap between columns sit in the order of their edges'
    // midpoints, each below the one before it, and none above the top.
    placed.sort((a, b) => a.mx - b.mx || a.my - b.my);
    let gap = null, bottom = 0;
    for (const p of placed) {
      if (gap !== p.mx) { gap = p.mx; bottom = 0; }
      const top = Math.max(p.my - p.h / 2, bottom + 4);
      p.label.style.left = `${p.mx}px`;
      p.label.style.top = `${top}px`;
      bottom = top + p.h;
    }
    svg.innerHTML = '<defs><marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse"><path d="M0,0L10,5L0,10z" fill="currentColor"></path></marker></defs>' + paths;
  }

  // highlight marks what a selection touches in the graph, and dims the
  // rest, or clears it when given nothing.
  let lit = []; // the graph keys the selection lights, kept across redraws
  function highlight(keys) {
    lit = keys;
    const g = document.getElementById('graph');
    g.querySelectorAll('.hl').forEach(el => el.classList.remove('hl'));
    g.classList.toggle('dim', keys.length > 0);
    for (const k of keys) g.querySelectorAll(`[data-g="${CSS.escape(k)}"]`).forEach(el => el.classList.add('hl'));
  }

  // pathKeys returns the graph keys of a column and its path from a corpus:
  // each lift on it, the types they go between, and the column itself.
  function pathKeys(column, corpus) {
    const c = cols.get(column);
    if (!c) return [];
    const keys = [`col:${column}`];
    const lifts = corpus && c.paths ? ((c.paths.find(p => p.corpus === corpus) || {}).lifts || []) : [];
    for (const l of [column, ...lifts]) {
      const lc = cols.get(l);
      if (!lc) continue;
      keys.push(`col:${l}`);
      if (lc.from) keys.push(`type:${lc.from}`, `type:${lc.to}`);
      if (lc.consumes) keys.push(`type:${lc.consumes}`);
    }
    return keys;
  }

  // ---- filters and matrix ----
  const STATES = ['accepted', 'rejected', 'stopped', 'skipped', 'panicked', 'unknown'];
  const filter = { states: new Set(STATES), frozen: false, expected: false, unmet: false, hidden: new Set(), property: '', perturbation: '', text: '' };
  // perturbationKey is a perturbation's value in the perturbation filter.
  const perturbationKey = (corpus, name) => JSON.stringify([corpus, name]);
  let selected = null; // {kind, keys}

  function renderFilters() {
    const allCols = [...new Set(M.corpora.flatMap(c => c.columns))];
    document.getElementById('filters').innerHTML =
      `<fieldset><legend>outcome</legend>${STATES.map(s => `<label><input type="checkbox" data-f="state" value="${s}" checked> ${s}</label>`).join('')}</fieldset>` +
      `<fieldset><legend>marks</legend><label><input type="checkbox" data-f="frozen"> frozen</label>` +
      `<label><input type="checkbox" data-f="expected"> expected to err</label>` +
      `<label><input type="checkbox" data-f="unmet"> expectation unmet</label></fieldset>` +
      `<fieldset><legend>property</legend><select data-f="property"><option value="">any</option>${M.properties.map(p => `<option>${esc(p.name)}</option>`).join('')}</select></fieldset>` +
      (M.corpora.some(c => c.perturbations.length) ? `<fieldset><legend>perturbation’s variants</legend><select data-f="perturbation"><option value="">any case</option>${M.corpora.flatMap(c => c.perturbations.map(tr => `<option value="${esc(perturbationKey(c.name, tr.name))}">${esc(c.name + ': ' + tr.name)}</option>`)).join('')}</select></fieldset>` : '') +
      `<fieldset><legend>case</legend><input type="search" data-f="text" placeholder="name contains"></fieldset>` +
      `<fieldset><legend>columns</legend><details class="cols-filter"><summary>${allCols.length} shown</summary>${allCols.map(n => `<label><input type="checkbox" data-f="col" value="${esc(n)}" checked> ${esc(n)}</label>`).join(' ')}</details></fieldset>` +
      '<div class="legend"><span><b class="mk mk-f">F</b> frozen by a gaps line</span><span><b class="mk mk-e">E</b> expected to err: the case states a property the column rejects</span><span><b class="mk mk-u">!</b> expectation unmet: accepted though expected to err, or rejected though not</span><span><i>italic</i> column header: a lift</span></div>';
    document.getElementById('filters').addEventListener('input', e => {
      const t = e.target, f = t.dataset.f;
      if (f === 'state') t.checked ? filter.states.add(t.value) : filter.states.delete(t.value);
      else if (f === 'col') {
        t.checked ? filter.hidden.delete(t.value) : filter.hidden.add(t.value);
        document.querySelector('.cols-filter summary').textContent = `${allCols.length - filter.hidden.size} shown`;
      } else if (f === 'frozen' || f === 'expected' || f === 'unmet') filter[f] = t.checked;
      else if (f === 'property') filter.property = t.value;
      else if (f === 'perturbation') filter.perturbation = t.value;
      else if (f === 'text') filter.text = t.value;
      renderMatrix();
    });
  }

  const unmet = cell => cell.unmet;
  const cellMatches = cell => filter.states.has(cell.state) &&
    (!filter.frozen || cell.frozen) && (!filter.expected || cell.expected.length > 0) && (!filter.unmet || unmet(cell));

  function cellHTML(corpus, row, name, cell) {
    const key = sel('cell', row.case, name);
    if (!cell) return '<td class="c none"></td>';
    const isSel = selected && selected.kind === 'cell' && selected.keys[0] === row.case && selected.keys[1] === name;
    if (!cell.present) return `<td class="c none${isSel ? ' sel' : ''}" ${key} title="${esc('a gaps line marks this cell, which doesn’t exist: ' + plain(cell.gap))}"><span class="muted">no cell</span><b class="mk mk-f">F</b></td>`;
    const cls = ['c', `s-${cell.state}`];
    if (!cellMatches(cell)) cls.push('faded');
    if (unmet(cell)) cls.push('unmet');
    if (isSel) cls.push('sel');
    let mk = '';
    if (cell.frozen) mk += '<b class="mk mk-f">F</b>';
    if (unmet(cell)) mk += '<b class="mk mk-u">!</b>';
    else if (cell.expected.length) mk += '<b class="mk mk-e">E</b>';
    let title = cell.outcome;
    if (cell.frozen) title += `\nfrozen: ${plain(cell.gap)}`;
    if (cell.expected.length) title += `\nexpected to err: ${cell.expected.join(', ')}`;
    return `<td class="${cls.join(' ')}" ${key} title="${esc(title)}">${esc(cell.outcome)}${mk}</td>`;
  }

  // cellFiltered reports whether a filter on cells is set; while none is,
  // every case is shown, a case with no cell among them.
  const cellFiltered = () => filter.states.size < STATES.length || filter.frozen || filter.expected || filter.unmet;
  function rowShown(corpus, row, shownCols) {
    if (filter.text && !row.case.includes(filter.text)) return false;
    if (filter.perturbation && (row.kind !== 'perturbation' || perturbationKey(corpus.name, row.name) !== filter.perturbation)) return false;
    if (filter.property && !row.properties.some(p => p.name === filter.property)) return false;
    return !cellFiltered() || row.cells.some(cell => cell.present && shownCols.includes(cell.column) && cellMatches(cell));
  }

  function renderMatrix() {
    let html = '';
    for (const corpus of M.corpora) {
      const shownCols = corpus.columns.filter(n => !filter.hidden.has(n));
      const shown = corpus.rows.filter(r => rowShown(corpus, r, shownCols));
      html += `<section class="grid"><h3><span class="chip" ${corpus.type ? sel('type', corpus.type) : ''}>testdata/${esc(corpus.name)}/</span> <small>${shown.length} of ${corpus.rows.length} cases</small></h3>`;
      if (!shown.length) { html += '<p class="muted">No case matches the filters.</p></section>'; continue; }
      html += '<table class="matrix"><thead><tr><th class="case">case</th>';
      for (const n of shownCols) {
        const c = cols.get(n) || {};
        const s = selected && selected.kind === 'column' && selected.keys[0] === n ? ' sel' : '';
        html += `<th class="${c.kind || 'unlisted'}${s}" style="border-top:3px solid ${colour(c.owner)}" ${sel('column', n)} title="${esc(plain(c.description))}">${esc(n)}</th>`;
      }
      html += '</tr></thead><tbody>';
      for (const row of shown) {
        const byCol = new Map(row.cells.map(c => [c.column, c]));
        const label = row.kind === 'base' ? row.case.slice(corpus.name.length + 1) : `${row.kind}/${row.name}`;
        const s = selected && selected.kind === 'case' && selected.keys[0] === row.case ? ' sel' : '';
        html += `<tr><th class="case ${row.kind}${s}" ${sel('case', row.case)} title="${esc(plain(row.description))}">${esc(label)}` +
          (row.properties.length ? ' <span class="k">' + row.properties.map(p => esc(p.name) + (p.how ? ` (${p.how})` : '')).join(', ') + '</span>' : '') + '</th>';
        for (const n of shownCols) html += cellHTML(corpus, row, n, byCol.get(n));
        html += '</tr>';
      }
      html += '</tbody></table></section>';
    }
    document.getElementById('matrix').innerHTML = html;
  }

  // ---- selected ----
  const dl = pairs => '<dl>' + pairs.filter(p => p).map(([k, v]) => `<dt>${esc(k)}</dt><dd>${v}</dd>`).join('') + '</dl>';
  const pre = data => `<pre>${esc(data)}</pre>`;
  // secPre shows a section's text, or, for bytes that aren't UTF-8, which
  // the model holds as base64, how many there are.
  const secPre = s => !s ? pre('') : s.base64
    ? `<p class="muted">${atob(s.data).length} bytes that aren’t UTF-8, not shown.</p>` : pre(s.data);
  const outcomeChip = cell => `<span class="outcome s-${esc(cell.state)}" style="background:var(--${esc(cell.state)});color:var(--${esc(cell.state)}-fg)">${esc(cell.outcome)}</span>`;
  const STATEMENT = {
    func: 'its ranges come from a function',
    positions: 'its ranges come from Positions',
    all: 'it depends on all inputs',
    none: 'it states no source of ranges',
    '': 'not recorded before registry format 8',
  };
  const outputsTable = (outs, prefix) => outs.length
    ? '<table><tr><th>pattern</th><th>description</th><th>inputs</th></tr>' + outs.map(o =>
      `<tr><td><code>${esc(prefix + o.pattern)}</code></td><td>${text(o.description)}</td><td>${esc(STATEMENT[o.inputs] || o.inputs)}</td></tr>`).join('') + '</table>'
    : '<p class="muted">none</p>';

  function columnDetail(name) {
    const c = cols.get(name);
    if (!c) return `<p>No column ${esc(name)}.</p>`;
    const cells = [];
    for (const corpus of M.corpora) for (const r of corpus.rows) for (const cell of r.cells) if (cell.column === name && cell.present) cells.push(cell);
    const reasons = new Map();
    for (const cell of cells) if (cell.state === 'skipped') reasons.set(cell.detail, (reasons.get(cell.detail) || 0) + 1);
    const declared = c.kind && !c.conflict;
    let probe = '';
    if (c.kind === 'suite') {
      probe = 'The registry doesn’t record whether the suite has a probe.';
      if (reasons.size) probe += ' Its skipped cells give these reasons:<ul>' + [...reasons].sort().map(([r, n]) => `<li>${esc(r)} <span class="muted">(${n})</span></li>`).join('') + '</ul>';
      else probe += ' None of its cells is skipped.';
    } else if (c.kind === 'lift') probe = 'A lift has no probe.';
    const paths = c.paths
      ? c.paths.map(p => `<div><code>testdata/${esc(p.corpus)}/</code> ${p.lifts.length ? '→ ' + [...p.lifts].reverse().map(colChip).join(' → ') : '<span class="muted">directly</span>'}</div>`).join('')
      : '<span class="muted">not recorded before registry format 7</span>';
    const basisNote = {
      possible: 'the registry says a cell can reach it',
      unrecorded: 'the registry doesn’t record whether a cell can',
      reached: 'known only because some cell reaches it',
      unpredicted: 'some cell reaches it, though the registry says none can',
    };
    const endStates = '<table><tr><th>end state</th><th>cells</th><th>basis</th></tr>' + c.endStates.map(es => {
      let label = es.state;
      if (es.codes) label += ' ' + es.codes.join(' ');
      if (es.noCode) label += ' (no code)';
      if (es.lift) label += ' ' + es.lift;
      return `<tr class="${es.cells ? '' : 'zero'}"><td><code>${esc(label)}</code></td><td>${es.cells}</td><td>${esc(basisNote[es.basis] || es.basis)}</td></tr>`;
    }).join('') + '</table>';
    return `<h3>${esc(c.name)} <span class="badge">${esc(c.kind || 'no registry lists it')}</span></h3>` +
      (c.conflict ? `<p>${c.registries.map(r => `<code>${esc(r)}</code>`).join(' and ')} each claim the column, so the view shows neither one’s declaration.</p>` : '') +
      `<p>${text(c.description)}</p>` +
      dl([
        declared && ['owner', pkgChip(c.owner)],
        declared && c.kind === 'lift' && ['users', c.users.length ? c.users.map(pkgChip).join(' ') : '<span class="muted">none</span>'],
        declared && ['Go type', `<code>${esc(c.goType)}</code>`],
        c.bytes && ['bytes lift', 'its product is committed under <code>via/' + esc(c.name) + '/</code>'],
        ['corpora', c.corpora.map(n => `<code>testdata/${esc(n)}/</code>`).join(' ')],
        declared && ['paths', paths],
        declared && ['rejects', c.rejects.length ? c.rejects.map(propChip).join(' ') : '<span class="muted">nothing</span>'],
        declared && ['probe', probe],
        c.classifier && ['classifier', `<b>${esc(c.classifier.name)}</b>: ${text(c.classifier.description)}`],
        ['cells', String(cells.length)],
      ]) +
      (declared ? `<h4>Outputs</h4>${outputsTable(c.outputs, '')}` : '') +
      (c.bytes ? `<h4>Product</h4>${outputsTable(c.productFiles, 'via/' + c.name + '/')}` : '') +
      `<h4>End states</h4><p class="muted">Every outcome the column’s cells could reach, and every one they do, with how many cells reach each. A state no cell reaches shows 0.</p>${endStates}`;
  }

  function rangeLines(archive, r) {
    if (r.bad) return `<p class="muted">No lines: ${esc(r.bad)}.</p>`;
    const sec = sections.get(archive).get(r.section);
    if (sec.base64) return secPre(sec);
    const ls = lines(sec.data);
    const first = r.start || 1, last = r.end || ls.length;
    const cap = 60, out = [];
    for (let n = first; n <= Math.min(last, first + cap - 1, ls.length); n++) out.push(`<span class="ln">${String(n).padStart(4)}  </span>${esc(ls[n - 1])}`);
    if (last - first + 1 > cap) out.push(`<span class="ln">  ... ${last - first + 1 - cap} more lines</span>`);
    return `<pre>${out.join('\n')}</pre>`;
  }

  function cellDetail(caseName, column) {
    const found = rows.get(caseName);
    if (!found) return `<p>No case ${esc(caseName)}.</p>`;
    const { corpus, row } = found;
    const cell = row.cells.find(c => c.column === column);
    const secs = sections.get(row.archive);
    const head = `<h3>${esc(caseName)} <span class="muted">×</span> ${colChip(column)}</h3>`;
    if (!cell) return head + '<p>The cell doesn’t exist.</p>';
    const out = row.prefix + 'out/' + column + '/';
    const via = row.prefix + 'via/' + column + '/';
    const files = [...cell.files].sort((a, b) => (b === 'error.txt') - (a === 'error.txt') || (a < b ? -1 : 1));
    let html = head + dl([
      ['outcome', cell.present ? outcomeChip(cell) : '<span class="muted">no outcome file: the cell doesn’t exist</span>'],
      cell.gap && ['known gap', `${cell.frozen ? '<b>frozen</b>: ' : ''}${text(cell.gap)}`],
      ['expected to err', (cell.expected.length ? cell.expected.map(propChip).join(' ') : '<span class="muted">no: the case states nothing the column rejects</span>') +
        (unmet(cell) ? ` <b class="mk mk-u">!</b> ${cell.expected.length ? 'it doesn’t err' : 'it errs'}` : '')],
      ['case', `<span class="chip" ${sel('case', caseName)}>${esc(caseName)}</span> ${text(row.description)}`],
      ['archive', `<code>${esc(row.archive)}</code>`],
    ]);
    if (files.length) {
      html += '<h4>Files</h4>' + files.map(f => `<details open><summary><code>${esc(out + f)}</code></summary>${secPre(secs.get(out + f))}</details>`).join('');
    }
    if (cell.product.length) {
      html += '<h4>Product</h4>' + cell.product.map(f => `<details${cell.product.length > 8 ? '' : ' open'}><summary><code>${esc(via + f)}</code></summary>${secPre(secs.get(via + f))}</details>`).join('');
    }
    // An inputs file the loader leaves out isn't the cell's.
    const inputs = secs.get(out + 'inputs');
    if (inputs !== undefined && !inputs.dropped) {
      html += `<h4>Inputs file</h4><details><summary><code>${esc(out + 'inputs')}</code></summary>${secPre(inputs)}</details>`;
    }
    if (cell.inputs) {
      html += '<h4>Input lines</h4>';
      if (!cell.inputs.length) html += '<p class="muted">The cell wrote no files, so its inputs file maps none.</p>';
      for (const m of cell.inputs) {
        html += `<div><code>${esc(m.path)}</code> `;
        if (m.all) html += 'depends on all of the cell’s inputs.</div>';
        else if (!m.ranges.length) html += 'comes from no input lines.</div>';
        else html += 'comes from:</div><div class="excerpt">' + m.ranges.map(r =>
          `<div><code>${esc(r.section)}${r.start ? `:${r.start}-${r.end}` : ''}</code></div>${rangeLines(row.archive, r)}`).join('') + '</div>';
      }
    } else if (M.ranges && cell.present && ['accepted', 'rejected', 'panicked'].includes(cell.state)) {
      html += '<p class="muted">The cell has no inputs file the view can read; the problems say why.</p>';
    }
    return html;
  }

  function caseDetail(caseName) {
    const found = rows.get(caseName);
    if (!found) return `<p>No case ${esc(caseName)}.</p>`;
    const { corpus, row } = found;
    const archive = M.archives.find(a => a.path === row.archive);
    const own = (archive ? archive.sections : []).filter(s => {
      if (s.dropped) return false;
      if (row.prefix) return s.name.startsWith(row.prefix) && !/^(out|via)\//.test(s.name.slice(row.prefix.length));
      return !/^(out|via|variant|perturbation)\//.test(s.name);
    });
    const variants = row.kind === 'base' ? corpus.rows.filter(r => r.archive === row.archive && r.kind !== 'base') : [];
    return `<h3>${esc(caseName)} <span class="badge">${esc(row.kind)}</span></h3><p>${text(row.description)}</p>` +
      dl([
        ['archive', `<code>${esc(row.archive)}</code>`],
        ['properties', row.properties.length ? row.properties.map(p => propChip(p.name) + (p.how ? ` <span class="muted">${esc(p.how)}</span>` : '')).join(' ') : '<span class="muted">none</span>'],
        variants.length && ['variants', variants.map(v => `<span class="chip" ${sel('case', v.case)}>${esc(v.kind + '/' + v.name)}</span>`).join(' ')],
        ['cells', row.cells.map(c => `<span class="chip" ${sel('cell', caseName, c.column)}>${esc(c.column)}: ${esc(c.outcome || 'no cell')}</span>`).join(' ')],
      ]) +
      (row.prefix ? '<p class="muted">A variant’s inputs are the base’s, with its own laid over them and its deletions removed.</p>' : '') +
      '<h4>Sections</h4>' + (own.length ? own.map(s => `<details open><summary><code>${esc(s.name)}</code></summary>${secPre(s)}</details>`).join('') : '<p class="muted">none</p>');
  }

  function typeDetail(id) {
    const t = types.get(id);
    if (!t) return `<p>No type ${esc(id)}.</p>`;
    const corpus = corpusOfType.get(id);
    return `<h3>${esc(t.raw ? 'raw input view' : shortType(t.goType))} <span class="badge">${t.raw ? 'raw input view' : t.corpus ? 'corpus type' : 'stage'}</span></h3>` +
      `<p>${text(t.description)}</p>` +
      dl([
        ['Go type', `<code>${esc(t.goType)}</code>`],
        t.corpus && ['corpus', `<code>testdata/${esc(t.corpus)}/</code>`],
        ['depth', String(t.depth)],
        t.packages.length && ['registered by', t.packages.map(pkgChip).join(' ')],
        ['lifts in', (liftsTo.get(id) || []).map(c => colChip(c.name)).join(' ') || '<span class="muted">none</span>'],
        ['lifts out', (liftsFrom.get(id) || []).map(c => colChip(c.name)).join(' ') || '<span class="muted">none</span>'],
        ['suites', (suitesOn.get(id) || []).map(c => colChip(c.name)).join(' ') || '<span class="muted">none</span>'],
        corpus && ['perturbations', corpus.perturbations.length ? `<button class="link" ${sel('perturbations', corpus.name)}>${corpus.perturbations.length}</button>` : '<span class="muted">none</span>'],
      ]);
  }

  function perturbationsDetail(corpusName) {
    const corpus = corpora.get(corpusName);
    return `<h3>Perturbations of <code>testdata/${esc(corpusName)}/</code></h3><table><tr><th>perturbation</th><th>gives</th><th>keeps</th><th>variants</th></tr>` +
      corpus.perturbations.map(tr => `<tr><td><span class="chip" ${sel('perturbation', corpusName, tr.name)}>${esc(tr.name)}</span></td><td>${tr.gives.map(propChip).join(' ')}</td><td>${tr.keeps.map(propChip).join(' ')}</td><td>${corpus.rows.filter(r => r.kind === 'perturbation' && r.name === tr.name).length}</td></tr>`).join('') + '</table>';
  }

  function perturbationDetail(corpusName, name) {
    const corpus = corpora.get(corpusName);
    const tr = corpus && corpus.perturbations.find(t => t.name === name);
    if (!tr) return `<p>No perturbation ${esc(name)}.</p>`;
    const variants = corpus.rows.filter(r => r.kind === 'perturbation' && r.name === name);
    return `<h3>${esc(name)} <span class="badge">perturbation</span></h3><p>${text(tr.description)}</p>` +
      dl([
        ['corpus', `<code>testdata/${esc(corpusName)}/</code>`],
        ['owner', pkgChip(tr.owner)],
        ['gives', tr.gives.map(propChip).join(' ') || '<span class="muted">nothing</span>'],
        ['keeps', tr.keeps.map(propChip).join(' ') || '<span class="muted">nothing</span>'],
        ['probe', tr.probe ? 'yes' : 'no'],
        ['variants', `${variants.length} <button class="link" data-filter-perturbation="${esc(perturbationKey(corpusName, name))}">show their rows</button>`],
      ]);
  }

  function propertyDetail(name) {
    const p = props.get(name);
    if (!p) return `<p>No property ${esc(name)}.</p>`;
    const rejecting = M.columns.filter(c => c.rejects.includes(name)).map(c => c.name);
    const giving = [], keeping = [];
    for (const c of M.corpora) for (const tr of c.perturbations) {
      if (tr.gives.includes(name)) giving.push([c.name, tr.name]);
      if (tr.keeps.includes(name)) keeping.push([c.name, tr.name]);
    }
    const trChip = ([c, n]) => `<span class="chip" ${sel('perturbation', c, n)}>${esc(n)}</span>`;
    let stating = 0;
    for (const c of M.corpora) for (const r of c.rows) if (r.properties.some(s => s.name === name)) stating++;
    return `<h3>${esc(name)} <span class="badge">property</span></h3><p>${text(p.description)}</p>` +
      dl([
        ['registered by', p.packages.map(pkgChip).join(' ')],
        ['rejected by', rejecting.map(colChip).join(' ') || '<span class="muted">no column</span>'],
        ['given by', giving.map(trChip).join(' ') || '<span class="muted">no perturbation</span>'],
        ['kept by', keeping.map(trChip).join(' ') || '<span class="muted">no perturbation</span>'],
        ['stated by', `${stating} case${stating === 1 ? '' : 's'} <button class="link" data-filter-property="${esc(name)}">show their rows</button>`],
      ]);
  }

  function packageDetail(dir) {
    const p = pkgs.get(dir);
    if (!p) return `<p>No package ${esc(dir)}.</p>`;
    const owned = M.columns.filter(c => c.owner === dir).map(c => c.name);
    const used = M.columns.filter(c => c.users.includes(dir)).map(c => c.name);
    const trs = [];
    for (const c of M.corpora) for (const tr of c.perturbations) if (tr.owner === dir) trs.push(`<span class="chip" ${sel('perturbation', c.name, tr.name)}>${esc(tr.name)}</span>`);
    return `<h3><span class="swatch" style="background:${colour(dir)}"></span>${esc(dir)} <span class="badge">package</span></h3>` +
      dl([
        ['registry', `<code>${esc(p.registry)}</code>, format ${p.format}`],
        ['root package', p.rootPackage ? 'yes: it runs the root-package check' : 'no'],
        ['Codes', p.codes ? 'supplied' : 'not supplied'],
        ['Positions', p.positions ? 'supplied' : 'not supplied'],
        ['owns', owned.map(colChip).join(' ') || '<span class="muted">no column</span>'],
        ['uses', used.map(colChip).join(' ') || '<span class="muted">no lift</span>'],
        ['perturbations', trs.join(' ') || '<span class="muted">none</span>'],
      ]) +
      '<h4>Corpus checks</h4>' + (p.checks.length ? p.checks.map(c => `<details open><summary><b>${esc(c.name)}</b> ${text(c.description)}</summary>` +
        (c.read ? (c.findings.length ? pre(c.findings.join('\n')) : '<p class="muted">no findings</p>') : '<p class="muted">The view can’t read its findings; the problems say why.</p>') + '</details>').join('') : '<p class="muted">none</p>');
  }

  function problemsDetail() {
    return `<h3>Problems</h3><p class="muted">What the loader found that it can’t show as it is.</p><ul>` +
      M.problems.map(p => `<li>${p.where ? `<code>${esc(p.where)}</code>: ` : ''}${esc(p.msg)}</li>`).join('') + '</ul>';
  }

  function overview() {
    return '<p>Select a node of the graph, a column, a case or a cell.</p>' +
      dl([
        ['packages', M.packages.map(p => pkgChip(p.dir)).join(' ')],
        ['corpora', M.corpora.map(c => `<code>testdata/${esc(c.name)}/</code> <span class="muted">${c.rows.length} cases</span>`).join('<br>')],
        ['properties', M.properties.map(p => propChip(p.name)).join(' ') || '<span class="muted">none</span>'],
      ]);
  }

  const DETAIL = {
    column: k => [columnDetail(k[0]), pathKeys(k[0])],
    cell: k => [cellDetail(k[0], k[1]), pathKeys(k[1], (rows.get(k[0]) || { corpus: {} }).corpus.name)],
    case: k => [caseDetail(k[0]), []],
    type: k => [typeDetail(k[0]), [`type:${k[0]}`]],
    perturbations: k => [perturbationsDetail(k[0]), [`type:${(corpora.get(k[0]) || {}).type}`]],
    perturbation: k => [perturbationDetail(k[0], k[1]), [`type:${(corpora.get(k[0]) || {}).type}`]],
    property: k => [propertyDetail(k[0]), M.columns.filter(c => c.rejects.includes(k[0])).map(c => `col:${c.name}`)],
    package: k => [packageDetail(k[0]), M.columns.filter(c => c.owner === k[0]).map(c => `col:${c.name}`)],
    problems: () => [problemsDetail(), []],
  };

  function select(kind, keys) {
    selected = { kind, keys };
    const [html, hl] = DETAIL[kind](keys);
    document.getElementById('detail').innerHTML = html;
    document.getElementById('detail-pane').scrollTop = 0;
    highlight(hl);
    renderMatrix();
  }

  document.addEventListener('click', e => {
    const t = e.target.closest('[data-sel],[data-filter-perturbation],[data-filter-property]');
    if (!t || e.target.closest('a')) return;
    if (t.dataset.filterPerturbation !== undefined) {
      const s = document.querySelector('[data-f="perturbation"]');
      s.value = filter.perturbation = t.dataset.filterPerturbation;
      renderMatrix();
      return;
    }
    if (t.dataset.filterProperty !== undefined) {
      const s = document.querySelector('[data-f="property"]');
      s.value = filter.property = t.dataset.filterProperty;
      renderMatrix();
      return;
    }
    const [kind, ...keys] = JSON.parse(t.dataset.sel);
    e.stopPropagation();
    select(kind, keys);
  });

  renderHeader();
  renderGraph();
  renderFilters();
  renderMatrix();
  document.getElementById('detail').innerHTML = overview();
  window.addEventListener('resize', () => { drawEdges(); highlight(lit); });
})();
