// От черновика до сдачи: запись в файл обработки, наборы значений, что изменит код, разбор ошибки, проверка.
'use strict';

// ---------- записать в обработку ----------
const Store = (() => {
  let body = null, info = null, whole = true, busy = '', why = '', code = '', near = null;
  const names = l => l.slice(0, 12).join(', ') + (l.length > 12 ? ` и ещё ${l.length - 12}` : '');
  async function start() {
    near = { ...Near.now() };
    if (!near.file) return Code.say('Выберите внешнюю обработку или отчёт кнопкой «Контекст»: тогда известно, в какой файл писать', true);
    if (Code.offers()) return Code.say('Сначала примите или отклоните правки', true);
    code = Code.now().text;
    try { info = await call('epf.look', { ...near, text: code }); } catch (e) { return Code.say(e.message, true); }
    // Сами выбираем то, при чём ничего не пропадёт. Иначе решает человек.
    whole = !info.lost.length ? true : info.methods ? false : null;
    busy = why = '';
    body ||= Sheet.make('store', 'Записать в обработку');
    draw();
    Sheet.show('store', body.querySelector('input:checked') || body.querySelector('input'));
  }
  function draw() {
    const way = (v, title, about, off) => el('label.way1', {}, el('input', { type: 'radio', name: 'storeway', checked: whole === v, disabled: off || Boolean(busy), onchange: () => { whole = v; draw(); } }), el('span', {}, el('b', { text: title }), el('small', { text: about })));
    const list = (t, l) => l.length > 0 && el('p', {}, el('b', { text: t + ': ' }), names(l));
    const note = (t, bad) => el('div.warnbox' + (bad ? '' : '.calm'), {}, icon(bad ? 'warn' : 'info', 17), el('span', { text: t }));
    const nothing = info.same || whole === false && !info.added.length && !info.changed.length;
    body.replaceChildren(...[
      el('p', {}, el('b', { text: info.name }), ` ${info.part}`), el('small.path', { text: info.file }),
      el('div.ways', { role: 'radiogroup', 'aria-label': 'Что записать' },
        way(true, 'Модуль целиком', `В файле строк: ${info.was}, станет: ${info.now}`),
        way(false, 'Только методы из редактора', info.methods ? 'Одноимённые заменятся, новые добавятся, остальное в модуле не изменится' : 'В редакторе нет процедур и функций', !info.methods)),
      list('Новые методы', info.added), list('Изменённые методы', info.changed),
      whole !== false && info.lost.length > 0 && note(`Из модуля исчезнут методы: ${names(info.lost)}`, true),
      whole === false && info.loose > 0 && note(`Строки вне методов не запишутся, их ${info.loose}`, true),
      nothing && note('В файле уже такой код, записывать нечего'),
      !nothing && note('Если обработка открыта в конфигураторе, закройте её там и откройте снова. Иначе конфигуратор при сохранении вернёт старый код'),
      why && el('p.bad', { role: 'alert', text: why }),
      el('div.row.foot', {}, el('button.primary', { disabled: Boolean(busy) || nothing || whole === null, onclick: () => save(true) }, icon('form', 15), busy || 'Записать и открыть форму'),
        el('button', { disabled: Boolean(busy) || nothing || whole === null, onclick: () => save(false) }, icon('save', 15), 'Только записать'),
        info.copies > 0 && el('button', { disabled: Boolean(busy), title: 'Нынешний файл тоже останется копией', onclick: back }, icon('undo', 15), 'Вернуть прежний файл'),
        el('button', { disabled: Boolean(busy), title: 'Открыть в новой вкладке модуль, который сейчас в файле', onclick: see }, icon('code', 15), 'Показать модуль'), el('small', { text: 'Прежний файл сохраняется как копия' })),
    ].filter(Boolean));
  }
  async function work(text, f) {
    busy = text; why = ''; draw();
    try { await Near.work(f); } catch (e) { why = e.message; }
    busy = ''; draw();
    return !why;
  }
  async function save(show) {
    const was = await call('epf.text', { ...near, text: code }).catch(() => null);
    if (!await work('Записываю, 1С проверяет файл', () => call('epf.save', { ...near, text: code, whole }))) return;
    Keep.add('Записано в обработку', code);
    if (was) call('epf.text', { ...near, text: code }).then(v => Edits.written(`${info.name}: ${info.part}`, was.text, v.text, 'Записано в обработку')).catch(() => {});
    Sheet.shut();
    Code.say(`Записано: ${info.name}, ${info.part.toLowerCase()}`);
    if (show) Fill.start(true);
  }
  async function back() {
    if (!await work('Возвращаю прежний файл', () => call('epf.undo', { file: near.file }))) return;
    Sheet.shut();
    Code.say(`Прежний файл возвращён: ${info.name}`);
  }
  async function see() {
    try { const v = await call('epf.text', { ...near, text: code }); Sheet.shut(); Code.open({ title: `${info.name}: ${v.part}`, text: '', fill: v.text, writable: true, draft: true, extra: true, near }); } catch (e) { why = e.message; draw(); }
  }
  return { start, can: () => Boolean(Near.now().file) };
})();

