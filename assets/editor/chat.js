// Чат: заголовок, сообщения, поле ввода. Состояние присылает программа, страница его только показывает.
'use strict';
let S = { view: 'chat', intent: { v: 'auto' }, attached: [], actions: [], models: [], hosts: [] }, M = [], useCode = true, started = 0;
const nf = new Intl.NumberFormat('ru');
// Без движения: так настроена Windows или включён облегчённый режим.
const still = matchMedia('(prefers-reduced-motion: reduce)'), calm = { get matches() { return still.matches || Boolean(S.lite); } };

// ---------- меню ----------
const menu = $('menu');
let owner = null;
// После выбора пункта кнопка сразу свободна: следующий список может открыться у неё же.
// items: [значок, название, пояснение, действие, выбран, примерка] либо null: черта, строка: заголовок.
let closed = null;
function openMenu(btn, items, after = null) {
  if (owner === btn) return menu.hidePopover();
  owner = btn;
  closed = after;
  menu.replaceChildren(...items.map(i => i === null ? el('hr') : typeof i === 'string' ? el('h4', { text: i }) : el('button', { role: 'menuitem', onmouseenter: () => i[5]?.(), onfocus: () => i[5]?.(), class: i[4] ? 'on' : '', onclick: () => { menu.hidePopover(); owner = null; i[3](); } }, i[0] && (typeof i[0] === 'string' ? icon(i[0], 16) : i[0]), el('span', {}, el('b', { text: i[1] }), i[2] && el('small', { text: i[2] })), i[4] && icon('check', 15))));
  menu.showPopover();
  // Пока готовился список, кнопку могли перерисовать: берём ту, что сейчас на экране.
  const at = btn.isConnected ? btn : [...document.querySelectorAll('.chip.base')].find(c => c.checkVisibility()) || btn;
  const b = at.getBoundingClientRect(), m = menu.getBoundingClientRect();
  menu.style.left = Math.max(8, Math.min(b.left, innerWidth - m.width - 8)) + 'px';
  menu.style.top = (b.top - m.height - 6 > 8 && b.top > innerHeight / 2 ? b.top - m.height - 6 : Math.min(b.bottom + 6, innerHeight - m.height - 8)) + 'px';
  (menu.querySelector('button.on') || menu.querySelector('button'))?.focus();
}
menu.addEventListener('toggle', e => { if (e.newState === 'closed') { closed?.(); closed = null; const b = owner; setTimeout(() => { if (owner === b) owner = null; }, 120); } });
menu.addEventListener('keydown', e => {
  const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
  if (!d) return;
  e.preventDefault();
  const b = [...menu.querySelectorAll('button')];
  b[(b.indexOf(document.activeElement) + d + b.length) % b.length].focus();
});

// ---------- заголовок ----------
const tool = (name, label, f, on) => el('button.tool' + (on ? '.on' : ''), { title: label, 'aria-label': label, onclick: f, ...(on === undefined ? {} : { 'aria-pressed': String(on) }) }, icon(name));
const VIEWS = [['home', 'Главная'], ['chat', 'Только чат'], ['split', 'Чат и код'], ['code', 'Только код']];
$('views').append(...VIEWS.map(([v, t]) => el('button', { role: 'radio', title: t, 'aria-label': t, onclick: () => turn(v) }, icon(v))));
const SERVER = {
  ready: ['BSL готов', 'Сервер проверки кода работает'], busy: ['BSL проверяет', 'Идёт проверка кода'], starting: ['BSL запускается', 'Первый запуск занимает несколько секунд'],
  off: ['BSL спит', 'Сервер запустится при первой проверке. Нажмите, чтобы запустить сейчас'], disabled: ['Проверка выключена', 'Включается в настройках, раздел «Модель»'], none: ['Нет BSL LS', 'Рядом с программой нет папки bsl-language-server'],
};
$('bsl').onclick = () => S.bsl === 'disabled' ? send({ type: 'settings' }) : send({ type: 'bsl' });
// Где помощник работает: с Конфигуратором этого компьютера или сервера, и есть ли связь по RDP.
function modeOf() {
  const links = S.rdp || [], far = S.far, old = links.filter(l => !l[1]).map(l => l[0]);
  const note = old.length ? `\nАгент на ${old.join(', ')} старой версии: базы и файлы сервера недоступны. Скопируйте туда новый ai1c-agent.exe` : '';
  if (far) return far.on ? ['ready', `RDP: ${far.name}`, `Работаю с Конфигуратором на сервере ${far.name}. Связь есть${note}`] : ['none', `RDP: ${far.name}, нет связи`, `Выбран Конфигуратор на сервере ${far.name}, но связи нет. Подключитесь к серверу снова и запустите там агент`];
  const here = 'Работаю с Конфигуратором на этом компьютере';
  if (links.length) return ['ready', `Локально, на связи ${links.length === 1 ? links[0][0] : 'серверов: ' + links.length}`, `${here}. По RDP на связи: ${links.map(l => l[0]).join(', ')}${note}`];
  return S.rdp ? ['off', 'Локально, сервера нет', `${here}. Связь по RDP включена, но сервер не подключён. Подключитесь к нему и запустите там агент`] : ['off', 'Локально', `${here}. Работа с сервером по RDP включается в настройках, раздел «Запуск»`];
}
let linked = 0;
function drawMode() {
  if (own === JOIN && S.rdp?.length > linked) own = null;
  linked = S.rdp?.length || 0;
  const [state, text, title] = modeOf(), b = $('mode');
  b.dataset.state = state;
  b.title = b.ariaLabel = title;
  swap(b, el('i.dot'), icon(S.far ? 'swap' : 'window', 14), el('span', { text }));
}
// ---------- выгрузка конфигурации с сервера ----------
let haul = null, hauling = 0;
async function haulBase() {
  const list = await call('far.bases').catch(() => []);
  const go = (far, name) => call('cfg.start', { far, name }).then(on => on && watchHaul()).catch(e => alarm(e.message));
  openMenu($('mode'), ['Выгрузить конфигурацию с сервера и работать с ней', ...list.flatMap(s => [`База на ${s.name}`, ...(s.bad ? [['warn', 'Базы сервера не прочитаны', s.bad, () => alarm(s.bad)]] : [
    ...s.list.map(([name, place]) => ['data', name, `Закройте её Конфигуратор. ${place}`, () => go(s.id, name)]),
    ['folder', 'Готовая папка с выгрузкой', 'Если Конфигуратор закрывать нельзя: выгрузите в нём сами и выберите папку', () => go(s.id, '')]])])]);
}
async function watchHaul() {
  clearTimeout(hauling);
  const was = haul?.stage;
  haul = await call('cfg.state').catch(() => null);
  if (haul?.stage) { drawHaul(); if (['dump', 'list', 'copy'].includes(haul.stage)) hauling = setTimeout(watchHaul, 1000); else if (was !== haul.stage && haul.stage === 'done') Code.say('Выгрузка с сервера готова, состав берётся из неё'); }
}
function drawHaul() {
  const b = $('haul'), h = haul, name = h && h.name.split('\\').filter(Boolean).at(-1);
  b.hidden = !h?.stage;
  if (b.hidden) return;
  const spent = h.secs < 60 ? `${h.secs} с` : `${Math.floor(h.secs / 60)} мин`, hide = () => { haul = null; drawHaul(); };
  const text = h.stage === 'dump' ? `1С на ${h.server} выгружает «${name}», ${spent}. Если она спросит пароль, введите его в окне на сервере. Большая конфигурация в первый раз занимает десятки минут`
    : h.stage === 'list' ? `Сравниваю выгрузку «${name}» с прошлой, файлов: ${h.done}` : h.stage === 'copy' ? `Забираю выгрузку «${name}»: ${h.done} из ${h.total}`
    : h.stage === 'done' ? `Выгрузка «${name}» готова. Помощник работает с ней, папку можно сменить в настройках, раздел «Конфигурация»` : h.why;
  const over = h.stage === 'done' || h.stage === 'bad';
  swap(b, icon(h.stage === 'bad' ? 'warn' : h.stage === 'done' ? 'check' : 'get', 17), el('span', { text: (h.cut && !over ? 'Связь с сервером прервалась, жду. ' : '') + text }), over ? tool('close', 'Скрыть', hide) : el('button', { onclick: () => call('cfg.stop') }, icon('stop', 15), 'Остановить'));
}

