// История версий кода и список всех правок по открытым вкладкам.
'use strict';

// ---------- история версий ----------
const Keep = (() => {
  let body = null, list = [], at = null, look = null, differ = null, pane = null, models = [], key = '', serial = 0;
  const name = t => t.draft ? t.title : Code.label(t);
  // Запомнить код вкладки. Сбой записи не мешает работе, но о нём говорим один раз.
  let told = false;
  function add(why, text, t = Code.me()) {
    if (!t || !text?.trim()) return Promise.resolve();
    return call('kept.add', { name: name(t), text, what: why }).catch(e => { if (!told) { told = true; Code.say(e.message, true); } });
  }
  const day = t => { const d = new Date(t), now = new Date(); return d.toDateString() === now.toDateString() ? 'Сегодня' : d.toLocaleDateString('ru', { day: 'numeric', month: 'long' }); };
  const hour = t => new Date(t).toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit' });
  const ic = why => /ошибк/i.test(why) ? 'error' : /запуск/i.test(why) ? 'play' : /запис|модул/i.test(why) ? 'insert' : /шаг/i.test(why) ? 'list' : /AI|правк/i.test(why) ? 'spark' : 'clock';
  async function start() {
    if (!Code.on()) return alarm('Сначала откройте код в редакторе');
    key = name(Code.me());
    body ||= Sheet.make('keep', 'История версий', 'clock');
    at = look = null;
    try { list = await call('kept.list', { name: key }); } catch (e) { return Code.say(e.message, true); }
    draw();
    Sheet.show('keep', body.querySelector('.ver') || body.querySelector('button'), free);
    if (list.length) pick(list[0].id);
  }
  // Сам редактор сравнения не уничтожаем: вместе с ним у Monaco ломаются подсказки во всех остальных.
  function free() { differ?.setModel(null); models.forEach(m => m.dispose()); models = []; }
  async function pick(id) {
    const n = ++serial;
    at = id;
    mark();
    let v;
    try { v = await call('kept.look', { name: key, line: id, text: Code.now().text }); } catch (e) { return Code.say(e.message, true); }
    if (n !== serial) return;
    look = v;
    side();
  }
  function mark() { body.querySelectorAll('.ver').forEach(b => b.setAttribute('aria-current', String(Number(b.dataset.id) === at))); }
  function draw() {
    let was = '';
    const items = list.flatMap(v => {
      const d = day(v.at), head = d !== was && el('h4', { text: d });
      was = d;
      return [head, el('button.ver', { title: v.why.slice().reverse().join('\n'), 'data-id': String(v.id), 'aria-current': String(v.id === at), onclick: () => pick(v.id) }, icon(ic(v.why.at(-1)), 15), el('span', {}, el('b', { text: v.why.at(-1) }), el('small', { text: v.why.length > 1 ? `а также: ${v.why.slice(0, -1).reverse().slice(0, 3).map(w => w[0].toLowerCase() + w.slice(1)).join(', ')}` : `строк: ${v.lines}` })), el('span.num', {}, hour(v.at), (v.plus || v.minus) ? el('small', {}, el('i.plus', { text: `+${v.plus}` }), ' ', el('i.minus', { text: `−${v.minus}` })) : ''))].filter(Boolean);
    });
    body.replaceChildren(list.length ? el('div.vers', {}, el('div.timeline', { role: 'list', 'aria-label': `Версии: ${key}` }, ...items), el('div.verside', {})) : el('p', { text: 'Версий пока нет. Код запоминается сам: перед правкой AI, при запуске и при записи в модуль.' }),
      el('div.row.foot', {}, el('button', { onclick: note }, icon('bookmark', 15), 'Запомнить сейчас'), list.length > 0 && el('button', { onclick: e => openMenu(e.currentTarget, ['Удалить все версии этого кода?', ['trash', 'Удалить', 'Сам код в редакторе останется', () => call('kept.clear', { name: key }).then(start, x => Code.say(x.message, true))]]) }, icon('trash', 15), 'Очистить'), el('small', { text: 'Версии хранятся только на этом компьютере, последние 80 для каждого кода' })));
  }
  function side() {
    const box = body.querySelector('.verside');
    if (!box) return;
    free();
    const now = Code.now().text, same = look.text === now, stop = Code.stuck();
    pane ||= el('div.verdiff.themed', {});
    const HOW = { changed: 'изменён', gone: 'удалён после версии', new: 'появился после версии' };
    box.replaceChildren(...[el('div.row', {}, el('b.grow', { text: same ? 'Совпадает с кодом в редакторе' : 'Слева версия, справа код сейчас' }),
      el('button.small.primary', { disabled: same || stop, title: stop ? 'Сначала примите или отклоните правки' : 'Показать возврат как правку: её можно принять или отклонить', onclick: () => back('') }, icon('undo', 14), 'Вернуть целиком'), el('button.small', { onclick: () => { Sheet.shut(); Code.open({ title: `${key}: версия ${hour(list.find(v => v.id === at).at)}`, text: '', fill: look.text, writable: true, draft: true, extra: true }); } }, icon('code', 14), 'В новой вкладке')),
    !same && look.methods.length > 0 && el('div.parts2', {}, ...look.methods.slice(0, 30).map(m => el('button.small', { disabled: stop, title: `Вернуть только «${m.name}»: ${HOW[m.how]}`, onclick: () => back(m.name) }, icon('undo', 13), m.name, el('small', { text: HOW[m.how] }))), look.methods.length > 30 && el('small', { text: `И ещё ${look.methods.length - 30}` })),
    pane].filter(Boolean));
    Code.ready(m => {
      models = [m.editor.createModel(look.text, 'bsl'), m.editor.createModel(now, 'bsl')];
      differ ||= m.editor.createDiffEditor(pane, { ...Code.options(), readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: true, renderSideBySideInlineBreakpoint: 620, renderOverviewRuler: false, stickyScroll: { enabled: false } });
      differ.updateOptions({ hideUnchangedRegions: { enabled: !same } });
      differ.setModel({ original: models[0], modified: models[1] });
    });
  }
  async function back(what) {
    try {
      const h = await call('kept.back', { name: key, line: at, text: Code.now().text, what });
      if (!h.length) return Code.say('Возвращать нечего: код уже такой');
      await add('До возврата версии', Code.now().text);
      Sheet.shut();
      if (Code.offer(h)) Code.say(what ? `Метод «${what}» из версии предложен правкой` : 'Версия предложена правкой: примите её или отклоните');
    } catch (e) { Code.say(e.message, true); }
  }
  function note() {
    Sheet.shut();
    Craft.askName('Запомнить версию', '', 'Чем она важна, например: до переноса в общий модуль', why => { add(why || 'Сохранено вручную', Code.now().text).then(() => Code.say('Версия сохранена')); });
  }
  return { add, start };
})();

