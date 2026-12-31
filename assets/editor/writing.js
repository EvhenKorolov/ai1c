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
  const map = () => (localStorage.getItem('minimap') || (S.lite ? 'no' : 'yes')) !== 'no';
  const MAP = { side: 'right', size: 'proportional', renderCharacters: false, maxColumn: 90, showSlider: 'always', showRegionSectionHeaders: true, showMarkSectionHeaders: false, sectionHeaderFontSize: 9, sectionHeaderLetterSpacing: 0, scale: 1 };
  let wide = null;
  // В узком окне карта отняла бы место у кода.
  function fit() {
    const on = map() && editor.getLayoutInfo().width >= 560;
    if (on !== wide) editor.updateOptions({ minimap: { ...MAP, enabled: wide = on } });
  }

  // ---------- закладки ----------
  // У закладки есть строка, подпись и описание. Всё это помнится отдельно для каждого модуля.
  const shelf = () => { try { return JSON.parse(localStorage.getItem('marks')) || {}; } catch { return {}; } };
  const shown = new Map();
  let timer, card;
  function spots(m) {
    const seen = new Set();
    return (shown.get(m)?.marks || []).map(x => ({ ...x, line: m.getDecorationRange(x.id)?.startLineNumber })).filter(x => x.line && !seen.has(x.line) && seen.add(x.line)).sort((a, b) => a.line - b.line);
  }
  const plain = t => t.replace(/[\\`*_{}[\]()#+\-.!<>|]/g, '\\$&');
  function paint(m, list) {
    const s = shown.get(m), blue = '#4c8dff';
    const ids = m.deltaDecorations([...s.marks.map(x => x.id), ...s.notes], list.map(x => ({ range: new monaco.Range(x.line, 1, x.line, 1), options: { stickiness: 1, glyphMarginClassName: 'mark', overviewRuler: { color: blue, position: 1 }, minimap: { color: blue, position: 2 },
      glyphMarginHoverMessage: [x.name && { value: `**${plain(x.name)}**` }, x.about && { value: plain(x.about) }, { value: 'Щелчок: подписать или убрать. F2: следующая закладка' }].filter(Boolean) } })));
    s.marks = list.map((x, i) => ({ id: ids[i], name: x.name || '', about: x.about || '' }));
    // Подпись видна и прямо в коде, в конце строки.
    s.notes = m.deltaDecorations([], list.filter(x => x.name).map(x => { const end = m.getLineMaxColumn(x.line); return { range: new monaco.Range(x.line, end, x.line, end), options: { showIfCollapsed: true, after: { content: `   ${x.name}`, inlineClassName: 'marknote' } } }; }));
    hooks.marks?.();
  }
  function store(m) {
    clearTimeout(timer);
    const s = shown.get(m), all = shelf();
    if (!s) return;
    s.saved = spots(m).map(x => [x.line, m.getLineContent(x.line).trim().slice(0, 120), x.name, x.about]);
    delete all[s.name];
    if (s.saved.length) all[s.name] = s.saved;
    const keys = Object.keys(all);
    keys.slice(0, Math.max(0, keys.length - 60)).forEach(k => delete all[k]);
    try { localStorage.setItem('marks', JSON.stringify(all)); } catch { /* хранить негде */ }
  }
  // После замены всего текста закладки ищут свою строку по содержимому, ближайшую к прежнему месту.
  function restore(m) {
    const s = shown.get(m), all = lines(m);
    if (!s) return;
    const place = (l, t) => {
      if (!t) return l <= all.length && !all[l - 1].trim() ? l : 0;
      for (let d = 0; d < all.length; d++) for (const i of [l - 1 - d, l - 1 + d]) if (all[i]?.trim().slice(0, 120) === t) return i + 1;
      return 0;
    };
    paint(m, s.saved.map(([l, t, name, about]) => ({ line: place(l, t), name, about })).filter(x => x.line));
  }
  function show(m, name) {
    const s = shown.get(m);
    shut();
    if (s && s.name === name) return hooks.marks?.();
    shown.set(m, { name, marks: s?.marks || [], notes: s?.notes || [], saved: shelf()[name] || [] });
    if (!s) m.onWillDispose(() => shown.delete(m));
    restore(m);
  }
  function put(line, name, about) { const m = editor.getModel(); paint(m, [...spots(m).filter(x => x.line !== line), { line, name, about }]); store(m); }
  function drop(line) { const m = editor.getModel(); shut(true); paint(m, spots(m).filter(x => x.line !== line)); store(m); }
  function toggle(line = editor.getPosition().lineNumber) {
    if (spots(editor.getModel()).some(x => x.line === line)) return drop(line);
    put(line, '', '');
    sign(line);
  }
  // Карточка: подпись и описание. Её можно увести за заголовок в любое место окна. Enter сохраняет, Esc оставляет как было.
  function shut(cancel, back) {
    if (!card) return;
    const c = card;
    card = null;
    c.box.remove();
    removeEventListener('resize', c.stay);
    // Написанное не теряем, даже если открыли другую закладку или вкладку.
    if (!c.m.isDisposed()) {
      const line = c.m.getDecorationRange(c.id)?.startLineNumber, x = spots(c.m).find(x => x.line === line), [name, about] = c.read();
      c.m.deltaDecorations([c.id], []);
      if (!cancel && x && (x.name !== name || x.about !== about)) { paint(c.m, spots(c.m).map(y => y.line === line ? { line, name, about } : y)); store(c.m); }
    }
    if (back) editor.focus();
  }
  function sign(line) {
    shut();
    const m = editor.getModel(), x = spots(m).find(x => x.line === line);
    if (!x) return;
    editor.revealLineInCenterIfOutsideViewport(line);
    const field = (label, value, max, hint) => el('input', { type: 'text', value, maxlength: String(max), placeholder: hint, 'aria-label': label, spellcheck: 'false' });
    const name = field('Подпись закладки', x.name, 60, 'Подпись, например «Проверить цены»'), about = field('Описание закладки', x.about, 300, 'Короткое описание, если нужно');
    const head = el('b', { title: 'Потяните, чтобы переместить' }, icon('bookmark', 15), el('span', { text: `Закладка, строка ${line}` }), el('span.grow'), el('i.grip', { 'aria-hidden': 'true' }));
    const box = el('form.markcard', { role: 'dialog', 'aria-label': 'Закладка', onsubmit: e => { e.preventDefault(); shut(false, true); } }, head, name, about,
      el('div.row', {}, el('button.small.primary', { type: 'submit' }, icon('check', 14), 'Сохранить'), el('button.small', { type: 'button', onclick: () => shut(true, true) }, icon('close', 14), 'Без изменений'), el('span.grow'),
        el('button.tool', { type: 'button', title: 'Убрать закладку', 'aria-label': 'Убрать закладку', onclick: () => { const l = m.getDecorationRange(card.id)?.startLineNumber; shut(true, true); if (l) drop(l); } }, icon('trash', 16))));
    box.addEventListener('keydown', e => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); shut(true, true); } });
    document.body.append(box);
    // Карточка целиком остаётся в окне, как бы её ни тянули и как бы ни меняли размер окна.
    const move = (l, t) => { box.style.left = Math.max(6, Math.min(innerWidth - box.offsetWidth - 6, l)) + 'px'; box.style.top = Math.max(6, Math.min(innerHeight - box.offsetHeight - 6, t)) + 'px'; };
    const stay = () => move(box.offsetLeft, box.offsetTop);
    const pane = editor.getDomNode().getBoundingClientRect(), at = editor.getScrolledVisiblePosition({ lineNumber: line, column: 1 }) || { left: 60, top: 60, height: 20 }, under = pane.top + at.top + at.height + 4;
    move(pane.left + at.left, under + box.offsetHeight > innerHeight - 6 ? pane.top + at.top - box.offsetHeight - 4 : under);
    head.addEventListener('pointerdown', e => {
      if (e.button) return;
      e.preventDefault();
      const dx = e.clientX - box.offsetLeft, dy = e.clientY - box.offsetTop, drag = e => move(e.clientX - dx, e.clientY - dy);
      head.setPointerCapture(e.pointerId);
      head.addEventListener('pointermove', drag);
      head.addEventListener('lostpointercapture', () => head.removeEventListener('pointermove', drag), { once: true });
    });
    addEventListener('resize', stay);
    card = { box, stay, m, id: m.deltaDecorations([], [{ range: new monaco.Range(line, 1, line, 1), options: { stickiness: 1 } }])[0], read: () => [name.value.trim(), about.value.trim()] };
    setTimeout(() => name.focus(), 0);
  }
  function step(d) {
    const at = spots(editor.getModel()).map(x => x.line), now = editor.getPosition().lineNumber;
    if (!at.length) return hooks.say('Закладок пока нет. Поставить: Alt+F2 или щелчок слева от номера строки');
    hooks.go((d > 0 ? at.find(l => l > now) ?? at[0] : at.findLast(l => l < now) ?? at.at(-1)));
  }
  // Закладки открытого кода: подпись, а без неё сама строка.
  const list = () => { const m = editor?.getModel(); if (!m || !shown.has(m)) return []; const all = spots(m), own = all.length ? methodsOf(m) : []; return all.map(x => ({ line: x.line, name: x.name, about: x.about, text: m.getLineContent(x.line).trim() || 'пустая строка', method: own.find(o => o.from <= x.line && x.line <= o.to)?.name || '' })); };
  // Список в нижней панели.
  function rows() {
    const all = list();
    if (!all.length) return [el('p', { text: 'Закладок нет. Поставьте первую: Alt+F2 или щелчок слева от номера строки. Закладке можно дать подпись и описание, F2 переходит к следующей.' })];
    return all.map(x => el('div.row.markrow', { role: 'listitem' }, el('button', { onclick: () => hooks.go(x.line) }, icon('bookmark', 15), el('span.ln', { text: x.line }), el('span.what', {}, el('b', { text: x.name || x.text }), (x.about || x.name) && el('small', { text: x.about || x.text })), x.method && el('small', { text: x.method })),
      el('button.tool', { title: 'Подписать', 'aria-label': `Подписать закладку, строка ${x.line}`, onclick: () => { hooks.go(x.line); sign(x.line); } }, icon('pencil', 15)), el('button.tool', { title: 'Убрать', 'aria-label': `Убрать закладку, строка ${x.line}`, onclick: () => drop(x.line) }, icon('close', 14))));
  }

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
    map, list, rows, shut, toggle, step, restore: () => restore(editor.getModel()),
    // Только методы: области остаются открытыми, иначе от модуля видна одна строка.
    folded() { editor.focus(); editor.getAction('editor.fold').run({ levels: 1, direction: 'down', selectionLines: methodsOf(editor.getModel()).map(x => x.from - 1) }); },
    keep: () => store(editor.getModel()), fit: () => { wide = null; fit(); },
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
        if (!s || hooks.quiet() || !s.marks.length) return;
        if (x.isFlush || x.changes.some(c => s.saved.filter(([l]) => l > c.range.startLineNumber && l < c.range.endLineNumber || c.range.startLineNumber === 1 && c.range.endLineNumber > 1 && l <= c.range.endLineNumber).length)) return restore(model);
        clearTimeout(timer);
        timer = setTimeout(() => shown.has(model) && store(model), 300);
      });
      e.onDidPaste(pasted);
      e.onDidLayoutChange(fit);
      e.onMouseDown(x => { if (x.target.type !== m.editor.MouseTargetType.GUTTER_GLYPH_MARGIN) return;
        const line = x.target.position.lineNumber;
        if (x.event.leftButton) setTimeout(() => spots(e.getModel()).some(s => s.line === line) ? sign(line) : toggle(line), 0); });
      const K = m.KeyMod, C = m.KeyCode, act = (id, label, key, run) => e.addAction({ id, label, keybindings: key, run });
      act('ai1c.mark', 'Поставить или убрать закладку', [K.Alt | C.F2], () => toggle());
      act('ai1c.signmark', 'Подписать закладку', [K.Shift | K.Alt | C.F2], () => { const l = e.getPosition().lineNumber; if (spots(e.getModel()).some(s => s.line === l)) sign(l); else toggle(l); });
      act('ai1c.nextmark', 'Следующая закладка', [C.F2], () => step(1));
      act('ai1c.prevmark', 'Предыдущая закладка', [K.Shift | C.F2], () => step(-1));
      fit();
    },
  };
})();
