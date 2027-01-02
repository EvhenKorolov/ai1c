// Консоль: подключение к базе, выполнение кода и запросов, таблица результата.
'use strict';
const Base = (() => {
  let now = { state: 'none' }, timer = null, then = null, limit = Number(localStorage.getItem('limit')) || 1000, keep = false, asking = false, turn = 0, debug = false, help = null, away = null;
  const heard = [];
  const tell = () => heard.forEach(f => f());
  async function poll() {
    clearTimeout(timer);
    const was = now.state + now.working, my = turn, v = await call('con.state').catch(() => ({ state: 'none' }));
    // Пока ждали ответ, подключение отменили или выбрали другую базу.
    if (my !== turn) return;
    now = v;
    if (now.lost) keep = false;
    if (help && (now.state !== 'on' || now.debug)) { help = null; tell(); }
    if (now.failed) { then = null; alarm(`Не удалось открыть базу «${short(now.failed)}». ${now.why}`); }
    // Пока ждём, меняем только надпись: перерисовка мешала бы работать дальше.
    if (now.state + now.working !== was) tell(); else if (now.state === 'wait') document.querySelectorAll('.basewait > span').forEach(s => { s.textContent = waits(); });
    if (now.state === 'on' && then) { if (!debug || now.debug) { const f = then; then = null; f(); } else if (!help) setup(); }
    if (now.state !== 'none') timer = setTimeout(poll, now.state === 'wait' || help ? 700 : document.hidden ? 10000 : S.lite ? 5000 : 2500);
  }
  // url: чужой сервер отладки, если подключаются к нему. win: окно 1С, где база уже открыта. another: открыть именно новое окно.
  async function open(name, after, dbg, url = '', win = 0, another = false, far = null) {
    away = far;
    keep = asking = false;
    help = null;
    debug = Boolean(dbg);
    then = after || null;
    const my = ++turn;
    now = { state: 'wait', base: name, seconds: 0 };
    tell();
    try { await call('con.open', { name, debug, server: url, window: win, another, far: far?.id || '', pid: far?.pid || 0 }); if (my === turn) poll(); } catch (e) { if (my !== turn) return; now = { state: 'none', error: e.message }; then = null; tell(); alarm(`Не удалось подключить базу «${short(name)}»: ${e.message}`); }
  }
  async function drop() {
    clearTimeout(timer);
    turn++;
    then = help = null;
    now = { state: 'none' };
    tell();
    await call('con.close').catch(() => {});
  }
  // 1С умеет включить отладку в открытом окне, но только из своих параметров. Это нужно один раз на окно.
  async function setup() {
    help = { url: '' };
    try { const url = await call('con.debug'); if (help) help = { url }; } catch (e) { then = help = null; alarm(e.message); }
    tell();
    poll();
  }
  const quit = () => { then = help = null; tell(); };
  const guide = () => help?.url && el('div.warnbox.setup', {}, icon('bug', 17), el('span', {}, el('b', { text: `Включите отладку в этом окне 1С${where()}, один раз` }), el('ol', {},
    el('li', { text: 'В окне 1С справа вверху откройте меню, там «Настройки», «Параметры».' }),
    el('li', { text: '«Отладка в текущем сеансе»: «Разрешена (протокол HTTP)».' }),
    el('li', {}, '«Сервер отладки»: ', el('code', { text: help.url }), '. Нажмите «ОК», и код запустится сам.')), el('small', { text: 'Поля серые? Значит, окно уже связано с другим отладчиком: с конфигуратором или с помощником до его перезапуска. Тогда нужно новое окно.' })),
    el('div.row1', {}, el('button.small', { onclick: () => { send({ type: 'copy', text: help.url }); call('con.bring').catch(() => {}); } }, icon('copy', 14), 'Скопировать адрес и показать 1С'),
      now.known && el('button.small', { title: 'База откроется ещё раз, уже готовая к отладке', onclick: () => open(now.base, then, true, '', 0, true, away && { id: away.id, pid: 0 }) }, icon('window', 14), 'Открыть новое окно'), el('button.small', { onclick: quit }, 'Отмена')));
  const waits = () => now.attached ? `Подключаюсь к открытому окну «${short(now.base)}»${where()}, ${now.seconds || 0} с. ` + (now.asking ? '1С спрашивает, открыть ли обработку помощника: ответьте «Да»' : (now.seconds || 0) < 15 ? 'Если 1С спросит про обработку помощника, ответьте «Да»' : 'Посмотрите в окно 1С: там может быть открыт вопрос. Если его нет, нажмите «Отменить» и откройте базу новым окном') : `Открываю «${short(now.base)}»${where()}, ${now.seconds || 0} с. ` + ((now.seconds || 0) < 40 ? `Войдите в базу в окне 1С${now.server ? ' на сервере' : ''}. Помощником можно пользоваться и дальше` : 'Если 1С показала ошибку, закройте её окно и нажмите «Отменить»');
  const waiting = () => guide() || now.state === 'wait' && el('div.running.basewait', {}, el('i.pulse', {}), el('span', { text: waits() }), el('button.small', { onclick: drop }, icon('stop', 14), 'Отменить'));
  const choose = (btn, after, dbg, url) => pickBase(btn, dbg ? 'Открыть базу для отладки. Входите в неё сами, пароль помощник не видит' : 'Подключить базу. Входите в неё сами, пароль помощник не видит', name => open(name, after, dbg, url), [], url ? null : (win, name) => open(name, after, dbg, '', win), url ? null : (id, name, win = 0, pid = 0) => open(name, after, dbg, '', win, false, { id, pid }));
  const short = n => String(n || '').split('\\').filter(Boolean).at(-1) || '';
  const where = () => now.server ? ` на ${now.server}` : '';
  function chip() {
    const on = now.state === 'on', wait = now.state === 'wait';
    const b = el('button.chip.base', { title: on ? `${now.working ? '1С ещё выполняет прошлый код. Прервать его можно в окне 1С\n' : ''}${now.about.config} ${now.about.release}\nПользователь: ${now.about.user || 'без имени'}\nПлатформа ${now.about.platform}\n${now.about.base}${now.server ? `\nСервер: ${now.server}` : ''}` : wait ? 'Нажмите, чтобы отменить. В первый раз это занимает до минуты. Войдите в базу, когда откроется окно 1С. Если 1С спросит про внешнюю обработку помощника, разрешите её' : 'Код и запросы выполняются в открытой базе 1С' }, icon('plug', 14), el('span', { text: on ? short(now.base) + where() + (now.cut ? ': нет связи' : now.working ? ': занята' : '') : wait ? `${now.attached ? 'Подключаюсь к' : 'Открываю'} ${short(now.base)}` : 'Подключить базу' }));
    b.dataset.state = on && now.working ? 'busy' : now.state;
    if (wait) b.append(icon('close', 13));
    b.onclick = () => wait ? drop() : now.state === 'none' ? choose(b) : openMenu(b, [`${now.about.config}, ${now.about.user || 'без имени'}`, ['arrows', 'Другая база', 'Эта отключится', () => setTimeout(() => choose(b), 150)], ['close', 'Отключить', 'Сама 1С останется открытой', drop]]);
    return b;
  }
  // Откат включён всегда, пока его не выключили для этой базы.
  function guard() {
    return el('button.chip.guard' + (keep ? '.off' : ''), { 'aria-pressed': String(!keep), title: keep ? 'Всё, что код запишет, останется в базе. Нажмите, чтобы снова откатывать' : 'После запуска изменения в базе отменяются. Файлы, письма и фоновые задания откатить нельзя', onclick: () => { if (keep) keep = false; else asking = true; tell(); } }, icon(keep ? 'unlock' : 'lock', 14), el('span', { text: keep ? 'Изменения сохраняются' : 'Изменения откатываются' }));
  }
  const question = () => asking && el('div.warnbox', {}, icon('warn', 17), el('span', { text: `Код сможет менять данные базы «${short(now.base) || 'не выбрана'}» насовсем. Для рабочей базы сначала сделайте копию.` }), el('button.small', { onclick: () => { asking = false; tell(); } }, 'Оставить откат'), el('button.small.danger', { onclick: () => { asking = false; keep = true; tell(); } }, 'Сохранять изменения'));
  const lim = f => el('button.chip', { title: 'Сколько строк результата показывать', onclick: e => openMenu(e.currentTarget, ['Строк в результате', ...[100, 1000, 5000, 20000].map(n => ['table', n.toLocaleString('ru'), '', () => { limit = n; localStorage.setItem('limit', n); f(); }, n === limit])]) }, icon('list', 14), `До ${limit.toLocaleString('ru')} строк`);
  const history = kind => JSON.parse(localStorage.getItem('runs-' + kind) || '[]');
  function remember(kind, text) {
    const list = [{ text, when: Date.now() }, ...history(kind).filter(r => r.text !== text)].slice(0, 40);
    // Очень длинный код в историю не помещаем: место на странице ограничено.
    if (text.length < 60000) try { localStorage.setItem('runs-' + kind, JSON.stringify(list)); } catch { localStorage.removeItem('runs-' + kind); }
  }
  // Планы запросов серверной базы пишет сервер 1С, а не это приложение.
  const server = () => now.state === 'on' && /^srvr/i.test(now.about.base || '');
  const past = (kind, put) => el('button.tool', { title: 'Прошлые запуски', 'aria-label': 'Прошлые запуски', onclick: e => { const l = history(kind); openMenu(e.currentTarget, l.length ? ['Прошлые запуски', ...l.slice(0, 15).map(r => ['clock', r.text.trim().split('\n').find(x => x.trim() && !x.trim().startsWith('//'))?.trim().slice(0, 60) || 'Код', new Date(r.when).toLocaleString('ru', { dateStyle: 'short', timeStyle: 'short' }), () => put(r.text)])] : ['Запусков ещё не было']); } }, icon('clock', 17));
  const files = (kind, get, put, say) => [
    el('button.tool', { title: 'Открыть файл', 'aria-label': 'Открыть файл', onclick: () => call('load').then(t => { if (t !== null) put(t); }).catch(e => say(e.message, true)) }, icon('folder', 17)),
    el('button.tool', { title: 'Сохранить в файл', 'aria-label': 'Сохранить в файл', onclick: () => call('save', { text: get(), name: kind === 'code' ? 'Код.bsl' : 'Запрос.sdbl' }).then(n => { if (n) say('Сохранено: ' + n); }).catch(e => say(e.message, true)) }, icon('save', 17))];
  return {
    server, server1: () => now.state === 'on' && now.server, chip, guard, question, waiting, lim, past, files, remember, choose, on: () => now.state === 'on', opening: () => now.state === 'wait' && waits(), drop, working: () => now.state === 'on' && now.working, name: () => short(now.base), error: () => now.error, keep: () => keep, limit: () => limit,
    heard: f => heard.push(f),
    again: () => now.base && open(now.base, null, debug, '', 0, true, away && { id: away.id, pid: 0 }), debug: () => now.state === 'on' && now.debug === true,
    // Выполнить, когда база подключена. Если нет, сначала предложить её выбрать.
    // dbg: база должна быть открыта для отладки.
    need(btn, f, dbg) {
      if (now.state === 'on' && (!dbg || now.debug)) return f();
      if (now.state === 'wait' && (!dbg || debug)) { then = f; return; }
      if (now.state === 'none') return choose(btn, f, dbg);
      debug = true;
      then = f;
      if (!help) setup();
    },
  };
})();

