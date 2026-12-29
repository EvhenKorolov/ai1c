// Редактор: правки «до/после» на полях, сравнение, список замечаний.
'use strict';
const $ = id => document.getElementById(id);
const send = m => window.ipc.postMessage(JSON.stringify(m));
const Code = (() => {
  let monaco, editor, differ, model, original, names = {}, waiting = null;
  let open = false, writable = true, title = '', base = '', hunks = [], busy = false, saving = false, linted = 0, timer, quiet = false, mode = 'edit';
  let notes = [], shown = [], note = -1, state = 'wait', panel = localStorage.getItem('problems') !== 'no', levels = JSON.parse(localStorage.getItem('levels') || '[1,2]');

  const text = () => model.getValue(1 /* LF */);
  const locked = () => busy || saving || !writable;

  // ---------- правки ----------
  function drop(h) {
    editor.changeViewZones(a => a.removeZone(h.zone));
    h.deco.clear();
    hunks = hunks.filter(x => x !== h);
  }
  function reject(h) {
    const r = h.deco.getRange(0), m = model, s = r.startLineNumber;
    let edit;
    if (!h.new.length) {
      // Строки удалены: возвращаем их перед отмеченным местом.
      edit = h.end ? { range: new monaco.Range(s, m.getLineMaxColumn(s), s, m.getLineMaxColumn(s)), text: '\n' + h.old.join('\n') }
                   : { range: new monaco.Range(s, 1, s, 1), text: h.old.join('\n') + '\n' };
    } else if (h.old.length) {
      edit = { range: new monaco.Range(s, 1, r.endLineNumber, m.getLineMaxColumn(r.endLineNumber)), text: h.old.join('\n') };
    } else if (r.endLineNumber < m.getLineCount()) {
      edit = { range: new monaco.Range(s, 1, r.endLineNumber + 1, 1), text: '' };
    } else {
      const from = Math.max(1, s - 1);
      edit = { range: new monaco.Range(from, s > 1 ? m.getLineMaxColumn(from) : 1, r.endLineNumber, m.getLineMaxColumn(r.endLineNumber)), text: '' };
    }
    drop(h);
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [edit]);
    editor.pushUndoStop();
    refresh();
  }
  function mark(h, line) {
    const total = model.getLineCount();
    h.end = !h.new.length && line > total;
    const at = Math.min(line, total);
    h.deco = editor.createDecorationsCollection([h.new.length
      ? { range: new monaco.Range(line, 1, line + h.new.length - 1, 1), options: { isWholeLine: true, className: 'added', linesDecorationsClassName: 'addbar', overviewRuler: { color: '#3f9d63', position: 4 } } }
      : { range: new monaco.Range(at, 1, at, 1), options: {} }]);
    const box = el('div.hunk', {}), bar = el('div.acts', {}), old = el('div.old', {});
    for (const [name, i, f] of [['Принять', 'check', h => { drop(h); refresh(); }], ['Отклонить', 'close', reject]]) {
      const b = el('button.small', { onclick: () => { if (!busy && !saving) f(h); } }, icon(i, 14), name);
      // Monaco перехватывает мышь, чтобы двигать каретку.
      b.addEventListener('mousedown', e => e.stopPropagation());
      bar.append(b);
    }
    editor.applyFontInfo(old);
    old.append(...hl(h.old.join('\n')));
    box.append(bar, old);
    const height = editor.getOption(monaco.editor.EditorOption.lineHeight);
    editor.changeViewZones(a => { h.zone = a.addZone({ afterLineNumber: h.end ? total : line - 1, heightInPx: 32 + h.old.length * height, domNode: box }); });
  }
  function setText(t) {
    quiet = true;
    [...hunks].forEach(drop);
    model.setValue(t);
    quiet = false;
  }
  // Показать предложение поверх текущего текста. Номера строк hunks относятся к прежнему тексту.
  function propose(list) {
    [...hunks].forEach(drop);
    const lines = text().split('\n'), out = [], place = [];
    let i = 0;
    for (const h of list) {
      out.push(...lines.slice(i, h.at));
      place.push(out.length + 1);
      out.push(...h.new);
      i = h.at + h.old.length;
    }
    out.push(...lines.slice(i));
    quiet = true;
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: out.join('\n') }]);
    editor.pushUndoStop();
    quiet = false;
    setMode('edit');
    list.forEach((h, k) => mark(h, place[k]));
    hunks = list;
    if (place.length) editor.revealLineInCenter(place[0]);
    lint();
    refresh();
  }

  // ---------- вид ----------
  function setMode(m) {
    if (m === mode) return;
    mode = m;
    $('editor').hidden = m === 'diff';
    $('diff').hidden = m !== 'diff';
    if (m === 'diff') {
      original.setValue(base);
      differ ||= monaco.editor.createDiffEditor($('diff'), { ...options(), readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: true, renderSideBySideInlineBreakpoint: 760, hideUnchangedRegions: { enabled: true }, renderOverviewRuler: false });
      differ.setModel({ original, modified: model });
    } else {
      differ?.setModel(null);
      editor.focus();
    }
    refresh();
  }
  function step(d) {
    if (mode === 'diff') return differ.goToDiff(d > 0 ? 'next' : 'previous');
    const now = editor.getPosition().lineNumber;
    if (hunks.length) {
      const lines = hunks.map(h => h.deco.getRange(0).startLineNumber), l = d > 0 ? lines.find(l => l > now) ?? lines[0] : lines.findLast(l => l < now) ?? lines.at(-1);
      return go(l, 1);
    }
    if (!shown.length) return;
    note = d > 0 ? shown.findIndex(n => n.line > now) : shown.findLastIndex(n => n.line < now);
    if (note < 0) note = d > 0 ? 0 : shown.length - 1;
    go(shown[note].line, shown[note].col);
    rows();
  }
  function go(line, col) {
    setMode('edit');
    editor.setPosition({ lineNumber: line, column: col });
    editor.revealLineInCenterIfOutsideViewport(line);
    editor.focus();
  }
  const count = l => notes.filter(n => l < 3 ? n.level === l : n.level >= 3).length;
  function refresh() {
    if (!open || !editor) return;
    const n = hunks.length, changed = text() !== base;
    $('title').textContent = title + (changed ? ' •' : '');
    $('title').title = writable ? title : title + ', только просмотр';
    $('offer').hidden = !n;
    if (n) $('offer').replaceChildren(el('span', { text: `Правок: ${n}` }), el('span.grow'), el('button.small', { text: 'Отклонить всё', disabled: busy || saving, onclick: () => [...hunks].reverse().forEach(reject) }), el('button.small.primary', { disabled: busy || saving, onclick: () => { [...hunks].forEach(drop); refresh(); } }, icon('check', 15), 'Принять всё'));
    const c = $('counts');
    c.replaceChildren(...(state === 'wait' ? ['Проверяю'] : state === 'none' ? ['Без проверки'] : !notes.length ? [icon('check', 14), 'Чисто'] : [el('span.lv1', {}, icon('error', 14), String(count(1))), el('span.lv2', {}, icon('warn', 14), String(count(2))), el('span.lv3', {}, icon('info', 14), String(count(3)))]));
    c.title = state === 'none' ? 'Сервер проверки не ответил или выключен в настройках' : 'Ошибки, предупреждения и советы. Нажмите, чтобы показать или скрыть список';
    c.setAttribute('aria-expanded', String(panel));
    $('modes').replaceChildren(...[['edit', 'Правка'], ['diff', 'Сравнение']].map(([m, t]) => el('button', { role: 'radio', 'aria-checked': String(mode === m), text: t, disabled: m === 'diff' && !changed, title: m === 'diff' ? 'Чем код отличается от модуля' : '', onclick: () => setMode(m) })));
    const what = n || mode === 'diff' ? 'правка' : 'замечание';
    const t = (i, label, f, off) => el('button.tool', { title: label, 'aria-label': label, disabled: off, onclick: f }, icon(i, 17));
    const none = !n && mode !== 'diff' && !shown.length;
    $('codetools').replaceChildren(t('prev', `Назад: ${what}`, () => step(-1), none), t('down', `Дальше: ${what}`, () => step(1), none), el('i.sep'),
      t('shield', 'Исправить замечания', () => job('fix'), locked() || n > 0 || !notes.length || state === 'none'), t('doc', 'Добавить описания процедур и функций', () => job('describe'), locked() || n > 0), t('format', 'Форматировать код', () => job('format'), locked() || n > 0 || state === 'none'), el('i.sep'),
      t('close', 'Закрыть код', close, busy || saving));
    const s = $('save');
    s.replaceChildren(icon(writable ? 'insert' : 'copy', 16), saving ? 'Записываю' : writable ? 'Вставить в модуль' : 'Копировать код');
    s.disabled = busy || saving || writable && (n > 0 || !changed);
    s.title = n ? 'Сначала примите или отклоните правки' : writable ? 'Записать изменения в модуль конфигуратора. Отмена там: Ctrl+Z' : '';
    $('reset').hidden = !changed || n > 0 || !writable;
    $('reset').disabled = busy || saving;
    $('asksend').disabled = saving || !writable && !busy;
    $('asksend').replaceChildren(icon(busy ? 'stop' : 'up', 16));
    $('ask').disabled = busy || !writable;
    problems();
  }
  function close() {
    open = false;
    clearTimeout(timer);
    setMode('edit');
    setText('');
    notes = shown = [];
    monaco.editor.setModelMarkers(model, 'bsl', []);
    draw();
    send({ type: 'shut' });
    drawContext();
  }
  function draw() { $('desk').hidden = !open; $('empty').hidden = open; }
  function say(t, bad) { $('status').textContent = t || ''; $('status').className = bad ? 'bad' : ''; if (bad && t) { $('status').animate([{ transform: 'translateX(-4px)' }, { transform: 'translateX(4px)' }, { transform: 'none' }], 160); } }
  function job(what) { if (!S.running) send({ type: 'tidy', what, text: text() }); }

  // ---------- замечания ----------
  const LEVEL = l => l < 3 ? l : 3;
  function problems() {
    $('problems').hidden = !panel || !notes.length || mode === 'diff';
    if ($('problems').hidden) return;
    const f = (l, i, t) => el('button.lv' + l, { 'aria-pressed': String(levels.includes(l)), title: t, onclick: () => { levels = levels.includes(l) ? levels.filter(x => x !== l) : [...levels, l]; localStorage.setItem('levels', JSON.stringify(levels)); filter(); refresh(); } }, icon(i, 14), `${t}: ${count(l)}`);
    $('problems').querySelector('.head').replaceChildren(f(1, 'error', 'Ошибки'), f(2, 'warn', 'Предупреждения'), f(3, 'info', 'Советы'), el('span.grow'),
      el('button.tool', { title: 'Скрыть список', 'aria-label': 'Скрыть список', onclick: toggle }, icon('down', 16)));
    rows();
  }
  function filter() { shown = notes.filter(n => levels.includes(LEVEL(n.level))); note = -1; }
  function rows() {
    const icons = ['', 'error', 'warn', 'info'];
    $('problems').querySelector('.rows').replaceChildren(...(shown.length ? shown.slice(0, 300).map((n, i) => el('button.row' + (i === note ? '.on' : ''), { role: 'listitem', onclick: () => { note = i; go(n.line, n.col); rows(); } },
      el('span.lv' + LEVEL(n.level), {}, icon(icons[LEVEL(n.level)], 15)), el('span.ln', { text: n.line }), el('span.what', { text: n.text, title: n.text }), el('small', { text: n.code }))) : [el('p', { text: 'Для выбранных видов замечаний нет.' })]));
    $('problems').querySelector('.row.on')?.scrollIntoView({ block: 'nearest' });
  }
  function toggle() { panel = !panel; localStorage.setItem('problems', panel ? 'yes' : 'no'); refresh(); }
  function lint() {
    clearTimeout(timer);
    if (!['none', 'disabled'].includes(S.bsl)) timer = setTimeout(() => { if (open) send({ type: 'lint', text: text(), n: ++linted }); }, 700);
    else state = 'none';
  }

  // ---------- Monaco ----------
  const options = () => ({
    automaticLayout: true, fontFamily: 'Consolas, monospace', fontSize: 14, minimap: { enabled: false }, scrollBeyondLastLine: false, renderWhitespace: 'none',
    unicodeHighlight: { ambiguousCharacters: false, invisibleCharacters: true }, wordBasedSuggestions: 'currentDocument', fixedOverflowWidgets: true, folding: true, lineNumbersMinChars: 4,
    stickyScroll: { enabled: true, maxLineCount: 3 }, smoothScrolling: !calm.matches, cursorSmoothCaretAnimation: calm.matches ? 'off' : 'on', padding: { top: 8 },
    bracketPairColorization: { enabled: false }, guides: { indentation: true }, renderLineHighlight: 'all', scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10 },
  });
  function load() {
    if (load.done) return;
    load.done = true;
    require.config({ paths: { vs: '/vs' }, 'vs/nls': { availableLanguages: { '*': 'ru' } } });
    window.MonacoEnvironment = { getWorker: () => new Worker('/vs/base/worker/workerMain.js') };
    require(['vs/nls.messages.ru'], () => require(['vs/editor/editor.main'], m => {
      monaco = m;
      setupBsl(m, () => names);
      const make = () => { const x = m.editor.createModel('', 'bsl'); x.setEOL(m.editor.EndOfLineSequence.LF); x.updateOptions({ tabSize: 4, insertSpaces: false }); return x; };
      model = make();
      original = make();
      editor = m.editor.create($('editor'), { ...options(), model, detectIndentation: false });
      editor.onDidChangeModelContent(() => { if (!quiet) { lint(); refresh(); drawContext(); } });
      let sel;
      editor.onDidChangeCursorSelection(() => { clearTimeout(sel); sel = setTimeout(drawContext, 120); });
      editor.addAction({ id: 'ai1c.ask', label: 'Изменить с помощником', keybindings: [m.KeyMod.CtrlCmd | m.KeyCode.KeyI], contextMenuGroupId: '1_ai', contextMenuOrder: 1, run: () => (S.view === 'code' ? $('ask') : $('input')).focus() });
      S.actions.forEach(([name], i) => editor.addAction({ id: 'ai1c.' + i, label: name, contextMenuGroupId: '1_ai', contextMenuOrder: 2 + i, run: () => act(i) }));
      theme(S.dark);
      const w = waiting;
      waiting = null;
      if (w) show(w);
    }));
  }
  const theme = dark => { if (monaco) monaco.editor.setTheme(dark ? 'ai1c-dark' : 'ai1c-light'); };
  function show(m) {
    open = true;
    draw();
    setMode('edit');
    title = m.title;
    writable = m.writable;
    base = m.text;
    busy = saving = false;
    notes = shown = [];
    state = 'wait';
    monaco.editor.setModelMarkers(model, 'bsl', []);
    editor.updateOptions({ readOnly: !writable });
    setText(m.text);
    editor.setScrollTop(0);
    say('');
    if (m.hunks.length) propose(m.hunks); else lint();
    refresh();
    drawContext();
  }

  const place = $('empty');
  place.append(el('div.ghost', { 'aria-hidden': 'true' }, ...[62, 84, 46, 71, 58, 33].map((w, i) => el('i', { style: `width:${w}%;margin-left:${[0, 6, 12, 12, 6, 0][i]}%` }))),
    el('h2', { text: 'Код из конфигуратора' }), el('p', { text: 'Здесь его можно проверить, исправить и записать обратно в модуль' }),
    el('div.row', {}, el('button.primary', { onclick: () => take('module') }, icon('get', 16), 'Модуль целиком'), el('button', { onclick: () => take('auto') }, icon('code', 16), 'Метод под кареткой')),
    el('small', { text: 'В самом конфигураторе: Ctrl и правая кнопка мыши' }));
  $('counts').onclick = toggle;
  $('reset').onclick = () => { setText(base); lint(); refresh(); };
  $('save').onclick = () => {
    if (!writable) { send({ type: 'copy', text: text() }); return say('Скопировано'); }
    saving = true;
    say('');
    refresh();
    send({ type: 'save', text: text() });
  };
  $('askbar').addEventListener('submit', e => {
    e.preventDefault();
    if (busy) return send({ type: 'stop' });
    const t = $('ask').value.trim();
    if (!t) return;
    if (hunks.length) return say('Сначала примите или отклоните прошлые правки', true);
    send({ type: 'send', text: t, code: Code.now() });
  });

  return {
    theme, refresh, say, title: () => title, on: () => open && Boolean(editor), offers: () => hunks.length > 0,
    now() {
      const s = editor.getSelection();
      let to = s.endLineNumber;
      if (s.endColumn === 1 && to > s.startLineNumber) to--;
      return { text: text(), from: s.isEmpty() ? 0 : s.startLineNumber - 1, to: s.isEmpty() ? 0 : to };
    },
    open(m) { if (editor) show(m); else { waiting = m; load(); } },
    names(m) { names = m.names; },
    markers(m) {
      if (m.n !== linted || !open) return;
      state = m.list ? 'ok' : 'none';
      notes = m.list || [];
      filter();
      const total = model.getLineCount(), sev = [0, monaco.MarkerSeverity.Error, monaco.MarkerSeverity.Warning, monaco.MarkerSeverity.Info, monaco.MarkerSeverity.Hint];
      monaco.editor.setModelMarkers(model, 'bsl', notes.map(p => ({ severity: sev[p.level], message: p.text, source: p.code, startLineNumber: Math.min(p.line, total), endLineNumber: Math.min(p.end_line, total), startColumn: p.col, endColumn: p.end_col })));
      refresh();
    },
    lock() { busy = true; editor?.updateOptions({ readOnly: true }); refresh(); },
    answer(m) {
      busy = false;
      editor?.updateOptions({ readOnly: !writable });
      if (m.hunks.length && open) propose(m.hunks);
      say(m.hunks.length ? '' : '');
      refresh();
    },
    saved(m) {
      saving = false;
      if (m.text !== null) { base = m.text; setMode('edit'); const at = editor.getPosition(); setText(m.text); editor.setPosition(at); lint(); }
      say(m.error || 'Код записан в модуль', Boolean(m.error));
      refresh();
    },
    work(t) { if (busy || t) { $('status').textContent = t; $('status').className = t ? 'busy' : ''; } },
    warm: load,
  };
})();
