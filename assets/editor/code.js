// Редактор: правки «до/после» на полях, сравнение, список замечаний.
'use strict';
const $ = id => document.getElementById(id);
const send = m => window.ipc.postMessage(JSON.stringify(m));
// Сообщить программе о проблеме: она решит, что сказать голосом. kind: code, run, query, find или пусто.
const trouble = (text, kind = '') => send({ type: 'trouble', text: String(text || ''), kind });
// Просьба программе с ответом. На каждую приходит reply с тем же номером.
let calls = 0;
const waits = new Map();
const wait = f => new Promise((ok, no) => { waits.set(++calls, [ok, no]); f(calls); });
const call = (what, arg = {}) => wait(n => send({ type: 'call', n, what, arg }));
function replied(m) { const w = waits.get(m.n); waits.delete(m.n); if (w) m.error === undefined ? w[0](m.value) : w[1](new Error(m.error)); }

// Вкладки справа.
// Все вкладки помещаются не всегда: ряд прокручивается колесом.
$('tabs').addEventListener('wheel', e => { if (e.deltaY) { $('tabs').scrollLeft += e.deltaY; e.preventDefault(); } }, { passive: false });
const TABS = [['code', 'Код', 'code'], ['query', 'Запрос', 'data'], ['find', 'Поиск', 'search'], ['meta', 'Метаданные', 'tree'], ['audit', 'Проверка', 'shield'], ['ext', 'Расширения', 'puzzle'], ['log', 'Журнал', 'clock'], ['help', 'Справка', 'help']];
let tab = 'code';
const tabNow = () => tab;
function showTab(t) {
  tab = t;
  if (t !== 'code') Writing.shut();
  TABS.forEach(([id]) => { $('t-' + id).hidden = id !== t; });
  $('tabs').replaceChildren(...TABS.map(([id, name, i]) => el('button', { role: 'tab', 'aria-selected': String(id === t), 'aria-label': name, title: name, onclick: () => { showTab(id); if (S.view === 'chat') send({ type: 'view', v: 'split' }); } }, icon(i, 15), el('span', { text: name }))));
  $('tabs').querySelector('[aria-selected=true]').scrollIntoView({ block: 'nearest', inline: 'nearest' });
  if (t === 'query') Query.shown();
  if (t === 'find') Finder.shown();
  if (t === 'meta') Meta.shown();
  if (t === 'audit') Audit.shown();
  if (t === 'ext') Merge.shown();
  if (t === 'log') Journal.shown();
  if (t === 'help') Syntax.shown();
}

// Модули конфигурации из выгрузки, куда ведёт переход к определению. Только просмотр, поверх своего кода.
const Outer = (() => {
  const kept = new Map(), trail = [];
  let monaco, view = null, box, head;
  const title = m => kept.get(m.uri.toString())?.title ?? null;
  // Модель нужна заранее: по ней Monaco показывает и всплывающий отрывок, и окно по Alt+F12.
  function keep(v) {
    const uri = monaco.Uri.from({ scheme: 'ai1c', path: '/' + v.title }), key = uri.toString(), old = kept.get(key);
    if (old) { if (old.model.getValue(1) !== v.text) old.model.setValue(v.text); kept.delete(key); kept.set(key, old); return uri; }
    const model = monaco.editor.createModel(v.text, 'bsl', uri);
    model.updateOptions({ tabSize: 4, insertSpaces: false });
    kept.set(key, { title: v.title, model });
    for (const [k, o] of kept) {
      if (kept.size <= 12) break;
      if (k !== key && o.model !== view?.getModel() && !trail.some(t => t.model === o.model)) { o.model.dispose(); kept.delete(k); }
    }
    return uri;
  }
  function go(model, sel) {
    if (!view) {
      head = el('div.head');
      const pane = el('div.pane');
      box = el('div', { id: 'outer', hidden: true, role: 'region', 'aria-label': 'Модуль конфигурации' }, head, pane);
      $('panes').append(box);
      view = monaco.editor.create(pane, { ...Code.options(), readOnly: true, model: null });
      view.addCommand(monaco.KeyMod.Alt | monaco.KeyCode.LeftArrow, back);
      view.addAction({ id: 'ai1c.back', label: 'Назад', keybindings: [monaco.KeyCode.Escape], precondition: '!findWidgetVisible && !referenceSearchVisible && !suggestWidgetVisible', run: back });
      Debug.equip(view, false);
    }
    if (on()) trail.push({ model: view.getModel(), state: view.saveViewState() });
    box.hidden = false;
    if (!S.running) Code.say('');
    put(model);
    if (sel) {
      const r = { startLineNumber: sel.startLineNumber ?? sel.lineNumber, startColumn: sel.startColumn ?? sel.column };
      r.endLineNumber = sel.endLineNumber ?? r.startLineNumber;
      r.endColumn = sel.endColumn ?? r.startColumn;
      view.setSelection(r);
      view.revealLineNearTop(r.startLineNumber, 1);
    }
  }
  function put(model) {
    view.setModel(model);
    const name = title(model);
    head.replaceChildren(el('button.small', { title: 'Назад, Alt+← или Esc', onclick: back }, icon('undo', 15), 'Назад'), el('b', { text: name, title: name }), el('small', { text: 'только просмотр' }), el('span.grow'),
      el('button.small', { title: 'Показать этот модуль рядом со своим кодом', onclick: () => { const line = view.getPosition().lineNumber - 1; hide(); Twin.put({ title: name, text: model.getValue(1), line, method: true }); } }, icon('split', 15), 'Рядом'),
      el('button.tool', { title: 'Вернуться к своему коду', 'aria-label': 'Вернуться к своему коду', onclick: () => { hide(); Code.focus(); } }, icon('close', 16)));
    view.focus();
  }
  const on = () => Boolean(view) && !box.hidden;
  function back() {
    const t = trail.pop();
    if (!t) { hide(); return Code.focus(); }
    put(t.model);
    view.restoreViewState(t.state);
  }
  function hide() { if (!on()) return; box.hidden = true; trail.length = 0; view.setModel(null); }
  return {
    title, keep, hide, on, show: (uri, pos) => { const o = kept.get(uri.toString()); if (on() && view.getModel() === o.model) { view.setPosition(pos); view.revealLineInCenterIfOutsideViewport(pos.lineNumber); } else { go(o.model, pos); view.revealLineInCenter(pos.lineNumber); } },
    setup(m) {
      monaco = m;
      m.editor.registerEditorOpener({ openCodeEditor(from, uri, sel) {
        const o = kept.get(uri.toString());
        // Окно Alt+F12 внутри себя Monaco листает само.
        if (!o || from !== view && from.getModel() === o.model) return false;
        go(o.model, sel);
        return true;
      } });
    },
  };
})();

