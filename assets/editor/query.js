// Вкладка «Запрос»: язык запросов 1С и SQL других СУБД.
'use strict';
const DIALECTS = [['1c', '1С'], ['mssql', 'MS SQL Server'], ['mysql', 'MySQL'], ['postgres', 'PostgreSQL'], ['oracle', 'Oracle'], ['sqlite', 'SQLite']];
const Query = (() => {
  let monaco, editor, model, differ, old, info = null, dialect = '', from = null, before = null, comparing = false, part = 'advice', result = null, running = 0, typed = {}, unlift, tick, timer, count = 0, lit = 0, built = false, whole = false, folded = false;
  const text = () => model.getValue(1), name = d => DIALECTS.find(x => x[0] === d)?.[1] || '', now = () => dialect || info?.dialect || '1c';
  const say = (t, bad) => { if (bad && t) trouble(t); $('qstatus').textContent = t || ''; $('qstatus').className = 'status' + (bad ? ' bad' : ''); };
  const attempt = f => async (...a) => { say(''); try { await f(...a); } catch (e) { say(e.message, true); } };
  function set(t) {
    compare(false);
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: t }]);
    editor.pushUndoStop();
    editor.setPosition({ lineNumber: 1, column: 1 });
    editor.revealLine(1);
    editor.setScrollLeft(0);
  }
  function build() {
    built = true;
    $('t-query').append(
      el('div.bar', {}, el('button.chip', { id: 'qdialect', title: 'Язык запроса. Определяется по тексту, можно выбрать самому', onclick: e => openMenu(e.currentTarget, [['wand', 'Определять по тексту', '', () => pick(''), !dialect], null, ...DIALECTS.map(([id, t]) => ['data', t, '', () => pick(id), dialect === id])]) }), el('span.grow'), el('div', { id: 'qtools' })),
      el('div.panes.themed', {}, el('div', { id: 'qedit' }), el('div', { id: 'qdiff', hidden: true })),
      el('div.info', {}, el('div.head', { id: 'qhead' }), el('div.rows', { id: 'qrows' })),
      el('div.foot', {}, el('form.ask', { id: 'qask' }, el('input', { id: 'qinput', type: 'text', spellcheck: 'false', 'aria-label': 'Что написать или изменить', placeholder: 'Что написать или изменить в запросе?' }), el('button.round', { id: 'qsend', 'aria-label': 'Написать запрос' })),
        el('button', { id: 'qcode', title: 'Код с этим запросом: параметры, выполнение, обход результата', onclick: attempt(async () => Code.put(await call('query.code', { text: text(), dialect: now() }))) }, icon('code', 16), 'Код 1С'),
        el('button.primary', { id: 'qput', onclick: attempt(toCode) }, icon('insert', 16), 'В код')),
      el('div.status', { id: 'qstatus', role: 'status' }));
    unlift = lift($('qhead').parentElement, 'lift-query');
    $('qsend').type = 'submit';
    $('qask').addEventListener('submit', e => {
      e.preventDefault();
      if (S.running) return send({ type: 'stop' });
      const t = $('qinput').value.trim();
      if (t) attempt(async () => { await job('write', t, now()); $('qinput').value = ''; })();
    });
    Code.ready(m => {
      monaco = m;
      const make = () => { const x = m.editor.createModel('', 'sdbl'); x.setEOL(m.editor.EndOfLineSequence.LF); x.updateOptions({ tabSize: 4, insertSpaces: false }); return x; };
      model = make();
      old = make();
      model.setValue(localStorage.getItem('query') || '');
      editor = m.editor.create($('qedit'), { ...Code.options(), model, detectIndentation: false });
      editor.addAction({ id: 'ai1c.run', label: 'Выполнить в базе 1С', keybindings: [m.KeyMod.CtrlCmd | m.KeyCode.Enter], contextMenuGroupId: 'navigation', run: () => start($('qtools').firstChild) });
      editor.onDidChangeModelContent(look);
      refresh();
      look();
      if (Query.pending) { const p = Query.pending; Query.pending = null; p(); }
    });
    refresh();
  }
  function pick(d) { dialect = d; look(); refresh(); }
  function look() {
    localStorage.setItem('query', text());
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const n = ++count, v = await call('query.look', { text: text(), dialect: dialect || null }).catch(e => (say(e.message, true), null));
      if (n !== count || !v) return;
      info = v;
      const lang = now() === '1c' ? 'sdbl' : 'sql', W = monaco.MarkerSeverity, total = model.getLineCount();
      if (model.getLanguageId() !== lang) [model, old].forEach(x => monaco.editor.setModelLanguage(x, lang));
      monaco.editor.setModelMarkers(model, 'query', v.advice.filter(a => a.line < total).map(a => ({ severity: a.level === 1 ? W.Warning : W.Info, message: `${a.title}. ${a.how}`, source: 'запрос', startLineNumber: a.line + 1, endLineNumber: a.line + 1, startColumn: model.getLineFirstNonWhitespaceColumn(a.line + 1) || 1, endColumn: model.getLineMaxColumn(a.line + 1) })));
      refresh();
    }, 400);
  }
  function compare(on) {
    if (comparing === on) return;
    comparing = on;
    $('qedit').hidden = on;
    $('qdiff').hidden = !on;
    if (on) {
      old.setValue(before);
      differ ||= monaco.editor.createDiffEditor($('qdiff'), { ...Code.options(), readOnly: true, useInlineViewWhenSpaceIsLimited: true, renderSideBySideInlineBreakpoint: 700, renderOverviewRuler: false });
      differ.setModel({ original: old, modified: model });
    } else differ?.setModel(null);
    refresh();
  }
  async function job(what, about, to) {
    if (S.running) throw new Error('Модель занята');
    const was = text(), v = await wait(n => send({ type: 'query', n, what, text: was, about, to }));
    before = was;
    if (what === 'translate') dialect = to;
    set(v);
    say(what === 'faster' ? 'Готово. Сравните результат с прежним на своих данных' : 'Готово');
    look();
    refresh();
  }
  async function toCode() {
    const t = text();
    if (from && !from.joined && now() === '1c') {
      const lit = await call('query.literal', { text: t, name: from.indent });
      if (Code.swap(from.from, from.to, from.piece, lit)) { from = null; refresh(); return; }
    }
    from = null;
    refresh();
    Code.put(await call('query.literal', { text: t, name: '\t' }));
  }
  function goto(line) { if (whole) { whole = false; refresh(); } compare(false); editor.setPosition({ lineNumber: line + 1, column: 1 }); editor.revealLineInCenterIfOutsideViewport(line + 1); editor.focus(); }
  const line = (l, t, sub, cls = '') => el('button.row' + cls, { onclick: () => goto(l) }, el('span.ln', { text: l + 1 }), el('span.what', { text: t, title: t }), sub && el('small', { text: sub }));
  // Строение запроса: пакет, таблицы, соединения, условия.
  function tree(q, i) {
    const list = [];
    if (q.selects.length) list.push(line(q.line, q.temp ? `${i + 1}. Временная таблица ${q.temp}` : `${i + 1}. Выборка`, q.index && `индекс: ${q.index}`, '.strong'));
    else list.push(line(q.line, `${i + 1}. ${q.drops ? 'Удаление ' + q.drops : q.verb.toUpperCase()}`, '', '.strong'));
    const kids = [];
    for (const s of q.selects) {
      kids.push(el('details', {}, el('summary', { text: `Поля: ${s.fields.length}` }), ...s.fields.map(f => line(f.line, f.name || f.expr, f.name && f.name !== f.expr ? f.expr : ''))));
      for (const x of s.sources) {
        kids.push(line(x.line, `${x.join ? x.join + ' ' : ''}${x.table || 'Вложенный запрос'}${x.called ? `(${x.args.join(', ')})` : ''}`, [x.alias, x.on && `по ${x.on}`].filter(Boolean).join(', ')));
        if (x.query) kids.push(el('div.nest', {}, ...tree(x.query, 0)));
      }
      if (s.filter) kids.push(line(s.line, `Условие: ${s.filter}`));
      if (s.group) kids.push(line(s.line, `Группировка: ${s.group}`));
      if (s.having) kids.push(line(s.line, `Отбор групп: ${s.having}`));
      s.inner.forEach(x => kids.push(el('div.nest', {}, ...tree(x, 0))));
    }
    if (q.order) kids.push(line(q.end_line, `Порядок: ${q.order}`));
    if (q.totals) kids.push(line(q.end_line, `Итоги: ${q.totals}`));
    return [...list, el('div.nest', {}, ...kids)];
  }
  function refresh() {
    if (!built) return;
    const empty = !model || !text().trim(), busy = S.running, c1 = now() === '1c';
    $('qdialect').replaceChildren(icon('data', 14), el('span', { text: name(now()) }), icon('down', 13));
    const t = (i, label, f, off) => el('button.tool', { title: label, 'aria-label': label, disabled: off, onclick: f }, icon(i, 17));
    $('qtools').replaceChildren(
      el('button.tool.run' + (running ? '.on' : ''), { title: running ? 'Не ждать окончания' : c1 ? 'Выполнить в базе 1С, Ctrl+Enter' : 'Выполняются только запросы 1С', 'aria-label': 'Выполнить запрос', disabled: empty || !c1, onclick: e => start(e.currentTarget) }, icon(running ? 'stop' : 'play', 17)), el('i.sep'),
      t('get', 'Взять запрос из кода под курсором', () => fromCode(), !Code.on()), t('format', 'Форматировать', attempt(async () => set(await call('query.format', { text: text(), dialect: now() }))), empty),
      t('tree', 'Вынести вложенный запрос под курсором во временную таблицу', attempt(async () => set(await call('query.extract', { text: text(), line: editor.getPosition().lineNumber - 1 }))), empty), el('i.sep'),
      t('bolt', 'Ускорить с AI', attempt(() => job('faster', '', now())), empty || busy),
      t('arrows', 'Перевести на другой язык запросов', e => openMenu(e.currentTarget, ['Перевести на', ...DIALECTS.filter(d => d[0] !== now()).map(([id, n]) => ['data', n, '', attempt(() => job('translate', '', id))])]), empty || busy),
      t('split', comparing ? 'Вернуться к правке' : 'Сравнить с прежним текстом', () => compare(!comparing), before === null), el('i.sep'),
      t('doc', 'Собрать обработку, которая выполнит запрос в базе и покажет время', attempt(async () => { say('1С собирает обработку'); say(`Готово: ${await call('console', { text: text() })}. Откройте её в базе в режиме предприятия`); }), empty || !c1));
    $('qcode').disabled = empty; $('qput').disabled = empty;
    $('qput').title = from ? 'Заменит запрос там, откуда он взят' : 'Вставит текст запроса строкой у каретки редактора кода';
    $('qsend').replaceChildren(icon(busy ? 'stop' : 'up', 16));
    $('qinput').disabled = busy;
    const tabs = [['advice', `Замечания ${info?.advice.length || ''}`], ['map', 'Схема'], ['tree', 'Строение'], ['params', `Параметры ${info?.params.length || ''}`], ['result', 'Результат']];
    $('qhead').replaceChildren(el('div.seg', { role: 'tablist' }, ...tabs.map(([id, n]) => el('button', { role: 'tab', 'aria-selected': String(part === id), title: n.trim(), onclick: () => { part = id; folded = false; if (id === 'params') learn(); refresh(); } }, icon({ advice: 'warn', map: 'graph', tree: 'list', params: 'gear', result: 'table' }[id], 14), n))), ...(part === 'result' || part === 'params' ? [Base.chip()] : []), ...(part === 'result' ? [planner(), Base.lim(refresh), Base.past('query', t => { set(t); look(); }), before !== null && before !== text() && c1 && el('button.small', { title: 'Выполнить прежний и новый текст, сравнить строки и время', disabled: Boolean(running), onclick: e => versus(e.currentTarget) }, icon('split', 14), 'Сравнить с прежним') || ''] : []), el('span.grow'), ...Base.files('query', text, t => { set(t); look(); }, say), sizeBtn(whole, () => { whole = !whole; folded = false; refresh(); }), !whole && el('button.tool', { title: folded ? 'Показать панель' : 'Свернуть панель', 'aria-label': folded ? 'Показать панель' : 'Свернуть панель', onclick: () => { folded = !folded; if (folded) unlift(); refresh(); } }, icon(folded ? 'up' : 'down', 16)) || '');
    $('qhead').parentElement.classList.toggle('whole', whole);
    $('qhead').parentElement.classList.toggle('folded', folded);
    const note = t => [el('p', { text: t })], icons = ['', 'error', 'warn', 'info'];
    if (part === 'result') return drawResult();
    $('qrows').dataset.of = part;
    if (part === 'params' && info?.params.length) return drawParams();
    if (part === 'map') return Scheme.query($('qrows'), empty ? [] : info?.tree, 'Схема запроса', goto, say);
    $('qrows').replaceChildren(...(empty || !info ? note('Вставьте запрос, возьмите его из кода или опишите словами внизу.') : part === 'tree' ? info.tree.flatMap(tree)
      : part === 'params' ? (info.params.length ? info.params.map(p => el('div.row', {}, icon('code', 14), el('span.what', { text: p }))) : note('Параметров нет.'))
      : info.advice.length ? info.advice.map(a => el('details.adv', {}, el('summary', {}, el('span.lv' + a.level, {}, icon(icons[a.level], 15)), el('span.ln', { text: a.line + 1 }), el('span', { text: a.title })), el('p', { text: a.why }), el('p', { text: a.how }), a.sample && el('pre', { text: a.sample }), el('div.row', {}, el('button.small', { onclick: () => goto(a.line) }, 'Показать строку')))) : note('Замечаний нет.')));
  }
  // ---------- план СУБД ----------
  let plans = false, ready = false;
  // У каждого сервера своя папка журнала: её выбирают в окне там же.
  const logkey = () => Base.server1() ? 'planlogs@' + Base.server1() : 'planlogs', logs = () => localStorage.getItem(logkey()) || '';
  const planner = () => el('button.chip.opt', { 'aria-pressed': String(plans), disabled: Boolean(running), title: plans ? 'Вместе с результатом показывается план запроса СУБД' : 'Показывать, как СУБД выполняет запрос: индексы, просмотры таблиц', onclick: () => { plans = !plans; drawResult.done = null; refresh(); } }, icon('tree', 14), el('span', { text: 'План' }));
  // Для серверной базы журнал настраивает администратор: нужна его папка.
  async function pickLogs() {
    say(`Выберите папку журнала в окне на сервере ${Base.server1()}`);
    try { const p = await call('con.planfolder'); if (p) { localStorage.setItem(logkey(), p); drawResult.done = null; drawResult(); } } catch (e) { say(e.message, true); }
  }
  function setup() {
    const there = Base.server1(), input = el('input', { value: logs(), readOnly: Boolean(there), spellcheck: 'false', placeholder: '\\\\server\\logs\\ai1c', oninput: e => localStorage.setItem(logkey(), e.target.value.trim()) });
    return el('details.var', { open: !logs() || Boolean(result?.fail) }, el('summary', {}, el('b', { text: 'План на сервере 1С' })), el('p', { text: 'План этой базы пишет сервер 1С в свой технологический журнал. Скопируйте настройку в файл logcfg.xml папки conf на сервере и укажите папку журнала, ' + (there ? 'которую видно с сервера ' + there : 'доступную вам по сети') + '. В журнал попадут только запросы этой консоли.' }),
      el('div.args', {}, el('label', {}, el('span', { text: 'Папка журнала' }), input, there && el('button.small', { type: 'button', onclick: pickLogs }, icon('folder', 14), 'Выбрать на сервере') || '', el('button.small', { type: 'button', onclick: () => logs() ? call('con.planlog', { name: logs() }).then(t => { send({ type: 'copy', text: t }); say('Настройка журнала скопирована'); }) : say('Сначала укажите папку журнала', true) }, icon('copy', 14), 'Копировать настройку'))));
  }
  function planView(p) {
    if (!p.plans) return '';
    const n = p.plans.reduce((s, x) => s + x.notes.length, 0);
    if (!p.plans.length) return el('p', { text: p.error ? '' : 'План этого запроса в журнал не попал. Выполните запрос ещё раз.' });
    return el('details.var.plan', { open: n > 0 }, el('summary', {}, el('b', { text: 'План СУБД' }), el('span.val', { text: n ? `замечаний: ${n}` : 'замечаний нет' })), ...p.plans.flatMap(x => [...x.notes.map(t => el('div.note', {}, icon('warn', 15), el('span', { text: t }))), el('pre', { text: x.plan || 'СУБД не вернула план.' }), el('details.var', {}, el('summary', {}, el('b', { text: 'Запрос к СУБД' }), el('span.val', { text: spent(Math.round(x.ms * 100) / 100) })), el('pre', { text: x.sql }))]));
  }
  // ---------- выполнение ----------
  const values = () => JSON.parse(localStorage.getItem('qparams') || '{}');
  const value = p => values()[p.toLowerCase()] ?? guess(p);
  const guess = p => { const l = p.toLowerCase(); return /^начал/.test(l) ? 'НачалоМесяца(ТекущаяДатаСеанса())' : /^кон(ец|ч)/.test(l) ? 'КонецДня(ТекущаяДатаСеанса())' : /дата|^период$|^момент/.test(l) ? 'ТекущаяДатаСеанса()' : ''; };
  function setValue(p, v) { const all = values(); all[p.toLowerCase()] = v; localStorage.setItem('qparams', JSON.stringify(all)); }
  // Типы параметров знает сама 1С.
  async function learn() {
    if (!Base.on() || !text().trim()) return;
    const r = await call('con.types', { text: text() }).catch(() => null);
    if (!r?.params) return;
    typed = Object.fromEntries(r.params.map(p => [p.name.toLowerCase(), p]));
    if (part === 'params') drawParams();
  }
  function drawParams() {
    if ($('qrows').contains(document.activeElement)) return;
    $('qrows').replaceChildren(el('div.args', {}, ...info.params.map(p => {
      const t = typed[p.toLowerCase()], input = el('input', { value: value(p), spellcheck: 'false', placeholder: 'Выражение 1С: 10, "текст", Неопределено', oninput: e => setValue(p, e.target.value) });
      return el('label', {}, el('span', { text: p, title: t?.types.join(', ') || '' }, t?.types.length ? el('small', { text: t.types.slice(0, 2).join(', ') }) : ''), input, t?.objects.length ? el('button.small', { type: 'button', title: 'Выбрать значение из базы', onclick: e => find(e.currentTarget, t.objects, input, p) }, icon('search', 14), 'Выбрать') : '');
    })), el('p', { text: Base.on() ? 'Пустое поле передаётся как Неопределено.' : 'Пустое поле передаётся как Неопределено. С подключённой базой здесь видны типы, а ссылки можно выбрать из списка.' }));
  }
  async function find(btn, objects, input, p) {
    const word = /[("]/.test(input.value) ? '' : input.value.trim();
    try {
      const all = (await Promise.all(objects.slice(0, 3).map(name => call('con.find', { name, text: word })))).flatMap(r => { if (r.error) throw new Error(r.error); return r.list; });
      openMenu(btn, [word ? `Найдено по «${word}»` : 'Первые значения. Для поиска впишите часть названия в поле', ...all.map(v => ['data', v.text, '', () => { input.value = v.value; setValue(p, v.value); }])]);
    } catch (e) { say(e.message, true); }
  }
  async function start(btn) {
    if (running) return call('con.stop');
    if (!text().trim() || now() !== '1c') return;
    const s = editor.getSelection(), some = !s.isEmpty(), t = some ? model.getValueInRange(s, 1) : text();
    part = 'result';
    result = null;
    Base.need(btn, () => go(async () => { result = await one(t, some ? s.startLineNumber - 1 : 0, plans); Base.remember('query', t); }));
    refresh();
  }
  const one = async (t, from, plan = false) => { const r = await call('con.query', { text: t, params: await inputs(t), limit: Base.limit(), plan, logs: Base.server() ? logs() : '' }); ready ||= plan; if (r.error) throw new Error(typeof r.error === 'string' ? r.error : r.error.text); r.from = from; return r; };
  async function inputs(t) { const v = await call('query.look', { text: t, dialect: '1c' }); return v.params.map(p => ({ name: p, value: value(p) })); }
  async function go(f) {
    running = Date.now();
    clearInterval(tick);
    tick = setInterval(drawResult, 500);
    refresh();
    try { await Shapes.quiet(); await f(); } catch (e) { result = { fail: e.message }; trouble(e.message, 'query'); }
    clearInterval(tick);
    running = 0;
    if (result?.parts?.some(p => p.error)) trouble('', 'query');
    const bad = result?.parts?.find(p => p.error), place = bad?.error.match(/\((\d+),\s*(\d+)\)/), l = bad && bad.line + result.from + (place ? Number(place[1]) - 1 : 0);
    monaco.editor.setModelMarkers(model, 'run', bad ? [{ severity: monaco.MarkerSeverity.Error, message: bad.error, source: '1С', startLineNumber: l + 1, endLineNumber: l + 1, startColumn: place ? Number(place[2]) : 1, endColumn: 1000 }] : []);
    drawResult.done = null;
    refresh();
  }
  // Прежний и новый запрос на одних данных: строки и время.
  function versus(btn) {
    const a = before, b = text();
    Base.need(btn, () => go(async () => {
      // Первый запуск греет данные для обоих, в сравнение он не идёт.
      await one(a, 0);
      const x = await one(a, 0), y = await one(b, 0), last = r => r.parts.findLast(p => p.columns && !p.temp), sum = r => r.parts.reduce((s, p) => s + (p.ms || 0), 0);
      const bad = [...x.parts, ...y.parts].find(p => p.error);
      if (bad) throw new Error(bad.error);
      const p = last(x), q = last(y), bag = t => { const m = new Map(); for (const r of t?.rows || []) { const k = JSON.stringify(r); m.set(k, (m.get(k) || 0) + 1); } return m; };
      const m = bag(p), n = bag(q), extra = (s, o) => [...s].reduce((c, [k, v]) => c + Math.max(0, v - (o.get(k) || 0)), 0);
      result = { ...y, versus: { was: sum(x), now: sum(y), a: p?.total ?? 0, b: q?.total ?? 0, gone: extra(m, n), added: extra(n, m), cut: (p?.total ?? 0) > (p?.rows.length ?? 0) } };
    }));
  }
  function drawResult() {
    if (part !== 'result') return;
    const key = result && !running ? result : null;
    // Готовую таблицу не перерисовываем: в ней ищут и листают.
    if (key && drawResult.done === key && $('qrows').dataset.of === 'result') return;
    drawResult.done = key;
    $('qrows').dataset.of = 'result';
    if (running) return $('qrows').replaceChildren(el('div.running', {}, el('i.pulse', {}), el('span', { text: `${plans && !ready ? '1С включает запись планов, в первый раз это до двух минут.' : 'Запрос выполняется'} ${Math.floor((Date.now() - running) / 1000)} с` }), el('button.small', { onclick: () => call('con.stop') }, icon('stop', 14), 'Не ждать')));
    const fail = t => el('div.fail', {}, icon('error', 16), el('pre', { text: t }));
    if (!result && Base.waiting()) return $('qrows').replaceChildren(Base.waiting());
    if (!result && plans && Base.server()) return $('qrows').replaceChildren(setup());
    if (!result) return $('qrows').replaceChildren(Base.error() ? fail(Base.error()) : el('p', { text: 'Ctrl+Enter выполняет запрос или его выделенную часть в подключённой базе. Для каждого запроса пакета видны строки, время и содержимое временных таблиц.' }));
    if (result.fail) return $('qrows').replaceChildren(fail(result.fail), plans && Base.server() ? setup() : '');
    const v = result.versus, same = v && !v.gone && !v.added && v.a === v.b, list = result.parts, main = list.findLastIndex(p => p.columns && !p.temp);
    $('qrows').replaceChildren(...[
      v && el('div.versus' + (same ? '.same' : ''), {}, icon(same ? 'check' : 'warn', 16), el('span', { text: `${same ? (v.cut ? 'Показанные строки совпали' : 'Результаты совпали') : `Результаты различаются: пропало ${rowsOf(v.gone)}, добавилось ${rowsOf(v.added)}`}. Было ${spent(v.was)}, стало ${spent(v.now)}` })),
      list.length > 1 && el('p.fact', { text: `Запросов: ${list.length}, всего ${spent(list.reduce((s, p) => s + (p.ms || 0), 0))}` }),
      ...list.map((p, i) => p.error ? fail(p.error) : el('details.var', { open: i === main || p.plans?.some(x => x.notes.length) }, el('summary', {}, el('b', { text: p.temp || (p.columns ? 'Выборка' : 'Без результата') }), el('small', { text: `строка ${p.line + result.from + 1}` }), el('span.val', { text: [p.total !== undefined && rowsOf(p.total), spent(p.ms), p.plans?.some(x => x.notes.length) && 'есть замечания к плану'].filter(Boolean).join(', ') })), planView(p), p.columns ? (p.rows.length ? grid(p, p.temp || 'Результат') : el('p', { text: 'Строк нет.' })) : '')),
      ...(result.messages || []).map(m => el('p', { text: m }))].filter(Boolean));
  }
  function open(t, place = null) {
    showTab('query');
    if (S.view === 'chat') send({ type: 'view', v: 'split' });
    const f = () => { if (text().trim() && text() !== t) before = text(); from = place; dialect = ''; set(t); look(); refresh(); };
    if (model) f(); else Query.pending = f;
  }
  async function fromCode() {
    if (!Code.on()) return;
    const c = Code.now();
    try {
      const f = await call('query.find', { text: c.text, line: c.at });
      open(f.text, { ...f, piece: Code.piece(f.from, f.to) });
      if (f.joined) setTimeout(() => say('Запрос собирают из частей, здесь одна из них. Обратно он вставится у каретки'), 0);
    } catch (e) { tab === 'query' ? say(e.message, true) : Code.say(e.message, true); }
  }
  Base.heard(() => { if (!Base.on()) ready = false; if (built && part === 'params') learn(); refresh(); });
  return { shown() { if (!built) build(); else refresh(); }, refresh, open, fromCode, pending: null };
})();