// ---------- значения реквизитов ----------
const Values = (() => {
  let info = null, whose = '', asked = 0, keep = localStorage.getItem('keepattrs') === 'yes';
  const now = () => Near.now(), id = () => now().file + '|' + now().title.split(': ')[0];
  const args = more => ({ ...now(), text: Code.now().text, ...more });
  async function refresh() {
    if (!Code.on()) return;
    const n = ++asked, mine = id(), v = now().title ? await call('held', args()).catch(() => null) : null;
    if (n !== asked) return;
    info = v; whose = mine;
    Code.refresh();
  }
  const changed = () => { refresh(); Shapes.check(0); };
  const act = (what, more, done) => async () => { try { const r = await call(what, args(more)); done?.(r); changed(); } catch (e) { Code.say(e.message, true); } };
  const day = t => new Date(t).toLocaleString('ru', { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
  function save() {
    Craft.askName('Сохранить значения как набор', info.from.match(/^набор «(.*)»$/)?.[1] || '', 'Например: Март, два счёта. Пароли и ключи в набор не попадут', name => {
      if (!name) throw new Error('Назовите набор');
      act('held.save', { name }, bad => Code.say(`Набор «${name}» сохранён${bad.length ? `. Не записаны: ${bad.join(', ')}` : ''}`))();
    });
  }
  const remove = btn => openMenu(btn, ['Удалить набор', ...info.sets.map(s => ['trash', s.name, `Значений: ${s.count}`, act('held.remove', { name: s.name }, () => Code.say(`Набор «${s.name}» удалён`))])]);
  function menu(btn) {
    const sets = info.sets;
    openMenu(btn, [info.count ? `Заполнено: ${info.count}, ${info.from}` : 'Значений пока нет',
      ['form', Fill.opens() ? 'Открыть форму в базе' : 'Взять значения с формы', 'Ввести значения руками', () => Fill.start()],
      info.count > 0 && ['save', 'Сохранить как набор', 'Потом можно запускать, не открывая форму', () => setTimeout(save, 60)],
      ...sets.length ? ['Наборы', ...sets.slice(0, 12).map(s => ['list', s.name, `Значений: ${s.count}, ${day(s.when)}${s.skipped.length ? `. Без: ${s.skipped.join(', ')}` : ''}`, act('held.take', { name: s.name }, lack => Code.say(`Взяты значения из набора «${s.name}»${lack.length ? `. Введите на форме: ${lack.join(', ')}` : ''}`)), info.from === `набор «${s.name}»`])] : [],
      null, ['again', 'Оставлять между запусками', 'То, что код присвоил реквизитам, увидит следующий запуск', () => { keep = !keep; localStorage.setItem('keepattrs', keep ? 'yes' : 'no'); Code.refresh(); }, keep],
      info.count > 0 && ['close', 'Очистить значения', 'Реквизиты снова пустые', act('held.clear', {}, () => Code.say('Значения очищены'))],
      sets.length > 0 && ['trash', 'Удалить набор', '', () => setTimeout(() => remove(btn), 60)]].filter(x => x !== false));
  }
  function chip() {
    if (!now().title) return '';
    if (whose !== id()) { whose = id(); info = null; refresh(); }
    if (!info) return '';
    return el('button.chip.opt', { 'aria-haspopup': 'menu', 'aria-pressed': String(keep), title: `Реквизиты обработки для запуска: ${info.count ? `заполнено ${info.count}, ${info.from}` : 'пустые'}${keep ? '. Присвоенное кодом остаётся до следующего запуска' : ''}`, onclick: e => menu(e.currentTarget) }, icon('form', 14), el('span', { text: info.count ? `Значения: ${info.from}` : 'Значения' }));
  }
  return { chip, refresh, keep: () => keep };
})();

// ---------- что изменит код ----------
const Changes = (() => {
  let force = localStorage.getItem('watch') === 'yes';
  const HOW = { new: 'новый', delete: 'удалён', change: 'изменён' };
  const show = v => plain(v) || 'пусто';
  function one(c, open) {
    const head = [el('b', { text: c.name }), el('small.how', { 'data-how': c.how, text: HOW[c.how] || '' }), el('span.val', { text: c.text, title: c.text })];
    const out = [c.error && el('p.bad', { text: c.error }), c.fields.length > 0 && el('table.grid.was', {}, el('tbody', {}, ...c.fields.map(f => el('tr', {}, el('td', {}, el('b', { text: f.name })), ...c.how === 'new' ? [el('td.new', { colspan: 2, text: show(f.now) })] : [el('td.old', { text: show(f.was) }), el('td.new', { text: c.how === 'delete' ? '' : show(f.now) })]))))];
    for (const t of c.tables) {
      out.push(el('h4', { text: `${t.name ? t.name + ': ' : ''}${[t.came && `строк добавлено ${t.came}`, t.gone && `строк убрано ${t.gone}`].filter(Boolean).join(', ')}` }));
      const row = (k, r) => el('tr.' + k, {}, el('td.n', { text: k === 'new' ? '+' : '−' }), ...r.map(v => el('td', { text: plain(v) })));
      out.push(el('div.gridbox', {}, el('table.grid.was', {}, el('thead', {}, el('tr', {}, el('th.n'), ...t.columns.map(n => el('th', { text: n })))), el('tbody', {}, ...t.minus.map(r => row('old', r)), ...t.plus.map(r => row('new', r))))));
    }
    if (!out.some(Boolean)) out.push(el('p', { text: 'Записан, но значения остались прежними.' }));
    return el('details.var', { open }, el('summary', {}, ...head), ...out.filter(Boolean));
  }
  function view(c, failed) {
    if (!c) return [];
    const out = [el('h4', { text: failed ? 'Что код успел записать до ошибки' : 'Что изменит код' })];
    if (c.error) out.push(el('div.fail', {}, icon('warn', 16), el('pre', { text: c.error })));
    if (c.list.length) out.push(...c.list.map((x, i) => one(x, i === 0 || c.list.length < 4))); else if (!c.error) out.push(el('p', { text: 'В базу код ничего не записывает.' }));
    if (c.more > 0) out.push(el('p', { text: `Показаны первые ${c.list.length}, ещё объектов: ${c.more}.` }));
    return out;
  }
  const chip = () => el('button.chip.opt', { 'aria-pressed': String(force), title: force ? 'После каждого запуска с откатом видно, что код записал. Нажмите, чтобы смотреть, только когда запись видна в самом коде' : 'Показывать, что код записал, и когда запись спрятана в общих модулях', onclick: () => { force = !force; localStorage.setItem('watch', force ? 'yes' : 'no'); Code.refresh(); } }, icon('eye', 14), el('span', { text: 'Что изменит' }));
  return { view, chip, want: plan => force || plan.writes.length > 0 };
})();

// ---------- ошибка по данным ----------
const Explain = (() => {
  const SECRET = /парол|password|passwd|pwd|токен|token|secret|секрет|ключ(api|доступа|шифр)|api_?key|логин|login|bearer|authorization/i;
  const cut = (t, n) => { t = String(t).replace(/\s+/g, ' ').trim(); return t.length > n ? t.slice(0, n) + '…' : t; };
  const hide = (name, v) => SECRET.test(name) || SECRET.test(String(v)) ? 'скрыто' : cut(v, 200);
  function line(v, pad = '  ') {
    if (v.columns) {
      const rows = v.rows.slice(0, 3).map(r => `${pad}  ${v.columns.map((c, i) => `${c.name}=${hide(c.name, plain(r[i]))}`).join('; ')}`);
      return [`${pad}${v.name}: ${v.type}, строк ${v.total ?? v.rows.length}${SECRET.test(v.name) ? ', скрыто' : ''}`, ...SECRET.test(v.name) ? [] : rows];
    }
    const own = [`${pad}${v.name} = ${hide(v.name, v.text)} (${v.type})`];
    return v.items?.length && !SECRET.test(v.name) ? [...own, ...v.items.slice(0, 15).flatMap(i => line(i, pad + '  ')).slice(0, 25)] : own;
  }
  // Ровно этот текст увидит модель. Человек читает его до отправки.
  function facts(r, values) {
    const out = [`Ошибка: ${values ? cut(r.error.text.split('\n').map(l => hide('', l)).join(' | '), 900) : cut(r.error.text.split('\n')[0], 300)}`];
    if (!values) return out.join('\n');
    const frames = r.frames?.length ? r.frames : r.vars?.length ? [{ method: '', vars: r.vars }] : [];
    for (const f of frames.slice(0, 4)) out.push(f.method ? `Переменные метода ${f.method}:` : 'Переменные:', ...f.vars.slice(0, 25).flatMap(v => line(v)));
    return cut1(out.join('\n'));
  }
  const cut1 = t => t.length > 7000 ? t.slice(0, 7000) + '\n…' : t;
  function stack(r) {
    if (!r.frames?.length) return [];
    return [el('h4', { text: 'Переменные в момент ошибки' }), ...r.frames.map((f, i) => el('details.var', { open: i === 0 }, el('summary', {}, el('b', { text: f.method }), el('span.val', { text: i ? 'откуда вызван' : 'здесь случилась ошибка' })), el('div.nest', {}, ...f.vars.length ? f.vars.map(v => valueView(v, false)) : [el('p', { text: 'Переменных нет.' })])))];
  }
  // send(факты) отправляет, shut закрывает вопрос.
  function ask(r, send1, shut) {
    const full = facts(r, true), has = full.includes('\n'), b = (t, i, f, main) => el('button.small' + (main ? '.primary' : ''), { onclick: f }, icon(i, 14), t);
    return el('div.warnbox.setup.consent', {}, icon('spark', 17), el('span', {}, el('b', { text: has ? 'Отправить модели значения из базы?' : 'Отправить ошибку модели?' }),
      el('small', { text: S.local ? 'Модель работает на этом компьютере, наружу ничего не уйдёт.' : 'Текст ниже и сам код уйдут в Claude API. Значения паролей и ключей здесь скрыты, но пароль, написанный прямо в коде, уйдёт вместе с кодом.' }), el('pre', { text: full, tabindex: '0' })),
    el('div.row1', {}, b(has ? 'Отправить со значениями' : 'Отправить', 'up', () => send1(full), true), has && b('Только код и ошибку', 'code', () => send1(facts(r, false))), b('Отмена', 'close', shut)));
  }
  return { facts, stack, ask };
})();

// ---------- проверка перед сдачей ----------
const Deliver = (() => {
  const GROUPS = [['error', 'Ошибки', 'error'], ['rights', 'Запись без проверки прав', 'lock'], ['risk', 'Опасные действия', 'shield'], ['slow', 'Медленные места', 'bolt'], ['debug', 'Следы отладки', 'bug'], ['note', 'Замечания', 'warn'], ['tests', 'Тесты', 'check']];
  // Об этом же говорит своя проверка, понятнее.
  const TWICE = ['CommentedCode', 'UsingServiceTag', 'UsingHardcodePath', 'UsingHardcodeNetworkAddress'];
  let body = null, rows = [], skipped = [], stage = '', serial = 0, tested = 0;
  async function start() {
    if (!Code.on()) return alarm('Сначала откройте код в редакторе');
    const my = ++serial, text = Code.now().text;
    if (!text.trim()) return Code.say('Проверять нечего: напишите код', true);
    body ||= Sheet.make('deliver', 'Проверка перед сдачей');
    rows = []; skipped = []; tested = 0; stage = 'Проверяю код';
    draw();
    Sheet.show('deliver', body.querySelector('button'));
    try { rows = (await call('deliver', { ...Near.now(), text })).map(r => ({ ...r, line: r.line + 1 })); } catch (e) { skipped.push('ошибки, права и следы отладки: ' + e.message); }
    if (my !== serial) return;
    const n = await Code.linted();
    if (my !== serial) return;
    if (!n.server) skipped.push('правила BSL Language Server: он не ответил или выключен');
    rows.push(...n.list.filter(x => x.level < 3 && !TWICE.includes(x.code)).map(x => ({ group: x.level === 1 || x.code === 'имена' ? 'error' : 'note', line: x.line, level: x.level, text: x.text })));
    const list = Probe.fresh(text);
    if (list.length && !Base.on()) skipped.push(`тесты, их ${list.length}: база не подключена`);
    else if (list.length && (Debug.stopped() || Runner.busy())) skipped.push('тесты: база занята другим кодом');
    else if (list.length) {
      stage = `Выполняю тесты: ${list.length}`; draw();
      const got = await Probe.pass(list, () => my === serial).catch(e => { skipped.push('тесты: ' + e.message); return []; });
      if (my !== serial) return;
      tested = got.length;
      rows.push(...got.filter(t => !t.ok).map(t => ({ group: 'tests', line: 0, level: 1, text: `Тест «${t.name}» не прошёл${t.error ? ': ' + t.error.split('\n')[0] : `: ожидалось ${t.want}, получено ${t.text}`}` })));
    }
    stage = '';
    draw();
  }
  function verdict() {
    const n = l => rows.filter(r => r.level === l).length, must = n(1), may = n(2) + n(3);
    return must ? ['error', `Сдавать рано. Исправьте обязательно: ${must}${may ? `. Посмотрите ещё: ${may}` : ''}`] : may ? ['warn', `Грубых ошибок не найдено. Посмотрите перед сдачей: ${may}`] : ['check', skipped.length ? 'В проверенном замечаний нет, но проверено не всё' : 'Замечаний нет'];
  }
  const report = () => [`Проверка перед сдачей: ${Near.now().title || Code.title()}`, verdict()[1], ...GROUPS.flatMap(([g, t]) => { const l = rows.filter(r => r.group === g); return l.length ? ['', t, ...l.map(r => `- ${r.line ? `строка ${r.line}: ` : ''}${r.text}`)] : []; }), ...tested ? ['', `Тестов выполнено: ${tested}`] : [], ...skipped.length ? ['', 'Не проверено', ...skipped.map(s => '- ' + s)] : []].join('\n');
  function draw() {
    if (stage) return body.replaceChildren(el('div.running', {}, el('i.pulse', {}), el('span', { text: stage })));
    const [i, t] = verdict(), icons = ['', 'error', 'warn', 'info'];
    body.replaceChildren(el('div.verdict', { 'data-of': i, role: 'status' }, icon(i, 20), el('b', { text: t })),
      ...GROUPS.flatMap(([g, name, ic]) => {
        const l = rows.filter(r => r.group === g).sort((a, b) => a.level - b.level || a.line - b.line);
        return l.length ? [el('h3', {}, icon(ic, 15), `${name}: ${l.length}`), el('div.found', {}, ...l.slice(0, 60).map(r => el('button.row', { disabled: !r.line, onclick: () => { Sheet.shut(); Code.goto(r.line, 1); } }, el('span.lv' + r.level, {}, icon(icons[r.level], 15)), el('span.ln', { text: r.line || '' }), el('span.what', { text: r.text }))), l.length > 60 && el('small', { text: `И ещё ${l.length - 60}` }) || '')] : [];
      }),
      ...[tested > 0 && !rows.some(r => r.group === 'tests') && el('p', { text: `Тесты прошли: ${tested}` }), skipped.length > 0 && el('div.warnbox.calm', {}, icon('info', 17), el('span', { text: 'Не проверено: ' + skipped.join('; ') }))].filter(Boolean),
      el('div.row.foot', {}, el('button.primary', { onclick: start }, icon('again', 15), 'Проверить снова'), el('button', { onclick: () => { send({ type: 'copy', text: report() }); Code.say('Отчёт скопирован'); Sheet.shut(); } }, icon('copy', 15), 'Копировать отчёт')));
  }
  return { start };
})();