// Вход на сервер остаётся за человеком: помощник только открывает клиент RDP.
const JOIN = 'Войдите на сервер и запустите там ai1c-agent.exe. Помощник подключится сам';
async function join() {
  const w = await call('rdp.ways').catch(() => ({ recent: [] }));
  const go = (how, host = '') => call('rdp.join', { how, host }).then(() => { own = JOIN; drawTop(); }).catch(e => alarm(e.message));
  openMenu($('mode'), ['Подключиться к серверу', w.multi && ['swap', 'MultiRDP', 'Откроется окно со списком ваших серверов', () => go('multi')],
    ...(w.recent.length ? ['Клиент Windows, последние серверы', ...w.recent.map(h => ['window', h, '', () => go('mstsc', h)])] : []),
    ['plus', 'Другой сервер', 'Откроется клиент Windows', () => go('mstsc')]].filter(Boolean));
}
$('mode').onclick = () => {
  const links = S.rdp || [], list = pc => S.hosts.filter(h => h[2] === pc).map(([id, t]) => [pc ? 'swap' : 'window', t || 'Конфигуратор', '', () => send({ type: 'host', id }), id === S.hostId]);
  const lost = S.far && !S.far.on && !links.some(l => l[0] === S.far.name);
  const part = (head, l) => [head, ...(l.length ? l : ['Открытых Конфигураторов нет'])];
  openMenu($('mode'), [...part('Локально, на этом компьютере', list('')),
    ...links.flatMap(([pc, can]) => part(`RDP: ${pc}, связь есть${can ? '' : ', агент старой версии'}`, list(pc))),
    ...(lost ? [`RDP: ${S.far.name}, связи нет`] : []), ...(S.rdp && !links.length && !lost ? ['RDP: сервер не подключён'] : []),
    null, ...(links.some(l => l[1]) ? [['get', 'Выгрузить конфигурацию с сервера', 'Состав объектов, поиск и проверки по всей конфигурации', () => setTimeout(haulBase, 150)]] : []), ...(S.rdp ? [['plug', 'Подключиться к серверу', 'Через MultiRDP или клиент Windows', () => setTimeout(join, 150)]] : []), ['gear', S.rdp ? 'Настройки RDP' : 'Включить работу по RDP', 'Раздел «Запуск»', () => send({ type: 'settings' })]]);
};
$('top').addEventListener('mousedown', e => { if (e.button === 0 && !e.target.closest('button')) send({ type: 'drag' }); });
$('top').addEventListener('dblclick', e => { if (!e.target.closest('button') && !S.screens) send({ type: 'full', on: !S.full }); });

