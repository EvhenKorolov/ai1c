// Удобства письма: окончания блоков, отступы, сворачивание, карта кода и закладки.
'use strict';
const Writing = (() => {
  let monaco, editor, hooks, own = false;
  const bsl = m => m?.getLanguageId() === 'bsl', lines = m => m.getLinesContent();

  // ---------- окончания и отступы ----------
  // Концы, поставленные нами: если человек дописал свой, лишний убираем.
  let tails = [];
  function edit(edits, at) {
    own = true;
    editor.executeEdits('ai1c.write', edits, at && [new monaco.Selection(at[0], at[1], at[0], at[1])]);
    own = false;
  }
  function enter(line) {
    const m = editor.getModel(), all = lines(m), at = editor.getPosition();
    if (at.lineNumber !== line + 1 || all[line].trim()) return;
    // Пустая строка ещё не закрывает блок, поэтому смотрим на текст вместе с ней.
    const end = Blocks.ending(all, line - 1);
    if (!end) return;
    const inner = end.indent + (end.deeper ? '\t' : '');
    edit([{ range: new monaco.Range(line + 1, 1, line + 1, all[line].length + 1), text: inner + '\n' + end.lines.join('\n') }], [line + 1, inner.length + 1]);
    const last = line + 1 + end.lines.length;
    tails = tails.filter(t => t.m === m && !t.gone).slice(-20);
    tails.push({ m, id: m.deltaDecorations([], [{ range: new monaco.Range(last, 1, last, 2), options: { stickiness: 1 } }])[0] });
  }
  function word(line) {
    const m = editor.getModel(), all = lines(m), i = line - 1, l = all[i];
    // Точка с запятой после конца блока уже стоит: вторую не добавляем.
    if (/;;\s*$/.test(l) && Blocks.isEnd(l.replace(/;;\s*$/, ';'))) { const e = l.lastIndexOf(';'); return edit([{ range: new monaco.Range(line, e + 1, line, e + 2), text: '' }]); }
    if (l.trimEnd().length + 1 > editor.getPosition().column) return;
    const want = Blocks.aligned(all, i);
    if (want === null) return;
    if (Blocks.isEnd(l)) {
      let k = i + 1;
      while (k < all.length && !all[k].trim()) k++;
      const same = k < all.length && all[k].trim().replace(/;$/, '').toLowerCase() === l.trim().replace(/;$/, '').toLowerCase(), t = same && tails.find(t => t.m === m && !t.gone && m.getDecorationRange(t.id)?.startLineNumber === k + 1);
      if (t) {
        t.gone = true;
        m.deltaDecorations([t.id], []);
        return edit([{ range: new monaco.Range(line, 1, k + 1, all[k].length + 1), text: all[k] }], [line, all[k].length + 1]);
      }
    }
    if (Blocks.pad(l) !== want) edit([{ range: new monaco.Range(line, 1, line, Blocks.pad(l).length + 1), text: want }]);
  }
  function typed(e) {
    if (own || hooks.quiet() || e.isFlush || e.isUndoing || e.isRedoing || e.changes.length !== 1 || !bsl(editor.getModel()) || editor.getSelections().length > 1) return;
    const c = e.changes[0], line = c.range.startLineNumber;
    if (/^\r?\n[\t ]*$/.test(c.text)) queueMicrotask(() => enter(line));
    else if (/^[\wа-яё;]+$/i.test(c.text)) queueMicrotask(() => word(line));
  }
  // Вставленный кусок кода выравниваем по месту, куда он попал.
  function pasted(e) {
    const m = editor.getModel(), r = e.range;
    if (!bsl(m) || hooks.locked() || r.endLineNumber === r.startLineNumber) return;
    const all = lines(m), from = r.startLineNumber - 1, to = r.endLineNumber - 1;
    if (Blocks.read(all.slice(0, from + 1))[from].text || all[from].slice(0, r.startColumn - 1).trim()) return;
    const good = Blocks.indent(all, from, to), edits = [];
    for (let i = from; i <= to; i++) if (good[i] !== all[i] && all[i].trim()) { const a = Blocks.pad(all[i]).length, b = Blocks.pad(good[i]); edits.push({ range: new monaco.Range(i + 1, 1, i + 1, a + 1), text: b }); }
    if (edits.length) edit(edits);
  }

  // ---------- карта кода ----------
  const map = () => localStorage.getItem('minimap') !== 'no';
  const MAP = { side: 'right', size: 'proportional', renderCharacters: false, maxColumn: 90, showSlider: 'always', showRegionSectionHeaders: true, showMarkSectionHeaders: false, sectionHeaderFontSize: 9, sectionHeaderLetterSpacing: 0, scale: 1 };
  let wide = null;
  // В узком окне карта отняла бы место у кода.
  function fit() {
    const on = map() && editor.getLayoutInfo().width >= 560;
    if (on !== wide) editor.updateOptions({ minimap: { ...MAP, enabled: wide = on } });
  }

  // ---------- закладки ----------
  const shelf = () => { try { return JSON.parse(localStorage.getItem('marks')) || {}; } catch { return {}; } };
  const shown = new Map();
  let timer;
  const spots = m => (shown.get(m)?.ids || []).map(id => m.getDecorationRange(id)?.startLineNumber).filter(Boolean).sort((a, b) => a - b).filter((l, i, a) => l !== a[i - 1]);
  function paint(m, at) {
    const s = shown.get(m);
    s.ids = m.deltaDecorations(s.ids, at.map(l => ({ range: new monaco.Range(l, 1, l, 1), options: { stickiness: 1, glyphMarginClassName: 'mark', glyphMarginHoverMessage: { value: 'Закладка. F2: следующая, Alt+F2: убрать' }, overviewRuler: { color: '#4c8dff', position: 1 }, minimap: { color: '#4c8dff', position: 2 } } })));
  }
  function store(m) {
    clearTimeout(timer);
    const s = shown.get(m), all = shelf(), at = spots(m);
    if (!s) return;
    s.saved = at.map(l => [l, m.getLineContent(l).trim().slice(0, 120)]);
    delete all[s.name];
    if (at.length) all[s.name] = s.saved;
    const keys = Object.keys(all);
    keys.slice(0, Math.max(0, keys.length - 60)).forEach(k => delete all[k]);
    try { localStorage.setItem('marks', JSON.stringify(all)); } catch { /* хранить негде */ }
  }
  // После замены всего текста закладки ищут свою строку по содержимому, ближайшую к прежнему месту.
  function restore(m) {
    const s = shown.get(m), all = lines(m);
    if (!s) return;
    paint(m, s.saved.map(([l, t]) => {
      if (!t) return l <= all.length && !all[l - 1].trim() ? l : 0;
      for (let d = 0; d < all.length; d++) for (const i of [l - 1 - d, l - 1 + d]) if (all[i]?.trim().slice(0, 120) === t) return i + 1;
      return 0;
    }).filter(Boolean));
  }
  function show(m, name) {
    const s = shown.get(m);
    if (s && s.name === name) return;
    shown.set(m, { name, ids: s?.ids || [], saved: shelf()[name] || [] });
    if (!s) m.onWillDispose(() => { if (shown.get(m)) shown.delete(m); });
    restore(m);
  }
  function toggle(line = editor.getPosition().lineNumber) {
    const m = editor.getModel(), at = spots(m);
    paint(m, at.includes(line) ? at.filter(l => l !== line) : [...at, line]);
    store(m);
  }
  function step(d) {
    const m = editor.getModel(), at = spots(m), now = editor.getPosition().lineNumber;
    if (!at.length) return hooks.say('Закладок пока нет. Поставить: Alt+F2 или щелчок слева от номера строки');
    hooks.go((d > 0 ? at.find(l => l > now) ?? at[0] : at.findLast(l => l < now) ?? at.at(-1)));
  }
  const list = () => { const m = editor?.getModel(); return m && shown.has(m) ? spots(m).map(l => { const t = methodsOf(m).find(x => x.from <= l && l <= x.to); return [l, m.getLineContent(l).trim() || 'пустая строка', t ? t.name : '']; }) : []; };

  // ---------- вид ----------
  // Тонкая черта над каждым методом, как в конфигураторе.
  let rules, drawing;
  function rule() {
    clearTimeout(drawing);
    drawing = setTimeout(() => {
      const m = editor.getModel();
      if (!bsl(m)) return;
      const all = lines(m);
      rules ||= editor.createDecorationsCollection();
      rules.set(methodsOf(m).map(x => { let l = x.from; while (l > 1 && /^\s*(\/\/|&)/.test(all[l - 2])) l--; return l; }).filter(l => l > 1).map(l => ({ range: new monaco.Range(l, 1, l, 1), options: { isWholeLine: true, className: 'mrule' } })));
    }, 250);
  }

  return {
    map, list, toggle, step, restore: () => restore(editor.getModel()),
    // Только методы: области остаются открытыми, иначе от модуля видна одна строка.
    folded() { editor.focus(); editor.getAction('editor.fold').run({ levels: 1, direction: 'down', selectionLines: methodsOf(editor.getModel()).map(x => x.from - 1) }); },
    keep: () => store(editor.getModel()),
    show(m, name) { show(m, name); rule(); },
    flip() { localStorage.setItem('minimap', map() ? 'no' : 'yes'); wide = null; fit(); },
    folding(m) {
      m.languages.registerFoldingRangeProvider('bsl', { provideFoldingRanges: model => Blocks.folds(lines(model)).map(f => ({ start: f.start, end: f.end, kind: f.kind === 'region' ? m.languages.FoldingRangeKind.Region : f.kind === 'comment' ? m.languages.FoldingRangeKind.Comment : undefined })) });
    },
    setup(m, e, h) {
      [monaco, editor, hooks] = [m, e, h];
      e.updateOptions({ glyphMargin: true, showFoldingControls: 'always' });
      e.onDidChangeModelContent(x => {
        const model = e.getModel(), s = shown.get(model);
        rule();
        typed(x);
        if (!s || hooks.quiet() || !s.ids.length) return;
        if (x.isFlush || x.changes.some(c => s.saved.filter(([l]) => l > c.range.startLineNumber && l < c.range.endLineNumber || c.range.startLineNumber === 1 && c.range.endLineNumber > 1 && l <= c.range.endLineNumber).length)) return restore(model);
        clearTimeout(timer);
        timer = setTimeout(() => shown.has(model) && store(model), 300);
      });
      e.onDidPaste(pasted);
      e.onDidLayoutChange(fit);
      e.onMouseDown(x => { if (x.target.type === m.editor.MouseTargetType.GUTTER_GLYPH_MARGIN && x.event.leftButton) toggle(x.target.position.lineNumber); });
      const K = m.KeyMod, C = m.KeyCode, act = (id, label, key, run) => e.addAction({ id, label, keybindings: key, run });
      act('ai1c.mark', 'Поставить или убрать закладку', [K.Alt | C.F2], () => toggle());
      act('ai1c.nextmark', 'Следующая закладка', [C.F2], () => step(1));
      act('ai1c.prevmark', 'Предыдущая закладка', [K.Shift | C.F2], () => step(-1));
      fit();
    },
  };
})();