// ---------- список изменений ----------
const Edits = (() => {
  const read = k => { try { return JSON.parse(localStorage.getItem(k)) || {}; } catch { return {}; } };
  // Замечания к правкам: ключ это код вкладки, метод и новые строки.
  const notes = read('remarks');
  let rows = [], wrote = [], sign = '', timer, serial = 0, open = null, report = null, telling = false;
  const keep = () => { const e = Object.entries(notes).slice(-60); localStorage.setItem('remarks', JSON.stringify(Object.fromEntries(e))); };
  const id = (t, c) => `${t}|${c.method}|${c.old.join('\n')}|${c.new.join('\n')}`.slice(0, 400);
  // Собрать по всем вкладкам. Считает программа, страница только показывает.
  async function gather() {
    const n = ++serial, out = [];
    for (const t of Code.tabs()) {
      const s = Code.state(t), title = Code.label(t);
      const done = s.under === s.base ? null : await call('changes', { doc: s.base, text: s.under }).catch(() => null);
      const wait = s.offers.length ? await call('changes', { doc: s.under, text: s.full }).catch(() => null) : null;
      if (n !== serial) return;
      if (done || wait) out.push({ t, title, done: done?.list || [], methods: done?.methods || [], wait: wait?.list || [], base: s.base, now: s.under });
    }
    rows = out;
    const mine = JSON.stringify([rows.map(r => [r.title, r.done, r.wait]), wrote.length, S.running]);
    if (mine !== sign) { sign = mine; Code.edits(); }
  }
  const seek = () => { clearTimeout(timer); timer = setTimeout(gather, 250); };
  // Код записан в модуль или в обработку: в списке остаётся, что именно.
  async function written(title, was, now, where) {
    if (was === now) return;
    const old = wrote.find(w => w.title === title), from = old ? old.was : was;
    const c = await call('changes', { doc: from, text: now }).catch(() => null);
    wrote = [...wrote.filter(w => w !== old), { title, was: from, now, where, at: Date.now(), list: c?.list || [], methods: c?.methods || [] }].slice(-30);
    sign = '';
    seek();
  }
  const count = () => rows.reduce((n, r) => n + r.done.length + r.wait.length, 0);
  const pre = (lines, cls) => lines.length ? el('pre.' + cls, {}, ...hl(lines.join('\n'))) : '';
  const solve = (r, c, yes) => { Code.to(r.t); if (Code.me() === r.t) Code.settle(c.at, yes); };
  // Строка в тексте вместе с предложениями, которые стоят выше.
  const real = (r, c, kind) => kind === 'wait' ? c.line : c.line + Code.state(r.t).offers.filter(h => h.at + h.old.length <= c.line).reduce((n, h) => n + h.new.length - h.old.length, 0);
  function one(r, c, kind) {
    const k = id(r?.title || '', c), busy = S.running || Code.busy();
    const act = (ic, t, f, main, off) => el('button.small' + (main ? '.primary' : ''), { disabled: off, onclick: f }, icon(ic, 14), t);
    const STATE = { wait: ['Ждёт решения', 'pause'], done: [r?.t.draft ? 'В черновике' : 'Не записано', 'pencil'], kept: ['Записано', 'check'] }[kind];
    const line = c.line + 1;
    return el('details.change', { open: open === k, ontoggle: e => { if (e.target.open) open = k; else if (open === k) open = null; } },
      el('summary', {}, el('span.state', { 'data-of': kind }, icon(STATE[1], 13), STATE[0]), el('b', { text: c.method || 'Вне методов' }), el('small', { text: `строка ${line}` }), notes[k] && icon('chat', 13), el('span.grow'), el('small.num', {}, el('i.plus', { text: `+${c.new.length}` }), ' ', el('i.minus', { text: `−${c.old.length}` }))),
      el('div.was1', {}, pre(c.old.slice(0, 60), 'del1'), pre(c.new.slice(0, 60), 'ins1'), c.old.length + c.new.length > 120 && el('small', { text: 'Показано начало, остальное видно в редакторе' })),
      r && el('div.row1', {}, act('eye', 'Показать', () => { Code.to(r.t); if (r.t === Code.me()) Code.go(Math.min(real(r, c, kind) + 1, Code.lines())); }),
        kind === 'wait' && act('check', 'Принять', () => solve(r, c, true), false, busy), kind === 'wait' && act('close', 'Отклонить', () => solve(r, c, false), false, busy),
        kind === 'done' && act('undo', 'Вернуть как было', () => undo(r, c), false, busy || r.wait.length > 0 || !r.t.writable)),
      r && r.t.writable && remark(r, c, k, kind, busy));
  }
  function remark(r, c, k, kind, busy) {
    const go = el('button.small.primary', { type: 'submit', disabled: busy || !notes[k]?.trim() }, icon('spark', 14), 'Переделать');
    const input = el('input', { type: 'text', value: notes[k] || '', spellcheck: 'false', placeholder: 'Замечание: что здесь не так', 'aria-label': 'Замечание к правке', oninput: e => { if (e.target.value.trim()) notes[k] = e.target.value; else delete notes[k]; keep(); go.disabled = busy || !e.target.value.trim(); } });
    return el('form.remark', { onsubmit: e => { e.preventDefault(); const t = notes[k]?.trim(); if (t && !go.disabled) redo(r, c, kind, t); } }, input, go);
  }
  function redo(r, c, kind, note) {
    Code.to(r.t);
    if (Code.me() !== r.t) return;
    const line = real(r, c, kind), at = c.new.length ? line : Math.max(0, line - 1), full = Code.state(r.t).full.split('\n');
    const spot = full.slice(at, at + Math.max(1, c.new.length)).join('\n').slice(0, 1500);
    Code.rework(at, `Человек посмотрел правку и оставил замечание: «${note}».\n${c.new.length ? `Оно относится к этим строкам:\n${spot}` : `Правка убрала эти строки:\n${c.old.join('\n').slice(0, 1500)}\nОни стояли рядом с этой строкой:\n${spot}`}\n\nПеределай только это место так, чтобы замечание было исправлено. Остальной код метода не меняй.`, `По замечанию: ${note}`);
  }
  function undo(r, c) {
    Code.to(r.t);
    if (Code.me() !== r.t || Code.offers()) return;
    const at = Code.now().text.split('\n');
    if (at.slice(c.line, c.line + c.new.length).join('\n') !== c.new.join('\n')) return Code.say('Код изменился, список сейчас обновится', true), seek();
    Keep.add('До возврата правки', Code.now().text);
    Code.offer([{ at: c.line, old: c.new, new: c.old }]);
  }
  function body() {
    const box = (title, list, ic, sub) => el('section.changes', {}, el('h4', {}, icon(ic, 14), title, sub && el('small', { text: sub })), ...list);
    const out = rows.map(r => box(r.title, [...r.wait.map(c => one(r, c, 'wait')), ...r.done.map(c => one(r, c, 'done'))], 'code', r.t.draft ? 'черновик' : ''));
    out.push(...[...wrote].reverse().map(w => box(w.title, w.list.map(c => one(null, c, 'kept')), 'check', `${w.where}, ${new Date(w.at).toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit' })}`)));
    return out.length ? out : [el('p', { text: 'Правок пока нет. Здесь появится всё, что изменено во вкладках: предложенное, принятое и уже записанное.' })];
  }
  const HOW = { new: 'добавлен', gone: 'удалён', changed: 'изменён' };
  // Описание доработки: из самих правок, без модели.
  function story(code) {
    const part = (title, where, list, methods) => {
      const loose = list.filter(c => !c.method), plus = list.reduce((n, c) => n + c.new.length, 0), minus = list.reduce((n, c) => n + c.old.length, 0);
      const lines = [`${title} (${where}, строк добавлено ${plus}, убрано ${minus})`, ...methods.map(m => `- ${m.name}: ${HOW[{ new: 'new', gone: 'gone', changed: 'changed' }[m.how]]}`), ...loose.length ? [`- вне методов: изменений ${loose.length}`] : []];
      if (code) lines.push(...list.map(c => `\n${c.method || 'Вне методов'}:\n${c.old.map(l => '- ' + l).join('\n')}${c.old.length && c.new.length ? '\n' : ''}${c.new.map(l => '+ ' + l).join('\n')}`));
      return lines.join('\n');
    };
    return [...wrote.map(w => part(w.title, w.where.toLowerCase(), w.list, w.methods)), ...rows.filter(r => r.done.length).map(r => part(r.title, r.t.draft ? 'черновик' : 'ещё не записано', r.done, r.methods))].join('\n\n');
  }
  function tell() {
    if (!story()) return Code.say('Описывать нечего: принятых правок нет', true);
    report ||= Sheet.make('story', 'Описание доработки', 'doc');
    const area = el('textarea', { rows: 14, spellcheck: 'false', 'aria-label': 'Описание доработки' }), why = el('small', { role: 'status' });
    area.value = `${Steps.task() ? `Задача: ${Steps.task()}\n\n` : ''}Что сделано\n\n${story()}`;
    const ai = el('button', { disabled: S.running, onclick: async () => {
      if (telling) { telling = false; call('errand.stop'); return paint(); }
      telling = true; paint();
      const my = {}; tell.now = my;
      try { const t = await call('changes.tell', { text: `${Steps.task() ? `Задача: ${Steps.task()}\n\n` : ''}${story(true)}`, ...Near.now() }); if (tell.now === my && telling) { area.value = t; why.textContent = 'Проверьте текст: его написала модель'; } } catch (e) { why.textContent = e.message; }
      telling = false; paint();
    } });
    const paint = () => { ai.replaceChildren(icon(telling ? 'stop' : 'spark', 15), telling ? 'Остановить' : 'Написать словами с AI'); if (telling) why.textContent = 'Модель пишет описание'; };
    paint();
    report.replaceChildren(area, el('div.row.foot', {}, el('button.primary', { onclick: () => { send({ type: 'copy', text: area.value }); why.textContent = 'Скопировано'; } }, icon('copy', 15), 'Копировать'), ai, el('button', { onclick: () => call('save', { text: area.value, name: 'Описание доработки.txt' }).then(n => { if (n) why.textContent = 'Сохранено: ' + n; }, e => { why.textContent = e.message; }) }, icon('save', 15), 'В файл'), why));
    Sheet.show('story', area, () => { if (telling) { telling = false; call('errand.stop'); } });
  }
  const head = () => [el('button.small', { onclick: tell }, icon('doc', 14), 'Описание доработки'), el('button.small', { onclick: () => Keep.start() }, icon('clock', 14), 'История')];
  return { seek, written, count, body, head, tell, sign: () => sign };
})();