const Code = (() => {
  let monaco, editor, differ, model, original, blank, names = {}, waiting = [];
  // Открытый код: у каждой вкладки своя модель Monaco, поэтому отмена и место в тексте у них свои.
  let all = [], me = null, tabs = 0;
  let open = false, fresh = false, writable = true, title = '', base = '', hunks = [], busy = false, saving = false, linted = 0, timer, quiet = false, mode = 'edit';
  let draft = false, put = null, lints = [], slips = [], perf = null, before = null, looked = 0, ptab = 'notes', asked = false, looking, whole = false;
  const unfolded = new Set();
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
    for (const [name, i, f] of [['Принять', 'check', h => { drop(h); taken(); refresh(); }], ['Отклонить', 'close', reject]]) {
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
    Writing.keep();
    quiet = true;
    [...hunks].forEach(drop);
    model.setValue(t);
    Writing.restore();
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
    Writing.keep();
    quiet = true;
    // Предложение можно показать и поверх кода, открытого только для чтения.
    editor.updateOptions({ readOnly: false });
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: out.join('\n') }]);
    editor.pushUndoStop();
    Writing.restore();
    quiet = false;
    setMode('edit');
    list.forEach((h, k) => mark(h, place[k]));
    hunks = list;
    check();
    refresh();
    // Место под редактор меняется вместе с полоской «Правок», поэтому прокручиваем после неё.
    if (place.length) requestAnimationFrame(() => requestAnimationFrame(() => editor.revealLineInCenter(place[0])));
  }

  // Тот же текст без предложенных правок и сами правки: номера строк у них от этого текста.
  function plain() {
    const lines = text().split('\n'), out = [], list = [], of = [];
    let i = 0;
    for (const h of hunks.map(h => [h, h.deco.getRange(0)]).sort((a, b) => a[1].startLineNumber - b[1].startLineNumber)) {
      const [o, at] = h, from = o.end ? lines.length : at.startLineNumber - 1, to = o.new.length ? at.endLineNumber : from;
      out.push(...lines.slice(i, from));
      list.push({ at: out.length, old: o.old, new: lines.slice(from, to) });
      of.push(o);
      out.push(...o.old);
      i = to;
    }
    out.push(...lines.slice(i));
    return { text: out.join('\n'), list, of };
  }
  // Снять предложенные правки, вернуть прежний текст и сами правки: на другой вкладке их не видно.
  function unpropose() {
    const { text: was, list } = plain();
    [...hunks].forEach(drop);
    Writing.keep();
    quiet = true;
    model.pushEditOperations([], [{ range: model.getFullModelRange(), text: was }], () => null);
    Writing.restore();
    quiet = false;
    return list;
  }
  const put1 = (t, list) => { const l = t.split('\n'); [...list].reverse().forEach(h => l.splice(h.at, h.old.length, ...h.new)); return l.join('\n'); };
  // Приняли последнюю правку: такую версию стоит запомнить.
  function taken() { if (!hunks.length) Keep.add('Правка принята', text()); }
  // Переделать место: модель видит метод, в котором стоит строка, вместе с ещё не принятыми правками.
  function rework(at, about, name, add = false) {
    if (locked()) return say(writable ? 'Дождитесь окончания работы с этим кодом' : 'Этот код открыт только для просмотра', true), false;
    if (S.running) return say('Модель занята', true), false;
    const lines = text().split('\n'), x = at < 0 ? null : Craft.core.methods(Craft.core.mask(lines)).find(m => at <= m.to && (at >= m.from || lines.slice(at, m.from).every(l => /^\s*(\/\/|&|$)/.test(l))));
    let from = x ? x.from : 0;
    while (x && from > 0 && /^\s*(\/\/|&)/.test(lines[from - 1])) from--;
    send({ type: 'rework', text: lines.join('\n'), base: plain().text, from, to: x ? x.to + 1 : 0, about, name, add });
    return true;
  }

  // ---------- вкладки ----------
  const METHOD = /^[ \t]*(?:(?:асинх|async)[ \t]+)?(?:процедура|функция|procedure|function)[ \t]+([\wА-Яа-яЁёІіЇї]+)/gim;
  const methods = t => [...t.matchAll(METHOD)].map(m => m[1].toLowerCase());
  const now1 = t => t === me ? text() : t.model.getValue(1);
  const touched = t => t.offers.length > 0 || now1(t) !== (t === me ? base : t.base);
  // Из конфигуратора модули приходят без имени: различаем их по первому методу.
  const label = t => {
    if (t.draft) return t.title;
    if (t.named !== t.base) { t.named = t.base; const m = t.title === 'модуль' && [...t.base.matchAll(METHOD)][0]; t.label = m ? `${t.title} · ${m[1]}` : t.title; }
    return t.label;
  };
  // Тот же модуль, взятый ещё раз после изменений в конфигураторе.
  function kin(t, m) {
    if (t.draft || m.draft || t.title !== m.title || t.writable !== m.writable || touched(t)) return false;
    const a = new Set(methods(t.base)), b = methods(m.text), both = b.filter(x => a.has(x)).length;
    return a.size && b.length ? both * 2 >= Math.min(a.size, b.length) : m.title !== 'модуль';
  }
  function stash() {
    if (!me) return;
    me.offers = hunks.length ? unpropose() : [];
    me.base = base;
    me.view = editor.saveViewState();
    unplace();
    clean();
  }
  function take(t) {
    me = t;
    ({ title, base, writable, draft, model } = t);
    editor.setModel(model);
    Writing.show(model, label(t));
    editor.updateOptions({ readOnly: !writable });
    if (t.view) editor.restoreViewState(t.view); else editor.setScrollTop(0);
    state = 'wait';
    fresh = !t.seen;
    t.seen = true;
    say('');
    send({ type: 'front', title, base, writable, draft });
    Near.front(t);
    const offers = t.offers;
    t.offers = [];
    if (offers.length) propose(offers); else check();
    refresh();
    drawContext();
  }
  function to(t) {
    if (t === me || !t) return;
    if (busy || saving) return say('Дождитесь окончания работы с этим кодом', true);
    setMode('edit');
    stash();
    take(t);
    editor.focus();
  }
  const side = d => { if (all.length > 1) to(all[(all.indexOf(me) + d + all.length) % all.length]); };
  // Главный черновик один, его хранит refresh. Остальные чистые листы берегутся вместе с правками модулей, см. keep.
  const idle = () => !all.some(t => t.draft && !t.extra);
  function sheet(fill = '') {
    if (idle() && !fill && !(localStorage.getItem('draft') || '').trim()) return send({ type: 'draft' });
    let n = 2;
    while (all.some(t => t.draft && t.title === `Новый код ${n}`)) n++;
    Code.open({ title: `Новый код ${n}`, text: '', fill, writable: true, draft: true, extra: true });
    editor?.focus();
  }
  let seen = null;
  function strip() {
    const box = $('sheets');
    box.hidden = !all.length;
    if (box.hidden) return;
    swap(box, ...all.map(t => el('div.leaf' + (t === me ? '.on' : ''), { 'data-n': String(t.n) },
      el('button', { role: 'tab', 'aria-selected': String(t === me), title: t.writable ? label(t) : label(t) + ', только просмотр', onclick: () => to(t), onauxclick: e => { if (e.button === 1) close(t); } }, el('span', { text: label(t) }), !t.draft && t.writable && touched(t) && el('i', { title: 'Есть незаписанные правки' })),
      el('button.tool', { title: 'Закрыть', 'aria-label': 'Закрыть: ' + label(t), onclick: () => close(t) }, icon('close', 12)))),
      el('button.tool.more', { title: 'Новая вкладка с чистым листом', 'aria-label': 'Новая вкладка', onclick: () => sheet() }, icon('plus', 16)));
    if (seen !== me) { seen = me; box.querySelector('.on')?.scrollIntoView({ block: 'nearest', inline: 'nearest' }); }
  }
  addEventListener('keydown', e => {
    const d = e.ctrlKey && !e.shiftKey && !e.altKey && { PageUp: -1, PageDown: 1 }[e.key];
    if (!d || !open || tab !== 'code' || all.length < 2) return;
    e.preventDefault();
    e.stopPropagation();
    side(d);
  }, true);

  // ---------- где работает AI ----------
  const badge = (id, label, cls = '') => {
    const node = el('div.aibadge' + cls, { 'aria-hidden': 'true' }, icon('spark', 13), label && el('span', { text: label }));
    let at = null;
    const w = { getId: () => id, getDomNode: () => node, getPosition: () => at && { position: at, preference: [0] } };
    return { move(line, col) { const was = at; at = { lineNumber: line, column: col }; was ? editor.layoutContentWidget(w) : editor.addContentWidget(w); }, hide() { if (at) editor.removeContentWidget(w); at = null; } , get on() { return Boolean(at); } };
  };
  let spot, marks, dot, think1, spotLine = 0;
  function locate(from, to) {
    if (!busy || !open || !editor) return;
    const total = model.getLineCount(), a = Math.min(from + 1, total), b = Math.min(Math.max(to, from + 1), total);
    marks ||= editor.createDecorationsCollection();
    marks.set([{ range: new monaco.Range(a, 1, b, 1), options: { isWholeLine: true, className: 'ailine', overviewRuler: { color: '#ffbe1a', position: 4 } } }, { range: new monaco.Range(a, 1, a, 1), options: { linesDecorationsClassName: 'aimark' } }]);
    (spot ||= badge('ai1c.spot', 'AI правит')).move(a, model.getLineMaxColumn(a));
    if (a !== spotLine) editor.revealLineInCenterIfOutsideViewport(a);
    spotLine = a;
  }
  function unplace() { marks?.clear(); spot?.hide(); spotLine = 0; }

  // ---------- незаписанные правки ----------
  // Пока правки не записаны, их копии лежат в 'desks'. Закрыли вкладку или помощника: копия уходит в 'lost', её можно вернуть.
  let keeping = 0;
  const kept = k => { try { return JSON.parse(localStorage.getItem(k)) || []; } catch { return []; } };
  const store = (k, list) => { try { list.length ? localStorage.setItem(k, JSON.stringify(list)) : localStorage.removeItem(k); } catch { /* очень большой модуль: хранить негде */ } };
  function keep() {
    clearTimeout(keeping);
    keeping = 0;
    store('desks', all.filter(t => t.writable && (!t.draft || t.extra)).map(t => ({ draft: t.draft, title: t.title, base: t === me ? base : t.base, text: now1(t) })).filter(t => t.text !== t.base && t.text.trim()));
  }
  function lose(list) {
    if (list.length) store('lost', [...list, ...kept('lost').filter(o => !list.some(n => n.title === o.title && n.text === o.text))].slice(0, 10));
    drawLost();
  }
  function drawLost() {
    const [d, ...more] = kept('lost');
    $('lost').hidden = !d;
    if (!d) return;
    const drop = () => { store('lost', more); drawLost(); };
    $('lost').replaceChildren(icon('undo', 17), el('span', { text: `${d.draft ? 'Закрытый черновик' : 'Правки не записаны в модуль'}: ${d.title}${more.length ? `, и ещё ${more.length}` : ''}`, title: d.title }), el('button', { onclick: drop }, icon('close', 14), 'Не нужны'),
      el('button.primary', { onclick: () => { if (S.running || busy || saving) return trouble('Модель занята'), say('Модель занята'); drop(); if (d.draft) sheet(d.text); else send({ type: 'reopen', ...d }); } }, icon('undo', 15), 'Вернуть'));
  }

  // ---------- вид ----------
  function setMode(m) {
    Outer.hide();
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
    // Строку кода не видно за развёрнутой панелью.
    if (whole) { whole = false; refresh(); }
    setMode('edit');
    editor.setPosition({ lineNumber: line, column: col });
    editor.revealLineInCenterIfOutsideViewport(line);
    editor.focus();
  }
  const count = l => notes.filter(n => l < 3 ? n.level === l : n.level >= 3).length;
  function refresh() {
    if (!open || !editor) return;
    const n = hunks.length, changed = text() !== base;
    if (draft && !me.extra && !n) localStorage.setItem('draft', text());
    if ((!draft || me.extra) && !keeping) keeping = setTimeout(keep, 400);
    strip();
    $('title').textContent = draft ? title : title + (changed ? ' •' : '');
    $('title').title = draft ? me.extra ? 'Черновик. Если закрыть вкладку, его можно вернуть' : 'Черновик хранится в помощнике, пока вы его не очистите' : writable ? title : title + ', только просмотр';
    $('offer').hidden = !n;
    const gain = before !== null && perf && before !== perf.score ? `, скорость: ${before} → ${perf.score}` : '';
    if (n) $('offer').replaceChildren(el('span', { text: `Правок: ${n}${gain}` }), el('span.grow'), Runner.mending() && el('button.small', { disabled: busy || saving || Runner.busy(), title: 'Выполнить код с правкой. Принимать её для этого не нужно', onclick: e => Runner.retry(e.currentTarget) }, icon('play', 14), 'Проверить запуском') || '', el('button.small', { disabled: busy || saving, onclick: () => [...hunks].reverse().forEach(reject) }, icon('close', 14), 'Отклонить всё'), el('button.small.primary', { disabled: busy || saving, onclick: () => { [...hunks].forEach(drop); taken(); refresh(); } }, icon('check', 15), 'Принять всё'));
    const c = $('counts');
    c.replaceChildren(...(state === 'wait' ? ['Проверяю'] : state === 'none' && !notes.length ? ['Без проверки'] : !notes.length ? [icon('check', 14), 'Чисто'] : [el('span.lv1', {}, icon('error', 14), String(count(1))), el('span.lv2', {}, icon('warn', 14), String(count(2))), el('span.lv3', {}, icon('info', 14), String(count(3)))]));
    c.title = state === 'none' ? 'Сервер проверки не ответил или выключен в настройках' : 'Ошибки, предупреждения и советы. Нажмите, чтобы показать или скрыть список';
    c.setAttribute('aria-expanded', String(panel && ptab === 'notes'));
    const v = $('speed');
    v.hidden = !perf || !text().trim();
    if (perf) v.replaceChildren(icon('bolt', 14), `Скорость ${perf.score}`);
    v.dataset.grade = !perf ? '' : perf.score >= 85 ? 'good' : perf.score >= 60 ? 'mid' : 'low';
    v.title = 'Оценка по коду от 0 до 100, без замера времени. Нажмите, чтобы увидеть медленные места';
    v.setAttribute('aria-expanded', String(panel && ptab === 'speed'));
    $('modes').hidden = draft;
    $('modes').replaceChildren(...[['edit', 'Правка', 'pencil'], ['diff', 'Сравнение', 'split']].map(([m, t, i]) => el('button', { role: 'radio', 'aria-checked': String(mode === m), 'aria-label': t, disabled: m === 'diff' && !changed, title: m === 'diff' ? 'Чем код отличается от модуля' : t, onclick: () => setMode(m) }, icon(i, 14), el('span', { text: t }))));
    const what = n || mode === 'diff' ? 'правка' : 'замечание';
    const t = (i, label, f, off) => el('button.tool', { title: label, 'aria-label': label, disabled: off, onclick: f }, icon(i, 17));
    const none = !n && mode !== 'diff' && !shown.length;
    const runs = Runner.busy();
    swap($('codetools'), el('button.tool.run' + (runs ? '.on' : ''), { title: runs ? 'Не ждать окончания' : 'Выполнить в базе 1С, Ctrl+Enter', 'aria-label': runs ? 'Не ждать окончания' : 'Выполнить код', disabled: !text().trim() || n > 0 || busy, onclick: e => Runner.start(e.currentTarget) }, icon(runs ? 'stop' : 'play', 17)), t('bug', 'Отладка: точки останова, шаги, значения', () => toggle('dbg')), t('list', 'Задача по шагам: план, правка на каждый шаг, проверка', () => toggle('task')), el('i.sep'), el('button.tool', { 'data-craft': '', title: 'Инструменты: окружить, вынести в метод, переименовать, регулярные выражения', 'aria-label': 'Инструменты кода', onclick: e => Craft.menu(e.currentTarget) }, icon('tools', 17)), t('prev', `Назад: ${what}`, () => step(-1), none), t('down', `Дальше: ${what}`, () => step(1), none), el('i.sep'),
      t('shield', 'Исправить замечания', () => job('fix'), locked() || n > 0 || !notes.length || state === 'none'), t('format', 'Форматировать код', () => job('format'), locked() || n > 0 || state === 'none'), ghostButton(), t('graph', 'Схема: кто кого вызывает', () => toggle('map')), t('dots', 'Другие действия', more), el('i.sep'),
      t('close', draft ? me.extra ? 'Закрыть. Черновик можно будет вернуть' : 'Закрыть. Черновик сохранится' : 'Закрыть код', () => close(), busy || saving));
    const s = $('save');
    s.replaceChildren(icon(writable ? 'insert' : 'copy', 16), saving ? 'Записываю' : draft ? 'В модуль' : writable ? 'Вставить в модуль' : 'Копировать код');
    s.disabled = busy || saving || (draft ? n > 0 || !text().trim() : writable && (n > 0 || !changed));
    s.title = n ? 'Сначала примите или отклоните правки' : draft ? 'Скопировать готовый код в модуль конфигуратора' : writable ? 'Записать изменения в модуль конфигуратора. Отмена там: Ctrl+Z' : '';
    $('reset').hidden = !changed || n > 0 || !writable || draft;
    $('reset').disabled = busy || saving;
    $('asksend').disabled = saving || !writable && !busy;
    $('asksend').replaceChildren(icon(busy ? 'stop' : 'up', 16));
    $('ask').disabled = busy || !writable;
    problems();
    Steps.beat();
  }
  function close(t = me) {
    if (!t || t === me && (busy || saving)) return;
    if (t.writable && (!t.draft || t.extra) && now1(t) !== (t === me ? base : t.base) && now1(t).trim()) lose([{ draft: t.draft, title: t.title, base: t === me ? base : t.base, text: now1(t) }]);
    const i = all.indexOf(t);
    all.splice(i, 1);
    if (t === me) {
      setMode('edit');
      [...hunks].forEach(drop);
      clean();
      me = null;
      if (all.length) take(all[i] || all[i - 1]);
      else {
        open = draft = false;
        clearTimeout(timer);
        clearTimeout(looking);
        model = blank;
        editor.setModel(blank);
        draw();
        send({ type: 'shut' });
        Near.front(null);
        drawContext();
      }
    }
    Twin.gone(t);
    t.model.dispose();
    keep();
    refresh();
  }
  function draw() { $('desk').hidden = !open; $('empty').hidden = open; }
  let working = false;
  function say(t, bad) { working = false; if (bad && t) trouble(t); $('status').textContent = t || ''; $('status').className = bad ? 'bad' : ''; if (bad && t) { $('status').animate([{ transform: 'translateX(-4px)' }, { transform: 'translateX(4px)' }, { transform: 'none' }], 160); } }
  function job(what) { if (!S.running) send({ type: 'tidy', what, text: text() }); }

  const ghost = () => localStorage.getItem('ghost') !== 'no';
  function ghostButton() {
    const on = ghost(), label = S.local ? (on ? 'Дополнение кода AI включено. Tab принимает, ' + (S.keys?.[0] || 'Alt+\\') + ' вызывает сразу' : 'Дополнение кода AI выключено') : `Дополнение AI по ${S.keys?.[0] || 'Alt+\\'}: код уйдёт в Claude API`;
    return el('button.tool' + (on && S.local ? '.on' : ''), { title: label, 'aria-label': label, 'aria-pressed': String(on), disabled: !S.local, onclick: () => { localStorage.setItem('ghost', on ? 'no' : 'yes'); refresh(); } }, icon('spark', 17));
  }
  const run = id => { editor.focus(); editor.getAction(id)?.run(); };
  function more(e) {
    const free = !locked() && !hunks.length;
    openMenu(e.currentTarget, [
      ['check', 'Проверка перед сдачей', 'Ошибки, права, медленные места, следы отладки, тесты', () => Deliver.start()], Store.can() && ['form', 'Записать в обработку', 'Прямо в файл, затем открыть форму', () => Store.start()], null,
      ['list', 'Список методов', 'Ctrl+Alt+P', () => run('editor.action.quickOutline')], ['data', 'Запрос под курсором', 'Открыть на вкладке «Запрос»', () => Query.fromCode()], ['help', 'Справка по слову', 'Ctrl+F1', () => Syntax.word(word())],
      free && ['doc', 'Добавить описания', 'Комментарии к процедурам и функциям', () => job('describe')], free && ['bolt', 'Ускорить весь код', 'AI перепишет медленные места', () => faster(null)], ['spark', 'Дополнить код', S.keys?.[0] || 'Alt+\\', () => run('editor.action.inlineSuggest.trigger')],
      'Контроль', ['clock', 'История версий', 'Вернуть код целиком или один метод', () => Keep.start()], ['pencil', 'Список изменений', 'Все правки, замечания к ним, описание доработки', () => Code.panel('edits')], ['list', 'Задача по шагам', 'План и отдельная правка на каждый шаг', () => Code.panel('task')], ['eye', 'Что ушло модели', 'Журнал запросов и запреты', () => Sent.start()],
      'Вид', ['split', 'Второе окно кода', 'Другой модуль, вкладка или метод рядом', () => setTimeout(() => Twin.menu($('codetools').lastChild.previousSibling), 130)], ['spark', 'Подсказки в строке', 'Имена параметров и типы переменных', Hints.flip, Hints.on()], ['bookmark', 'Закладка на этой строке', 'Alt+F2, или щелчок слева от номера строки', () => Writing.toggle()], ['bookmark', 'Список закладок', 'Подписи, описания, переход', () => { panel = asked = true; ptab = 'marks'; refresh(); }],
      ['split', 'Карта кода справа', 'Видна, когда окно достаточно широкое', () => Writing.flip(), Writing.map()], ['minus', 'Свернуть методы', 'Видны только заголовки', () => Writing.folded()], ['plus', 'Развернуть всё', 'Ctrl+K, Ctrl+J', () => run('editor.unfoldAll')], 'Файл',
      ['folder', 'Открыть файл', 'Код .bsl попадёт к каретке', () => call('load').then(t => { if (t !== null) add(t); }).catch(e => say(e.message, true))], ['save', 'Сохранить в файл', '', () => call('save', { text: text(), name: 'Код.bsl' }).then(n => { if (n) say('Сохранено: ' + n); }).catch(e => say(e.message, true))],
      ['plus', 'Новая вкладка', 'Чистый лист рядом с открытым кодом', () => sheet()], idle() && (localStorage.getItem('draft') || '').trim() && ['undo', 'Открыть черновик', 'Код, который вы писали раньше', () => send({ type: 'draft' })],
      draft && free && ['trash', 'Очистить черновик', 'Вернуть можно через Ctrl+Z', () => { editor.pushUndoStop(); editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: '' }]); editor.pushUndoStop(); }]].filter(x => x !== false && x !== undefined && x !== ''));
  }
  const word = () => { const s = editor.getSelection(); return s.isEmpty() ? model.getWordAtPosition(editor.getPosition())?.word || '' : model.getValueInRange(s).slice(0, 80); };
  // Готовый код из черновика в модуль конфигуратора.
  function insert(btn) {
    const s = editor.getSelection(), part = !s.isEmpty(), code = part ? model.getValueInRange(s, 1) : text(), what = part ? 'Выделенный код' : 'Весь код';
    const go = (how, done) => async () => {
      saving = true; say(''); refresh();
      try { say(await call(how, { text: code }) || done); Keep.add('Вставлено в модуль', text()); } catch (e) { say(e.message, true); }
      saving = false; refresh();
    };
    openMenu(btn, [...Store.can() ? [['form', 'Записать в обработку', 'Прямо в файл, затем открыть форму', () => Store.start()], null] : [], ['insert', 'Вставить у каретки', `${what}. Заменит выделение в модуле`, go('paste', 'Код вставлен в модуль')], ['down', 'Добавить в конец модуля', `${what}. Отмена там: Ctrl+Z`, go('append', 'Код добавлен в конец модуля')], ['copy', 'Копировать', 'В буфер обмена', () => { send({ type: 'copy', text: code }); say('Скопировано'); }]]);
  }
  const free = () => { if (S.running) return say('Модель занята', true), false; if (hunks.length) return say('Сначала примите или отклоните прошлые правки', true), false; return true; };
  function faster(line) { if (free()) send({ type: 'faster', text: text(), line: line === null ? null : line - 1 }); }
  function repair(line, message, facts = '') {
    if (locked()) return say('Этот код открыт только для просмотра', true), false;
    if (!free()) return false;
    send({ type: 'repair', text: text(), line: line - 1, about: message, facts });
    return true;
  }

  // ---------- замечания ----------
  const LEVEL = l => l < 3 ? l : 3;
  function fault(e) {
    monaco.editor.setModelMarkers(model, 'run', e ? [{ severity: monaco.MarkerSeverity.Error, message: e.text, source: 'запуск', startLineNumber: Math.min(e.line + 1, model.getLineCount()), endLineNumber: Math.min(e.line + 1, model.getLineCount()), startColumn: (e.col || 0) + 1, endColumn: 1000 }] : []);
    if (e) editor.revealLineInCenterIfOutsideViewport(Math.min(e.line + 1, model.getLineCount()));
  }
  // Время строк рядом с кодом: только заметное, до следующего запуска.
  let took = null;
  function times(list) {
    if (took && !took.m.isDisposed()) took.m.deltaDecorations(took.ids, []);
    took = null;
    const top = list?.[0]?.ms || 0;
    if (!top) return;
    took = { m: model, ids: model.deltaDecorations([], list.filter(l => l.ms >= Math.max(1, top / 100) && l.line < model.getLineCount()).map(l => { const end = model.getLineMaxColumn(l.line + 1); return { range: new monaco.Range(l.line + 1, end, l.line + 1, end), options: { showIfCollapsed: true, after: { content: `   ${spent(l.ms)}${l.count > 1 ? `, ${timesOf(l.count)}` : ''}`, inlineClassName: l.ms >= top / 3 ? 'took hot' : 'took' } } }; })) };
  }
  function problems() {
    $('problems').hidden = !panel || !asked && !notes.length && !perf?.list.length || mode === 'diff';
    $('problems').classList.toggle('whole', whole && !$('problems').hidden);
    $('problems').classList.toggle('runs', ptab === 'run' || ptab === 'map' || ptab === 'data' || ptab === 'dbg' || ptab === 'task' || ptab === 'edits');
    if ($('problems').hidden) return;
    // Пока вкладку не выбрали сами, показываем ту, где что-то есть.
    if (!asked) ptab = !notes.length && perf?.list.length ? 'speed' : 'notes';
    const f = (l, i, t) => el('button.lv' + l, { 'aria-pressed': String(levels.includes(l)), title: t, onclick: () => { levels = levels.includes(l) ? levels.filter(x => x !== l) : [...levels, l]; localStorage.setItem('levels', JSON.stringify(levels)); filter(); refresh(); } }, icon(i, 14), `${t}: ${count(l)}`);
    const t = (id, name, i) => el('button', { role: 'tab', 'aria-selected': String(ptab === id), title: name, onclick: () => { ptab = id; asked = true; refresh(); } }, icon(i, 14), el('span', { text: name }));
    $('problems').querySelector('.head').replaceChildren(el('div.seg', { role: 'tablist' }, t('notes', `Замечания ${notes.length || ''}`, 'warn'), t('speed', `Скорость ${perf?.list.length || ''}`, 'bolt'), t('run', 'Запуск', 'play'), t('dbg', 'Отладка', 'bug'), t('data', 'Данные', 'table'), t('map', 'Схема', 'graph'), t('task', `Задача ${Steps.left()}`, 'list'), t('edits', `Изменения ${Edits.count() || ''}`, 'pencil'), t('marks', `Закладки ${Writing.list().length || ''}`, 'bookmark')),
      ...(ptab === 'map' ? Scheme.head(refresh) : ptab === 'run' ? Runner.head() : ptab === 'dbg' ? Debug.head() : ptab === 'data' ? Shapes.head() : ptab === 'task' ? [] : ptab === 'edits' ? Edits.head() : ptab === 'marks' ? [el('small', { text: 'Alt+F2 ставит, F2 ведёт к следующей' })] : ptab === 'notes' ? [f(1, 'error', 'Ошибки'), f(2, 'warn', 'Предупреждения'), f(3, 'info', 'Советы')] : [el('small', { text: 'Оценка по коду, без замера времени' })]), el('span.grow'),
      ptab === 'speed' && perf?.list.length > 0 && el('button.small.primary', { disabled: locked() || hunks.length > 0 || S.running, onclick: () => faster(null) }, icon('bolt', 14), 'Ускорить с AI') || '',
      sizeBtn(whole, () => { whole = !whole; refresh(); }),
      el('button.tool', { title: 'Свернуть панель', 'aria-label': 'Свернуть панель', onclick: () => { whole = false; toggle(ptab); } }, icon('down', 16)));
    rows();
  }
  function filter() { shown = notes.filter(n => levels.includes(LEVEL(n.level))); note = -1; }
  function slow() {
    const icons = ['', 'error', 'warn', 'info'], off = locked() || hunks.length > 0 || S.running;
    if (!perf?.list.length) return [el('p', { text: perf?.methods.length ? 'Медленных мест не найдено.' : 'Обращений к базе в коде нет, ускорять нечего.' })];
    return perf.list.map(a => {
      const key = a.code + a.title;
      return el('details.adv', { open: unfolded.has(key), ontoggle: e => { e.target.open ? unfolded.add(key) : unfolded.delete(key); } },
        el('summary', {}, el('span.lv' + a.level, {}, icon(icons[a.level], 15)), el('span.ln', { text: a.line + 1 }), el('span', { text: a.title })),
        el('p', { text: a.why }), el('p', { text: a.how }), a.sample && el('pre', {}, ...hl(a.sample)),
        el('div.row', {}, el('button.small.primary', { disabled: off, onclick: () => faster(a.line + 1) }, icon('bolt', 14), 'Переписать быстрее'), el('button.small', { onclick: () => go(a.line + 1, 1) }, icon('eye', 14), 'Показать строку'), a.sample && el('button.small', { onclick: () => send({ type: 'copy', text: a.sample }) }, icon('copy', 14), 'Копировать образец')));
    });
  }
  function rows() {
    if (ptab === 'run') return drawRun();
    if (ptab === 'data') return drawData();
    if (ptab === 'dbg') { const box = $('problems').querySelector('.rows'); box.dataset.of = 'dbg'; return Debug.mount(box); }
    if (ptab === 'map') return drawMap();
    if (ptab === 'task') return fixed('task', Steps.sign() + S.running, Steps.body);
    if (ptab === 'edits') { Edits.seek(); return fixed('edits', Edits.sign(), Edits.body); }
    if (ptab === 'marks') { $('problems').querySelector('.rows').dataset.of = 'marks'; return $('problems').querySelector('.rows').replaceChildren(...Writing.rows()); }
    if (ptab === 'speed') { $('problems').querySelector('.rows').dataset.of = 'speed'; return $('problems').querySelector('.rows').replaceChildren(...slow()); }
    const icons = ['', 'error', 'warn', 'info'];
    $('problems').querySelector('.rows').dataset.of = 'notes';
    $('problems').querySelector('.rows').replaceChildren(...(shown.length ? shown.slice(0, 300).map((n, i) => el('button.row' + (i === note ? '.on' : ''), { role: 'listitem', onclick: () => { note = i; go(n.line, n.col); rows(); } },
      el('span.lv' + LEVEL(n.level), {}, icon(icons[LEVEL(n.level)], 15)), el('span.ln', { text: n.line }), el('span.what', { text: n.text, title: n.text }), el('small', { text: n.code }))) : [el('p', { text: 'Для выбранных видов замечаний нет.' })]));
    $('problems').querySelector('.row.on')?.scrollIntoView({ block: 'nearest' });
  }
  // Пока вводят параметры или листают таблицу, готовое не перерисовываем.
  let drawn = '';
  function drawRun(force) {
    const box = $('problems').querySelector('.rows');
    if (!force && drawn === 'run' && box.dataset.of === 'run') return;
    drawn = 'run';
    box.dataset.of = 'run';
    box.replaceChildren(...Runner.body());
  }
  function drawData() {
    const box = $('problems').querySelector('.rows'), now = Shapes.sign();
    if (box.dataset.of === 'data' && drawn === now) return;
    drawn = now;
    box.dataset.of = 'data';
    box.replaceChildren(...Shapes.body().filter(Boolean));
  }
  // Здесь есть поля ввода: перерисовываем, только когда что-то изменилось.
  function fixed(id, sign, body) {
    const box = $('problems').querySelector('.rows');
    if (box.dataset.of === id && drawn === sign) return;
    const top = box.dataset.of === id ? box.scrollTop : 0;
    drawn = sign;
    box.dataset.of = id;
    box.replaceChildren(...body().filter(Boolean));
    box.scrollTop = top;
  }
  function drawMap() {
    const box = $('problems').querySelector('.rows');
    box.dataset.of = 'map';
    Scheme.code(box, text(), editor.getPosition().lineNumber - 1, 'Схема кода', l => go(l + 1, 1), say);
  }
  function toggle(t) { panel = !(panel && ptab === t && !$('problems').hidden); asked = panel; ptab = t; localStorage.setItem('problems', panel ? 'yes' : 'no'); refresh(); }
  function merge() { const told = s => s.text.startsWith('Параметру') && lints.some(l => l.line === s.line && l.text.includes('не установлен')); notes = [...lints, ...slips.filter(s => !told(s))].sort((a, b) => a.line - b.line || a.col - b.col); filter(); }
  function clean() {
    lints = slips = notes = shown = [];
    perf = before = null;
    looked++;
    ['bsl', 'slips', 'perf'].forEach(o => monaco.editor.setModelMarkers(model, o, []));
    Code.onspeed?.();
  }
  // Проверка сервером и своя: имена по типам, скорость.
  function check() { lint(); look(); Runner.warm(); Shapes.check(); }
  window.addEventListener('focus', () => call('fresh').catch(() => {}));
  function look() {
    clearTimeout(looking);
    looking = setTimeout(async () => {
      const n = ++looked, v = await call('look', { text: text(), title: Code.context(), file: Code.nearfile() }).catch(() => null);
      if (n !== looked || !open || !v) return;
      perf = v.perf;
      slips = v.slips.map(([l, c, len, t]) => ({ line: l + 1, col: c + 1, end_line: l + 1, end_col: c + 1 + len, level: 2, code: 'имена', text: t }));
      merge();
      const total = model.getLineCount(), W = monaco.MarkerSeverity;
      monaco.editor.setModelMarkers(model, 'slips', slips.map(s => ({ severity: W.Warning, message: s.text, source: s.code, startLineNumber: s.line, endLineNumber: s.line, startColumn: s.col, endColumn: s.end_col })));
      monaco.editor.setModelMarkers(model, 'perf', perf.list.filter(a => a.line < total).map(a => ({ severity: a.level === 1 ? W.Warning : W.Info, message: `${a.title}. ${a.how}`, source: 'скорость', startLineNumber: a.line + 1, endLineNumber: a.line + 1, startColumn: model.getLineFirstNonWhitespaceColumn(a.line + 1) || 1, endColumn: model.getLineMaxColumn(a.line + 1) })));
      Code.onspeed?.();
      refresh();
    }, S.lite ? 1100 : 500);
  }
  function lint() {
    clearTimeout(timer);
    if (!['none', 'disabled'].includes(S.bsl)) timer = setTimeout(() => { if (open) send({ type: 'lint', text: text(), n: ++linted }); }, S.lite ? 1600 : 700);
    else state = 'none';
  }

  // ---------- Monaco ----------
  const options = () => ({
    automaticLayout: true, tabSize: 4, insertSpaces: false, detectIndentation: false, fontFamily: "'Cascadia Code', 'JetBrains Mono', Consolas, monospace", fontLigatures: false, lineHeight: 1.5, selectOnLineNumbers: false, fontSize: S.fonts?.[1] || 14, minimap: { enabled: false }, scrollBeyondLastLine: false, renderWhitespace: 'none',
    unicodeHighlight: { ambiguousCharacters: false, invisibleCharacters: true }, wordBasedSuggestions: S.lite ? 'off' : 'currentDocument', occurrencesHighlight: S.lite ? 'off' : 'singleFile', selectionHighlight: !S.lite, links: !S.lite, fixedOverflowWidgets: true, folding: true, lineNumbersMinChars: 4,
    stickyScroll: { enabled: !S.lite, maxLineCount: 3 }, smoothScrolling: !calm.matches, cursorSmoothCaretAnimation: calm.matches ? 'off' : 'on', padding: { top: 10, bottom: 10 }, roundedSelection: true, cursorWidth: 2, acceptSuggestionOnEnter: 'smart',
    ...Hints.look(), bracketPairColorization: { enabled: false }, quickSuggestions: { other: true, comments: false, strings: true }, inlineSuggest: { enabled: true }, suggest: { showStatusBar: false, preview: false }, parameterHints: { enabled: true }, guides: { indentation: true, highlightActiveIndentation: true }, renderLineHighlight: 'all', scrollbar: { verticalScrollbarSize: 10, horizontalScrollbarSize: 10 },
  });
  function load() {
    if (load.done) return;
    load.done = true;
    require.config({ paths: { vs: '/vs' }, 'vs/nls': { availableLanguages: { '*': 'ru' } } });
    window.MonacoEnvironment = { getWorker: () => new Worker('/vs/base/worker/workerMain.js') };
    require(['vs/nls.messages.ru'], () => {
      // В переводе Monaco клавиши набраны заглавными, а «Копировать» стало «Копирование».
      const own = { CTRL: 'Ctrl', SHIFT: 'Shift', ALT: 'Alt', 'Копирование': 'Копировать', 'Перейти к символу...': 'Список методов', 'Обзор': 'Показать на месте' }, said = globalThis._VSCODE_NLS_MESSAGES;
      if (said) said.forEach((t, i) => { if (Object.hasOwn(own, t)) said[i] = own[t]; });
      require(['vs/editor/editor.main'], m => {
      monaco = m;
      setupBsl(m, () => names);
      Writing.folding(m);
      Outer.setup(m);
      setupQuery(m);
      Theme.setup(m);
      model = blank = leaf('');
      original = leaf('');
      editor = m.editor.create($('editor'), { ...options(), model, detectIndentation: false });
      Craft.setup(m, editor, { locked, say, offers: () => hunks.length > 0 });
      Writing.setup(m, editor, { quiet: () => quiet, locked, say, go: l => go(l, 1), marks: () => { if (open) refresh(); } });
      Debug.setup(m, editor);
      editor.onDidChangeModelContent(() => { if (!quiet) { check(); refresh(); drawContext(); } });
      let sel;
      editor.onDidChangeCursorSelection(() => { clearTimeout(sel); sel = setTimeout(() => { drawContext(); if (ptab === 'map' && !$('problems').hidden) drawMap(); }, 120); });
      editor.addAction({ id: 'ai1c.ask', label: 'Изменить с помощником', keybindings: [m.KeyMod.CtrlCmd | m.KeyCode.KeyI], contextMenuGroupId: '1_ai', contextMenuOrder: 1, run: () => (S.view === 'code' ? $('ask') : $('input')).focus() });
      S.actions.forEach(([name], i) => editor.addAction({ id: 'ai1c.' + i, label: name, contextMenuGroupId: '1_ai', contextMenuOrder: 2 + i, run: () => act(i) }));
      const K = m.KeyMod, C = m.KeyCode;
      editor.addAction({ id: 'ai1c.run', label: 'Выполнить в базе 1С', keybindings: [K.CtrlCmd | C.Enter], contextMenuGroupId: 'navigation', run: () => { if (!busy && !hunks.length) Runner.start($('codetools').firstChild); } });
      editor.addAction({ id: 'ai1c.methods', label: 'Список методов', keybindings: [K.CtrlCmd | K.Alt | C.KeyP], run: () => run('editor.action.quickOutline') });
      editor.addAction({ id: 'ai1c.syntax', label: 'Справка по слову', keybindings: [K.CtrlCmd | C.F1], contextMenuGroupId: 'navigation', run: () => Syntax.word(word()) });
      editor.addAction({ id: 'ai1c.query', label: 'Открыть запрос в редакторе запросов', contextMenuGroupId: 'navigation', run: () => Query.fromCode() });
      // Клавиши как в конфигураторе. Monaco показывал в меню Ctrl+F12, потому что в обычном браузере F12 занята.
      const keys = (command, was, now) => m.editor.addKeybindingRules([...was.map(keybinding => ({ keybinding, command: '-' + command })), ...now.map(keybinding => ({ keybinding, command, when: 'editorTextFocus' }))]);
      keys('editor.action.revealDefinition', [K.CtrlCmd | C.F12], [C.F12]);
      keys('editor.action.goToReferences', [], [K.Shift | C.F12]);
      m.editor.registerCommand('ai1c.speed', () => { panel = asked = true; ptab = 'speed'; refresh(); });
      m.editor.registerCommand('ai1c.faster', (_, line) => faster(line));
      m.editor.registerCommand('ai1c.repair', (_, line, text) => repair(line, text));
      ready.forEach(f => f(m));
      waiting.splice(0).forEach(show);
      });
    });
  }
  const ready = [], theme = dark => Theme.follow(dark);
  function leaf(t) {
    const x = monaco.editor.createModel(t, 'bsl');
    x.setEOL(monaco.editor.EndOfLineSequence.LF);
    x.updateOptions({ tabSize: 4, insertSpaces: false });
    return x;
  }
  // Показать код: на его вкладке, если он уже открыт, иначе на новой.
  function show(m) {
    m = { draft: false, hunks: [], ...m };
    const free = busy || saving;
    let t = all.find(t => m.extra ? false : m.draft ? t.draft && !t.extra : !t.draft && t.title === m.title && t.writable === m.writable && (t === me ? base : t.base) === m.text && (!m.hunks.length || !touched(t)));
    if (!t && (t = all.find(t => kin(t, m) && !(free && t === me)))) {
      t.model.setValue(m.text);
      Object.assign(t, { base: m.text, offers: [], view: null, seen: false });
      if (t === me) base = m.text;
    }
    if (!t) {
      all.push(t = { n: ++tabs, title: m.title, base: m.text, writable: m.writable, draft: m.draft, extra: Boolean(m.extra), model: leaf(m.fill || m.text), offers: [], view: null, near: m.near });
      // Много вкладок не нужно никому: старые без правок закрываются сами.
      const old = all.length > 12 && all.find(o => o !== t && o !== me && !o.draft && !touched(o));
      if (old) close(old);
    }
    showTab('code');
    // Модель правит открытый код или он записывается: новую вкладку кладём рядом.
    if (free && t !== me) { t.offers = m.hunks; return strip(); }
    open = true;
    draw();
    setMode('edit');
    if (t !== me) stash();
    if (t !== me || !t.seen) take(t);
    if (m.hunks.length) propose(m.hunks);
    if (m.line) go(m.line, 1);
    if (put) { const t = put; put = null; add(t); }
  }
  // Код из чата, запроса или справочника попадает к каретке.
  function add(t) {
    if (locked() || hunks.length) return say(writable ? 'Сначала примите или отклоните прошлые правки' : 'Этот код открыт только для просмотра', true);
    setMode('edit');
    const s = editor.getSelection(), line = model.getLineContent(s.startLineNumber), pad = s.isEmpty() ? line.slice(0, s.startColumn - 1).match(/^\s*$/)?.[0] || '' : '';
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [{ range: s, text: t.trimEnd().split('\n').join('\n' + pad), forceMoveMarkers: true }]);
    editor.pushUndoStop();
    editor.revealPositionInCenterIfOutsideViewport(editor.getPosition());
    editor.focus();
  }

  const place = $('empty');
  place.append(el('div.ghost', { 'aria-hidden': 'true' }, ...[62, 84, 46, 71, 58, 33].map((w, i) => el('i', { style: `width:${w}%;margin-left:${[0, 6, 12, 12, 6, 0][i]}%` }))),
    el('h2', { text: 'Редактор кода' }), el('p', { text: 'Пишите новый код с подсказками и AI или откройте код из конфигуратора' }),
    el('div.row', {}, el('button.primary', { onclick: () => send({ type: 'draft' }) }, icon('plus', 16), 'Новый код')),
    el('div.row', { id: 'start2', hidden: true }, el('button', { id: 'launch2', onclick: () => start1c($('launch2')) }, icon('play', 16), 'Запустить конфигуратор 1С')),
    el('div.row', { id: 'take2' }, el('button', { onclick: () => take('module') }, icon('get', 16), 'Модуль целиком'), el('button', { onclick: () => take('auto') }, icon('code', 16), 'Метод под кареткой')),
    el('small', { text: 'В самом конфигураторе: Ctrl и правая кнопка мыши' }));
  // Прошлый раз помощника закрыли с незаписанными правками.
  lose(kept('desks'));
  localStorage.removeItem('desks');
  lift($('problems'), 'lift-code');
  $('counts').onclick = () => toggle('notes');
  $('speed').onclick = () => toggle('speed');
  $('reset').prepend(icon('undo', 15));
  $('reset').onclick = () => { Keep.add('До возврата исходного', text()); setText(base); check(); refresh(); };
  $('save').onclick = () => {
    if (draft) return insert($('save'));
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
    fault, times, repair,
    // Замечания сервера, когда он закончит проверять.
    async linted() { for (let i = 0; i < 80 && state === 'wait'; i++) await new Promise(r => setTimeout(r, 150)); return { server: state === 'ok', list: notes }; },
    line: n => n <= model.getLineCount() ? model.getLineContent(n) : '', goto: (l, c) => go(l, c),
    // Показать вкладку панели и перерисовать её.
    panel(t) { if (!open) return; panel = asked = true; ptab = t; drawn = ''; refresh(); },
    data() { if (ptab === 'data' && !$('problems').hidden) refresh(); },
    rerun() { if (ptab === 'run') drawn = ''; refresh(); },
    // Код для запуска: выделение целыми строками или всё.
    piece1() {
      const s = editor.getSelection(), part = !s.isEmpty() && s.endLineNumber > s.startLineNumber;
      if (!part) return { text: text(), from: 0, at: editor.getPosition().lineNumber - 1 };
      const to = s.endColumn === 1 ? s.endLineNumber - 1 : s.endLineNumber;
      return { text: model.getValueInRange(new monaco.Range(s.startLineNumber, 1, to, model.getLineMaxColumn(to)), 1), from: s.startLineNumber - 1, at: 0 };
    },
    focus: () => editor?.focus(), caret: () => { const p = editor?.getPosition(); return p ? [model.getLineContent(p.lineNumber), p.column - 1] : ['', 0]; },
    go: line => go(line, 1),
    refuse: () => [...hunks].reverse().forEach(reject), accept() { [...hunks].forEach(drop); taken(); refresh(); },
    me: () => me, label, rework, busy: () => busy || saving, lines: () => model.getLineCount(), stuck: () => locked() || hunks.length > 0,
    // Код вкладки: без предложений, с ними и такой, каким его открыли.
    state(t) { if (t === me) { const p = plain(); return { base, under: p.text, full: text(), offers: p.list }; } const u = t.model.getValue(1); return { base: t.base, under: u, full: put1(u, t.offers), offers: t.offers }; },
    offer(list) { if (!open || locked() || hunks.length) return say('Сначала примите или отклоните правки', true), false; showTab('code'); propose(list); return true; },
    // Изменить код сразу, без вопроса. Отмена обычная, Ctrl+Z.
    apply(list) { const now = put1(text(), list); editor.pushUndoStop(); editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: now }]); editor.pushUndoStop(); },
    // Решение по одной правке: at это строка текста без предложений.
    settle(at, yes) { if (busy || saving) return; const p = plain(), i = p.list.findIndex(h => at >= h.at && at <= h.at + h.old.length); if (i < 0) return; if (yes) { drop(p.of[i]); taken(); refresh(); } else reject(p.of[i]); Edits.seek(); },
    edits() { if (open) refresh(); }, steps() { if (open) refresh(); },
    // Облегчённый режим включили или выключили.
    lite() { if (monaco) { [...monaco.editor.getEditors()].forEach(e => { const { wordBasedSuggestions, occurrencesHighlight, selectionHighlight, links, stickyScroll, smoothScrolling, cursorSmoothCaretAnimation } = options(); e.updateOptions({ wordBasedSuggestions, occurrencesHighlight, selectionHighlight, links, stickyScroll, smoothScrolling, cursorSmoothCaretAnimation }); }); Writing.fit(); } },
    fonts() {
      if (!monaco) return;
      const again = hunks.length && !busy ? unpropose() : null;
      [...monaco.editor.getEditors(), ...monaco.editor.getDiffEditors()].forEach(e => e.updateOptions({ fontSize: S.fonts[1] }));
      if (again) propose(again);
    },
    // Для палитры: методы открытого кода и сами вкладки.
    outline: () => open && editor ? [...text().matchAll(METHOD)].map(m => ({ name: m[1], line: text().slice(0, m.index + m[0].length).split('\n').length })) : [],
    leaves: () => all.map(t => ({ title: label(t), on: t === me, go: () => { showTab('code'); to(t); } })),
    editor: () => editor, tabs: () => all, tabof: m => all.find(t => t.model === m), to,
    theme, refresh, say, ghost, options, title: () => title, shown: () => Boolean(open && editor), context: () => Near.now().title, nearfile: () => Near.now().file, recheck: () => { if (open && editor) check(); }, costs: () => open && perf ? perf.methods : [], repaint: () => { if (open && editor) { check(); refresh(); } },
    // Вызвать, когда Monaco загрузится.
    ready(f) { if (monaco) f(monaco); else { ready.push(f); load(); } },
    draft() { Code.open({ title: 'Новый код', text: localStorage.getItem('draft') || '', writable: true, draft: true, hunks: [] }); },
    put(t) {
      showTab('code');
      if (S.view === 'chat') send({ type: 'view', v: 'split' });
      if (open && editor) add(t); else { put = t; send({ type: 'draft' }); }
    },
    // Заменить часть кода, если она не изменилась.
    swap(from, to, old, t) {
      if (!open || locked() || hunks.length) return false;
      const r = new monaco.Range(from[0] + 1, from[1] + 1, to[0] + 1, to[1] + 1);
      if (model.getValueInRange(r, 1) !== old) return false;
      showTab('code');
      editor.pushUndoStop();
      editor.executeEdits('ai1c', [{ range: r, text: t }]);
      editor.pushUndoStop();
      editor.revealLineInCenter(from[0] + 1);
      return true;
    },
    piece: (from, to) => model.getValueInRange(new monaco.Range(from[0] + 1, from[1] + 1, to[0] + 1, to[1] + 1), 1), on: () => open && Boolean(editor), told: () => notes.map(n => `строка ${n.line}: ${n.text}`), offers: () => hunks.length > 0,
    now() {
      const s = editor.getSelection();
      let to = s.endLineNumber;
      if (s.endColumn === 1 && to > s.startLineNumber) to--;
      return { text: text(), from: s.isEmpty() ? 0 : s.startLineNumber - 1, to: s.isEmpty() ? 0 : to, at: s.positionLineNumber - 1 };
    },
    open(m) { if (editor) show(m); else { waiting.push(m); load(); } },
    names(m) { names = m.names; if (open && editor) look(); },
    markers(m) {
      if (m.n !== linted || !open) return;
      state = m.list ? 'ok' : 'none';
      lints = m.list || [];
      // Вслух один раз для открытого кода, а не на каждую букву.
      if (fresh && m.list) { fresh = false; if (lints.some(l => l.level === 1)) trouble('', 'code'); }
      merge();
      const total = model.getLineCount(), sev = [0, monaco.MarkerSeverity.Error, monaco.MarkerSeverity.Warning, monaco.MarkerSeverity.Info, monaco.MarkerSeverity.Hint];
      monaco.editor.setModelMarkers(model, 'bsl', lints.map(p => ({ severity: sev[p.level], message: p.text, source: p.code, startLineNumber: Math.min(p.line, total), endLineNumber: Math.min(p.end_line, total), startColumn: p.col, endColumn: p.end_col })));
      refresh();
    },
    lock() { busy = true; before = perf?.score ?? null; editor?.updateOptions({ readOnly: true }); refresh(); },
    place: m => locate(m.from, m.to),
    // Маленький значок у каретки, пока готовится подсказка. Возвращает, как его убрать.
    think(pos) {
      dot ||= badge('ai1c.dot', '', '.tiny');
      dot.move(pos.lineNumber, pos.column);
      const mine = think1 = {};
      return () => { if (think1 === mine) dot.hide(); };
    },
    answer(m) {
      busy = false;
      unplace();
      editor?.updateOptions({ readOnly: !writable });
      if (m.ok && open) {
        // Ответ посчитан от текста без прошлых предложений: новые их заменяют.
        const was = hunks.length ? (unpropose(), true) : false;
        if (m.hunks.length) { if (!was) Keep.add('До правки AI', text()); propose(m.hunks); } else check();
      }
      say('');
      Steps.answered(m.ok ? m.hunks.length : 0);
      refresh();
      Edits.seek();
    },
    saved(m) {
      saving = false;
      if (m.text !== null && !m.error) { const was = base, name = label(me); Keep.add('Записано в модуль', m.text); Edits.written(name, was, m.text, 'Записано в модуль'); }
      if (m.text !== null) { base = m.text; if (me) me.base = base; setMode('edit'); const at = editor.getPosition(); setText(m.text); editor.setPosition(at); check(); }
      say(m.error || 'Код записан в модуль', Boolean(m.error));
      refresh();
    },
    // Свою надпись убираем сами, чужую («Код записан») не трогаем.
    work(t) { if (busy || t || working) { $('status').textContent = t; $('status').className = t ? 'busy' : ''; working = Boolean(t); } },
    warm: load,
  };
})();