// Главная с карточками отдельно от чата: переписка под ней остаётся как была.
// null: ещё не решили. Помощник открывается с неё, если разговора нет, а код рядом не показан.
let home = null;
const page = () => home ? 'home' : S.view;
function setHome(on) {
  if (home === on) return;
  home = on;
  if (on) Past.hide();
  drawTop();
  drawPage();
  grow();
  stick = true;
  if (on) { $('bottom').hidden = true; scroller.scrollTop = 0; } else toBottom();
}
function turn(v) { setHome(v === 'home'); if (v !== 'home' && v !== S.view) send({ type: 'view', v }); }
// Перейти к разговору, не закрывая открытый код.
function toChat() { if (home && S.view === 'code') send({ type: 'view', v: 'split' }); setHome(false); }
function drawPage() {
  $('hero').hidden = !home;
  $('hello').hidden = home || M.length > 0;
  $('list').hidden = Boolean(home);
}
let own = null; // сообщение самой страницы, живёт до кнопки «Скрыть»
function drawTop() {
  document.body.className = [home ? 'chat home' : S.view, S.dark ? 'dark' : '', S.compact ? 'compact' : '', S.loose ? 'free' : '', S.running ? 'running' : '', S.lite ? 'lite' : ''].join(' ');
  $('bsl').dataset.state = S.bsl;
  $('bsl').querySelector('span').textContent = SERVER[S.bsl][0];
  $('bsl').title = SERVER[S.bsl][1];
  drawMode();
  $('views').dataset.at = page();
  [...$('views').querySelectorAll('button')].forEach((b, i) => b.setAttribute('aria-checked', String(VIEWS[i][0] === page())));
  if (document.body.dataset.accent !== S.accent) { document.body.dataset.accent = S.accent; Code.theme(S.dark); }
  document.body.style.setProperty('--chatf', S.fonts[0] + 'px');
  // С историей прежний разговор не пропадает, без неё это очистка.
  const clear = S.history ? tool('plus', 'Новый чат. Этот останется в истории', Past.fresh) : tool('trash', 'Очистить чат', Past.fresh);
  clear.disabled = S.running || !M.length;
  swap($('tools'),
    S.screens && tool('swap', 'Поменять экраны конфигуратора и помощника местами', () => send({ type: 'swap' })) || '',
    tool(S.free ? 'pin' : 'dock', S.free ? 'Прижать к конфигуратору' : S.screens ? 'Помощник занимает отдельный экран. Нажмите, чтобы сделать обычным окном' : 'Прижато к конфигуратору. Нажмите, чтобы открепить окно', () => send({ type: 'pin', on: S.free }), !S.free),
    clear, tool('clock', 'Прошлые разговоры', Past.toggle, Past.on()),
    !S.screens && tool('compact', 'Свернуть в полоску', () => send({ type: 'compact', on: true })) || '',
    tool(S.dark ? 'sun' : 'moon', S.dark ? 'Светлая тема' : 'Тёмная тема', () => send({ type: 'theme' })),
    tool('gear', 'Настройки', () => send({ type: 'settings' })),
    (S.loose || S.screens || S.full) && tool('minimize', 'Свернуть', () => send({ type: 'minimize' })) || '',
    !S.screens && tool(S.full ? 'restore' : 'maximize', S.full ? 'Вернуть прежний размер' : 'Развернуть на весь экран', () => send({ type: 'full', on: !S.full })) || '',
    tool('close', 'Закрыть помощника', () => send({ type: 'close' })));
  const n = $('notice');
  n.hidden = !S.notice && !own;
  if (!n.hidden) swap(n, icon('warn', 17), el('span', { text: own || S.notice }), tool('close', 'Скрыть', () => { if (own) { own = null; drawTop(); } else send({ type: 'hide' }); }));
  const u = $('update');
  u.hidden = !S.update;
  if (S.update) swap(u, icon('get', 17), el('span', { text: `Готова версия ${S.update}` }), el('button.primary', { title: 'Панель перезапустится. Без нажатия версия поставится, когда вы закроете помощника', disabled: S.running, onclick: () => send({ type: 'update' }) }, icon('get', 15), 'Обновить'));
  const f = $('offer1');
  f.hidden = !S.offer && !S.load;
  if (S.load) swap(f, icon('get', 17), el('span', { text: `Модель ${S.load.name}: ${S.load.text}` }), el('button', { onclick: () => send({ type: 'settings' }) }, icon('info', 15), 'Подробнее'));
  else if (S.offer) swap(f, icon(S.offer.id === 'auto' ? 'play' : S.offer.id === 'far' ? 'swap' : 'spark', 17), el('span', { text: S.offer.text }), el('button', { title: S.offer.id === 'far' ? 'Выбрать можно потом в списке вверху' : 'Включить можно потом в настройках', onclick: () => send({ type: 'offer', id: S.offer.id, yes: false }) }, icon('close', 15), 'Не нужно'), el('button.primary', { onclick: () => send({ type: 'offer', id: S.offer.id, yes: true }) }, icon('check', 15), S.offer.yes));
  swap($('rail'), el('button.big', { title: 'Развернуть помощника', 'aria-label': 'Развернуть помощника', onclick: () => send({ type: 'compact', on: false }) }, logo(34)),
    ...S.actions.map(([name, about], i) => tool(ACT[i], `${name}: ${about}`, () => { send({ type: 'compact', on: false }); act(i); })),
    el('span.grow'), el('i.dot', { 'data-state': S.bsl, title: SERVER[S.bsl][0] }), tool('expand', 'Развернуть', () => send({ type: 'compact', on: false })));
}

// ---------- первый экран ----------
const ACT = ['bulb', 'search', 'wand', 'doc', 'data'];
const EXAMPLES = ['Добавь описание процедур и функций', 'Исправь все ошибки и предупреждения', 'Напиши функцию, которая возвращает остаток товара на складе'];
const TYPED = ['Процедура ОбработкаПроведения(Отказ, Режим)', '\tДвижения.Продажи.Записывать = Истина;', '\tДля Каждого Строка Из Товары Цикл', '\t\tДвижение = Движения.Продажи.Добавить();', '\t\tДвижение.Сумма = Строка.Цена * Строка.Количество;', '\tКонецЦикла;', 'КонецПроцедуры'];
function fill(t) { toChat(); $('input').value = t; grow(); $('input').focus(); }
function hero() {
  const card = (tint, i, t, about, f) => el('button.card', { 'data-tint': tint, onclick: f }, el('span.badge', {}, icon(i, 22)), el('b', { text: t }), el('small', { text: about }));
  $('hero').append(
    el('div.stage', {}, el('pre.typed', { 'aria-hidden': 'true' }), pan(214)),
    el('h1', { text: 'ИИшница 1С' }),
    el('p.slogan', { text: 'Готовим код, пока греется сковородка' }),
    el('p', { text: 'AI-помощник: пишет, проверяет и правит код рядом с конфигуратором' }),
    el('button.primary.launch', { id: 'launch', hidden: true, onclick: () => start1c($('launch')) }, icon('play', 17), 'Запустить конфигуратор 1С'),
    el('div.cards', {},
      card('blue', 'search', 'Анализ кода', 'Ошибки, блокировки, запросы в цикле', () => { toChat(); act(1); }),
      card('amber', 'code', 'Генерация кода', 'Процедуры и запросы по описанию', () => { send({ type: 'intent', v: 'auto' }); fill('Напиши '); }),
      card('blue', 'plus', 'Новый код', 'Редактор с подсказками, дополнением AI и оценкой скорости', () => { setHome(false); send({ type: 'draft' }); }),
      card('green', 'data', 'Запросы', '1С, MS SQL, MySQL, PostgreSQL: разбор, ускорение, перевод', () => { showTab('query'); turn('split'); }),
      card('green', 'shield', 'Проверка BSL LS', 'Весь модуль со списком замечаний', () => take('module')),
      card('coral', 'form', 'Обработки и отчёты', 'Форма, реквизиты, СКД и модули', () => { toChat(); send({ type: 'intent', v: 'processing' }); $('input').focus(); })),
    el('button.enter', { onclick: () => { toChat(); $('input').focus(); } }, icon('chat', 16), 'Перейти в чат'));
  // Пустой чат: только подсказки, без карточек.
  $('hello').append(
    el('p', { text: 'Спросите о коде или опишите, что нужно написать' }),
    el('div.examples', {}, ...EXAMPLES.map(t => el('button', { onclick: () => fill(t) }, icon(['doc', 'wand', 'code'][EXAMPLES.indexOf(t)], 14), t)), el('button', { onclick: () => send({ type: 'samples' }) }, icon('folder', 14), 'Разобрать готовую .epf или .erf')),
    el('div.recent', { id: 'recent', hidden: true }));
  const box = $('hero').querySelector('.typed'), full = TYPED.join('\n');
  // Код печатается два раза и остаётся на месте: страница в покое не тратит процессор.
  let n = 0, left = 2;
  setInterval(() => {
    if (document.hidden || S.compact) return;
    if (!home) { left = 2; return; }
    if (!left) return;
    if (calm.matches) { if (n !== -1) box.replaceChildren(...hl(full)); n = -1; return; }
    if (n > full.length + 60) { n = 0; if (!--left) return box.replaceChildren(...hl(full)); }
    n++;
    if (n <= full.length) box.replaceChildren(...hl(full.slice(0, n)), el('i.type'));
  }, 45);
}

