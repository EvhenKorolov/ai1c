// Отладка: точки останова, шаги, переменные, выражения, журнал и история остановок.
'use strict';
const Debug = (() => {
  let monaco, main = null, side = null, on = false, turn = 0, st = null, level = 0, vars = [], from = null, wish = '', opened = '', tipped = false;
  const spots = new WeakMap(), marks = new WeakMap(), moved = new Map(), wrong = {}, unfold = new Set();
  const read = (k, or) => { try { return JSON.parse(localStorage.getItem(k)) ?? or; } catch { return or; } };
  const saved = read('points', {}), errors = read('errstop', { on: false, text: '' });
  let watch = read('watch', []), looks = [], past = [], muted = false;
  // Код, который запускали последним, и запросы, выполненные при остановке.
  let lastOwn = null, asked = [];
  const store = (k, v) => { try { localStorage.setItem(k, JSON.stringify(v)); } catch { /* места нет: точки проживут до закрытия */ } };
  const stop = () => st?.stop || null, frame = () => stop()?.frames.find(f => f.level === level) || stop()?.frames[0] || null;
  const say = (t, bad) => Code.say(t, bad);

  const WORDS = new Set(BSL.words.concat(BSL.values));

  // ---------- точки ----------
  // Точки модулей конфигурации живут по имени модуля, точки своих вкладок по имени вкладки.
  const outer = m => Outer.title(m), tab = m => Code.tabof(m);
  const key = m => { const o = outer(m); if (o) return o; const t = tab(m); return !t || t.title === 'модуль' ? '' : 'tab:' + t.title; };
  // Модуль, который открыт на вкладке для правки.
  const MODULE = /^Общий модуль \S+$|: (Модуль|Форма|Команда) |: Модуль формы$|^Модуль /;
  const named = t => t.draft ? '' : MODULE.test(t.title) ? t.title : MODULE.test(t.near?.title || '') ? t.near.title : '';
  function spotsOf(m) {
    if (!spots.has(m)) { const total = m.getLineCount(); spots.set(m, (saved[key(m)] || []).filter(p => p.line < total).map(p => ({ on: true, cond: '', hits: 0, how: 'eq', log: '', ...p }))); }
    return spots.get(m);
  }
  const lineOf = (m, p) => Math.min(p.id && m.getDecorationRange(p.id)?.startLineNumber || p.line + 1, m.getLineCount()) - 1;
  function paint(m) {
    if (!m || m.isDisposed() || m.getLanguageId() !== 'bsl') return;
    const list = spotsOf(m), f = place(), here = f && f.model === m ? f.line : -1, live = new Map((st?.passes || []).map(([t, l, n]) => [t + '|' + l, n]));
    list.forEach(p => { p.line = lineOf(m, p); });
    const o = marks.get(m) || [], title = outer(m) || '';
    const ids = m.deltaDecorations(o, [...list.map(p => {
      const n = live.get(title + '|' + p.line), about = [p.log ? `Записывает в журнал: ${p.log}` : 'Точка останова', p.cond && `Условие: ${p.cond}`, p.hits && `Проход: ${howText(p)}`, n && `Проходов: ${n}`, !p.on && 'Выключена'].filter(Boolean).join('. ');
      return { range: new monaco.Range(p.line + 1, 1, p.line + 1, 1), options: { stickiness: 1, lineNumberClassName: 'bp' + (p.on && !muted ? '' : ' off') + (p.log ? ' log' : p.cond || p.hits ? ' cond' : ''), lineNumberHoverMessage: { value: about + '. Правая кнопка мыши: условие, счётчик, журнал' }, overviewRuler: { color: '#e5484d', position: 1 } } };
    }), ...(here >= 0 ? [{ range: new monaco.Range(here + 1, 1, here + 1, 1), options: { isWholeLine: true, className: level ? 'dbgframe' : 'dbgline', linesDecorationsClassName: 'dbgarrow', overviewRuler: { color: '#ffbe1a', position: 7 } } }, ...inline(m, here)] : [])]);
    marks.set(m, ids);
    list.forEach((p, i) => { p.id = ids[i]; });
  }
  const paintAll = () => { if (monaco) monaco.editor.getModels().forEach(paint); };
  const howText = p => p.how === 'ge' ? `начиная с ${p.hits}` : p.how === 'mod' ? `каждый ${p.hits}-й` : `только ${p.hits}-й`;
  let later = 0;
  function changed(m) {
    const k = key(m), list = spotsOf(m).map(p => ({ line: lineOf(m, p), on: p.on, cond: p.cond, hits: p.hits, how: p.how, log: p.log }));
    if (k) { if (list.length) saved[k] = list; else delete saved[k]; store('points', saved); }
    paint(m);
    draw();
    clearTimeout(later);
    later = setTimeout(push, 150);
  }
  const real = Trail.real;
  function toggle(m, line, keep) {
    const at = real(m, line), list = spotsOf(m);
    if (at < 0) return say('Здесь нечего останавливать: ниже нет выполняемых строк', true), null;
    let p = list.find(p => lineOf(m, p) === at) || list.find(p => lineOf(m, p) === line);
    if (p && !keep) list.splice(list.indexOf(p), 1);
    else if (!p) list.push(p = { line: at, on: true, cond: '', hits: 0, how: 'eq', log: '' });
    changed(m);
    if (!keep && list.includes(p) && !tipped && !on) { tipped = true; say('Точка поставлена. F5 запустит код с отладкой'); }
    return p;
  }
  function edit(m, line) {
    const p = toggle(m, line, true);
    if (!p) return;
    unfold.add(p);
    Code.panel('dbg');
    draw();
    box.querySelector('.bpform input')?.focus();
  }
  // Где текст вкладки лежит внутри модуля базы. Вкладка может держать один метод.
  async function shift(t, title) {
    const base = t.base.replace(/\r/g, ''), k = title + '\n' + base;
    if (moved.has(k)) return moved.get(k);
    const v = await call('dbg.source', { title, file: t.near?.file || '' }).catch(e => ({ why: e.message }));
    const i = v.text === undefined ? -1 : v.text.indexOf(base.trim()), lead = base.slice(0, base.length - base.trimStart().length).split('\n').length - 1;
    const r = i < 0 ? { why: v.why || 'Код на вкладке отличается от выгрузки, поэтому в базе точки не встали. Обновите выгрузку' } : { from: v.text.slice(0, i).split('\n').length - 1 - lead };
    if (moved.size > 60) moved.clear();
    moved.set(k, r);
    return r;
  }
  async function push() {
    if (!on || !monaco) return;
    const all = [], seen = new Set();
    const add = (title, list) => list.forEach(p => { const k = title + p.line; if (!seen.has(k)) { seen.add(k); all.push({ title, line: p.line, on: p.on, cond: p.cond, hits: p.hits, how: p.how, log: p.log }); } });
    for (const k of Object.keys(wrong)) delete wrong[k];
    for (const m of monaco.editor.getModels()) { const o = outer(m); if (o) add(o, spotsOf(m).map(p => ({ ...p, line: lineOf(m, p) }))); }
    for (const [k, l] of Object.entries(saved)) if (!k.startsWith('tab:') && !monaco.editor.getModels().some(m => outer(m) === k)) add(k, l);
    for (const t of Code.tabs()) {
      const title = named(t), list = title ? spotsOf(t.model) : [];
      if (!list.length) continue;
      const s = await shift(t, title);
      if (s.why) wrong[title] = s.why; else add(title, list.map(p => ({ ...p, line: lineOf(t.model, p) + s.from })));
    }
    try { Object.assign(wrong, await call('dbg.points', { list: all, file: Near.now().file })); } catch (e) { if (on) say(e.message, true); }
    draw();
  }
  // Точки кода, который запускают из редактора.
  function own(c, extra) {
    const m = main.getModel(), total = c.text.split('\n').length;
    from = lastOwn = { model: m, from: c.from, text: c.text };
    return [...spotsOf(m).map(p => ({ on: p.on, cond: p.cond, hits: p.hits, how: p.how, log: p.log, line: lineOf(m, p) - c.from })), ...(extra || []).map(l => ({ on: true, once: true, line: l - c.from }))].filter(p => p.line >= 0 && p.line < total);
  }

  // ---------- связь с базой ----------
  async function follow() {
    const my = ++turn;
    st = null;
    await push();
    if (errors.on) call('dbg.errors', errors).catch(() => {});
    for (let seen = 0; my === turn && on;) {
      const v = await call('dbg.wait', { seen }).catch(() => null);
      if (my !== turn) return;
      if (!v) { await new Promise(r => setTimeout(r, 1000)); continue; }
      seen = v.rev;
      const was = stop()?.n;
      st = v;
      muted = v.muted;
      if (v.ended) { say(v.ended); st = null; }
      if (stop() && stop().n !== was) await halted(); else if (!stop() && was) { vars = []; looks = []; asked = []; paintAll(); }
      paintAll();
      draw();
      Code.refresh();
    }
  }
  Base.heard(() => {
    const now = Base.on() && Base.debug();
    if (now === on) return;
    on = now;
    if (on) follow(); else { turn++; st = null; vars = []; looks = []; paintAll(); draw(); }
  });
  // Место в редакторе, где сейчас стоит код.
  function place(f = frame()) {
    if (!f || !monaco) return null;
    if (f.own) return from && !from.model.isDisposed() ? { model: from.model, line: f.line + from.from } : null;
    const uri = monaco.Uri.from({ scheme: 'ai1c', path: '/' + f.title }), m = monaco.editor.getModel(uri);
    return m ? { model: m, line: f.line } : null;
  }
  async function show(f = frame(), quiet) {
    if (!f) return;
    showTab('code');
    if (f.own) {
      const p = place(f), t = p && Code.tabs().find(t => t.model === p.model);
      if (t) { Code.to(t); Code.goto(Math.min(p.line + 1, p.model.getLineCount()), 1); }
      return;
    }
    try { await module(f.title, f.line); } catch (e) { if (!quiet) say(e.message, true); f.lost = e.message; draw(); }
  }
  async function module(title, line = 0) {
    const v = await call('dbg.source', { title, file: Near.now().file }), uri = Outer.keep(v);
    Outer.show(uri, { lineNumber: line + 1, column: 1 });
  }
  async function halted() {
    const s = stop();
    level = s.frames[0]?.level || 0;
    looks = [];
    asked = [];
    call('dbg.front').catch(() => {});
    Code.panel('dbg');
    await show(frame(), true);
    await values();
    const f = frame();
    if (!past.some(p => p.n === s.n)) past.unshift({ n: s.n, why: s.error || s.why, title: f.own ? '' : f.title, line: f.line, own: f.own, f, at: new Date(), vars: Object.fromEntries(vars.map(v => [v.name, v.text])) });
    past.length = Math.min(past.length, 200);
    if (wish && s.once) { const w = wish; wish = ''; contents([w]); }
  }
  async function values() {
    const l = level, n = stop()?.n, v = await call('dbg.locals', { level: l }).catch(e => { say(e.message, true); return []; });
    if (l !== level || n !== stop()?.n) return;
    vars = v;
    paintAll();
    draw();
  }
  async function pick(f) { level = f.level; vars = []; looks = []; draw(); paintAll(); await show(f); await values(); }
  // Значения рядом с кодом: в строках метода до места остановки.
  function inline(m, here) {
    const know = new Map(vars.filter(v => !v.bad).map(v => [v.name.toLowerCase(), v])), out = [], told = new Set();
    if (!know.size) return out;
    for (let i = here; i >= Math.max(0, here - 60); i--) {
      const t = m.getLineContent(i + 1).replace(/"[^"]*"?|\/\/.*$/g, s => ' '.repeat(s.length)), said = [];
      for (const w of t.matchAll(/(^|[^\wа-яё.])([a-zа-яё_][\wа-яё]*)/gi)) { const v = know.get(w[2].toLowerCase()); if (v && !told.has(v.name) && said.length < 4) { told.add(v.name); said.push(`${v.name} = ${brief(v, 40)}`); } }
      const end = m.getLineMaxColumn(i + 1);
      if (said.length) out.push({ range: new monaco.Range(i + 1, end, i + 1, end), options: { showIfCollapsed: true, after: { content: '   ' + said.join(', '), inlineClassName: 'dbgval' } } });
      if (/^\s*(?:(?:асинх|async)\s+)?(процедура|функция|procedure|function)\s/i.test(t)) break;
    }
    return out;
  }
  const brief = (v, n = 120) => { const t = String(v.error || v.text || v.type || '').replace(/\s+/g, ' '); return t.length > n ? t.slice(0, n) + '…' : t; };

  // ---------- команды ----------
  async function go(how, text = '') {
    if (!stop()) return;
    past[0] && (past[0].left = true);
    try { await call('dbg.go', { how, text }); } catch (e) { say(e.message, true); }
  }
  const anchor = () => $('codetools').firstChild || $('codetools');
  // Запустить код из редактора под отладкой. extra: строки, на которых остановиться один раз.
  // task: что сделать до запуска и после него, например записать ход.
  async function start(extra, task) {
    if (stop()) return go('go');
    if (on && muted) { await mute(); muted = false; }
    if (Runner.busy()) return say('Код уже выполняется');
    if (!Code.on() || Code.offers()) return say('Сначала откройте код и примите или отклоните правки', true);
    Outer.hide();
    say('');
    if (!task && !extra && !spotsOf(main.getModel()).length && !Object.keys(saved).some(k => !k.startsWith('tab:'))) say('Точек останова нет, код выполнится до конца. Щёлкните по номеру строки, чтобы поставить точку');
    Runner.start(anchor(), { extra, task });
  }
  function first() {
    const m = main.getModel(), c = Code.piece1();
    let l = c.from;
    // Выполняется метод под курсором, если курсор в нём.
    if (!c.from) { const at = main.getPosition().lineNumber, x = methodsOf(m).find(x => x.from <= at && at <= x.to); if (x) l = x.from - 1; }
    return real(m, l);
  }
  const step = how => stop() ? go(how) : start([first()]);
  async function cursor(e) {
    const m = e.getModel(), line = real(m, e.getPosition().lineNumber - 1), o = outer(m);
    if (line < 0) return say('Ниже нет выполняемых строк', true);
    if (o) return need(async () => { try { await call('dbg.to', { point: { title: o, line } }); if (!stop()) say('Код остановится здесь, когда база до него дойдёт'); } catch (x) { say(x.message, true); } });
    if (stop() && from?.model === m) return call('dbg.to', { point: { title: '', line: line - from.from } }).catch(x => say(x.message, true));
    start([line]);
  }
  const need = f => Base.need(anchor(), f, true);
  async function mute() { try { await call('dbg.mute', { on: !muted }); } catch (e) { say(e.message, true); } }
  function halt() { if (!on) return; if (stop() || !muted) mute(); }
  function selected(e) {
    const s = e.getSelection(), m = e.getModel();
    return (s.isEmpty() ? chain(m, e.getPosition()) : m.getValueInRange(s)).trim();
  }
  function evaluate(e) {
    const t = selected(e);
    Code.panel('dbg');
    if (t && !watch.includes(t)) { watch.push(t); store('watch', watch); }
    draw();
    if (!t) box.querySelector('.watchadd input')?.focus(); else if (!stop()) say('Выражение вычислится, когда код остановится');
  }
  // Имя вместе с тем, что стоит перед ним: Заказ.Товары.
  function chain(m, pos) {
    const w = m.getWordAtPosition(pos);
    if (!w) return '';
    const before = m.getLineContent(pos.lineNumber).slice(0, w.startColumn - 1).match(/(?:[a-zа-яё_][\wа-яё]*\s*\.\s*)+$/i)?.[0] || '';
    return before.replace(/\s/g, '') + w.word;
  }
  const calls = (m, pos) => { const w = m.getWordAtPosition(pos); return Boolean(w) && /^\s*\(/.test(m.getLineContent(pos.lineNumber).slice(w.endColumn - 1)); };
  // Подсказка при наведении, пока код стоит.
  async function hover(m, pos) {
    const f = place();
    if (!stop() || !f || f.model !== m || calls(m, pos)) return null;
    const w = m.getWordAtPosition(pos), name = w && chain(m, pos);
    if (!name || WORDS.has(w.word.toLowerCase())) return null;
    const v = await call('dbg.eval', { level, path: [name] }).catch(() => null);
    if (!v || v.error || !v.type && !v.text) return null;
    const out = [{ value: '**Сейчас:** `' + brief(v, 300).replaceAll('`', "'") + '`' + (v.type && v.type !== v.text ? `, ${v.type}` : '') }];
    if (v.more) out.push({ value: `[Посмотреть содержимое](command:ai1c.holds?${encodeURIComponent(JSON.stringify([name]))})`, isTrusted: { enabledCommands: ['ai1c.holds'] } });
    return { range: new monaco.Range(pos.lineNumber, w.startColumn, pos.lineNumber, w.endColumn), contents: out };
  }
  // Запрос вместе с его временными таблицами. Код от этого не меняется.
  async function ask(path, what) {
    const id = path.join('.'), a = { id, what, n: stop()?.n, busy: true, tab: 0 };
    asked = [a, ...asked.filter(x => x.id !== id)].slice(0, 4);
    draw(true);
    try { Object.assign(a, await call(what, { level, path })); a.tab = Math.max(0, a.parts.findLastIndex(p => !p.name)); } catch (e) { a.error = e.message; }
    a.busy = false;
    draw(true);
  }
  function askNode(a) {
    if (a.busy) return el('div.running', {}, el('i.pulse', {}), el('span', { text: `Выполняю ${a.id}` }));
    if (a.error) return el('div.fail', {}, icon('error', 16), el('pre', { text: a.error }));
    const p = a.parts[a.tab], shut = el('button.tool', { title: 'Убрать', 'aria-label': 'Убрать результат запроса', onclick: () => { asked = asked.filter(x => x !== a); draw(true); } }, icon('close', 13));
    return el('div.asked', {}, el('div.parts1', {}, el('b', { text: a.id }), ...a.parts.map((x, i) => el('button.chip', { 'aria-pressed': String(i === a.tab), title: x.was ? 'Эту таблицу создал код раньше' : '', onclick: () => { a.tab = i; draw(true); } }, icon(x.error ? 'error' : x.name ? 'table' : 'data', 14), x.name || `Запрос ${i + 1}`)), shut),
      a.left && el('div.warnbox', {}, icon('warn', 16), el('span', { text: `Не всё удалось вернуть как было: ${a.left}` })), !p ? el('p', { text: 'Временных таблиц нет.' }) : p.error ? el('div.fail', {}, icon('error', 16), el('pre', { text: p.error })) : p.items?.rows?.length ? grid(p.items, p.name || a.id) : el('p', { text: 'Строк нет.' }));
  }
  // «Посмотреть содержимое»: из остановки, из прошлого запуска, из функции или остановкой после этой строки.
  function contents(path) {
    looks = [path, ...looks.filter(p => p.join() !== path.join())].slice(0, 6);
    opened = path.join();
    Code.panel('dbg');
    draw();
  }
  async function holds(e) {
    const m = e.getModel(), pos = e.getPosition(), name = chain(m, pos), f = place();
    if (!name) return say('Поставьте курсор на имя переменной', true);
    if (stop() && f?.model === m) {
      const v = await call('dbg.eval', { level, path: [name] }).catch(x => ({ error: x.message }));
      return v.error ? say(`${name}: ${v.error}`, true) : contents([name]);
    }
    const word = name.split('.')[0];
    if (!outer(m)) {
      if (!name.includes('.') && Runner.reveal(word, m)) return;
      const d = Shapes.held(word, pos.lineNumber - 1);
      if (d) return Shapes.see(d.key);
    }
    if (stop()) return say('Код стоит в другом месте. Нажмите F5, чтобы идти дальше', true);
    // Значение появится после присваивания, поэтому встаём на следующий оператор.
    let line = pos.lineNumber - 1;
    if (new RegExp(`^\\s*${word}\\s*=`, 'i').test(m.getLineContent(line + 1))) { const at = real(m, line); do line++; while (line < m.getLineCount() && real(m, line) <= at && real(m, line) >= 0); }
    line = real(m, line);
    if (line < 0) return say('После этой строки остановиться негде', true);
    wish = name;
    const o = outer(m);
    if (o) return need(async () => { try { await call('dbg.to', { point: { title: o, line } }); say(`Когда база дойдёт до этого места, покажу «${name}»`); } catch (x) { wish = ''; say(x.message, true); } });
    say(`Выполню код до строки ${line + 1} и покажу «${name}»`);
    start([line]);
  }

  function origin(e) {
    const m = e.getModel(), pos = e.getPosition(), name = chain(m, pos), at = methodsOf(m).find(x => x.from <= pos.lineNumber && pos.lineNumber <= x.to);
    if (!name) return say('Поставьте курсор на имя переменной', true);
    Probe.why(name, outer(m) || '', at?.name || '', pos.lineNumber - 1);
  }
  // Показать строку модуля или кода из редактора.
  function reveal(title, line, model) {
    if (title) return module(title, line).catch(e => say(e.message, true));
    const m = model || lastOwn?.model || main?.getModel();
    if (m && !m.isDisposed()) show2(m, Math.min(line, m.getLineCount() - 1));
  }

  // ---------- вид ----------
  const box = el('div.dbg', {});
  function valueNode(v, path, open, extra) {
    const name = v.name ?? String(path.at(-1)), k = path.join('\u0001'), text = el('span.val' + (v.bad || v.error ? '.bad' : ''), { text: brief(v, 400), title: String(v.error || v.text || '').slice(0, 2000) });
    const acts = el('span.acts1', {}, ...(extra || []), !v.error && el('button.tool', { title: 'Изменить значение', 'aria-label': `Изменить ${name}`, onclick: e => { e.preventDefault(); e.stopPropagation(); change(text, path, v); } }, icon('pencil', 14)),
      path.every(p => typeof p === 'string') && /^(Запрос|МенеджерВременныхТаблиц)$/.test(v.type) && el('button.tool', { title: v.type === 'Запрос' ? 'Выполнить с его параметрами и показать временные таблицы' : 'Показать временные таблицы', 'aria-label': v.type === 'Запрос' ? 'Выполнить запрос' : 'Показать временные таблицы', onclick: e => { e.preventDefault(); ask(path, v.type === 'Запрос' ? 'dbg.query' : 'dbg.tables'); } }, icon(v.type === 'Запрос' ? 'play' : 'table', 14)),
      path.length === 1 && !v.more && el('button.tool', { title: 'Откуда это значение', 'aria-label': `Откуда значение ${name}`, onclick: e => { e.preventDefault(); const f = frame(); Probe.why(name, f.own ? '' : f.title, f.method, f.line + (f.own ? from?.from || 0 : 0)); } }, icon('undo', 14)),
      v.type === 'Запрос' && el('button.tool', { title: 'Открыть текст запроса', 'aria-label': 'Открыть текст запроса', onclick: async e => { e.preventDefault(); const q = await call('dbg.eval', { level, path: [...path, 'Текст'] }).catch(() => null); if (typeof q?.raw === 'string') Query.open(q.raw); } }, icon('data', 14)));
    const head = [el('b', { text: name }), el('small', { text: v.type === (v.text || 'Неопределено') ? '' : v.type || '' }), text, acts];
    if (!v.more) return el('div.var', {}, ...head);
    const body = el('div.nest', {}), d = el('details.var', { ontoggle: () => { if (d.open && !d.done) { d.done = true; fill(body, v, path); } if (d.open) unfold.add(k); else unfold.delete(k); } }, el('summary', {}, ...head), body);
    if (open || unfold.has(k)) d.open = true;
    return d;
  }
  const STRUCT = /^(Фиксированная)?Структура$/;
  async function fill(body, v, path) {
    const rows = v.rows && !STRUCT.test(v.type);
    body.replaceChildren(el('p', { text: 'Читаю' }));
    let r = await call('dbg.eval', { level, path, view: rows ? v.rows : 'props' }).catch(e => ({ error: e.message }));
    const kids = [];
    if (r.error) kids.push(el('p', { text: r.error }));
    else if (rows && r.items) {
      const t = r.items, one = i => { const p = [...path, i]; inner.replaceChildren(valueNode({ name: `[${i}]`, type: v.type === 'ТаблицаЗначений' ? 'Строка таблицы' : '', text: '', more: true, rows: false }, p, true)); }, inner = el('div', {});
      // Строку коллекции можно раскрыть, если 1С даёт взять её по номеру.
      if (t.rows.length) kids.push(grid({ ...t, pick: v.rows === 'collection' ? one : null }, path.join('.')), inner); else kids.push(el('p', { text: 'Пусто' }));
    }
    if (!rows && r.fields?.length) kids.push(...r.fields.map(f => valueNode(f, [...path, f.name], false)));
    if (!kids.length) kids.push(el('p', { text: rows ? 'Пусто' : r.text || 'Полей нет' }));
    body.replaceChildren(...kids);
  }
  function change(text, path, v) {
    const start = v.type === 'Строка' ? `"${String(v.raw ?? '').replace(/"/g, '""')}"` : v.type === 'Число' ? String(v.raw) : v.type === 'Булево' ? (v.raw ? 'Истина' : 'Ложь') : '';
    const input = el('input', { value: start, placeholder: 'Выражение 1С', 'aria-label': 'Новое значение', spellcheck: 'false' }), f = el('form.setval', { onsubmit: async e => {
      e.preventDefault();
      try { await call('dbg.set', { level, path, text: input.value }); await values(); draw(true); } catch (x) { say('Значение не изменено: ' + x.message, true); }
    } }, input, el('button.small', { type: 'submit' }, icon('check', 14)));
    f.onclick = e => { if (e.target !== f.lastChild && !f.lastChild.contains(e.target)) e.preventDefault(); e.stopPropagation(); };
    input.onkeydown = e => { e.stopPropagation(); if (e.key === 'Escape') { e.preventDefault(); f.replaceWith(text); } };
    text.replaceWith(f);
    input.focus();
    input.select();
  }
  const section = (id, title, kids, side1) => { const d = el('details.sect', { 'data-id': id, open: localStorage.getItem('dbg-' + id) !== 'no', ontoggle: () => localStorage.setItem('dbg-' + id, d.open ? 'yes' : 'no') }, el('summary', {}, el('b', { text: title }), side1 || ''), ...kids); return d; };
  function bpRow(title, m, p, list) {
    const line = m ? lineOf(m, p) : p.line, name = title || (m && tab(m)?.title) || 'Код', save = () => m ? changed(m) : (store('points', saved), draw(), clearTimeout(later), later = setTimeout(push, 150));
    const note = [p.cond && `если ${p.cond}`, p.hits && howText(p), p.log && `журнал: ${p.log}`].filter(Boolean).join(', ');
    const row = el('div.bprow', {}, el('input', { type: 'checkbox', checked: p.on, 'aria-label': 'Включена', onchange: e => { p.on = e.target.checked; save(); } }),
      el('button', { title: 'Показать строку', onclick: () => m && !outer(m) ? show2(m, line) : module(title, line).catch(e => say(e.message, true)) }, el('span.ln', { text: line + 1 }), el('span.what', { text: m ? m.getLineContent(line + 1).trim() : name }), el('small', { text: note || name })),
      el('button.tool', { title: 'Условие, счётчик, журнал', 'aria-label': 'Настроить точку', 'aria-expanded': String(unfold.has(p)), onclick: () => { unfold.has(p) ? unfold.delete(p) : unfold.add(p); draw(true); } }, icon('gear', 14)),
      el('button.tool', { title: 'Убрать', 'aria-label': 'Убрать точку', onclick: () => { list.splice(list.indexOf(p), 1); if (!m && !list.length) delete saved[title]; save(); } }, icon('close', 13)));
    if (!unfold.has(p)) return [row];
    const field = (label, value, hint, set, more) => el('label', {}, el('span', { text: label }), el('input', { value, placeholder: hint, spellcheck: 'false', onchange: e => { set(e.target.value.trim()); save(); } }), more || '');
    return [row, el('div.bpform', {}, field('Условие', p.cond, 'Сумма > 1000', v => { p.cond = v; }),
      field('Проход', p.hits || '', 'Номер', v => { p.hits = Math.max(0, parseInt(v, 10) || 0); }, el('select', { 'aria-label': 'Как считать проходы', onchange: e => { p.how = e.target.value; save(); } }, ...[['eq', 'только этот'], ['ge', 'начиная с него'], ['mod', 'каждый такой']].map(([v, t]) => el('option', { value: v, text: t, selected: p.how === v })))),
      field('Записать в журнал', p.log, 'Цена {Цена}, скидка {Скидка}', v => { p.log = v; }), el('small', { text: 'С записью в журнал код не останавливается' }))];
  }
  const show2 = (m, line) => { const t = Code.tabs().find(t => t.model === m); if (t) { showTab('code'); Code.to(t); Code.goto(line + 1, 1); } };
  function allPoints() {
    const out = [], live = monaco ? monaco.editor.getModels() : [];
    for (const m of live) { const l = m.getLanguageId() === 'bsl' && (outer(m) || tab(m)) ? spotsOf(m) : []; [...l].sort((a, b) => a.line - b.line).forEach(p => out.push(bpRow(outer(m) || '', m, p, l))); }
    for (const [k, l] of Object.entries(saved)) if (!k.startsWith('tab:') && !live.some(m => outer(m) === k)) l.forEach(p => out.push(bpRow(k, null, p, l)));
    return out.flat();
  }
  let sig = '', wsig = '', wnodes = [];
  function draw(force) {
    if (!box.isConnected) { sig = ''; return; }
    // Пока вводят условие или новое значение, панель не трогаем.
    if (!force && box.contains(document.activeElement) && /INPUT|SELECT/.test(document.activeElement.tagName) && document.activeElement.type !== 'checkbox' && document.activeElement.value) return;
    const s = stop(), f = frame(), now = JSON.stringify([on, Base.opening(), s?.n, level, vars, watch, looks, opened, muted, errors, wrong, st?.walking, st?.targets, st?.stands, st?.measuring, Probe.sign(), st?.log?.length, allSign(), past.length, f?.lost, Runner.busy()]);
    if (!force && now === sig) return;
    sig = now;
    const out = [Base.waiting()];
    if (s) out.push(el('div.dbgstop' + (s.error ? '.bad' : ''), {}, icon(s.error ? 'error' : 'pause', 16), el('div', {}, el('b', { text: s.error ? 'Ошибка' : s.why }), el('span', { text: s.error || `${f.own ? 'Код из редактора' : f.title}${f.method ? ', ' + f.method : ''}, строка ${f.line + (f.own ? from?.from || 0 : 0) + 1}${s.kind ? `. ${s.kind}` : ''}${s.more ? `. Ещё остановлено: ${s.more}` : ''}` })), el('button.small', { title: 'Модель увидит место остановки, стек и значения переменных', onclick: explain }, icon('spark', 14), 'Объяснить')));
    else if (on) out.push(el('p', { text: muted ? 'Отладка приостановлена: точки не срабатывают.' : st?.walking ? 'Выполняю.' : st?.targets?.length ? 'База работает. Код остановится на точке останова.' : 'Жду сеанс базы.' }));
    else if (!Base.opening()) out.push(el('p', { text: 'Щёлкните по номеру строки, чтобы поставить точку останова, и нажмите F5. Код можно остановить и в модулях конфигурации: откройте модуль и поставьте точку в нём.' }));
    if (s && st.stands?.length > 1) out.push(el('div.parts1', {}, el('small', { text: 'Стоят:' }), ...st.stands.map(x => el('button.chip', { 'aria-pressed': String(x.n === s.n), title: `${x.own ? 'Код из редактора' : x.title}, строка ${x.line + 1}`, onclick: () => call('dbg.turn', { n: x.n }).catch(e => say(e.message, true)) }, icon('pause', 13), `${x.kind || 'Сеанс'} ${x.session ?? ''}`))));
    Object.entries(wrong).forEach(([t, w]) => out.push(el('div.warnbox', {}, icon('warn', 16), el('span', { text: `${t}: ${w}` }))));
    if (s && asked.length) out.push(section('asked', 'Запросы', asked.map(askNode)));
    if (s && looks.length) out.push(section('look', 'Содержимое', looks.map(p => { const n = el('div', {}); call('dbg.eval', { level, path: p }).then(v => n.replaceChildren(valueNode({ ...v, name: p.join('.') }, p, p.join() === opened))).catch(() => {}); return n; })));
    if (s) out.push(el('div.dbgcols', {}, section('vars', 'Переменные', vars.length ? vars.map(v => valueNode(v, [v.name], false)) : [el('p', { text: 'Переменных пока нет.' })]),
      section('stack', 'Стек вызовов', s.frames.map(x => el('button.row' + (x.level === level ? '.on' : ''), { title: x.lost || (x.args ? `Параметры: ${x.args}` : x.title), onclick: () => pick(x) }, el('span.ln', { text: x.line + (x.own ? from?.from || 0 : 0) + 1 }), el('span.what', { text: x.method || 'Начало' }), el('small', { text: x.own ? 'код из редактора' : x.title }))))));
    const sign = JSON.stringify([s?.n, level, watch, vars]);
    if (sign !== wsig || force) {
      wsig = sign;
      wnodes = watch.map((t, i) => { const n = el('div', {}), end = [el('button.tool', { title: 'Идти, пока значение не изменится', 'aria-label': 'Идти до изменения', disabled: !s, onclick: e => { e.preventDefault(); say(`Иду по шагам, пока изменится ${t}`); go('until', t); } }, icon('right', 14)), el('button.tool', { title: 'Убрать', 'aria-label': 'Убрать выражение', onclick: e => { e.preventDefault(); watch.splice(i, 1); store('watch', watch); draw(true); } }, icon('close', 13))]; const put = v => n.replaceChildren(valueNode({ ...v, name: t }, [t], false, end)); put({ text: s ? '…' : 'нет значения' }); if (s) call('dbg.eval', { level, path: [t] }).then(put, e => put({ error: e.message })); return n; });
    }
    out.push(section('watch', 'Выражения', [...wnodes, el('form.watchadd', { onsubmit: e => { e.preventDefault(); const t = e.target.firstChild.value.trim(); if (t && !watch.includes(t)) { watch.push(t); store('watch', watch); } e.target.firstChild.value = ''; draw(true); box.querySelector('.watchadd input').focus(); } }, el('input', { placeholder: 'Выражение 1С: Товары.Количество(), Цена * 2', 'aria-label': 'Новое выражение', spellcheck: 'false' }), el('button.small', { type: 'submit' }, icon('plus', 14), 'Добавить'))]));
    out.push(...Probe.nodes(section));
    const points = allPoints();
    out.push(section('points', 'Точки останова', [...(points.length ? points : [el('p', { text: 'Точек пока нет.' })]),
      el('label.bprow', {}, el('input', { type: 'checkbox', checked: errors.on, onchange: e => { errors.on = e.target.checked; fault(); } }), el('span', { text: 'Останавливаться на ошибках' }), el('input', { value: errors.text, placeholder: 'Только со словами', 'aria-label': 'Только ошибки с этими словами', spellcheck: 'false', onchange: e => { errors.text = e.target.value.trim(); fault(); } }))]));
    if (on) out.push(section('people', `Сеансы: ${new Set((st?.targets || []).map(t => t[2])).size}`, people(), st?.shared ? el('small', { text: st.url }) : ''));
    if (st?.log?.length) out.push(section('log', `Журнал: ${st.log.length}`, [el('div.dbglog', {}, ...st.log.slice(-300).map(l => el('button', { title: `${l.title || 'Код из редактора'}, строка ${l.line + 1}`, onclick: () => l.title ? module(l.title, l.line).catch(e => say(e.message, true)) : from && show2(from.model, l.line + from.from) }, el('span.ln', { text: l.line + 1 }), el('span', { text: l.text }))))], el('button.small', { onclick: e => { e.preventDefault(); call('dbg.clear').catch(() => {}); } }, 'Очистить')));
    if (past.length > 1) out.push(section('past', `История остановок: ${past.length}`, past.slice(0, 40).map((p, i) => { const was = past[i + 1]?.vars || {}, diff = Object.entries(p.vars).filter(([k, v]) => k in was && was[k] !== v).map(([k, v]) => `${k}: ${was[k]} → ${v}`); return el('details.var', {}, el('summary', {}, el('span.ln', { text: p.line + (p.own ? from?.from || 0 : 0) + 1 }), el('b', { text: p.f.method || 'Код' }), el('span.val', { text: diff.join(', ') || p.why })), el('pre.says', { text: Object.entries(p.vars).map(([k, v]) => `${k} = ${v}`).join('\n') || 'Переменных не было' })); }), el('button.small', { onclick: e => { e.preventDefault(); past = []; draw(true); } }, 'Очистить')));
    const top = box.parentElement?.scrollTop;
    box.replaceChildren(...out.filter(Boolean));
    if (top !== undefined) box.parentElement.scrollTop = top;
    const d = box.querySelector('.dbglog');
    if (d) d.scrollTop = d.scrollHeight;
  }
  // Сеансы базы: клиент и его сервер вместе, фоновые задания отдельно.
  function people() {
    const by = new Map();
    for (const [kind, user, n, picked] of st?.targets || []) { const x = by.get(n) || by.set(n, { n, user, picked, kinds: [] }).get(n); x.user ||= user; if (!x.kinds.includes(kind)) x.kinds.push(kind); }
    const list = [...by.values()].sort((a, b) => (b.n === st.mine) - (a.n === st.mine) || a.n - b.n);
    return [...list.map(x => el('label.bprow', { title: 'Без отметки код этого сеанса не останавливается' }, el('input', { type: 'checkbox', checked: x.picked, onchange: e => call('dbg.session', { n: x.n, on: e.target.checked }).catch(e => say(e.message, true)) }), el('span.ln', { text: x.n }), el('span', { text: x.kinds.join(', ') }), el('small', { text: [x.n === st.mine ? 'сеанс помощника' : '', x.user].filter(Boolean).join(', ') }))),
      el('p', { text: st?.shared ? 'Чужие сеансы без отметки работают как обычно. Отметьте тот, который хотите остановить.' : `Здесь видны сеансы, открытые отсюда, и их фоновые задания. Своё окно можно добавить: включите в его параметрах отладку по HTTP с адресом ${st?.url}.` }),
      el('div.row1', {}, el('button.small', { title: 'Например, под другим пользователем', onclick: () => call('dbg.another').catch(e => say(e.message, true)) }, icon('window', 14), 'Ещё окно этой базы'))];
  }
  // Сервер отладки 1С, на котором уже работают другие люди.
  function join() {
    Craft.askName('Адрес сервера отладки', localStorage.getItem('dbgserver') || 'http://', 'Например, http://сервер:1550. Сервер 1С должен быть запущен с ключами -debug -http', url => {
      if (!/^(https?:\/\/)?[^\s/:]+:\d+\/?$/i.test(url)) throw new Error('Нужны имя сервера и порт: http://сервер:1550');
      localStorage.setItem('dbgserver', url);
      setTimeout(() => Base.choose(anchor(), null, true, url), 50);
    });
  }
  const allSign = () => (monaco ? monaco.editor.getModels() : []).filter(m => m.getLanguageId() === 'bsl' && (outer(m) || tab(m))).map(m => spotsOf(m).map(p => [lineOf(m, p), p.on, p.cond, p.hits, p.how, p.log, unfold.has(p)])).concat([Object.keys(saved).length]);
  function fault() { store('errstop', errors); if (on) call('dbg.errors', errors).catch(e => say(e.message, true)); draw(true); }
  function explain() {
    const s = stop(), f = frame(), at = place();
    if (!s || !at) return say('Текста этого модуля нет, объяснять нечего', true);
    const a = Math.max(1, at.line - 14), code = Array.from({ length: Math.min(at.model.getLineCount(), at.line + 16) - a + 1 }, (_, i) => `${a + i === at.line + 1 ? '>>' : '  '} ${at.model.getLineContent(a + i)}`).join('\n');
    if (S.running) return say('Модель занята', true);
    const text = `${s.error ? `Код 1С остановился с ошибкой: ${s.error}` : 'Код 1С стоит в отладчике.'} Место: ${f.title}, ${f.method || 'начало'}, строка отмечена знаком >>.\n\n${code}\n\nСтек вызовов: ${s.frames.map(x => `${x.title}.${x.method}(${x.args})`).join(' ← ')}\n\nПеременные:\n${vars.slice(0, 40).map(v => `${v.name} (${v.type}) = ${brief(v, 200)}`).join('\n')}\n\nОбъясни коротко, что здесь происходит, ${s.error ? 'почему возникла ошибка и как её исправить' : 'и есть ли в значениях что-то подозрительное'}.`;
    if (S.view === 'code') send({ type: 'view', v: 'split' });
    send({ type: 'send', text, code: null });
  }
  function head() {
    const s = stop(), b = (i, label, f, off, cls = '') => el('button.tool' + cls, { title: label, 'aria-label': label, disabled: off, onclick: f }, icon(i, 17));
    return [Base.chip(), el('span.dbgbar', {}, b('play', s ? 'Продолжить, F5' : 'Запустить с отладкой, F5', () => start(), !s && Runner.busy(), s ? '.run' : ''), b('pause', 'Остановить на ближайшей строке', () => need(() => call('dbg.pause').catch(e => say(e.message, true))), Boolean(s) || !on), b('over', 'Шаг, F10', () => step('over'), !s && Runner.busy()), b('into', 'Войти в метод, F11', () => step('into'), !s && Runner.busy()), b('out', 'Выйти из метода, Shift+F11', () => go('out'), !s), b(muted ? 'bug' : 'stop', muted ? 'Включить точки снова' : 'Закончить: снять с остановки и не останавливаться, Shift+F5', mute, !on)),
      el('button.chip', { title: 'Открыть модуль конфигурации, чтобы поставить в нём точку', onclick: openModule }, icon('open', 14), el('span', { text: 'Модуль' })), !on && !Base.opening() ? el('button.chip', { title: 'Открыть базу для отладки', onclick: e => openMenu(e.currentTarget, ['Отладка базы', ['bug', 'Открыть базу для отладки', 'Отладчик помощника, только ваши сеансы', () => setTimeout(() => need(() => {}), 150)], ['plug', 'Подключиться к серверу отладки', 'Сеансы других людей и сервера 1С', join]]) }, icon('bug', 14), el('span', { text: 'Отладка базы' })) : '',
      el('button.chip', { title: 'Записать ход, сравнить запуски, показать выполненные строки, сделать тест', onclick: e => openMenu(e.currentTarget, Probe.tools(st)) }, icon('search', 14), el('span', { text: 'Проверки' }))];
  }
  function openModule() {
    Palette.pick('Общий модуль, справочник, документ или другой объект', async (k, name) => {
      const open = t => module(t).catch(e => say(e.message, true));
      if (k === 'ОбщийМодуль' || k === 'Общий модуль') return open(`Общий модуль ${name}`);
      const about = await call('near', { title: `${k} ${name}`, file: '' }).catch(() => null), reg = k.startsWith('Регистр');
      openMenu(anchor(), [`${k} ${name}`, ...(reg ? ['Модуль набора записей'] : ['Модуль объекта']).concat('Модуль менеджера').map(t => ['code', t, '', () => open(`${k} ${name}: ${t}`)]), ...(about?.forms || []).slice(0, 20).map(f => ['form', `Форма ${f}`, '', () => open(`${k} ${name}: Форма ${f}`)])]);
    });
  }

  // ---------- редакторы ----------
  function equip(e, isMain) {
    if (isMain) main = e; else side = e;
    const K = monaco.KeyMod, C = monaco.KeyCode, T = monaco.editor.MouseTargetType, has = e.createContextKey('ai1cHolds', true), at = () => e.getPosition().lineNumber - 1;
    e.onDidChangeModel(() => { const m = e.getModel(); if (m) { paint(m); Probe.paint(m); } });
    e.onDidChangeModelContent(() => { const m = e.getModel(); if (spotsOf(m).length) { clearTimeout(equip.t); equip.t = setTimeout(() => !m.isDisposed() && changed(m), 400); } });
    e.onMouseDown(x => {
      const t = x.target.type;
      if (t === T.GUTTER_LINE_NUMBERS) { const l = x.target.position.lineNumber - 1; if (x.event.leftButton) toggle(e.getModel(), l); else if (x.event.rightButton) { x.event.preventDefault(); setTimeout(() => edit(e.getModel(), l), 0); } return; }
      if (!x.event.rightButton || !x.target.position) return;
      // Пункт «Посмотреть содержимое» нужен только там, где у имени есть содержимое.
      const m = e.getModel(), pos = x.target.position, w = m.getWordAtPosition(pos), f = place(), n = equip.n = (equip.n || 0) + 1;
      has.set(Boolean(w) && !/^\d/.test(w.word) && !WORDS.has(w.word.toLowerCase()) && !calls(m, pos));
      if (!w) return;
      const live = f?.model === m && vars.find(v => v.name.toLowerCase() === chain(m, pos).toLowerCase());
      if (live) return has.set(Boolean(live.more));
      call('hover', { text: m.getValue(1), title: outer(m) ?? Code.context(), file: Code.nearfile(), line: pos.lineNumber - 1, col: pos.column - 1 }).then(v => { if (n === equip.n && v?.code && /: (Число|Строка|Булево|Дата|Null|Неопределено)(, (Число|Строка|Булево|Дата|Null|Неопределено))*$/.test(v.code)) has.set(false); }).catch(() => {});
    });
    const act = (id, label, keys, group, order, run, precondition) => e.addAction({ id: 'ai1c.' + id, label, keybindings: keys, contextMenuGroupId: group, contextMenuOrder: order, run, precondition });
    act('holds1', 'Посмотреть содержимое', [K.Alt | C.F9], 'navigation', 0.5, () => holds(e), 'ai1cHolds');
    act('why', 'Откуда это значение', [], 'navigation', 0.6, () => origin(e), 'ai1cHolds');
    act('bp', 'Точка останова', [C.F9], '2_debug', 1, () => toggle(e.getModel(), at()));
    act('bpset', 'Условие, счётчик, журнал точки', [K.CtrlCmd | C.F9], '2_debug', 2, () => edit(e.getModel(), at()));
    act('cursor', 'Выполнить до курсора', [K.Shift | C.F10], '2_debug', 3, () => cursor(e));
    act('eval', 'Вычислить в отладчике', [K.Shift | C.F9], '2_debug', 4, () => evaluate(e));
  }
  // Клавиши шагов работают, где бы ни был курсор на вкладке кода.
  addEventListener('keydown', e => {
    if (e.ctrlKey || e.altKey || e.metaKey || tabNow() !== 'code' || !Code.on() && !stop() || document.querySelector('dialog[open], #palette:not([hidden])')) return;
    const f = { 'F5': () => start(), 'F10': () => step('over'), 'F11': () => step('into'), 'Shift+F5': halt, 'Shift+F11': () => go('out') }[(e.shiftKey ? 'Shift+' : '') + e.key];
    if (!f) return;
    e.preventDefault();
    e.stopPropagation();
    if (!e.repeat) f();
  }, true);
  function setup(m, e) {
    monaco = m;
    const hide = () => m.editor.getEditors().forEach(e => e.getContribution('editor.contrib.contentHover')?._hideWidgets?.());
    m.editor.registerCommand('ai1c.holds', (_, name) => { hide(); contents([name]); });
    equip(e, true);
    paintAll();
    if (on) push();
  }
  return {
    setup, equip, own, hover, head, draw, start, reveal, frame: () => stop() && frame(), last: () => lastOwn, monaco: () => monaco, on: () => on, stopped: () => Boolean(stop()),
    // Показать панель в этом месте. Она сохраняет раскрытое, пока её не видно.
    mount(at) { if (box.parentElement !== at) { at.replaceChildren(box); sig = ''; } draw(); },
    ended() { from = st?.stop ? from : null; paintAll(); draw(); },
  };
})();
