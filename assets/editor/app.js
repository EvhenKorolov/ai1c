// Окно редактора: правки «до/после» на полях, проверка кода и просьбы к модели.
'use strict';
const $ = id => document.getElementById(id);
const send = m => window.ipc.postMessage(JSON.stringify(m));
let editor, monaco, names = {}, base = '', hunks = [], busy = false, saving = false, linted = 0, timer, quiet = false;

const text = () => editor.getModel().getValue(1 /* LF */);

function refresh() {
  const n = hunks.length, changed = editor && text() !== base;
  $('count').textContent = n ? `Правок: ${n}` : changed ? 'Есть изменения' : '';
  $('none').hidden = !n;
  $('reset').hidden = !changed || n > 0;
  $('main').textContent = n ? 'Принять всё' : 'Вставить в модуль';
  $('main').disabled = saving || busy || (!n && !changed);
  $('reset').disabled = $('none').disabled = saving || busy;
  $('go').textContent = busy ? 'Остановить' : 'Изменить';
  $('go').disabled = saving;
  $('ask').disabled = busy;
}

function status(t, bad) {
  $('status').textContent = t || '';
  $('status').className = bad ? 'bad' : '';
}

// Убрать отметку правки, сам код не трогая.
function drop(h) {
  editor.changeViewZones(a => a.removeZone(h.zone));
  h.deco.clear();
  hunks = hunks.filter(x => x !== h);
}

function accept(h) {
  drop(h);
  refresh();
}

function reject(h) {
  const r = h.deco.getRange(0), m = editor.getModel(), s = r.startLineNumber;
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
  const total = editor.getModel().getLineCount();
  h.end = !h.new.length && line > total;
  const at = Math.min(line, total);
  h.deco = editor.createDecorationsCollection([h.new.length
    ? { range: new monaco.Range(line, 1, line + h.new.length - 1, 1), options: { isWholeLine: true, className: 'added', overviewRuler: { color: '#2b7a3d', position: 4 } } }
    : { range: new monaco.Range(at, 1, at, 1), options: {} }]);
  const box = document.createElement('div'), bar = document.createElement('div'), old = document.createElement('div');
  box.className = 'hunk'; bar.className = 'bar'; old.className = 'old';
  for (const [name, f] of [['Принять', accept], ['Отменить', reject]]) {
    const b = document.createElement('button');
    b.textContent = name;
    // Monaco перехватывает мышь, чтобы двигать каретку.
    b.addEventListener('mousedown', e => e.stopPropagation());
    b.onclick = () => { if (!busy && !saving) f(h); };
    bar.append(b);
  }
  editor.applyFontInfo(old);
  old.textContent = h.old.join('\n');
  monaco.editor.colorize(h.old.join('\n'), 'bsl', { tabSize: 4 }).then(html => { if (h.old.length) old.innerHTML = html; });
  box.append(bar, old);
  const height = editor.getOption(monaco.editor.EditorOption.lineHeight);
  editor.changeViewZones(a => { h.zone = a.addZone({ afterLineNumber: h.end ? total : line - 1, heightInPx: 30 + h.old.length * height, domNode: box }); });
}

function setText(t) {
  quiet = true;
  [...hunks].forEach(drop);
  editor.getModel().setValue(t);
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
  editor.executeEdits('ai1c', [{ range: editor.getModel().getFullModelRange(), text: out.join('\n') }]);
  editor.pushUndoStop();
  quiet = false;
  list.forEach((h, k) => mark(h, place[k]));
  hunks = list;
  if (place.length) editor.revealLineInCenter(place[0]);
  lint();
  refresh();
}

function lint() {
  clearTimeout(timer);
  timer = setTimeout(() => send({ type: 'lint', text: text(), n: ++linted }), 700);
}

function ask() {
  if (busy) return send({ type: 'stop' });
  const request = $('ask').value.trim();
  if (!request || saving) return;
  if (hunks.length) return status('Сначала примите или отклоните прошлые правки', true);
  const s = editor.getSelection();
  let to = s.endLineNumber;
  if (s.endColumn === 1 && to > s.startLineNumber) to--;
  busy = true;
  editor.updateOptions({ readOnly: true });
  status('Думаю');
  refresh();
  send({ type: 'ask', request, text: text(), from: s.isEmpty() ? 0 : s.startLineNumber - 1, to: s.isEmpty() ? 0 : to });
}

const on = {
  open(m) {
    document.body.className = m.dark ? 'dark' : '';
    monaco.editor.setTheme(m.dark ? 'ai1c-dark' : 'ai1c-light');
    $('title').textContent = m.title;
    base = m.text;
    busy = saving = false;
    editor.updateOptions({ readOnly: false });
    setText(m.text);
    status('');
    if (m.hunks.length) propose(m.hunks);
    lint();
    refresh();
    editor.focus();
  },
  names(m) { names = m.names; },
  markers(m) {
    if (m.n !== linted) return;
    const model = editor.getModel(), total = model.getLineCount();
    monaco.editor.setModelMarkers(model, 'bsl', m.list.map(p => {
      const l = Math.min(p.line, total);
      return { severity: p.fix ? monaco.MarkerSeverity.Error : monaco.MarkerSeverity.Warning, message: p.text,
        startLineNumber: l, endLineNumber: l, startColumn: model.getLineFirstNonWhitespaceColumn(l) || 1, endColumn: model.getLineMaxColumn(l) };
    }));
  },
  status(m) { status(m.text, m.bad); },
  answer(m) {
    busy = false;
    editor.updateOptions({ readOnly: false });
    status(m.text, m.bad);
    if (m.hunks.length) { $('ask').value = ''; propose(m.hunks); }
    refresh();
  },
  saved(m) {
    saving = false;
    if (m.text !== null) { base = m.text; const at = editor.getPosition(); setText(m.text); editor.setPosition(at); }
    status(m.error || 'Код записан в модуль. Отменить в конфигураторе: Ctrl+Z', !!m.error);
    refresh();
  },
};
window.fromHost = m => on[m.type](m);

$('main').onclick = () => {
  if (hunks.length) { [...hunks].forEach(drop); return refresh(); }
  saving = true;
  refresh();
  send({ type: 'save', text: text() });
};
$('none').onclick = () => [...hunks].reverse().forEach(reject);
$('reset').onclick = () => { setText(base); lint(); refresh(); };
$('go').onclick = ask;
$('ask').addEventListener('keydown', e => { if (e.key === 'Enter') ask(); });

require.config({ paths: { vs: '/vs' }, 'vs/nls': { availableLanguages: { '*': 'ru' } } });
window.MonacoEnvironment = { getWorker: () => new Worker('/vs/base/worker/workerMain.js') };
require(['vs/nls.messages.ru'], () => require(['vs/editor/editor.main'], m => {
  monaco = m;
  setupBsl(m, () => names);
  editor = m.editor.create($('editor'), {
    language: 'bsl', automaticLayout: true, fontFamily: 'Consolas, monospace', fontSize: 14, tabSize: 4, insertSpaces: false, detectIndentation: false,
    minimap: { enabled: false }, scrollBeyondLastLine: false, renderWhitespace: 'none', unicodeHighlight: { ambiguousCharacters: false, invisibleCharacters: true },
    wordBasedSuggestions: 'currentDocument', fixedOverflowWidgets: true, folding: true, lineNumbersMinChars: 4,
  });
  editor.getModel().setEOL(m.editor.EndOfLineSequence.LF);
  editor.onDidChangeModelContent(() => { if (!quiet) { lint(); refresh(); } });
  refresh();
  send({ type: 'ready' });
}));