// ---------- текст ответов ----------
const WORDS = new RegExp('^(' + BSLWORDS + ')$', 'i');
function hl(code) {
  const out = [], re = /(\/\/[^\n]*)|("(?:[^"\n]|""|\n\s*\|)*"?)|(^[ \t]*[#&][^\n]*)|([A-Za-zА-Яа-яЁё_][\wА-Яа-яЁё]*)|(\d+(?:\.\d+)?)/gm;
  let at = 0;
  for (const m of code.matchAll(re)) {
    if (m.index > at) out.push(code.slice(at, m.index));
    const kind = m[1] ? 'c' : m[2] ? 's' : m[3] ? 'd' : m[5] ? 's' : WORDS.test(m[4]) && code[m.index - 1] !== '.' ? 'k' : 'n';
    out.push(el('span.' + kind, { text: m[0] }));
    at = m.index + m[0].length;
  }
  out.push(code.slice(at));
  return out;
}
function inline(t) {
  return t.split(/(`[^`]+`|\*\*[^*]+\*\*|\[[^\]\n]+\]\(https?:\/\/[^\s)]+\)|(?<![\wА-Яа-яЁё*])\*(?=[^\s*])[^*\n]*(?<=[^\s*])\*(?![\wА-Яа-яЁё*]))/).filter(Boolean).map(p => {
    const a = p.match(/^\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)$/);
    // Страница никуда не переходит: ссылку открывает обычный браузер, адрес виден в подсказке.
    if (a) return el('a', { href: a[2], title: a[2], text: a[1], onclick: e => { e.preventDefault(); send({ type: 'link', url: a[2] }); } });
    if (/^\*[^*]+\*$/.test(p)) return el('em', { text: p.slice(1, -1) });
    return p.length > 2 && p[0] === '`' && p.at(-1) === '`' ? el('code', { text: p.slice(1, -1) }) : p.startsWith('**') && p.endsWith('**') && p.length > 4 ? el('strong', { text: p.slice(2, -2) }) : p;
  });
}
function codeBlock(lang, code) {
  const copy = el('button.small', { title: 'Копировать', onclick: () => { send({ type: 'copy', text: code }); copy.replaceChildren(icon('check', 15), 'Скопировано'); setTimeout(() => copy.replaceChildren(icon('copy', 15), 'Копировать'), 1400); } }, icon('copy', 15), 'Копировать');
  const bsl = ['', 'bsl', '1c', 'sdbl'].includes(lang), query = /^\s*(выбрать|select|with)\s/i.test(code);
  return el('div.block', {}, el('div.cap', {}, el('span', { text: bsl ? '1С' : lang }), copy,
    el('button.small', { title: query ? 'Открыть в редакторе запросов' : 'Вставить в редактор помощника', onclick: () => query ? Query.open(code) : Code.put(code) }, icon('code', 15), 'В редактор'),
    el('button.small.primary', { title: 'Заменит выделение в модуле или вставит у каретки. Отмена: Ctrl+Z', disabled: S.running, 'data-idle': '', onclick: () => send({ type: 'paste', text: code }) }, icon('insert', 15), 'Вставить')),
    el('pre', {}, ...(bsl ? hl(code) : [code])));
}
const cells = l => l.trim().replace(/^\||(?<!\\)\|$/g, '').split(/(?<!\\)\|/).map(c => c.trim().replace(/\\\|/g, '|'));
const RULE = /^\s*\|?\s*:?-{2,}:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;
function table(head, rule, rows) {
  const side = cells(rule).map(c => c.endsWith(':') ? (c.startsWith(':') ? 'center' : 'right') : ''), wide = cells(head).length;
  const line = (tag, l) => { const c = cells(l); return el('tr', {}, ...Array.from({ length: wide }, (_, i) => el(tag, side[i] ? { style: `text-align:${side[i]}` } : {}, ...inline(c[i] || '')))); };
  return el('div.sheet', {}, el('table', {}, el('thead', {}, line('th', head)), el('tbody', {}, ...rows.map(r => line('td', r)))));
}
function markdown(t) {
  const out = [];
  let list = null, para = [];
  const flush = () => { if (para.length) out.push(el('p', {}, ...para.flatMap((l, i) => [i ? el('br') : null, ...inline(l)]))); para = []; list = null; };
  const lines = t.split('\n');
  for (let i = 0; i < lines.length; i++) {
    const l = lines[i], f = l.match(/^\s*```\s*(\S*)/);
    if (f) {
      flush();
      const body = [];
      while (++i < lines.length && !/^\s*```\s*$/.test(lines[i])) body.push(lines[i]);
      out.push(codeBlock(f[1].toLowerCase(), body.join('\n').trimEnd()));
      continue;
    }
    if (l.includes('|') && RULE.test(lines[i + 1] || '') && lines[i + 1].includes('|')) {
      flush();
      const rule = lines[++i], rows = [];
      while (lines[i + 1]?.includes('|') && lines[i + 1].trim()) rows.push(lines[++i]);
      out.push(table(l, rule, rows));
      continue;
    }
    if (/^\s*([-*_])(\s*\1){2,}\s*$/.test(l)) { flush(); out.push(el('hr')); continue; }
    if (/^\s*>/.test(l)) {
      flush();
      const said = [l];
      while (/^\s*>/.test(lines[i + 1] || '')) said.push(lines[++i]);
      out.push(el('blockquote', {}, ...markdown(said.map(s => s.replace(/^\s*> ?/, '')).join('\n'))));
      continue;
    }
    const h = l.match(/^#{1,6}\s+(.*)/), b = l.match(/^\s*(?:[-*•]|(\d+)[.)])\s+(.*)/);
    if (h) { flush(); out.push(el('h3', {}, ...inline(h[1]))); }
    else if (b) {
      const kind = b[1] ? 'ol' : 'ul';
      if (!list || list.localName !== kind) { flush(); list = el(kind, b[1] ? { start: b[1] } : {}); out.push(list); }
      list.append(el('li', {}, ...inline(b[2])));
    } else if (!l.trim()) flush();
    else if (list && /^\s{2,}/.test(l)) list.lastChild.append(' ', ...inline(l.trim()));
    else { list = null; para.push(l); }
  }
  flush();
  return out;
}

// ---------- сообщения ----------
const deed = (i, label, f) => el('button.tool', { title: label, 'aria-label': label, disabled: S.running, 'data-idle': '', onclick: f }, icon(i, 15));
function copier(text, label) {
  const b = el('button.tool', { title: label, 'aria-label': label, onclick: () => { send({ type: 'copy', text }); b.replaceChildren(icon('check', 15)); setTimeout(() => b.replaceChildren(icon('copy', 15)), 1400); } }, icon('copy', 15));
  return b;
}
// Вопрос заново. Ответы после него заменятся, прежний вариант разговора остаётся в истории.
function again(i, text, btn) {
  if (S.running || !text.trim()) return;
  const later = M.slice(i + 1).some(m => m.kind === 'user'), desk = M[i].again === 'desk';
  const go = () => {
    if (desk && Code.offers()) {
      if (later) return alarm('Сначала примите или отклоните правки в редакторе');
      Code.refuse();
    }
    stick = true;
    send({ type: 'retry', i, text, code: desk && Code.on() ? Code.now() : null });
  };
  if (later && !S.history) openMenu(btn, ['История выключена', ['again', 'Спросить ещё раз', 'Следующие вопросы и ответы пропадут', go]]); else go();
}
function rephrase(i) {
  const art = $('list').children[i], m = M[i], t = el('textarea', { 'aria-label': 'Исправленный вопрос' }), old = [...art.childNodes];
  t.value = m.prompt || m.text;
  const back = () => { art.classList.remove('editing'); art.replaceChildren(...old); };
  const fit = () => { t.style.height = 'auto'; t.style.height = Math.min(t.scrollHeight + 2, 260) + 'px'; };
  const go = el('button.small.primary', { 'data-idle': '', disabled: S.running, onclick: () => { const v = t.value; back(); again(i, v, art); } }, icon('up', 15), 'Отправить');
  t.oninput = fit;
  t.onkeydown = e => {
    if (e.key === 'Escape') { e.stopPropagation(); back(); }
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (!S.running) go.click(); }
  };
  art.classList.add('editing');
  art.replaceChildren(el('div.bubble', {}, t, el('div.row', {}, el('small.grow', { text: M.slice(i + 1).some(x => x.kind === 'user') ? 'Разговор продолжится отсюда' : '' }), el('button.small', { onclick: back }, icon('close', 14), 'Отмена'), go)));
  fit();
  t.focus();
}
const button = (name, text, f, cls = '') => el('button.small' + cls, { onclick: f, disabled: S.running, 'data-idle': '' }, name && icon(name, 15), text);
const DRAW = {
  user: (m, i) => [el('div.bubble', {}, el('span', { text: m.text }), m.attached && el('small', { text: m.attached })),
    el('div.deeds', {}, m.again && deed('again', 'Спросить ещё раз', e => again(i, m.text, e.currentTarget)), m.again && deed('pencil', 'Изменить и отправить', () => rephrase(i)), copier(m.prompt || m.text, 'Копировать вопрос'))],
  bot: m => [...markdown(m.text), el('div.deeds', {}, copier(m.text, 'Копировать ответ целиком'))],
  tool: m => [icon('search', 14), el('span', { text: m.text })],
  check: m => [icon(m.ok ? 'check' : 'warn', 16), el('span', { text: m.text })],
  error: m => [icon('error', 17), el('span', { text: m.text })],
  made: (m, i) => [el('div.object', {}, el('div.name', {}, el('span.badge', { 'data-tint': 'coral' }, icon(m.report ? 'chart' : 'form', 20)), el('div', {}, el('b', { text: m.title }), el('small', { text: m.file || 'Файл не собран' }))),
    el('dl', {}, ...m.rows.flatMap(([a, b]) => [el('dt', { text: a }), el('dd', { text: b })])),
    m.file && el('div.row', {}, button('open', 'Открыть в конфигураторе', () => send({ type: 'openfile', i }), '.primary'), button('folder', 'Показать файл', () => send({ type: 'reveal', i }))),
    el('div.files', {}, ...m.sources.map((s, k) => el('button', { onclick: () => send({ type: 'source', i, k }) }, icon('file', 15), el('span', { text: s })))))],
  sample: (m, i) => [el('div.object', {}, el('div.name', {}, el('span.badge', { 'data-tint': 'blue' }, icon(m.report ? 'chart' : 'form', 20)), el('div', {}, el('b', { text: m.name }), el('small', { text: `${m.report ? 'Внешний отчёт' : 'Внешняя обработка'}, методов: ${m.methods}` }))),
    m.about && el('p', { text: m.about }), ...m.closed.map(c => el('p.bad', { text: c })),
    m.found === null ? el('small', { text: 'Проверяю код' }) : m.found.length ? el('details', { open: m.found.length < 6 }, el('summary', { text: `Замечания проверки: ${m.found.length}` }), el('ul', {}, ...m.found.slice(0, 40).map(t => el('li', { text: t })))) : el('p.good', { text: 'Проверка не нашла ошибок' }),
    el('div.row', {}, button('search', 'Разобрать', () => send({ type: 'study', i }), '.primary')),
    el('div.files', {}, ...m.modules.map((s, k) => el('button', { onclick: () => send({ type: 'source', i, k }) }, icon('file', 15), el('span', { text: s.title }), el('small', { text: `строк: ${s.lines}` })))))],
  review: (m, i) => {
    const wait = m.hunks.filter(h => h.verdict === 'wait').length, yes = m.hunks.filter(h => h.verdict === 'yes').length;
    const go = (name, text, act, h, verdict, cls) => { const b = button(name, text, () => send({ type: 'review', i, act, h: h || 0, verdict: verdict || '' }), cls); b.disabled ||= m.busy; if (m.busy) delete b.dataset.idle; return b; };
    return [el('div.object', {}, el('div.name', {}, el('span.badge', { 'data-tint': 'amber' }, icon('wand', 20)), el('div', {}, el('b', { text: `Правки: ${m.hunks.length}` }), el('small', { text: m.title }))),
      el('div.row', {}, wait > 0 && go('check', wait === m.hunks.length ? 'Принять всё' : 'Принять остальные', 'all', 0, '', '.primary'), (yes > 0 || wait > 0) && go('undo', yes ? 'Вернуть исходный' : 'Отклонить всё', 'undo'), go('window', 'В редакторе', 'window'))),
      ...m.hunks.map((h, k) => el('div.block' + (h.verdict === 'no' ? '.off' : ''), {}, el('div.cap', {}, el('span', { text: `строка ${h.at + 1}` }),
        ...(h.verdict === 'wait' ? [go('', 'Отклонить', 'set', k, 'no'), go('check', 'Принять', 'set', k, 'yes')] : h.verdict === 'yes' ? [el('span.good', { text: 'Принято' }), go('undo', 'Отменить', 'set', k, 'no')] : [el('span', { text: 'Отклонено' }), go('', 'Вернуть', 'set', k, 'wait')])),
        el('pre', {}, ...h.old.map(l => el('div.del', {}, ...hl(l || ' '))), ...h.new.map(l => el('div.ins', {}, ...hl(l || ' '))))))];
  },
};
const scroller = $('scroll');
let stick = true;
scroller.addEventListener('scroll', () => { if (home) return; stick = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40; $('bottom').hidden = stick || !M.length; });
const toBottom = () => { if (!home && stick && M.length) scroller.scrollTop = scroller.scrollHeight; };
new ResizeObserver(toBottom).observe($('list'));
$('bottom').append(icon('down'));
$('bottom').onclick = () => { stick = true; scroller.scrollTo({ top: scroller.scrollHeight, behavior: calm.matches ? 'auto' : 'smooth' }); };
// Заданные вопросы: стрелка вверх в пустом поле возвращает их по одному.
const asked = [];
let recalled = -1;
function recall(d) {
  const t = $('input'), at = recalled < 0 ? asked.length : recalled;
  if (t.value && t.value !== asked[recalled]) return false;
  const next = at + d;
  if (next < 0 || recalled < 0 && d > 0) return false;
  recalled = next < asked.length ? next : -1;
  t.value = asked[recalled] ?? '';
  grow();
  t.setSelectionRange(t.value.length, t.value.length);
  return true;
}
function drawMessages(m) {
  M.length = m.len;
  const list = $('list');
  while (list.children.length > m.len) list.lastChild.remove();
  for (const [i, v] of m.set) {
    const fresh = !list.children[i], open = fresh ? undefined : list.children[i].querySelector('details')?.open;
    // Новый вопрос показываем, даже если чат был прокручен вверх.
    if (fresh && v.kind === 'user') { stick = true; home = false; }
    M[i] = v;
    if (v.kind === 'user' && !v.prompt && asked.at(-1) !== v.text) asked.push(v.text);
    const n = el('article.' + v.kind + (fresh ? '.new' : ''), {}, ...DRAW[v.kind](v, i));
    if (v.kind === 'check') n.classList.add(v.ok ? 'good' : 'bad');
    // Список, который развернули или свернули сами, таким и остаётся.
    if (open !== undefined) n.querySelector('details')?.toggleAttribute('open', open);
    if (fresh) list.append(n); else list.children[i].replaceWith(n);
  }
  drawPage();
  Past.recent();
  toBottom();
}

// ---------- поле ввода ----------
const INTENTS = {
  auto: ['wand', 'Авто', 'Сам решит: ответить или править код'], ask: ['chat', 'Вопрос', 'Только ответ, код не меняется'], edit: ['code', 'Правка', 'Точечные изменения в коде'],
  processing: ['form', 'Обработка', 'Новая обработка с формой'], report: ['chart', 'Отчёт', 'Новый отчёт на СКД'], sample: ['search', 'Разбор', ''],
};
function hint() {
  const v = S.intent.v;
  if (v === 'processing') return S.intent.name ? 'Что изменить в обработке?' : 'Что делает обработка, какие поля и кнопки на форме';
  if (v === 'report') return S.intent.name ? 'Что изменить в отчёте?' : 'Какие данные, из каких регистров или документов, группировки и отборы';
  if (v === 'sample') return 'Спросите об этой обработке';
  if (v === 'edit') return 'Что изменить в коде?';
  return Code.on() && useCode ? 'Спросите о коде или попросите его изменить, / для команд' : 'Спросите о коде или опишите, что написать, / для команд';
}
const usesCode = () => Code.on() && useCode && !['processing', 'report', 'sample'].includes(S.intent.v);
const codeNow = () => usesCode() ? Code.now() : null;
function act(i) { if (!S.running) send({ type: 'action', i, code: Code.on() && S.view !== 'chat' ? Code.now() : null }); }
function take(what, open = true) { send({ type: 'grab', what, open }); }

function drawContext() {
  const chip = (i, text, off, label) => el('span.tag', {}, icon(i, 14), el('span', { text }), el('button', { title: label, 'aria-label': label, onclick: off }, icon('close', 12)));
  const list = [];
  if (['processing', 'report', 'sample'].includes(S.intent.v)) list.push(chip(INTENTS[S.intent.v][0], S.intent.name ? `${S.intent.v === 'sample' ? 'Разбор' : 'Правка'}: ${S.intent.name}` : S.intent.v === 'report' ? 'Новый отчёт на СКД' : 'Новая обработка', () => send({ type: 'intent', v: 'auto' }), 'Вернуться к вопросам о коде'));
  S.attached.forEach((a, i) => list.push(chip('file', `${a.title}, строк: ${a.lines}`, () => send({ type: 'detach', i }), 'Убрать')));
  let size = S.attached.reduce((n, a) => n + a.chars, 0);
  if (usesCode()) {
    const c = Code.now(), part = c.to > c.from;
    size += part ? c.text.split('\n').slice(c.from, c.to).join('\n').length : c.text.length;
    list.push(chip('code', part ? `выделено строк: ${c.to - c.from}` : `${Code.title()}, строк: ${c.text.replace(/\n$/, '').split('\n').length}`, () => { useCode = false; drawContext(); }, 'Не показывать код модели'));
  } else if (Code.on() && !useCode) list.push(el('button.tag.add', { onclick: () => { useCode = true; drawContext(); } }, icon('code', 14), 'Добавить код из редактора'));
  swap($('context'), ...list);
  $('size').textContent = size ? `${nf.format(size)} зн.` : '';
  $('size').title = S.local && size > S.limit ? 'Модель увидит подходящие к вопросу методы и список остальных' : 'Сколько кода увидит модель';
  $('size').classList.toggle('big', Boolean(S.local && size > S.limit));
  $('input').placeholder = hint();
}
// Действия, которым не хватило ширины, уходят под кнопку «Ещё».
function fold() {
  const all = [...$('quick').children], more = all.pop();
  if (!more || !$('quick').clientWidth) return;
  for (const b of all) b.hidden = false;
  more.hidden = true;
  // Ряд не заходит дальше поля ввода под ним.
  const edge = $('composer').getBoundingClientRect().right;
  const fits = () => [...$('quick').children].findLast(b => !b.hidden).getBoundingClientRect().right <= edge - 4;
  if (fits()) return;
  more.hidden = false;
  while (all.length && !fits()) all.pop().hidden = true;
}
new ResizeObserver(fold).observe($('quick'));
function drawComposer() {
  const it = INTENTS[S.intent.v];
  swap($('intent'), icon(it[0], 15), el('span', { text: it[1] }), icon('down', 13));
  $('intent').title = it[2];
  swap($('model'), el('span', { text: S.model }), icon('down', 13));
  $('model').title = S.server ? `Код отправляется на сервер модели: ${S.server}` : S.local ? 'Модель на этом компьютере, код никуда не отправляется' : 'Код отправляется в Claude API';
  const start = S.host === null && S.launch;
  $('host').classList.toggle('start', start);
  if (start) swap($('host'), icon('play', 14), el('span', { text: 'Запустить конфигуратор' }));
  else swap($('host'), el('i.dot', { 'data-state': S.host === null || S.far && !S.far.on ? 'off' : 'ready' }), el('span', { text: S.host === null ? 'Жду конфигуратор' : S.host || 'Конфигуратор' }), icon('down', 13));
  $('host').title = start ? 'Выбрать базу и открыть её в конфигураторе' : S.host === null ? 'Откройте базу в режиме конфигуратора' : `Конфигуратор ${S.platform || ''}: ${S.host}`;
  $('launch').hidden = $('start2').hidden = !start;
  $('take2').hidden = S.host === null;
  $('get').disabled = $('getmore').disabled = S.host === null;
  $('intent').disabled = $('model').disabled = S.running;
  swap($('send'), icon(S.running ? 'stop' : 'up'));
  $('send').title = S.running ? 'Остановить' : 'Отправить (Enter)';
  $('send').setAttribute('aria-label', $('send').title);
  document.querySelectorAll('#list [data-idle]').forEach(b => { b.disabled = S.running; });
  const names = S.actions.map(([name, about], i) => el('button', { title: about, disabled: S.running, onclick: () => act(i) }, icon(ACT[i], 14), name));
  swap($('quick'), ...names, el('button', { title: 'Загрузить внешнюю обработку или отчёт и разобрать код', disabled: S.running || S.loading > 0, onclick: () => send({ type: 'samples' }) }, icon('folder', 14), 'Разобрать .epf'),
    el('button', { id: 'more1', title: 'Остальные действия', 'aria-label': 'Остальные действия', disabled: S.running, onclick: () => openMenu($('more1'), [...$('quick').children].filter(b => b.hidden).map(b => [b.icon, b.textContent, b.title, () => b.click()])) }, 'Ещё', icon('down', 12)));
  [...ACT.slice(0, names.length), 'folder'].forEach((n, i) => { $('quick').children[i].icon = n; });
  fold();
  drawContext();
  work();
}
function work() {
  if (!S.running) started = 0; else if (!started) started = Date.now();
  $('work').hidden = !S.running && !S.loading;
  $('work').querySelector('.what').textContent = S.running ? S.status : '1С раскладывает обработку на модули';
  const n = started ? Math.floor((Date.now() - started) / 1000) : 0;
  $('work').querySelector('.time').textContent = n > 2 ? (n < 60 ? `${n} с` : `${Math.floor(n / 60)} мин ${n % 60} с`) : '';
  Code.work(S.running ? $('work').querySelector('.what').textContent + ($('work').querySelector('.time').textContent && ', ' + $('work').querySelector('.time').textContent) : '');
}
setInterval(() => { if (S.running) work(); }, 1000);
// Высота поля: сама растёт по тексту, пока её не выбрали мышью.
let high = +localStorage.getItem('input') || 0;
{
  const bar = el('div.lift', { role: 'separator', tabindex: '0', 'aria-orientation': 'horizontal', 'aria-label': 'Высота поля ввода', title: 'Потяните вверх, чтобы увеличить поле. Двойной щелчок вернёт размер' });
  const to = px => { high = px && Math.round(Math.max(54, px)); high ? localStorage.setItem('input', high) : localStorage.removeItem('input'); grow(); };
  let from = 0;
  $('composer').prepend(bar);
  bar.onpointerdown = e => { bar.setPointerCapture(e.pointerId); from = $('input').offsetHeight + e.clientY; e.preventDefault(); };
  bar.onpointermove = e => { if (bar.hasPointerCapture(e.pointerId)) to(Math.min(from - e.clientY, space())); };
  bar.ondblclick = () => to(0);
  bar.onkeydown = e => { const d = { ArrowUp: 30, ArrowDown: -30 }[e.key]; if (d) { e.preventDefault(); to(Math.min($('input').offsetHeight + d, space())); } };
  addEventListener('resize', () => grow());
}
// Больше этого поле не займёт: кнопки под ним должны остаться видны.
function space() { return Math.max(54, $('chat').clientHeight - ($('composer').offsetHeight - $('input').offsetHeight) - $('quick').offsetHeight - 60); }
function grow() { const t = $('input'); t.style.height = 'auto'; t.style.height = (high ? Math.min(high, space()) : Math.min(t.scrollHeight, 200)) + 'px'; $('composer').classList.toggle('full', t.value.trim() !== ''); }
function submit() {
  if (S.running) return send({ type: 'stop' });
  const text = $('input').value.trim();
  if (!text || Slash.run(text)) return;
  if (Code.offers() && usesCode()) return Code.say('Сначала примите или отклоните прошлые правки', true);
  send({ type: 'send', text, code: codeNow() });
}
$('composer').addEventListener('submit', e => { e.preventDefault(); submit(); });
// Щелчок по полю или набор: разговор начался, карточки больше не нужны. Сам фокус при запуске ничего не значит.
$('input').addEventListener('pointerdown', toChat);
$('input').addEventListener('input', () => { toChat(); grow(); Slash.typed(); });
$('input').addEventListener('keydown', e => {
  if (Slash.key(e)) return;
  if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) { e.preventDefault(); if (!S.running) submit(); }
  if (e.key === 'Escape' && S.running) send({ type: 'stop' });
  // Внутри длинного вопроса стрелки двигают каретку как обычно.
  const t = e.target, d = { ArrowUp: -1, ArrowDown: 1 }[e.key];
  if (d && !e.shiftKey && !e.ctrlKey && !e.altKey && (d < 0 ? !t.value.slice(0, t.selectionStart).includes('\n') : !t.value.slice(t.selectionEnd).includes('\n')) && recall(d)) e.preventDefault();
});
$('get').append(icon('get', 16), 'Получить код');
$('get').title = 'Открыть модуль целиком в редакторе';
$('get').onclick = () => take('module');
$('getmore').append(icon('down', 14));
$('getmore').onclick = () => openMenu($('getmore'), [
  ['file', 'Модуль целиком', 'Откроется в редакторе', () => take('module')], ['code', 'Метод или выделение', 'Метод под кареткой, если ничего не выделено', () => take('auto')], null,
  ['insert', 'Приложить выделение к вопросу', 'Без редактора', () => take('selection', false)], ['insert', 'Приложить модуль к вопросу', 'Без редактора', () => take('module', false)]]);
$('intent').onclick = () => openMenu($('intent'), ['auto', 'ask', 'edit', null, 'processing', 'report'].map(k => k && [INTENTS[k][0], INTENTS[k][1], INTENTS[k][2], () => send({ type: 'intent', v: k }), S.intent.v === k]));
$('model').onclick = () => openMenu($('model'), [...S.models.map(([id, name]) => [null, name, '', () => send({ type: 'model', name: id }), id === S.modelId]), ...(S.models.length ? [null] : []), ['gear', 'Настроить модели', '', () => send({ type: 'settings' })]]);
let wantHosts = false;
// Базы из списка 1С. Последняя открытая стоит первой.
// open: окна 1С, в которых базы уже открыты. far: базы на серверах, с которыми есть связь по RDP.
async function pickBase(btn, note, act, extra = [], open = null, far = null) {
  if (owner === btn) return menu.hidePopover();
  const last = localStorage.getItem('base'), [list, shown, away] = await Promise.all([call('bases').catch(() => []), open ? call('con.windows').catch(() => []) : [], far ? call('far.bases').catch(() => []) : []]), busy = new Set(shown.map(w => w[2]));
  list.sort((a, b) => (b[0] === last) - (a[0] === last));
  const go = name => { localStorage.setItem('base', name); act(name); };
  // Работаем с Конфигуратором сервера: его базы показываем первыми.
  const there = away.flatMap(s => { const taken = new Set((s.windows || []).map(w => w[2])); return [`На сервере ${s.name}`, ...(s.bad ? [['warn', 'Базы сервера не прочитаны', s.bad, () => alarm(s.bad)]] : [
    ...s.windows.map(([id, title, name, pid]) => ['window', name || title, name && title !== name ? `Открыта на сервере: ${title}` : 'Открыта на сервере', () => far(s.id, name || title, id, pid)]),
    ...s.list.filter(b => !taken.has(b[0])).map(([name, place]) => ['data', name, place, () => far(s.id, name)]),
    ['folder', 'Папка файловой базы на сервере', 'Окно выбора откроется на сервере', async () => { Code.say(`Выберите папку в окне на сервере ${s.name}`); const p = await call('far.folder', { far: s.id }).catch(e => alarm(e.message)); if (p) far(s.id, p); }]])]; });
  const first = there.length && S.far;
  openMenu(btn, [note, ...(first ? there : []), there.length ? 'На этом компьютере' : false, ...shown.map(([id, title, name]) => ['window', name || title, name && title !== name ? `Открыта в 1С: ${title}` : 'Открыта в 1С', () => { if (name) localStorage.setItem('base', name); open(id, name || title); }]), shown.length ? null : false, ...list.filter(b => !busy.has(b[0])).map(([name, place]) => ['data', name, place, () => go(name)]), list.length ? null : 'Список баз 1С пуст', ...extra, ['folder', 'Папка файловой базы', 'Если базы нет в списке', async () => { const p = await call('folder'); if (p) go(p); }], ...(first ? [] : there)].filter(i => i !== false));
}
const start1c = btn => pickBase(btn, 'Открыть в конфигураторе', name => call('launch', { name }).catch(e => alarm(e.message)), [['window', 'Окно запуска 1С', 'Обычный список баз', () => call('launch', { name: '' }).catch(e => alarm(e.message))]]);
const alarm = t => { trouble(t); own = t; drawTop(); };
$('host').onclick = () => { if (S.host === null && S.launch && !S.hosts.length) return start1c($('host')); if (owner === $('host')) return menu.hidePopover(); wantHosts = true; send({ type: 'hosts' }); setTimeout(showHosts, 250); };
function showHosts() {
  if (!wantHosts) return;
  wantHosts = false;
  const more = S.launch ? [null, ['play', 'Открыть другую базу', 'Запустит ещё один конфигуратор', () => setTimeout(() => start1c($('host')), 150)]] : [];
  openMenu($('host'), S.hosts.length ? S.hosts.map(([id, t, pc]) => [pc ? 'swap' : 'window', t || 'Конфигуратор', pc ? `На сервере ${pc}` : '', () => send({ type: 'host', id }), id === S.hostId]).concat(more) : [[null, 'Открытых конфигураторов нет', 'Запустите 1С в режиме конфигуратора', () => {}]]);
}

// ---------- ширина чата рядом с кодом ----------
const share = () => Number(localStorage.getItem('share')) || 0.42;
const setShare = v => { v = Math.max(0.25, Math.min(0.7, v)); localStorage.setItem('share', v); document.body.style.setProperty('--chat', v * 100 + '%'); };
setShare(share());
$('splitter').addEventListener('pointerdown', e => { $('splitter').setPointerCapture(e.pointerId); e.preventDefault(); });
$('splitter').addEventListener('pointermove', e => { if ($('splitter').hasPointerCapture(e.pointerId)) setShare(e.clientX / innerWidth); });
$('splitter').addEventListener('keydown', e => { const d = { ArrowLeft: -0.03, ArrowRight: 0.03 }[e.key]; if (d) setShare(share() + d); });

// ---------- сообщения программы ----------
const on = {
  state(m) {
    const theme = S.dark !== m.dark, busy = S.running !== m.running, font = S.fonts?.[1] !== m.fonts[1], lite = Boolean(S.lite) !== Boolean(m.lite);
    // Программа сама показала код, например открыла модуль, или сменила занятие: главная уступает место.
    if (home === null) home = m.view === 'chat' && !M.length; else if (m.view !== S.view || m.intent.v !== S.intent.v) home = false;
    S = m;
    drawTop();
    drawPage();
    drawComposer();
    if (lite) Code.lite();
    if (theme) Code.theme(m.dark);
    if (font) Code.fonts();
    Tour.offer();
    Past.recent();
    if (busy) { Code.refresh(); Query.refresh(); }
  },
  msgs(m) { drawMessages(m); drawTop(); },
  sent() { recalled = -1; $('input').value = ''; $('ask').value = ''; grow(); },
  // Alt+Q и всё, после чего программа ждёт вопроса.
  focus() { toChat(); (S.view === 'code' ? $('ask') : $('input')).focus(); },
  reply: m => replied(m), draft() { setHome(false); useCode = true; Code.draft(); drawContext(); },
  help(m) { Syntax.state(m); Code.repaint(); },
  open(m) { setHome(false); useCode = true; Code.open(m); drawContext(); },
  names(m) { Code.names(m); Meta.reset(); }, markers: m => Code.markers(m), lock: () => Code.lock(), place: m => Code.place(m), answer: m => Code.answer(m), saved: m => Code.saved(m),
};
$('themes').append(icon('palette', 17));
$('themes').onclick = () => Theme.menu($('themes'));
showTab('code');
$('find').append(icon('keys', 17));
$('find').onclick = Palette.show;
window.fromHost = m => on[m.type](m);
hero();
grow();
send({ type: 'ready' });
