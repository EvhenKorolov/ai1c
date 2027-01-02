// Изменение параметров метода, журнал отправленного модели, подсказки в строке и свои шаблоны.
'use strict';

// ---------- параметры метода ----------
const Reach = (() => {
  let body = null, head = null, line = 0, name = '', list = [], seen = null, why = '', busy = false, source = '', asked = 0;
  async function start() {
    if (!Code.on()) return alarm('Сначала откройте код в редакторе');
    if (Code.stuck()) return Code.say('Сначала примите или отклоните правки', true);
    const c = Code.now();
    source = c.text; line = c.at;
    try { head = await call('calls.head', { text: source, line }); } catch (e) { return Code.say(e.message, true); }
    name = head.name; list = head.params.map(p => ({ ...p })); why = ''; seen = null; busy = false;
    body ||= Sheet.make('calls', 'Параметры метода', 'arrows');
    draw();
    Sheet.show('calls', body.querySelector('input'));
  }
  const stale = () => { if (seen) { seen = null; draw(); } };
  function draw() {
    const text = (v, label, f, hint = '', cls = '') => el('input' + cls, { type: 'text', value: v, spellcheck: 'false', 'aria-label': label, placeholder: hint, oninput: e => { f(e.target.value); if (seen) { seen = null; result(); } } });
    const tool = (ic, t, f, off) => el('button.tool', { title: t, 'aria-label': t, disabled: off, onclick: f }, icon(ic, 15));
    const move = (i, k) => { const [p] = list.splice(i, 1); list.splice(i + k, 0, p); seen = null; draw(); };
    const rows = list.map((p, i) => el('div.param', {},
      el('label', {}, el('span', { text: 'Имя' }), text(p.name, `Параметр ${i + 1}, имя`, v => { p.name = v.trim(); })),
      el('label', {}, el('span', { text: 'По умолчанию' }), text(p.default ?? '', `Параметр ${i + 1}, значение по умолчанию`, v => { p.default = v.trim() || null; }, 'обязательный')),
      p.from === null ? el('label', {}, el('span', { text: 'В готовые вызовы' }), text(p.fill, `Параметр ${i + 1}, что поставить в вызовы`, v => { p.fill = v; }, 'Неопределено')) : el('small', { text: 'был раньше' }),
      el('label.val', { title: 'Знач: метод получит копию и не изменит переменную там, откуда его вызвали' }, el('input', { type: 'checkbox', checked: p.val, onchange: e => { p.val = e.target.checked; stale(); } }), 'Знач'),
      el('span.moves', {}, tool('prev', 'Выше', () => move(i, -1), i === 0), tool('down', 'Ниже', () => move(i, 1), i === list.length - 1), tool('trash', 'Убрать параметр', () => { list.splice(i, 1); seen = null; draw(); }))));
    body.replaceChildren(el('div.param.one', {}, el('label', {}, el('span', { text: head.export ? 'Имя метода, он доступен из других модулей' : 'Имя метода' }), text(name, 'Имя метода', v => { name = v.trim(); }))),
      el('div.params', {}, ...rows, !rows.length && el('p', { text: 'Параметров нет' })),
      el('div.row', {}, el('button.small', { onclick: () => { list.push({ name: '', val: false, default: null, from: null, fill: '' }); seen = null; draw(); body.querySelectorAll('.params .param').item(list.length - 1).querySelector('input').focus(); } }, icon('plus', 14), 'Добавить параметр')),
      el('div.reach', {}));
    result();
  }
  function result() {
    const box = body.querySelector('.reach');
    const note = (t, bad) => el('div.warnbox' + (bad ? '' : '.calm'), {}, icon(bad ? 'warn' : 'info', 17), el('span', { text: t }));
    if (!seen) return box.replaceChildren(...[why && el('p.bad', { role: 'alert', text: why }), busy ? el('div.running', {}, el('i.pulse', {}), el('span', { text: head.export ? 'Ищу вызовы во всей выгрузке' : 'Ищу вызовы в модуле' })) : el('div.row.foot', {}, el('button.primary', { onclick: look }, icon('search', 15), 'Найти вызовы и показать замены'), el('small', { text: 'Пока ничего не меняется' }))].filter(Boolean));
    const sure = seen.others.filter(o => o.sure).length, rest = seen.others.length - sure;
    box.replaceChildren(...[
      el('div.verdict', { 'data-of': seen.others.length || seen.notes.length ? 'warn' : 'check', role: 'status' }, icon(seen.others.length ? 'warn' : 'check', 20), el('b', { text: !seen.hunks.length && !seen.others.length ? 'Менять нечего' : `Вызовов в этом модуле: ${seen.own}${seen.searched ? `. В других модулях: ${sure + rest}${rest ? `, из них проверьте сами: ${rest}` : ''}` : head.export ? '' : '. Из других модулей метод не вызвать'}` })),
      ...seen.notes.map(t => note(t, true)),
      head.export && !seen.searched && note('Папка с выгрузкой конфигурации не указана: вызовы в других модулях не найдены', true),
      seen.partial && note('Мест очень много, найдены не все. Остальные ищите поиском по конфигурации', true),
      seen.others.length > 0 && el('h3', {}, icon('tree', 15), 'Другие модули. Помощник их не меняет: скопируйте замену и вставьте в конфигураторе'),
      seen.others.length > 0 && el('div.places', {}, ...seen.others.slice(0, 200).map(place), seen.others.length > 200 && el('small', { text: `Показаны первые 200. Полный список попадёт в копию` })),
      el('div.row.foot', {}, el('button.primary', { disabled: !seen.hunks.length, onclick: put }, icon('check', 15), 'Предложить правку в этом модуле'), seen.others.length > 0 && el('button', { onclick: copy }, icon('copy', 15), 'Копировать список'), el('small', { text: 'Правку можно принять или отклонить в редакторе' }))].filter(Boolean));
  }
  const place = o => el('div.place', { 'data-sure': String(o.sure) }, el('div.row', {}, el('b', { text: o.title }), o.path && el('small', { text: `строка ${o.line + 1}` }) || '', el('span.grow'), o.path && el('button.small', { onclick: () => see(o) }, icon('eye', 14), 'Открыть') || '', o.after && el('button.small', { onclick: () => { send({ type: 'copy', text: o.after }); Code.say('Замена скопирована'); } }, icon('copy', 14), 'Копировать замену') || ''),
    el('pre', {}, el('span.del', { text: o.before }), ...o.after ? ['\n', el('span.ins', { text: o.after })] : []), o.note && el('small', { text: o.note }) || '');
  async function see(o) { try { const v = await call('audit.open', { name: o.path }); Sheet.shut(); Code.ready(() => Outer.show(Outer.keep(v), { lineNumber: o.line + 1, column: 1 })); } catch (e) { Code.say(e.message, true); } }
  async function look() {
    const n = ++asked;
    busy = true; why = ''; result();
    try { const v = await call('calls.look', { text: source, title: Near.now().title || Code.title(), line, doc: JSON.stringify({ name, params: list }) }); if (n === asked) seen = v; } catch (e) { if (n === asked) why = e.message; }
    if (n !== asked) return;
    busy = false; result();
  }
  function put() {
    if (Code.now().text !== source) { why = 'Код изменился, откройте окно ещё раз'; seen = null; return result(); }
    Sheet.shut();
    Keep.add('До изменения параметров', source);
    Code.offer(seen.hunks);
    if (seen.others.length) Code.say(`Ещё мест в других модулях: ${seen.others.length}. Список: «Инструменты кода», «Вызовы в других модулях»`);
  }
  function copy() {
    const t = [`Метод ${head.name}: вызовы, которые нужно изменить`, ...seen.others.map(o => `\n${o.title}${o.path ? `, строка ${o.line + 1}` : ''}\nбыло: ${o.before}\n${o.after ? `стало: ${o.after}` : 'замену впишите сами'}${o.note ? `\nпримечание: ${o.note}` : ''}`)].join('\n');
    send({ type: 'copy', text: t });
    Code.say('Список скопирован');
  }
  // Список мест остаётся под рукой и после того, как правку приняли.
  const again = () => { result(); Sheet.show('calls', body.querySelector('.reach button')); };
  return { start, again, left: () => seen?.others.length || 0 };
})();

