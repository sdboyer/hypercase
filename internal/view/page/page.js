'use strict';
// hypercase view: renders the model in the script element #model, which is
// the page's whole input. The matrix shows a row for each input and a
// column for each test, each square a hypercase; the selected pane expands
// whatever is selected. Nothing is fetched.
(function () {
  const M = JSON.parse(document.getElementById('model').textContent);
  const X = M.matrix;
  const C = M.changes || null;

  // ---- helpers ----
  const ESC = { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' };
  const esc = s => String(s).replace(/[&<>"']/g, c => ESC[c]);
  const text = t => (t || []).map(seg => /^https?:\/\//i.test(seg.url || '')
    ? `<a href="${esc(seg.url)}" target="_blank" rel="noopener">${esc(seg.text)}</a>`
    : esc(seg.text)).join('');
  const plain = t => (t || []).map(seg => seg.text).join('');
  const shortType = t => {
    if (!t) return '';
    if (t.startsWith('raw:')) return 'raw input view';
    const star = t.startsWith('*') ? '*' : '';
    const s = t.replace(/^\*/, '');
    return star + s.slice(s.lastIndexOf('/') + 1);
  };
  const plural = (n, one, many) => `${n} ${n === 1 ? one : (many || one + 's')}`;
  const sel = (kind, ...keys) => `data-sel="${esc(JSON.stringify([kind, ...keys]))}"`;
  const lines = data => {
    if (!data) return [];
    const ls = data.split('\n');
    if (ls[ls.length - 1] === '') ls.pop();
    return ls;
  };
  const dl = pairs => '<dl>' + pairs.filter(p => p).map(([k, v]) => `<dt>${esc(k)}</dt><dd>${v}</dd>`).join('') + '</dl>';
  const pre = data => `<pre>${esc(data)}</pre>`;
  const secPre = s => !s ? pre('') : s.base64
    ? `<p class="muted">${atob(s.data).length} bytes that aren’t UTF-8, not shown.</p>` : pre(s.data);
  const ISSUE92 = '<a href="https://github.com/sdboyer/hypercase/issues/92" target="_blank" rel="noopener">sdboyer/hypercase#92</a>';

  // ---- indexes ----
  const cols = new Map(M.columns.map(c => [c.name, c]));
  const corpora = new Map(M.corpora.map(c => [c.name, c]));
  const sections = new Map(M.archives.map(a => [a.path, new Map(a.sections.map(s => [s.name, s]))]));
  const rows = new Map(); // case → {corpus, row}
  for (const c of M.corpora) for (const r of c.rows) rows.set(r.case, { corpus: c, row: r });
  const inputs = new Map(); // archive → {block, input}
  for (const b of X.blocks) for (const i of b.inputs) inputs.set(i.archive, { block: b, input: i });
  const hkey = (archive, test) => archive + '\u0000' + test;
  const hypercases = new Map();
  for (const b of X.blocks) for (const i of b.inputs) for (const h of i.hypercases) hypercases.set(hkey(i.archive, h.test), h);
  const changes = new Map();
  if (C) for (const h of C.hypercases) changes.set(hkey(h.archive, h.test), h);
  const cellOf = (caseName, test) => {
    const f = rows.get(caseName);
    return f ? f.row.cells.find(c => c.column === test) : undefined;
  };
  const siblingLabel = caseName => {
    const f = rows.get(caseName);
    if (!f) return caseName;
    return f.row.kind === 'base' ? 'base' : f.row.name;
  };
  const KIND = { base: 'base', variant: 'hand-written variant', perturbation: 'perturbation' };
  const KINDS = { base: 'base', variant: 'hand-written variants', perturbation: 'perturbations' };
  const isLift = name => (cols.get(name) || {}).kind === 'lift';
  // consumers lists the tests whose path passes through a lift.
  const consumers = name => M.columns.filter(c => (c.paths || []).some(p => p.lifts.includes(name))).map(c => c.name);

  // ---- state ----
  let mode = 'state'; // or 'changes'
  let selected = null; // [kind, ...keys]
  let only = ''; // a stated name the matrix is filtered by
  try {
    const h = JSON.parse(decodeURIComponent(location.hash.slice(1)) || 'null');
    if (h && (h.mode === 'state' || (h.mode === 'changes' && C))) mode = h.mode;
    if (h && Array.isArray(h.sel)) selected = h.sel;
  } catch (e) { /* a hash this page didn't write */ }
  const remember = () => {
    try { history.replaceState(null, '', '#' + encodeURIComponent(JSON.stringify({ mode, sel: selected }))); } catch (e) { /* history this page can't write */ }
  };

  // ---- header ----
  function renderHeader() {
    const commit = r => r.commit ? ` <code>${esc(r.commit.slice(0, 12))}</code>` : '';
    const toggle = C
      ? `<span class="toggle"><button class="${mode === 'state' ? 'on' : ''}" data-mode="state">state</button><button class="${mode === 'changes' ? 'on' : ''}" data-mode="changes">changes since ${esc(C.base.name)}</button></span>`
      : '';
    document.getElementById('top').innerHTML =
      `<h1>hypercase view</h1><span>${esc(M.rev.name)}${commit(M.rev)}</span>` +
      (C ? `<span class="muted">base ${esc(C.base.name)}${commit(C.base)}</span>` : '') +
      `<span class="muted">corpus root <code>${esc(M.root)}</code></span>` + toggle +
      (M.problems.length ? `<button class="link" ${sel('problems')}>${plural(M.problems.length, 'problem')}</button>` : '');
  }

  // ---- filter ----
  function renderFilters() {
    const names = M.properties.map(p => p.name);
    document.getElementById('filters').innerHTML = names.length
      ? `<label>inputs that state <select data-f="only"><option value="">anything</option>${names.map(n => `<option${n === only ? ' selected' : ''}>${esc(n)}</option>`).join('')}</select></label>`
      : '';
  }
  // states reports whether some sibling of an input states a name.
  const states = (input, name) => input.siblings.some(s => (rows.get(s).row.properties || []).some(p => p.name === name));

  // ---- matrix ----
  function stateCell(input, h) {
    const n = h.cases.length, na = h.na.length;
    const why = h.cut.length || na || input.declined.length || h.noOutcome.length;
    const naText = na ? `<span class="na">${n ? '· ' : ''}${na} n/a</span>` : '';
    if (!n) return { cls: 'empty' + (why ? ' why' : ''), body: naText, title: na ? `${na} n/a: skipped by the test’s probe` : 'no case: no sibling reaches the test' };
    const title = plural(n, 'case') + (h.frozen ? ` · ${h.frozen} frozen` : '') + (h.unmet ? ` · ${h.unmet} unmet` : '') + (na ? ` · ${na} n/a` : '');
    return { cls: `m-${h.mark}`, body: `<span class="dot"></span><span class="n">${n}</span>${naText}`, title };
  }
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
  function changeCell(input, h) {
    const hc = changes.get(hkey(input.archive, h.test));
    if (!hc) return { cls: 'empty', body: '', title: 'unchanged' };
    const t = tally(hc);
    const parts = [];
    if (t.add) parts.push(`<span class="add">+${t.add}</span>`);
    if (t.del) parts.push(`<span class="del">−${t.del}</span>`);
    if (t.chg) parts.push(`<span class="chg">~${t.chg}</span>`);
    if (!parts.length) parts.push('<span class="muted">·</span>');
    return { cls: 'changed', body: parts.join(' '), title: `${t.add} added · ${t.del} removed · ${t.chg} changed` + (t.other ? ` · ${t.other} siblings that are no case moved` : '') };
  }

  function renderMatrix() {
    const tests = X.tests;
    const isSel = (...k) => selected && JSON.stringify(selected) === JSON.stringify(k);
    let html = '<table class="hx"><thead><tr><th class="corner"><span class="muted">inputs</span> ╲ <span class="muted">tests</span></th>';
    for (const t of tests) {
      const c = cols.get(t) || {};
      const dim = only && !(c.rejects || []).includes(only) ? ' dim' : '';
      html += `<th class="test${isSel('test', t) ? ' sel' : ''}${dim}" ${sel('test', t)} title="${esc(plain(c.description))}">${esc(t)}${c.kind === 'lift' ? '<span class="tag">lift</span>' : ''}</th>`;
    }
    html += '</tr></thead><tbody>';
    for (const b of X.blocks) {
      const corpus = corpora.get(b.corpus);
      html += `<tr class="block"><th colspan="${tests.length + 1}">${esc(b.corpus)} <span class="muted">${esc(shortType(corpus.type))} · ${plural(b.inputs.length, 'input')}</span></th></tr>`;
      for (const input of b.inputs) {
        const dim = only && !states(input, only) ? ' dim' : '';
        const more = input.siblings.length - 1;
        html += `<tr class="${dim}"><th class="input${isSel('input', input.archive) ? ' sel' : ''}" ${sel('input', input.archive)}>${esc(input.name)}` +
          (more ? ` <span class="muted" title="${esc(plural(more, 'sibling') + ' besides the base')}">+${more}</span>` : '') + '</th>';
        for (const t of tests) {
          const i = b.reaches.indexOf(t);
          if (i < 0) { html += `<td class="unreach" title="${esc(`${b.corpus} doesn’t reach ${t}`)}"></td>`; continue; }
          const h = input.hypercases[i];
          const cell = mode === 'changes' ? changeCell(input, h) : stateCell(input, h);
          html += `<td class="hc ${cell.cls}${isSel('hypercase', input.archive, t) ? ' sel' : ''}" ${sel('hypercase', input.archive, t)} title="${esc(cell.title)}">${cell.body}</td>`;
        }
        html += '</tr>';
      }
    }
    html += '</tbody></table>';
    if (C && mode === 'changes' && (C.inputs.length || C.tests.length)) {
      html += '<p class="removed">' +
        (C.inputs.length ? `Inputs only ${esc(C.base.name)} has: ${C.inputs.map(a => `<code>${esc(a)}</code>`).join(', ')}. ` : '') +
        (C.tests.length ? `Tests only ${esc(C.base.name)} has: ${C.tests.map(t => `<code>${esc(t)}</code>`).join(', ')}.` : '') + '</p>';
    }
    document.getElementById('matrix').innerHTML = html;
    document.getElementById('legend').innerHTML = mode === 'changes'
      ? '<span><b class="add">+n</b> cases added</span><span><b class="del">−n</b> removed</span><span><b class="chg">~n</b> changed</span><span><i class="sw unreach"></i> the input’s type doesn’t reach the test</span>'
      : '<span><i class="dot m-met"></i> every case as expected</span><span><i class="dot m-frozen"></i> some case frozen by a known gap</span><span><i class="dot m-unmet"></i> some case unmet</span>' +
        '<span><b>n</b> cases the test ran</span><span><b>n/a</b> skipped by the test’s probe, not counted</span><span><i class="sw unreach"></i> the input’s type doesn’t reach the test</span><span>blank: no case reaches the test; select it to see why</span>';
  }

  // ---- expanding a hypercase ----
  function liftOutcome(caseName, lift) {
    const c = cellOf(caseName, lift);
    return c && c.present ? c.outcome : 'no outcome';
  }
  function pathsHTML(test, paths, corpusName) {
    if (paths === null || paths === undefined) return '<span class="muted">not recorded before registry format 7</span>';
    if (!paths.length) return '<span class="muted">none</span>';
    return paths.map(p => `<div><code>${esc(corpusName)}</code> → ` +
      [...p.lifts].reverse().map(l => `<span class="chip" ${sel('test', l)}>${esc(l)}</span> → `).join('') + `<b>${esc(test)}</b></div>`).join('');
  }
  function expectation(cell, test) {
    if (!cell || !cell.present) return '';
    let s;
    if (cell.expected.length) s = `expected to err: states ${cell.expected.map(n => `<b>${esc(n)}</b>`).join(', ')}, which ${esc(test)} rejects`;
    else s = '<span class="muted">expected to pass</span>';
    if (cell.state === 'panicked' && !cell.frozen) s += ' <b class="bad">panicked: never expected</b>';
    else if (cell.unmet) s += ` <b class="bad">unmet: it ${cell.expected.length ? 'didn’t err' : 'erred'}</b>`;
    return s;
  }
  function gapHTML(cell) {
    if (!cell || !cell.gap) return '';
    return `${cell.frozen ? '<span class="frozen">frozen</span> ' : ''}${text(cell.gap)}`;
  }
  function declinedHTML(input, d) {
    const corpus = corpora.get(inputs.get(input.archive).block.corpus);
    const tr = corpus.perturbations.find(t => t.name === d.perturbation) || {};
    const head = `<b>${esc(d.perturbation)}</b>`;
    if (d.by === 'gate') return `${head}: the base states ${d.names.map(n => `<b>${esc(n)}</b>`).join(', ')}, which ${esc(d.perturbation)} neither gives nor keeps`;
    if (d.by === 'probe') return `${head}: its probe declined the base; no file records why (${ISSUE92})`;
    return `${head}: no sibling, and neither the gate nor a probe explains why${tr.probe ? '' : ' <span class="muted">(it has no probe)</span>'}`;
  }

  function hypercaseDetail(archive, test) {
    const f = inputs.get(archive);
    const h = hypercases.get(hkey(archive, test));
    if (!f || !h) return `<p>No hypercase of ${esc(archive)} under ${esc(test)}.</p>`;
    const { block, input } = f;
    const col = cols.get(test) || {};
    let html = `<h3><span class="chip" ${sel('input', archive)}>${esc(input.name)}</span> <span class="muted">×</span> <span class="chip" ${sel('test', test)}>${esc(test)}</span></h3>`;
    const n = h.cases.length, na = h.na.length;
    html += `<p class="sum">${plural(n, 'case')}${h.frozen ? ` · ${h.frozen} frozen` : ''}${h.unmet ? ` · <b class="bad">${h.unmet} unmet</b>` : ''}${na ? ` · ${na} n/a` : ''}</p>`;
    if (mode === 'changes' && C) html += changesHTML(archive, test);
    const reached = n + na;
    html += dl([
      ['consumes', col.kind === 'lift' ? `<code>${esc(shortType(col.from))}</code>, making <code>${esc(shortType(col.to))}</code>` : `<code>${esc(shortType(col.consumes))}</code>`],
      ['reaches it through', pathsHTML(test, h.paths, block.corpus)],
      ['axes', `siblings: ${reached} of ${input.siblings.length} reach ${esc(test)} · paths: ${h.paths ? Math.max(h.paths.length, 1) : '?'} · test variants: 1`],
    ]);
    if (n) {
      // Known gaps that several cases share are listed once, by number.
      const gapCount = new Map();
      for (const s of h.cases) { const g = plain(cellOf(s, test).gap); if (g) gapCount.set(g, (gapCount.get(g) || 0) + 1); }
      const shared = [...gapCount.values()].some(c => c > 1);
      const gapNo = new Map(), gapCells = [];
      const gapCol = cell => {
        if (!cell.gap) return '';
        if (!shared) return gapHTML(cell);
        const g = plain(cell.gap);
        if (!gapNo.has(g)) { gapNo.set(g, gapNo.size + 1); gapCells.push(cell); }
        return `${cell.frozen ? '<span class="frozen">frozen</span> ' : ''}<span class="gapno">${gapNo.get(g)}</span>`;
      };
      html += '<h4>Cases</h4><table class="cases"><tr><th>sibling</th><th>outcome</th><th>expectation</th><th>known gap</th></tr>';
      let kind = '';
      for (const s of h.cases) {
        const r = rows.get(s).row, cell = cellOf(s, test);
        if (r.kind !== kind) { kind = r.kind; html += `<tr class="group"><td colspan="4">${esc(KINDS[kind] || kind)}</td></tr>`; }
        html += `<tr><td><span class="chip" ${sel('case', s, test)}>${esc(siblingLabel(s))}</span></td><td><code class="o s-${esc(cell.state)}">${esc(cell.outcome)}</code></td><td>${expectation(cell, test)}</td><td>${gapCol(cell)}</td></tr>`;
      }
      html += '</table>';
      if (gapCells.length) {
        html += '<h5>Known gaps</h5><ol class="gaps">' + gapCells.map(c => `<li><span class="muted">${plural(gapCount.get(plain(c.gap)), 'case')}:</span> ${text(c.gap)}</li>`).join('') + '</ol>';
      }
    } else {
      html += `<p>No case: no sibling of ${esc(input.name)} ${na ? 'that reaches ' + esc(test) + ' is for it' : 'reaches ' + esc(test)}.</p>`;
    }
    if (na) {
      html += `<h4>n/a</h4><p class="muted">Siblings that reach ${esc(test)} and that its probe says aren’t for it. Not counted.</p><ul>` +
        h.na.map(s => `<li><span class="chip" ${sel('case', s, test)}>${esc(siblingLabel(s))}</span> ${esc(cellOf(s, test).detail)}</li>`).join('') + '</ul>';
    }
    const absent = h.cut.length + input.declined.length + h.noOutcome.length;
    if (absent) {
      const parts = [];
      if (h.cut.length) parts.push(`${plural(h.cut.length, 'sibling')} cut on the way`);
      if (input.declined.length) parts.push(`${plural(input.declined.length, 'perturbation')} that made no sibling`);
      if (h.noOutcome.length) parts.push(`${plural(h.noOutcome.length, 'sibling')} with no outcome`);
      html += `<details${n ? '' : ' open'}><summary>Not here: ${parts.join(', ')}</summary>`;
      const byLift = new Map();
      for (const c of h.cut) { if (!byLift.has(c.lift)) byLift.set(c.lift, []); byLift.get(c.lift).push(c.case); }
      for (const [lift, cut] of byLift) {
        html += `<h5>Cut at ${esc(lift)}, which rejected ${cut.length === 1 ? 'it' : 'them'}: <button class="link" ${sel('hypercase', archive, lift)}>${esc(input.name)} × ${esc(lift)}</button></h5><ul>` +
          cut.map(c => `<li><span class="chip" ${sel('case', c, lift)}>${esc(siblingLabel(c))}</span> <code>${esc(liftOutcome(c, lift))}</code></li>`).join('') + '</ul>';
      }
      if (input.declined.length) {
        html += '<h5>Perturbations that made no sibling</h5><ul>' + input.declined.map(d => `<li>${declinedHTML(input, d)}</li>`).join('') + '</ul>';
      }
      if (h.noOutcome.length) {
        html += `<h5>No outcome under ${esc(test)}</h5><ul>` + h.noOutcome.map(s => `<li><span class="chip" ${sel('sibling', s)}>${esc(siblingLabel(s))}</span></li>`).join('') + '</ul>';
      }
      html += '</details>';
    }
    return html;
  }

  // ---- changes in a hypercase ----
  const liftOf = outcome => (outcome || '').replace(/^stopped /, '');
  function cause(m) {
    const k = m.kind, name = m.name;
    if (m.to === 'case') {
      if (m.from === 'none') return k === 'base' ? 'new here' : k === 'variant' ? 'new hand-written variant' : k === 'perturbation' ? `perturbation ${esc(name)} now applies` : 'new sibling';
      if (m.from === 'cut') return `now reached: cut at ${esc(liftOf(m.fromOutcome))} before`;
      if (m.from === 'na') return 'no longer skipped by the probe';
      return 'now has an outcome';
    }
    if (m.from === 'case') {
      if (m.to === 'none') return k === 'base' ? 'gone: the input or the test is' : k === 'variant' ? 'hand-written variant removed' : k === 'perturbation' ? `perturbation ${esc(name)} no longer applies` : 'sibling removed';
      if (m.to === 'cut') return `now cut at ${esc(liftOf(m.toOutcome))}`;
      if (m.to === 'na') return `now skipped by the probe: ${esc(m.toOutcome.replace(/^skipped /, ''))}`;
      return 'no outcome now';
    }
    const st = { none: 'absent', cut: 'cut', na: 'n/a', nooutcome: 'no outcome' };
    return `${st[m.from] || esc(m.from)} → ${st[m.to] || esc(m.to)}`;
  }
  function memberDetails(m) {
    const out = [];
    if (m.fromOutcome !== m.toOutcome && m.fromOutcome && m.toOutcome) out.push(`<code>${esc(m.fromOutcome)}</code> → <code>${esc(m.toOutcome)}</code>`);
    if (m.expected) out.push(`expected to err for ${m.fromExpected.length ? m.fromExpected.map(esc).join(', ') : 'nothing'} → ${m.toExpected.length ? m.toExpected.map(esc).join(', ') : 'nothing'}`);
    if (m.gap) out.push(!m.fromGap ? `known gap added: ${esc(m.toGap)}` : !m.toGap ? `known gap removed: ${esc(m.fromGap)}` : `known gap now: ${esc(m.toGap)}`);
    if (m.files.length) out.push('bytes of ' + m.files.map(f => `<code>${esc(f)}</code>`).join(', '));
    if (m.inputs) out.push('which input lines its files come from (its inputs file)');
    return out.join('<br>');
  }
  function changesHTML(archive, test) {
    const hc = changes.get(hkey(archive, test));
    if (!hc) return `<div class="chgbox"><p class="muted">Nothing changed here since ${esc(C.base.name)}.</p></div>`;
    const groups = { add: [], del: [], chg: [], other: [] };
    for (const m of hc.members) {
      if (m.to === 'case' && m.from !== 'case') groups.add.push(m);
      else if (m.from === 'case' && m.to !== 'case') groups.del.push(m);
      else if (m.from === 'case' && m.to === 'case') groups.chg.push(m);
      else groups.other.push(m);
    }
    const label = m => `<span class="chip" ${rows.has(m.case) ? sel('case', m.case, test) : ''}>${esc(m.kind === 'base' ? 'base' : m.name || m.case)}</span>`;
    // Members whose change reads the same are listed together, once.
    const list = (ms, withCause) => {
      const byText = new Map();
      for (const m of ms) {
        const d = memberDetails(m);
        const t = (withCause ? cause(m) : '') + (d ? `<div class="sub">${d}</div>` : '');
        if (!byText.has(t)) byText.set(t, []);
        byText.get(t).push(m);
      }
      return '<ul>' + [...byText].map(([t, ms]) => `<li>${ms.map(label).join(' ')} ${t}</li>`).join('') + '</ul>';
    };
    let html = `<div class="chgbox"><h4>Since ${esc(C.base.name)}</h4>`;
    if (groups.add.length) html += `<h5>${plural(groups.add.length, 'case')} added</h5>${list(groups.add, true)}`;
    if (groups.del.length) html += `<h5>${plural(groups.del.length, 'case')} removed</h5>${list(groups.del, true)}`;
    if (groups.chg.length) html += `<h5>${plural(groups.chg.length, 'case')} changed</h5>${list(groups.chg, false)}`;
    if (groups.other.length) html += `<details><summary>${plural(groups.other.length, 'sibling')} that ${groups.other.length === 1 ? 'is' : 'are'} no case at either revision moved</summary>${list(groups.other, true)}</details>`;
    return html + '</div>';
  }

  // ---- one case: a sibling under a test ----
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
  function caseDetail(caseName, test) {
    const found = rows.get(caseName);
    if (!found) return `<p>No sibling ${esc(caseName)}.</p>`;
    const { row } = found;
    const cell = cellOf(caseName, test);
    const secs = sections.get(row.archive);
    const input = inputs.get(row.archive).input;
    let html = `<p><button class="link" ${sel('hypercase', row.archive, test)}>← ${esc(input.name)} × ${esc(test)}</button></p>` +
      `<h3><span class="chip" ${sel('sibling', caseName)}>${esc(siblingLabel(caseName))}</span> <span class="muted">×</span> ${esc(test)} <span class="badge">${esc(KIND[row.kind] || row.kind)}</span></h3>`;
    if (!cell || !cell.present) return html + '<p class="muted">No outcome here.</p>';
    html += dl([
      ['outcome', `<code class="o s-${esc(cell.state)}">${esc(cell.outcome)}</code>`],
      ['expectation', expectation(cell, test)],
      cell.gap && ['known gap', gapHTML(cell)],
      ['sibling', `${esc(caseName)} ${text(row.description)}`],
      ['archive', `<code>${esc(row.archive)}</code>`],
    ]);
    const out = row.prefix + 'out/' + test + '/';
    const via = row.prefix + 'via/' + test + '/';
    const files = [...cell.files].sort((a, b) => (b === 'error.txt') - (a === 'error.txt') || (a < b ? -1 : 1));
    if (files.length) html += '<h4>Files</h4>' + files.map(f => `<details open><summary><code>${esc(out + f)}</code></summary>${secPre(secs.get(out + f))}</details>`).join('');
    if (cell.product.length) html += '<h4>Product</h4>' + cell.product.map(f => `<details${cell.product.length > 8 ? '' : ' open'}><summary><code>${esc(via + f)}</code></summary>${secPre(secs.get(via + f))}</details>`).join('');
    if (cell.inputs) {
      html += '<h4>Input lines</h4>';
      if (!cell.inputs.length) html += '<p class="muted">The case wrote no files, so nothing maps to its input.</p>';
      for (const m of cell.inputs) {
        html += `<div><code>${esc(m.path)}</code> `;
        if (m.all) html += 'depends on all of its input.</div>';
        else if (!m.ranges.length) html += 'comes from no input lines.</div>';
        else html += 'comes from:</div><div class="excerpt">' + m.ranges.map(r =>
          `<div><code>${esc(r.section)}${r.start ? `:${r.start}-${r.end}` : ''}</code></div>${rangeLines(row.archive, r)}`).join('') + '</div>';
      }
    }
    return html;
  }

  // ---- a sibling ----
  function siblingDetail(caseName) {
    const found = rows.get(caseName);
    if (!found) return `<p>No sibling ${esc(caseName)}.</p>`;
    const { corpus, row } = found;
    const archive = M.archives.find(a => a.path === row.archive);
    const own = (archive ? archive.sections : []).filter(s => {
      if (s.dropped) return false;
      if (row.prefix) return s.name.startsWith(row.prefix) && !/^(out|via)\//.test(s.name.slice(row.prefix.length));
      return !/^(out|via|variant|perturbation)\//.test(s.name);
    });
    const tr = row.kind === 'perturbation' ? corpus.perturbations.find(t => t.name === row.name) : null;
    const input = inputs.get(row.archive).input;
    return `<p><button class="link" ${sel('input', row.archive)}>← ${esc(input.name)}</button></p>` +
      `<h3>${esc(siblingLabel(caseName))} <span class="badge">${esc(KIND[row.kind] || row.kind)}</span></h3><p>${text(row.description)}</p>` +
      dl([
        ['states', row.properties.length ? row.properties.map(p => `<b>${esc(p.name)}</b>` + (p.how ? ` <span class="muted">${esc(p.how)}</span>` : '')).join(', ') : '<span class="muted">nothing</span>'],
        tr && ['perturbation', `${text(tr.description)}${tr.gives.length ? `<br>gives ${tr.gives.map(esc).join(', ')}` : ''}${tr.keeps.length ? `<br>keeps ${tr.keeps.map(esc).join(', ')}` : ''}`],
        ['archive', `<code>${esc(row.archive)}</code>`],
      ]) +
      (row.prefix ? '<p class="muted">A variant’s input is the base’s, with its own sections laid over it and its deletions removed.</p>' : '') +
      '<h4>Sections</h4>' + (own.length ? own.map(s => `<details open><summary><code>${esc(s.name)}</code></summary>${secPre(s)}</details>`).join('') : '<p class="muted">none</p>');
  }

  // ---- an input ----
  function inputDetail(archive) {
    const f = inputs.get(archive);
    if (!f) return `<p>No input ${esc(archive)}.</p>`;
    const { block, input } = f;
    const corpus = corpora.get(block.corpus);
    const base = rows.get(input.siblings[0]).row;
    let html = `<h3>${esc(input.name)} <span class="badge">input</span></h3><p>${text(base.description)}</p>` +
      dl([
        ['archive', `<code>${esc(archive)}</code>`],
        ['corpus', `${esc(block.corpus)} <span class="muted">${esc(shortType(corpus.type))}</span>`],
        ['siblings', String(input.siblings.length)],
      ]);
    html += '<h4>Siblings</h4><table><tr><th>sibling</th><th>kind</th><th>states</th></tr>' + input.siblings.map(s => {
      const r = rows.get(s).row;
      return `<tr><td><span class="chip" ${sel('sibling', s)}>${esc(siblingLabel(s))}</span></td><td>${esc(KIND[r.kind] || r.kind)}</td><td>${r.properties.map(p => esc(p.name) + (p.how ? ` <span class="muted">${esc(p.how)}</span>` : '')).join(', ')}</td></tr>`;
    }).join('') + '</table>';
    if (input.declined.length) html += '<h4>Perturbations that made no sibling</h4><ul>' + input.declined.map(d => `<li>${declinedHTML(input, d)}</li>`).join('') + '</ul>';
    const lifts = block.reaches.filter(isLift);
    if (lifts.length) {
      html += '<h4>Through the lifts</h4><p class="muted">Each sibling’s outcome at each lift it meets: a lift that rejects it cuts its path.</p><table><tr><th>sibling</th>' + lifts.map(l => `<th>${esc(l)}</th>`).join('') + '</tr>' +
        input.siblings.map(s => `<tr><td>${esc(siblingLabel(s))}</td>` + lifts.map(l => {
          const c = cellOf(s, l);
          if (!c || !c.present) return '<td><span class="muted">—</span></td>';
          const v = c.state === 'stopped' ? `<span class="muted">cut at ${esc(c.detail)}</span>` : `<code class="o s-${esc(c.state)}">${esc(c.outcome)}</code>`;
          return `<td><button class="link plain" ${sel('case', s, l)}>${v}</button></td>`;
        }).join('') + '</tr>').join('') + '</table>';
    }
    html += '<h4>Hypercases</h4><ul class="hlist">' + input.hypercases.map(h => {
      const s = stateCell(input, h);
      return `<li><button class="link" ${sel('hypercase', archive, h.test)}>${esc(h.test)}</button> <span class="hc ${s.cls}">${s.body || '<span class="muted">no case</span>'}</span></li>`;
    }).join('') + '</ul>';
    return html;
  }

  // ---- a test ----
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
  function testDetail(name) {
    const c = cols.get(name);
    if (!c) return `<p>No test ${esc(name)}.</p>`;
    const declared = c.kind && !c.conflict;
    const reasons = new Map();
    for (const corpus of M.corpora) for (const r of corpus.rows) for (const cell of r.cells) if (cell.column === name && cell.state === 'skipped') reasons.set(cell.detail, (reasons.get(cell.detail) || 0) + 1);
    let probe = '';
    if (c.kind === 'suite') {
      probe = `Not recorded: no registry says whether a test has a probe (${ISSUE92}).`;
      if (reasons.size) probe += ' Its probe’s reasons, from the siblings it skipped:<ul>' + [...reasons].sort().map(([r, n]) => `<li>${esc(r)} <span class="muted">(${n})</span></li>`).join('') + '</ul>';
    } else if (c.kind === 'lift') probe = 'A lift has no probe.';
    const paths = c.paths
      ? c.paths.map(p => pathsHTML(name, [p], p.corpus)).join('')
      : '<span class="muted">not recorded before registry format 7</span>';
    const uses = c.kind === 'lift' ? consumers(name) : [];
    return `<h3>${esc(c.name)} <span class="badge">${c.kind === 'lift' ? 'lift: makes the input of later tests' : c.kind ? 'test' : 'no registry lists it'}</span></h3>` +
      (c.conflict ? `<p>${c.registries.map(r => `<code>${esc(r)}</code>`).join(' and ')} each claim it, so the view shows neither one’s declaration.</p>` : '') +
      `<p>${text(c.description)}</p>` +
      dl([
        declared && ['owner', c.owner ? `<code>${esc(c.owner)}</code>` : '<span class="muted">none</span>'],
        declared && c.kind === 'lift' && c.users.length && ['used by', c.users.map(u => `<code>${esc(u)}</code>`).join(' ')],
        declared && ['consumes', c.kind === 'lift' ? `<code>${esc(shortType(c.from))}</code>, making <code>${esc(shortType(c.to))}</code>` : `<code>${esc(shortType(c.consumes))}</code>`],
        c.bytes && ['product', 'committed under <code>via/' + esc(c.name) + '/</code>'],
        declared && ['reached through', paths],
        declared && ['rejects', c.rejects.length ? c.rejects.map(r => `<b>${esc(r)}</b>`).join(', ') + '<div class="muted">A case that states one of these is expected to err here.</div>' : '<span class="muted">nothing</span>'],
        declared && ['probe', probe],
        c.classifier && ['classifier', `<b>${esc(c.classifier.name)}</b>: ${text(c.classifier.description)}`],
        uses.length && ['input for', uses.map(u => `<span class="chip" ${sel('test', u)}>${esc(u)}</span>`).join(' ')],
      ]) +
      (declared ? `<details><summary>Outputs</summary>${outputsTable(c.outputs, '')}</details>` : '') +
      (c.bytes ? `<details><summary>Product</summary>${outputsTable(c.productFiles, 'via/' + c.name + '/')}</details>` : '');
  }

  function problemsDetail() {
    return '<h3>Problems</h3><p class="muted">What the loader found that it can’t show as it is.</p><ul>' +
      M.problems.map(p => `<li>${p.where ? `<code>${esc(p.where)}</code>: ` : ''}${esc(p.msg)}</li>`).join('') + '</ul>';
  }

  function overview() {
    let hc = 0, withCases = 0, unmet = 0, frozen = 0, cases = 0, na = 0;
    for (const b of X.blocks) for (const i of b.inputs) for (const h of i.hypercases) {
      hc++;
      if (h.cases.length) withCases++;
      if (h.mark === 'unmet') unmet++;
      if (h.mark === 'frozen') frozen++;
      cases += h.cases.length; na += h.na.length;
    }
    const nInputs = X.blocks.reduce((n, b) => n + b.inputs.length, 0);
    let html = '<p>Each row is an <b>input</b>: an archive’s base. Each column is a <b>test</b>; a lift is a test whose output is the input of later tests. ' +
      'Where they meet is a <b>hypercase</b>: the cases the test ran on the input’s siblings, the base, its hand-written variants and its perturbations. ' +
      'Select one to see its cases, and why the siblings that aren’t there aren’t.</p>' +
      dl([
        ['inputs', String(nInputs)],
        ['tests', String(X.tests.length)],
        ['hypercases', `${hc}, of which ${withCases} hold cases`],
        ['cases', `${cases}${na ? ` · ${na} n/a` : ''}`],
        ['unmet', unmet ? `<b class="bad">${plural(unmet, 'hypercase')}</b>` : '<span class="muted">none</span>'],
        ['frozen', frozen ? plural(frozen, 'hypercase') : '<span class="muted">none</span>'],
      ]);
    if (C) {
      let a = 0, d = 0, g = 0;
      for (const h of C.hypercases) { const t = tally(h); a += t.add; d += t.del; g += t.chg; }
      html += `<h4>Since ${esc(C.base.name)}</h4>` + dl([
        ['hypercases changed', String(C.hypercases.length)],
        ['cases', `+${a} −${d} ~${g}`],
      ]);
    }
    return html;
  }

  const DETAIL = {
    hypercase: k => hypercaseDetail(k[0], k[1]),
    input: k => inputDetail(k[0]),
    test: k => testDetail(k[0]),
    case: k => caseDetail(k[0], k[1]),
    sibling: k => siblingDetail(k[0]),
    problems: () => problemsDetail(),
  };

  function renderDetail() {
    const d = document.getElementById('detail');
    d.innerHTML = selected && DETAIL[selected[0]] ? DETAIL[selected[0]](selected.slice(1)) : overview();
  }
  function render() {
    renderHeader();
    renderMatrix();
    renderDetail();
  }

  document.addEventListener('click', e => {
    if (e.target.closest('a')) return;
    const m = e.target.closest('[data-mode]');
    if (m) { mode = m.dataset.mode; remember(); render(); return; }
    const t = e.target.closest('[data-sel]');
    if (!t) return;
    selected = JSON.parse(t.dataset.sel);
    remember();
    renderMatrix();
    renderDetail();
    document.getElementById('detail-pane').scrollTop = 0;
  });
  document.addEventListener('input', e => {
    if (e.target.dataset.f === 'only') { only = e.target.value; renderMatrix(); }
  });

  renderFilters();
  render();
})();
