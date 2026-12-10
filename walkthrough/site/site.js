// The tutorial site: tabs of files, references from the prose to a file,
// some of an archive's sections, or the view, and the arrow keys between
// steps.
(() => {
  const esc = s => (window.CSS && CSS.escape) ? CSS.escape(s) : s.replace(/"/g, '\\"');

  function select(file) {
    const panel = document.querySelector(`.panel[data-file="${esc(file)}"]`);
    if (!panel) return null;
    const group = panel.closest('.group');
    group.querySelectorAll('.tab').forEach(t => t.setAttribute('aria-selected', String(t.dataset.file === file)));
    group.querySelectorAll('.panel').forEach(p => { p.hidden = p !== panel; });
    return panel;
  }

  function pulse(el) {
    el.classList.add('pulse');
    setTimeout(() => el.classList.remove('pulse'), 700);
  }

  document.addEventListener('click', e => {
    const tab = e.target.closest('.tab');
    if (tab) { select(tab.dataset.file); return; }
    const vtab = e.target.closest('.vtab');
    if (vtab) {
      const pane = vtab.closest('.view');
      pane.querySelectorAll('.vtab').forEach(t => t.setAttribute('aria-selected', String(t === vtab)));
      pane.querySelector('iframe').src = vtab.dataset.src;
      pane.querySelector('.open').href = vtab.dataset.src;
      pane.querySelector('.view-how').textContent = vtab.dataset.how;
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
    const secs = (ref.dataset.sections || '').split(' ').filter(Boolean);
    let first = null;
    const region = ref.dataset.region;
    if (region) {
      let inside = false;
      panel.querySelectorAll('.ln').forEach(l => {
        const t = l.querySelector('.tx').textContent.trim();
        if (t === '// doc:end ' + region) inside = false;
        if (inside) { l.classList.add('focus'); first = first || l; }
        if (t === '// doc:begin ' + region) inside = true;
      });
    }
    if (secs.length) {
      panel.querySelectorAll('.ln').forEach(l => {
        const s = l.querySelector('[data-sec]');
        if (!s) return;
        const name = s.dataset.sec;
        if (secs.some(x => x.endsWith('/') ? name.startsWith(x) : name === x)) {
          l.classList.add('focus');
          first = first || l;
        }
      });
    }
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
    const rel = e.key === 'ArrowLeft' ? 'prev' : e.key === 'ArrowRight' ? 'next' : null;
    if (!rel) return;
    const a = document.querySelector(`a[rel="${rel}"]`);
    if (a) { e.preventDefault(); location.href = a.href; }
  });
})();