// ---------- что ушло модели ----------
const Sent = (() => {
  let body = null, data = null, open = 0, texts = null, only = false, n = 0;
  async function start() {
    body ||= Sheet.make('sent', 'Что ушло модели', 'eye');
    open = 0; texts = null;
    if (!await load()) return;
    Sheet.show('sent', body.querySelector('button'));
  }
  async function load() { try { data = await call('sent.list'); } catch (e) { alarm(e.message); return false; } draw(); return true; }
  const size = c => c < 1000 ? `${c} зн.` : `${nf.format(Math.round(c / 1000))} тыс. зн.`;
  async function pick(r) {
    const my = ++n;
    if (open === r.id) { open = 0; return draw(); }
    open = r.id; texts = null; draw();
    let t;
    try { t = await call('sent.text', { line: r.id }); } catch (e) { t = e.message; }
    if (my === n) { texts = t; draw(); }
  }
  function one(r) {
    const when = new Date(r.at), on = open === r.id;
    return el('div.sent1', {}, el('button.row', { 'aria-expanded': String(on), onclick: () => pick(r) }, el('span.where', { 'data-out': String(Boolean(r.place)) }, icon(r.place ? 'up' : 'home', 14), r.place || 'Этот компьютер'), el('span.what', { text: r.what }), r.state && el('small' + (r.state === 'идёт' ? '' : '.bad'), { text: r.state }) || '', el('small', { text: `${size(r.chars)}${r.ms ? `, ${(r.ms / 1000).toFixed(1).replace('.', ',')} с` : ''}` }), el('small', { text: when.toLocaleString('ru', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' }) })),
      on && el('div.sent2', {}, r.model && el('p', { text: `Модель: ${r.model}` }) || '', el('p', { text: `Строк кода: ${r.lines}. ${r.objects.length ? `Объекты: ${r.objects.slice(0, 30).join(', ')}` : 'Объекты конфигурации не упоминались'}` }),
        ...typeof texts === 'string' ? [el('p', { text: texts })] : texts ? texts.map(([who, t], i) => el('details', { open: i === texts.length - 1 }, el('summary', { text: `${who}, ${size(t.length)}` }), el('pre', { tabindex: '0', text: t }))) : [el('p', { text: 'Открываю' })]) || '');
  }
  function draw() {
    const now = Near.now().title, can = now && !['модуль', 'Новый код'].includes(now) ? now.split(': ')[0] : '', has = data.bars.includes(can), list = data.list.filter(r => !only || r.place);
    const bar = (name, on) => call('sent.bar', { name, text: on ? Code.on() ? Code.now().text : '' : '', kind: on ? 'on' : 'off' }).then(load, e => alarm(e.message));
    body.replaceChildren(el('div.bars', {}, el('h3', {}, icon('lock', 15), 'Не отправлять за пределы компьютера'),
      el('p', { text: 'Код этих объектов не уйдёт ни в Claude API, ни на чужой сервер. Модель на этом компьютере им пользоваться может.' }),
      el('div.row', {}, ...data.bars.map(b => el('span.chip.barred', {}, icon('lock', 13), b, el('button.tool', { title: `Снова разрешить: ${b}`, 'aria-label': `Снова разрешить: ${b}`, onclick: () => bar(b, false) }, icon('close', 12)))),
        can && !has && el('button.small', { onclick: () => bar(can, true) }, icon('lock', 14), `Запретить: ${can}`) || '', el('button.small', { onclick: () => { Sheet.shut(); Palette.pick('Чей код нельзя отправлять', (k, name) => bar(`${k === 'ОбщийМодуль' ? 'Общий модуль' : k} ${name}`, true).then(start), true); } }, icon('plus', 14), 'Выбрать объект'))),
    el('div.row', {}, el('h3', {}, icon('clock', 15), `Запросы: ${list.length}`), el('span.grow'), el('div.seg', { role: 'radiogroup', 'aria-label': 'Какие запросы показать' }, ...[[false, 'Все'], [true, 'Ушли наружу']].map(([v, t]) => el('button', { role: 'radio', 'aria-checked': String(only === v), onclick: () => { only = v; draw(); } }, t)))),
    el('div.sents', {}, ...list.length ? list.slice(0, 200).map(one) : [el('p', { text: only ? 'Наружу ничего не уходило.' : 'Запросов ещё не было.' })]),
    el('div.row.foot', {}, el('button', { onclick: load }, icon('again', 15), 'Обновить'), data.list.length > 0 && el('button', { onclick: () => call('sent.clear').then(load) }, icon('trash', 15), 'Очистить журнал') || '', el('small', { text: 'На диске остаются время, получатель и объём. Сами тексты видны, пока помощник открыт' })));
  }
  return { start };
})();

// ---------- подсказки в строке ----------
const Hints = (() => {
  const on = () => localStorage.getItem('hints') !== 'no', look = () => ({ inlayHints: { enabled: on() ? 'on' : 'off', fontSize: Math.max(10, (S.fonts?.[1] || 14) - 2), padding: false } });
  function flip() { localStorage.setItem('hints', on() ? 'no' : 'yes'); Code.ready(m => m.editor.getEditors().forEach(e => e.updateOptions(look()))); Code.say(on() ? 'Подсказки в строке включены' : 'Подсказки в строке выключены'); }
  // Где переменная меняется, а где только читается. Строки и места с нуля.
  function places(lines, line, col) {
    const { mask, methods, names } = Craft.core, m = mask(lines), w = names(m[line] || '').find(n => col >= n.at && col <= n.at + n.name.length);
    if (!w || w.call) return [];
    const x = methods(m).find(o => line >= o.from && line <= o.to), out = [];
    const inside = i => !x || i >= x.from && i <= x.to;
    const all = m.flatMap((l, i) => names(l).filter(n => n.low === w.low).map(n => {
      const before = l.slice(0, n.at), after = l.slice(n.at + n.name.length);
      const set = /^\s*=/.test(after) && /(?:^|;|(?<![\wа-яё])(?:тогда|цикл|попытка|иначе|исключение|then|do|try|else|except))\s*$/i.test(before) || /(?<![\wа-яё])(?:для(?:\s+каждого)?|for(?:\s+each)?)\s+$/i.test(before) || /^\s*(?:перем|var)\s/i.test(l);
      const o = methods(m).find(o => i >= o.from && i < o.body);
      return { line: i, col: n.at, len: n.name.length, write: set || Boolean(o && /[(,]\s*(?:(?:знач|val)\s+)?$/i.test(before)) };
    }));
    // Имя, которому дали значение внутри метода, живёт только в нём. Иначе это переменная модуля.
    const own = x && all.some(p => inside(p.line) && p.write);
    for (const p of all) if (!own || inside(p.line)) out.push(p);
    return out;
  }
  function setup(monaco, arg) {
    const L = monaco.languages, changed = new monaco.Emitter();
    L.registerInlayHintsProvider('bsl', {
      onDidChangeInlayHints: changed.event,
      async provideInlayHints(model, range, token) {
        const none = { hints: [], dispose() {} };
        if (!on() || model.getLineCount() > 12000) return none;
        const a = arg(model, { lineNumber: range.startLineNumber, column: 1 }), list = await call('hints', { ...a, col: range.endLineNumber }).catch(() => []);
        if (token.isCancellationRequested || model.isDisposed()) return none;
        return { hints: list.map(h => ({ position: { lineNumber: h.line + 1, column: h.col + 1 }, label: h.text, tooltip: h.tip || undefined, kind: h.kind === 'type' ? L.InlayHintKind.Type : L.InlayHintKind.Parameter, paddingRight: h.kind === 'param', paddingLeft: false })), dispose() {} };
      },
    });
    L.registerDocumentHighlightProvider('bsl', {
      provideDocumentHighlights: (model, pos) => places(model.getLinesContent(), pos.lineNumber - 1, pos.column - 1).map(p => ({ range: new monaco.Range(p.line + 1, p.col + 1, p.line + 1, p.col + 1 + p.len), kind: p.write ? L.DocumentHighlightKind.Write : L.DocumentHighlightKind.Read })),
    });
    return changed;
  }
  return { on, look, flip, setup, places };
})();

// ---------- свои шаблоны ----------
const Own = (() => {
  let body = null, list = [], at = -1, why = '', find = '', sure = false;
  call('own.list').then(l => { list = l; }, e => { why = e.message; });
  // Поля конфигуратора «<?"Подсказка", Тип>» становятся полями редактора, «<?>» местом каретки.
  function snippet(text) {
    let n = 0;
    const safe = t => t.replace(/[\\$}]/g, '\\$&');
    const out = text.split(/(<\?(?:\s*"(?:[^"]|"")*"[^>]*)?>)/).map((p, i) => {
      if (i % 2 === 0) return safe(p);
      const t = p.match(/"((?:[^"]|"")*)"/)?.[1].replace(/""/g, '"');
      return t === undefined ? '$0' : t ? `\${${++n}:${safe(t)}}` : `\${${++n}}`;
    }).join('');
    // Каретка одна: остальные места остаются пустыми полями.
    let first = true;
    return out.replace(/(?<!\\)\$0/g, () => first ? (first = false, '$0') : `\${${++n}}`);
  }
  const items = (monaco, range) => list.filter(t => t.text.trim()).map(t => ({ label: { label: t.word || t.name, description: t.word ? t.name : t.group || 'Свой шаблон' }, kind: monaco.languages.CompletionItemKind.Snippet, documentation: { value: '```bsl\n' + t.text + '\n```' }, insertText: snippet(t.text), insertTextRules: monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet, range, filterText: `${t.word} ${t.name}`.trim(), sortText: '1' + (t.word || t.name) }));
  async function save() { try { await call('own.save', { text: JSON.stringify(list) }); why = ''; } catch (e) { why = e.message; } }
  function start(pick = null) {
    body ||= Sheet.make('own', 'Свои шаблоны', 'insert');
    if (pick !== null) at = pick; else if (at < 0 && list.length) at = 0;
    find = ''; sure = false;
    draw();
    Sheet.show('own', body.querySelector(pick !== null ? '.ownside input' : 'button'), save);
  }
  function fromCode() {
    const s = Code.editor().getSelection(), t = Code.editor().getModel().getValueInRange(new (Object.getPrototypeOf(s).constructor)(s.startLineNumber, 1, s.endLineNumber, s.endColumn), 1);
    if (s.isEmpty() || !t.trim()) return Code.say('Выделите код, который станет шаблоном', true);
    const lines = t.split('\n'), pad = lines.filter(l => l.trim()).reduce((p, l) => { const w = l.match(/^\s*/)[0]; return p === null || w.length < p.length ? w : p; }, null) || '';
    list.push({ name: 'Новый шаблон', word: '', group: '', text: lines.map(l => l.startsWith(pad) ? l.slice(pad.length) : l.trimStart()).join('\n').trimEnd() });
    save();
    start(list.length - 1);
  }
  async function load() {
    try {
      const l = await call('own.load');
      if (!l) return;
      const have = new Set(list.map(t => t.name + '\0' + t.text)), fresh = l.filter(t => !have.has(t.name + '\0' + t.text));
      list.push(...fresh);
      await save();
      if (fresh.length) at = list.length - fresh.length;
      draw();
      tell(why || `Загружено шаблонов: ${fresh.length}${l.length > fresh.length ? `, уже были: ${l.length - fresh.length}` : ''}`);
    } catch (e) { tell(e.message, true); }
  }
  function tell(t, bad) { const s = body.querySelector('.foot small'); s.textContent = t; s.className = bad ? 'bad' : ''; }
  function put(t) {
    if (Code.on() && Code.stuck()) return tell('Сначала примите или отклоните правки', true);
    save();
    Sheet.shut();
    if (!Code.on()) return Code.put(t.text.replace(/<\?(?:\s*"((?:[^"]|"")*)"[^>]*)?>/g, (_, h) => h || ''));
    const e = Code.editor();
    showTab('code');
    e.focus(); e.pushUndoStop();
    e.getContribution('snippetController2').insert(snippet(t.text));
    e.pushUndoStop();
  }
  function rows() {
    const q = find.trim().toLowerCase();
    let was = null;
    return list.map((t, i) => [t, i]).filter(([t]) => !q || `${t.name} ${t.word} ${t.group}`.toLowerCase().includes(q)).sort((a, b) => a[0].group.localeCompare(b[0].group, 'ru') || a[1] - b[1]).flatMap(([t, i]) => {
      const head = t.group !== was && t.group && el('h4', { text: t.group });
      was = t.group;
      return [head, el('button.ver', { 'aria-current': String(i === at), onclick: () => { at = i; sure = false; draw(); } }, el('span', {}, el('b', { text: t.name || 'Без названия' }), el('small', { text: t.word || 'без слова для вызова' })))].filter(Boolean);
    });
  }
  function draw() {
    const t = list[at], side = el('div.timeline', { 'aria-label': 'Шаблоны' }, ...rows());
    const field = (k, name, hint) => el('label', {}, el('span', { text: name }), el('input', { type: 'text', value: t[k], spellcheck: 'false', placeholder: hint, oninput: e => { t[k] = e.target.value; side.replaceChildren(...rows()); }, onchange: save }));
    const area = t && el('textarea', { rows: 11, spellcheck: 'false', 'aria-label': 'Текст шаблона', value: t.text, oninput: e => { t.text = e.target.value; }, onchange: save });
    const add = s => { area.setRangeText(s, area.selectionStart, area.selectionEnd, 'end'); t.text = area.value; area.focus(); save(); };
    body.replaceChildren(el('div.vers.own', {}, el('div.ownlist', {}, list.length > 8 && el('input', { type: 'search', placeholder: 'Найти шаблон', 'aria-label': 'Найти шаблон', value: find, oninput: e => { find = e.target.value; side.replaceChildren(...rows()); } }) || '', side),
      el('div.ownside', {}, ...t ? [el('div.fields', {}, field('name', 'Название', 'Запрос с параметром'), field('word', 'Слово для вызова', 'Например: зпр'), field('group', 'Группа', 'Не обязательно')), area,
        el('div.row', {}, el('button.small', { title: 'Место, которое заполняют при вставке. Переход по Tab', onclick: () => add(`<?"${area.value.slice(area.selectionStart, area.selectionEnd).replace(/"/g, '""') || 'Подсказка'}">`) }, icon('plus', 14), 'Поле'), el('button.small', { title: 'Где окажется каретка после вставки', onclick: () => add('<?>') }, icon('plus', 14), 'Место каретки'), el('span.grow'), el('button.small', { onclick: async () => { if (!sure) { sure = true; return draw(); } list.splice(at, 1); at = Math.min(at, list.length - 1); sure = false; await save(); draw(); } }, icon('trash', 14), sure ? 'Точно удалить' : 'Удалить'), el('button.small.primary', { onclick: () => put(t) }, icon('insert', 14), 'Вставить у каретки'))]
        : [el('p', { text: 'Шаблонов пока нет. Создайте свой, загрузите файл .st из конфигуратора или выделите код и выберите «Выделенное в шаблон».' })])),
    el('div.row.foot', {}, el('button', { onclick: () => { list.push({ name: 'Новый шаблон', word: '', group: '', text: '' }); at = list.length - 1; draw(); const i = body.querySelector('.ownside input'); i.focus(); i.select(); } }, icon('plus', 15), 'Новый'), el('button', { onclick: load }, icon('folder', 15), 'Загрузить .st'), el('small' + (why ? '.bad' : ''), { text: why || 'Наберите слово шаблона в коде и выберите его в списке подсказок' })));
  }
  return { start, fromCode, items, snippet, count: () => list.length };
})();
