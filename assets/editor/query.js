// Вкладка «Запрос»: язык запросов 1С и SQL других СУБД.
'use strict';
const DIALECTS = [['1c', '1С'], ['mssql', 'MS SQL Server'], ['mysql', 'MySQL'], ['postgres', 'PostgreSQL'], ['oracle', 'Oracle'], ['sqlite', 'SQLite']];
const Query = (() => {
  let monaco, editor, model, differ, old, info = null, dialect = '', from = null, before = null, comparing = false, part = 'advice', timer, count = 0, lit = 0, built = false;
  const text = () => model.getValue(1), name = d => DIALECTS.find(x => x[0] === d)?.[1] || '', now = () => dialect || info?.dialect || '1c';
  const say = (t, bad) => { $('qstatus').textContent = t || ''; $('qstatus').className = 'status' + (bad ? ' bad' : ''); };
  const attempt = f => async (...a) => { say(''); try { await f(...a); } catch (e) { say(e.message, true); } };
  function set(t) {
    compare(false);
    editor.pushUndoStop();
    editor.executeEdits('ai1c', [{ range: model.getFullModelRange(), text: t }]);
    editor.pushUndoStop();
    editor.setPosition({ lineNumber: 1, column: 1 });
    editor.revealLine(1);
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
  function goto(line) { compare(false); editor.setPosition({ lineNumber: line + 1, column: 1 }); editor.revealLineInCenterIfOutsideViewport(line + 1); editor.focus(); }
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
      t('get', 'Взять запрос из кода под курсором', () => fromCode(), !Code.on()), t('format', 'Форматировать', attempt(async () => set(await call('query.format', { text: text(), dialect: now() }))), empty),
      t('tree', 'Вынести вложенный запрос под курсором во временную таблицу', attempt(async () => set(await call('query.extract', { text: text(), line: editor.getPosition().lineNumber - 1 }))), empty), el('i.sep'),
      t('bolt', 'Ускорить с AI', attempt(() => job('faster', '', now())), empty || busy),
      t('swap', 'Перевести на другой язык запросов', e => openMenu(e.currentTarget, ['Перевести на', ...DIALECTS.filter(d => d[0] !== now()).map(([id, n]) => ['data', n, '', attempt(() => job('translate', '', id))])]), empty || busy),
      t('split', comparing ? 'Вернуться к правке' : 'Сравнить с прежним текстом', () => compare(!comparing), before === null), el('i.sep'),
      t('play', 'Собрать обработку, которая выполнит запрос в базе и покажет время', attempt(async () => { say('1С собирает обработку'); say(`Готово: ${await call('console', { text: text() })}. Откройте её в базе в режиме предприятия`); }), empty || !c1));
    $('qcode').disabled = empty; $('qput').disabled = empty;
    $('qput').title = from ? 'Заменит запрос там, откуда он взят' : 'Вставит текст запроса строкой у каретки редактора кода';
    $('qsend').replaceChildren(icon(busy ? 'stop' : 'up', 16));
    $('qinput').disabled = busy;
    const tabs = [['advice', `Замечания ${info?.advice.length || ''}`], ['tree', 'Строение'], ['params', `Параметры ${info?.params.length || ''}`]];
    $('qhead').replaceChildren(el('div.seg', { role: 'tablist' }, ...tabs.map(([id, n]) => el('button', { role: 'tab', 'aria-selected': String(part === id), text: n, onclick: () => { part = id; refresh(); } }))));
    const note = t => [el('p', { text: t })], icons = ['', 'error', 'warn', 'info'];
    $('qrows').replaceChildren(...(empty || !info ? note('Вставьте запрос, возьмите его из кода или опишите словами внизу.') : part === 'tree' ? info.tree.flatMap(tree)
      : part === 'params' ? (info.params.length ? info.params.map(p => el('div.row', {}, icon('code', 14), el('span.what', { text: p }))) : note('Параметров нет.'))
      : info.advice.length ? info.advice.map(a => el('details.adv', {}, el('summary', {}, el('span.lv' + a.level, {}, icon(icons[a.level], 15)), el('span.ln', { text: a.line + 1 }), el('span', { text: a.title })), el('p', { text: a.why }), el('p', { text: a.how }), a.sample && el('pre', { text: a.sample }), el('div.row', {}, el('button.small', { onclick: () => goto(a.line) }, 'Показать строку')))) : note('Замечаний нет.')));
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
  return { shown() { if (!built) build(); else refresh(); }, refresh, open, fromCode, pending: null };
})();
