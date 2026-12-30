// The tutorial site: tabs of files, references from the prose to a file,
// or to some of its lines, or to the view, and the arrow keys between
// steps.
(() => {
  const esc = s => (window.CSS && CSS.escape) ? CSS.escape(s) : s.replace(/"/g, '\\"');

  // reveal scrolls a tab strip with more tabs than it shows to the tab.
  function reveal(tab) {
    const strip = tab && tab.closest('.tabs');
    if (!strip || strip.scrollHeight <= strip.clientHeight) return;
    const top = tab.offsetTop - strip.offsetTop;
    if (top < strip.scrollTop || top + tab.offsetHeight > strip.scrollTop + strip.clientHeight) {
      strip.scrollTop = top;
    }
  }

  function select(file) {
    const panel = document.querySelector(`.panel[data-file="${esc(file)}"]`);
    if (!panel) return null;
    const group = panel.closest('.group');
    group.querySelectorAll('.tab').forEach(t => t.setAttribute('aria-selected', String(t.dataset.file === file)));
    reveal(group.querySelector(`.tab[data-file="${esc(file)}"]`));
    group.querySelectorAll('.panel').forEach(p => { p.hidden = p !== panel; });
    return panel;
  }

  function pulse(el) {
    el.classList.add('pulse');
    setTimeout(() => el.classList.remove('pulse'), 700);
  }

  function highlightInView(view, name) {
    const frame = view && view.querySelector('iframe');
    let doc;
    try { doc = frame && frame.contentDocument; } catch { return; }
    if (!doc) return;
    doc.querySelectorAll('.hc-hl').forEach(el => el.classList.remove('hc-hl'));
    const low = name.toLowerCase();
    const matchesName = text => {
      const t = text.trim().toLowerCase();
      return t === low || t.endsWith('.' + low);
    };
    const hits = [];
    doc.querySelectorAll('table.hx th.test').forEach(th => {
      const n = th.querySelector('button.name, code');
      if (n && n.textContent.trim() === name) hits.push(th);
    });
    doc.querySelectorAll('table.hx th.cgroup').forEach(th => {
      const codes = [...th.querySelectorAll('code')];
      if (codes.length ? codes.some(c => matchesName(c.textContent)) : matchesName(th.textContent)) hits.push(th);
    });
    doc.querySelectorAll('table.hx th.grp').forEach(th => {
      const codes = [...th.querySelectorAll('.corpora code, .tname code')];
      if (codes.some(c => matchesName(c.textContent))) hits.push(th);
    });
    doc.querySelectorAll('table.hx td.reach code').forEach(c => {
      if (c.textContent.trim() === name) hits.push(c.closest('td.reach'));
    });
    hits.forEach(el => el.classList.add('hc-hl'));
    if (hits[0]) hits[0].scrollIntoView({ behavior: 'smooth', block: 'nearest', inline: 'nearest' });
    if (window.matchMedia('(max-width: 900px)').matches) view.scrollIntoView({ behavior: 'smooth', block: 'start' });
    pulse(view);
  }

  document.querySelectorAll('.tab[aria-selected="true"]').forEach(reveal);

  document.addEventListener('click', e => {
    const tab = e.target.closest('.tab');
    if (tab) { select(tab.dataset.file); return; }
    const vtab = e.target.closest('.vtab');
    if (vtab) {
      const pane = vtab.closest('.view');
      pane.querySelectorAll('.vtab').forEach(t => t.setAttribute('aria-selected', String(t === vtab)));
      pane.querySelector('iframe').src = vtab.dataset.src;
      return;
    }
    const handle = e.target.closest('button.handle');
    if (handle) {
      const name = handle.dataset.name;
      const view = document.getElementById('view');
      if (!view) return;
      const vtabs = view.querySelectorAll('.vtab');
      if (vtabs.length > 0 && vtabs[0].getAttribute('aria-selected') !== 'true') {
        vtabs.forEach((t, idx) => t.setAttribute('aria-selected', String(idx === 0)));
        const frame = view.querySelector('iframe');
        frame.addEventListener('load', () => highlightInView(view, name), { once: true });
        frame.src = vtabs[0].dataset.src;
        return;
      }
      highlightInView(view, name);
      return;
    }
    const ref = e.target.closest('.ref, .chip');
    if (!ref) return;
    if (ref.dataset.pane === 'view') {
      const v = document.getElementById('view');
      if (v) { v.scrollIntoView({ behavior: 'smooth', block: 'start' }); pulse(v); }
      return;
    }
    const panel = select(ref.dataset.file);
    if (!panel) return;
    document.querySelectorAll('.ln.focus').forEach(l => l.classList.remove('focus'));
    // data-focus lists the lines the reference shows, as ranges of line
    // numbers, each "from-to".
    const lines = panel.querySelectorAll('.ln');
    let first = null;
    (ref.dataset.focus || '').split(' ').filter(Boolean).forEach(r => {
      const [from, to] = r.split('-').map(Number);
      for (let n = from; n <= to; n++) {
        lines[n - 1].classList.add('focus');
        first = first || lines[n - 1];
      }
    });
    const box = panel.closest('.panels');
    if (first) {
      box.scrollTop = Math.max(0, first.offsetTop - panel.offsetTop - 40);
    } else {
      box.scrollTop = 0;
    }
    if (window.matchMedia('(max-width: 900px)').matches) panel.closest('.group').scrollIntoView({ behavior: 'smooth' });
    pulse(panel.closest('.group'));
  });

  document.addEventListener('keydown', e => {
    if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
    if (e.target.closest && e.target.closest('input, textarea, select, [contenteditable]')) return;
    // A reference in the prose is a span with the role of a button, so that
    // it wraps with its sentence. The keys that press a button press it.
    if ((e.key === 'Enter' || e.key === ' ') && e.target.matches && e.target.matches('span.ref')) {
      e.preventDefault();
      e.target.click();
      return;
    }
    const rel = e.key === 'ArrowLeft' ? 'prev' : e.key === 'ArrowRight' ? 'next' : null;
    if (!rel) return;
    const a = document.querySelector(`a[rel="${rel}"]`);
    if (a) { e.preventDefault(); location.href = a.href; }
  });
})();