// Время запуска словами.
const spent = ms => ms === undefined ? '' : ms < 1000 ? `${ms.toLocaleString('ru')} мс` : `${(ms / 1000).toLocaleString('ru', { maximumFractionDigits: 2 })} с`;
const timesOf = n => `${n.toLocaleString('ru')} ${n % 10 > 1 && n % 10 < 5 && (n % 100 < 12 || n % 100 > 14) ? 'раза' : 'раз'}`;
const rowsOf = n => { const d = n % 10, h = n % 100; return `${n.toLocaleString('ru')} ${d === 1 && h !== 11 ? 'строка' : d > 1 && d < 5 && (h < 12 || h > 14) ? 'строки' : 'строк'}`; };

// Ячейка результата словами.
const plain = v => v === null || v === undefined ? '' : v.d !== undefined ? v.d.replace(/^(\d+)-(\d+)-(\d+) (.*)$/, (_, y, m, d, h) => `${d}.${m}.${y}${h === '00:00:00' ? '' : ' ' + h}`) : v.z ? v.z : v === true ? 'Да' : v === false ? 'Нет' : typeof v === 'number' ? v.toLocaleString('ru', { maximumFractionDigits: 10 }) : String(v);

// Таблица результата: порядок, отбор, итоги чисел, выгрузка.
function grid(t, name = 'Результат') {
  const PAGE = 200;
  let sort = -1, down = false, find = '', shown = PAGE;
  const key = v => v === null || v === undefined || v.z ? null : v.d ?? v;
  const number = t.columns.map((_, i) => t.rows.some(r => typeof r[i] === 'number') && t.rows.every(r => r[i] === null || r[i]?.z || typeof r[i] === 'number'));
  // Итоговые записи в сумму не берём: иначе числа посчитаются дважды.
  const list = () => {
    let l = t.rows.map((r, i) => [r, t.levels?.[i]]);
    if (find) l = l.filter(([r]) => r.some(v => plain(v).toLowerCase().includes(find)));
    if (sort >= 0) l.sort(([a], [b]) => { const x = key(a[sort]), y = key(b[sort]), k = x === y ? 0 : x === null ? 1 : y === null ? -1 : typeof x === 'string' ? x.localeCompare(y, 'ru', { numeric: true }) : x - y; return down ? -k : k; });
    return l;
  };
  const table = el('table.grid', {}), foot = el('div.gridfoot', {}), box = el('div.gridbox', {}, table);
  function draw() {
    const l = list();
    table.replaceChildren(el('thead', {}, el('tr', {}, el('th.n', { text: '#' }), ...t.columns.map((c, i) => el('th', { 'aria-sort': sort === i ? (down ? 'descending' : 'ascending') : 'none' }, el('button', { title: c.type ? `Тип: ${c.type}` : '', onclick: () => { if (sort === i && down) { sort = -1; down = false; } else { down = sort === i; sort = i; } draw(); } }, c.name, sort === i ? (down ? ' ↓' : ' ↑') : ''))))),
      el('tbody', {}, ...l.slice(0, shown).map(([r, level], k) => el('tr' + (level > 0 ? '.sum' : ''), {}, t.pick ? el('td.n', {}, el('button', { title: 'Раскрыть строку', onclick: () => t.pick(t.rows.indexOf(r)) }, String(k + 1))) : el('td.n', { text: k + 1 }), ...r.map((v, i) => el('td' + (typeof v === 'number' ? '.num' : v === null || v?.z ? '.nil' : ''), { text: plain(v), title: plain(v).length > 40 ? plain(v) : '', style: i === 0 && level ? `padding-left:${8 + (Math.abs(level) - 1) * 16}px` : '' }))))),
      number.some(Boolean) && l.length > 1 ? el('tfoot', {}, el('tr', {}, el('td.n', { text: 'Σ' }), ...t.columns.map((_, i) => el('td.num', { text: number[i] ? Math.round(l.reduce((s, [r, lv]) => s + (lv > 0 ? 0 : key(r[i]) || 0), 0) * 1e6) / 1e6 : '' })))) : '');
    table.querySelectorAll('tfoot .num').forEach(c => { if (c.textContent) c.textContent = Number(c.textContent).toLocaleString('ru', { maximumFractionDigits: 6 }); });
    const all = t.total ?? t.rows.length;
    foot.replaceChildren(el('span', { text: `${rowsOf(find ? l.length : all)}${all > t.rows.length ? `, показаны первые ${t.rows.length.toLocaleString('ru')}` : ''}` }), l.length > shown && el('button.small', { onclick: () => { shown += 1000; draw(); } }, icon('down', 14), 'Показать ещё') || '');
  }
  // Текст, похожий на формулу, Excel не должен выполнить.
  const safe = v => typeof v === 'string' && /^[=+\-@\t\r]/.test(v) ? "'" + v : typeof v === 'number' ? String(v).replace('.', ',') : plain(v);
  const lines = (sep, wrap) => [t.columns.map(c => wrap(c.name)), ...list().map(([r]) => r.map(v => wrap(safe(v))))].map(r => r.join(sep)).join('\r\n');
  const save = (text, ext) => call('save', { text, name: `${name}.${ext}` }).catch(e => alarm(e.message));
  const tools = el('button.small', { onclick: e => openMenu(e.currentTarget, [['copy', 'Копировать для Excel', 'Вставьте в лист через Ctrl+V', () => send({ type: 'copy', text: lines('\t', v => v.replace(/[\t\r\n]+/g, ' ')) })], ['save', 'Сохранить CSV', 'Разделитель: точка с запятой', () => save('\ufeff' + lines(';', v => /[;"\r\n]/.test(v) ? `"${v.replace(/"/g, '""')}"` : v), 'csv')],
    ['save', 'Сохранить JSON', '', () => save(JSON.stringify(t.rows.map(r => Object.fromEntries(t.columns.map((c, i) => [c.name, r[i]?.d ?? (r[i]?.z ? null : r[i])]))), null, 2), 'json')]]) }, icon('get', 14), 'Выгрузить');
  const input = el('input.find', { type: 'search', placeholder: 'Найти в результате', 'aria-label': 'Найти в результате', spellcheck: 'false', oninput: e => { find = e.target.value.trim().toLowerCase(); draw(); } });
  draw();
  return el('div.gridwrap', {}, el('div.gridhead', {}, input, tools), box, foot);
}

// Значение переменной: простое строкой, составное раскрывается.
function valueView(v, open) {
  const sub = v.columns ? rowsOf(v.total ?? v.rows.length) : v.text;
  const head = [el('b', { text: v.name }), el('small', { text: v.type }), el('span.val', { text: sub, title: sub })];
  if (v.columns) return el('details.var', { open }, el('summary', {}, ...head), v.rows.length ? grid(v, v.name) : el('p', { text: 'Строк нет.' }));
  if (v.items?.length) return el('details.var', { open }, el('summary', {}, ...head), el('div.nest', {}, ...v.items.map(i => valueView(i, false))));
  return el('div.var', {}, ...head);
}

// ---------- запуск кода ----------
const Runner = (() => {
  // lack: код ждёт решения о незаполненных реквизитах, blind: для какой обработки пустые согласованы.
  let reveal = '', lack = null, blind = '';
  const whose = () => ({ title: Near.now().title, file: Near.now().file });
  let state = 'idle', began = 0, result = null, form = null, risk = null, ran = null, dbg = null, tick, side = null, timed = localStorage.getItem('timed') === 'yes', agreed = '', halted = false, hot = false, warming, asking = false, mend = null;
  const atClient = plan => side === null ? plan.client : side;
  const show = () => Code.panel(dbg && !form && !risk && !lack && (state === 'run' || dbg.task && !result?.error) ? 'dbg' : 'run');
  const cell = v => el('span', { text: v });
  // how: запуск с отладкой, extra в нём строки, на которых остановиться один раз.
  async function start(btn, how) {
    if (state === 'run') { halted = true; return call('con.stop'); }
    const c = Code.piece1();
    if (!c.text.trim()) return Code.say('Выполнять нечего: напишите код', true);
    dbg = how || null;
    mend = null;
    Base.need(btn, () => prepare(c), Boolean(dbg));
    show();
  }
  async function prepare(c) {
    risk = form = lack = null;
    try {
      const plan = await call('con.plan', { text: c.text, line: c.at, ...whose() });
      // С пустыми реквизитами код может сделать не то, чего ждут: спрашиваем один раз на обработку.
      if (!atClient(plan) && plan.lack.length && blind !== Near.now().title) { lack = { c, plan }; result = null; return show(); }
      if (plan.params.length) { const saved = JSON.parse(localStorage.getItem('args') || '{}'); form = { c, plan, values: plan.params.map(p => saved[p.name.toLowerCase()] ?? p.value) }; result = null; return show(); }
      check(c, plan, []);
    } catch (e) { trouble(e.message); result = { error: { text: e.message, line: null } }; show(); }
  }
  // Без отката каждый запуск кода, который пишет данные, подтверждаем отдельно.
  function check(c, plan, args) {
    // На клиенте отката нет. О нём предупреждаем раз на базу, а о записи данных всякий раз.
    if (atClient(plan) ? plan.writes.length || agreed !== Base.name() : Base.keep() && plan.writes.length) { risk = { c, plan, args }; return show(); }
    go(c, plan, args);
  }
  async function go(c, plan, args) {
    form = risk = null;
    if (atClient(plan)) agreed = Base.name();
    halted = false;
    asking = false;
    state = 'run'; began = Date.now(); result = null; ran = { ...c, args, model: Code.editor().getModel() };
    reveal = '';
    Code.fault(null);
    Code.times(null);
    Base.remember('code', c.text);
    clearInterval(tick);
    tick = setInterval(() => Code.rerun(), 500);
    show();
    const kept = Base.keep(), task = dbg?.task;
    // База может как раз узнавать состав функции.
    await Shapes.quiet();
    try { if (halted) throw new Error('Запуск отменён, код не выполнялся'); await task?.before(c); result = await call('con.code', { text: c.text, line: c.at, ...whose(), args, rollback: !kept, limit: Base.limit(), timed: timed && !dbg, client: side, points: dbg ? Debug.own(c, dbg.extra) : undefined, keep: Values.keep(), watch: !kept && Changes.want(plan) }); result.model = ran.model; result.saved = kept; if (result.error) trouble('', 'run'); }
    catch (e) { trouble(e.message, 'run'); result = { error: { text: e.message, line: null } }; }
    clearInterval(tick);
    state = 'idle';
    hot = true;
    if (!halted) { const t = Code.tabof(ran.model), ok = !result.error; if (t && t === Code.me()) { if (!Code.offers()) Keep.add(ok ? 'Запуск без ошибок' : 'Запуск с ошибкой', Code.now().text); Steps.ran(ok, result.error?.text); } }
    if (result.held) Values.refresh();
    if (dbg) Debug.ended();
    if (task) await task.after(result, c).catch(e => Code.say(e.message, true));
    if (result.lines) { result.lines = result.lines.map(l => ({ ...l, line: l.line + c.from })).sort((a, b) => b.ms - a.ms || b.count - a.count); Code.times(result.lines); }
    if (result.error && result.error.line !== null) Code.fault({ line: result.error.line + c.from, col: result.error.col, text: result.error.text });
    show();
  }
  // После первого запуска собираем обработку, пока человек пишет: следующий запуск начнётся сразу.
  function warm() {
    clearTimeout(warming);
    if (!hot || !Base.on()) return;
    warming = setTimeout(async () => {
      if (state === 'run' || !Base.on()) return;
      const c = Code.piece1();
      if (!c.text.trim()) return;
      try {
        const plan = await call('con.plan', { text: c.text, line: c.at, ...whose() }), saved = JSON.parse(localStorage.getItem('args') || '{}');
        await call('con.warm', { text: c.text, line: c.at, ...whose(), args: plan.params.map(p => saved[p.name.toLowerCase()] ?? p.value), timed, client: side, keep: Values.keep() });
      } catch { /* Код ещё не дописан. */ }
    }, 1500);
  }
  // Самые долгие строки. Время вызова включает всё, что сделал вызванный метод.
  function times(list) {
    const top = list[0].ms, box = el('div.times', {});
    const draw = n => box.replaceChildren(...list.slice(0, n).map(l => el('button', { title: 'Показать строку', onclick: () => Code.goto(l.line + 1, 1) }, el('i', { style: `width:${top ? Math.max(1, l.ms / top * 100) : 0}%` }), el('span.n', { text: l.line + 1 }), el('code', { text: Code.line(l.line + 1).trim() }), el('small', { text: timesOf(l.count) }), el('b', { text: l.ms ? spent(l.ms) : 'меньше 1 мс' }))), list.length > n ? el('button.small', { onclick: () => draw(list.length) }, `Все строки: ${list.length}`) : '');
    draw(8);
    return el('details.var', { open: true }, el('summary', {}, el('b', { text: 'Время по строкам' }), el('span.val', { text: 'вместе с вызванными методами' })), box);
  }
  const sides = () => el('button.chip', { title: 'Где выполнять код', onclick: e => openMenu(e.currentTarget, ['Где выполнять', ['code', 'По директиве метода', '&НаКлиенте на клиенте, остальное на сервере', () => { side = null; Code.refresh(); }, side === null], ['data', 'На сервере', 'Изменения можно откатить', () => { side = false; Code.refresh(); }, side === false], ['window', 'На клиенте', 'Работают окна и формы, отката нет', () => { side = true; Code.refresh(); }, side === true]]) }, icon(side ? 'window' : 'data', 14), el('span', { text: side === null ? 'Авто' : side ? 'Клиент' : 'Сервер' }));
  const meter = () => el('button.chip.opt', { 'aria-pressed': String(timed), title: timed ? 'Время каждой строки измеряется. Сам код от этого работает медленнее' : 'Измерить время каждой строки при запуске', onclick: () => { timed = !timed; localStorage.setItem('timed', timed ? 'yes' : 'no'); Code.refresh(); } }, icon('clock', 14), el('span', { text: 'Замер' }));
  function body() {
    const out = [Base.question(), Base.waiting()];
    if (risk && atClient(risk.plan)) out.push(el('div.warnbox', {}, icon('warn', 17), el('span', { text: `Код выполнится на клиенте 1С. Отката там нет: всё, что он запишет, останется в базе «${Base.name()}».${risk.plan.writes.length ? ` В нём есть: ${risk.plan.writes.join(', ')}.` : ''}` }), el('button.small', { onclick: () => { risk = null; show(); } }, 'Отмена'), el('button.small.danger', { onclick: () => go(risk.c, risk.plan, risk.args) }, 'Выполнить на клиенте')));
    else if (risk) out.push(el('div.warnbox', {}, icon('warn', 17), el('span', { text: `Код изменит базу «${Base.name()}» без отката. В нём есть: ${risk.plan.writes.join(', ')}.` }), el('button.small', { onclick: () => { risk = null; show(); } }, 'Отмена'), el('button.small.danger', { onclick: () => go(risk.c, risk.plan, risk.args) }, 'Выполнить и сохранить')));
    if (lack) {
      const l = lack, names = l.plan.lack, drop = () => { lack = null; show(); };
      out.push(el('div.warnbox', {}, icon('form', 17), el('span', { text: `Код обращается к реквизитам: ${names.slice(0, 8).join(', ')}${names.length > 8 ? ` и ещё ${names.length - 8}` : ''}. Их значения с формы ещё не взяты.` }), el('button.small', { onclick: drop }, 'Отмена'),
        el('button.small', { title: 'Больше не спрашивать для этой обработки', onclick: () => { blind = Near.now().title; lack = null; prepare(l.c); } }, 'Выполнить с пустыми'), el('button.small.primary', { onclick: () => { lack = null; show(); Fill.start(); } }, icon('form', 14), l.plan.opens ? 'Заполнить на форме' : 'Взять значения')));
    }
    if (form) {
      const f = form, submit = () => { const saved = JSON.parse(localStorage.getItem('args') || '{}'); f.plan.params.forEach((p, i) => { saved[p.name.toLowerCase()] = f.values[i]; }); localStorage.setItem('args', JSON.stringify(saved)); form = null; check(f.c, f.plan, f.values); };
      out.push(el('form.args', { onsubmit: e => { e.preventDefault(); submit(); } }, el('h4', { text: `Параметры метода ${f.plan.name}` }), ...f.plan.params.map((p, i) => el('label', {}, el('span', { text: p.name + (p.optional ? ', не обязательно' : '') }), el('input', { value: f.values[i], spellcheck: 'false', placeholder: 'Выражение 1С: 10, "текст", ТекущаяДата()', oninput: e => { f.values[i] = e.target.value; } }))), el('div.row', {}, el('button.small.primary', { type: 'submit' }, icon('play', 14), 'Выполнить'), el('button.small', { type: 'button', onclick: () => { form = null; show(); } }, 'Отмена'))));
    }
    if (state === 'run') out.push(el('div.running', {}, el('i.pulse', {}), cell(`${Base.working() ? '1С заканчивает прошлый код, жду' : 'Выполняется'} ${Math.floor((Date.now() - began) / 1000)} с`), el('button.small', { onclick: () => call('con.stop') }, 'Не ждать')));
    else if (result) {
      const r = result, line = r.error?.line;
      if (r.error) out.push(el('div.fail', {}, icon('error', 16), el('pre', { text: r.error.text }), line !== null && line !== undefined && el('button.small', { onclick: () => Code.goto(line + (ran?.from || 0) + 1, (r.error.col || 0) + 1) }, `Строка ${line + (ran?.from || 0) + 1}`), ran && line !== null && line !== undefined && !asking && !ran.mended && el('button.small.primary', { disabled: S.running, onclick: () => { asking = true; show(); document.querySelector('#problems .consent .row1')?.scrollIntoView({ block: 'nearest' }); } }, icon('spark', 14), 'Объяснить и исправить')));
      if (r.error && asking) out.push(Explain.ask(r, fix, () => { asking = false; show(); }));
      if (ran?.mended) out.push(el('div.warnbox.calm', {}, icon(r.error ? 'warn' : 'check', 17), el('span', { text: r.error ? 'С предложенной правкой ошибка осталась или появилась другая. Отклоните правку и попробуйте ещё раз' : 'С предложенной правкой код выполнился без ошибки. Правку можно принять' })));
      if (r.ms !== undefined) out.push(el('p.fact', { text: `${r.error ? 'Остановлено' : 'Выполнено'} за ${spent(r.ms)}${r.client ? ' на клиенте' : ''}. ${r.client ? 'Отката на клиенте нет.' : r.kept ? 'Код сам завершил транзакцию, поэтому его изменения остались в базе.' : r.saved ? (r.open ? 'Код не закрыл свою транзакцию, её изменения отменены.' : 'Изменения сохранены в базе.') : 'Изменения в базе отменены.'}` }));
      if (r.held?.length) out.push(el('p.fact', { text: `Для следующего запуска оставлены: ${r.held.slice(0, 12).join(', ')}${r.held.length > 12 ? ` и ещё ${r.held.length - 12}` : ''}.` }));
      if (r.error) out.push(...Explain.stack(r));
      out.push(...Changes.view(r.changes, r.error));
      if (r.lines?.length) out.push(times(r.lines));
      if (r.messages?.length) out.push(el('h4', { text: 'Сообщения' }), el('pre.says', { text: r.messages.join('\n') }));
      if (r.vars?.length) out.push(el('h4', { text: 'Переменные' }), ...r.vars.map((v, i) => valueView(v, reveal ? v.name.toLowerCase() === reveal : i === 0 && Boolean(v.columns || v.items))));
    } else if (!form && !risk && !lack && !out.some(Boolean)) out.push(Base.error() ? el('div.fail', {}, icon('error', 16), el('pre', { text: Base.error() })) : el('p', { text: 'Ctrl+Enter выполняет выделенные строки, весь код или процедуру под курсором. Методы с &НаКлиенте работают на клиенте 1С, остальное на сервере. Здесь появятся сообщения, значения переменных и ошибки.' }));
    return out.filter(Boolean);
  }
  // Отдать ошибку модели. Код в редакторе должен быть тем же, что выполнялся.
  function fix(facts) {
    const line = result.error.line + ran.from, same = Code.editor().getModel() === ran.model && Code.now().text.split('\n').slice(ran.from, ran.from + ran.text.split('\n').length).join('\n') === ran.text;
    asking = false;
    if (!same) { show(); return Code.say('Код изменился после запуска. Выполните его ещё раз', true); }
    if (Code.repair(line + 1, result.error.text.split('\n')[0], facts)) mend = { args: ran.args, at: ran.at + ran.from, text: Code.now().text, model: ran.model };
    show();
  }
  // Выполнить предложенную правку, не принимая её: тот же метод с теми же параметрами.
  function retry(btn) {
    const m = mend, text = Code.now().text, heads = t => { const out = []; t.split('\n').forEach((l, i) => { const h = l.match(METHOD); if (h) out.push([i, h[2].toLowerCase()]); }); return out; };
    const was = heads(m.text).filter(([i]) => i <= m.at).at(-1), at = was ? heads(text).find(([, n]) => n === was[1])?.[0] : undefined;
    const end = was && m.text.split('\n').findIndex((l, i) => i > was[0] && /^\s*(конецпроцедуры|конецфункции|endprocedure|endfunction)/i.test(l));
    const inside = was && m.at <= end, c = { text, from: 0, at: inside ? at ?? -1 : text.split('\n').length - 1 };
    if (c.at < 0) return Code.say('Метод, который выполнялся, в правке переименован. Примите её и запустите сами', true);
    dbg = null;
    Base.need(btn, async () => {
      risk = form = lack = null;
      try { const plan = await call('con.plan', { text: c.text, line: c.at, ...whose() }); check({ ...c, mended: true }, plan, m.args); } catch (e) { trouble(e.message); result = { error: { text: e.message, line: null } }; show(); }
    });
    show();
  }
  Base.heard(() => Code.rerun());
  return { start, warm, body, retry, mending: () => mend && mend.model === Code.editor()?.getModel() && Code.now().text !== mend.text,
    // Показать переменную прошлого запуска, если она в нём есть.
    reveal(name, model) {
      const low = name.toLowerCase();
      if (state === 'run' || result?.model !== model || !result.vars?.some(v => v.name.toLowerCase() === low)) return false;
      reveal = low;
      show();
      [...document.querySelectorAll('#problems .var b')].find(b => b.textContent.toLowerCase() === low)?.scrollIntoView({ block: 'center' });
      return true;
    },
    busy: () => state === 'run', head: () => [Base.chip(), Base.guard(), Values.chip(), sides(), Changes.chip(), meter(), Base.lim(() => Code.refresh()), Base.past('code', t => Code.put(t))] };
})();
