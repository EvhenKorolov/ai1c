// Для чего пишут код: внешняя обработка, объект конфигурации, их формы. Подсказки берут отсюда реквизиты.
'use strict';
const Near = (() => {
  // «Документ Заказ: Модуль объекта» уже говорит, чей это код.
  const OWN = /^(Справочник|Документ|Перечисление|План[А-Яа-я]+|БизнесПроцесс|Задача|Регистр[А-Яа-я]+|Отч[её]т|Обработка|Константа|ЖурналДокументов|Общий модуль|Внешн[а-я]+ [а-яё]+)\s/;
  const none = { title: '', file: '' };
  const read = k => { try { return JSON.parse(localStorage.getItem(k)); } catch { return null; } };
  // Раньше здесь лежала просто строка.
  const main = () => { const s = localStorage.getItem('draftctx'); if (!s) return null; const v = read('draftctx'); return v?.title ? v : { title: s, file: '' }; };
  let tab = null, about = null, asked = 0, busy = false, wait = 0, told = {}, base = false;
  const chosen = () => !tab ? null : tab.draft && !tab.extra ? main() : tab.near || null;
  function now() {
    const c = chosen();
    if (c) return c;
    return tab && !tab.draft ? { title: tab.title, file: '' } : none;
  }
  const kindName = o => ({ ВнешняяОбработка: 'Внешняя обработка', ВнешнийОтчет: 'Внешний отчёт' }[o.kind] || o.kind) + ' ' + o.name;
  const head = t => t.split(': ')[0], part = t => t.split(': ').slice(1).join(': ');
  const tell = () => send({ type: 'near', ...now() });
  function put(c) {
    if (!tab) return;
    if (tab.draft && !tab.extra) { if (c) localStorage.setItem('draftctx', JSON.stringify(c)); else localStorage.removeItem('draftctx'); } else {
      tab.near = c;
      // Модули из конфигуратора приходят без имени, для них выбор живёт до закрытия вкладки.
      if (tab.title !== 'модуль') { const all = read('nearby') || {}; delete all[tab.title]; if (c) all[tab.title] = c; localStorage.setItem('nearby', JSON.stringify(Object.fromEntries(Object.entries(all).slice(-40)))); }
    }
    told = {};
    again();
  }
  // Контекст или состав объекта изменился: подсказки и проверка должны это увидеть.
  async function again() {
    tell();
    Code.recheck();
    await load();
    live();
  }
  async function load() {
    const n = ++asked, c = now();
    const v = c.title || c.file ? await call('near', c).catch(() => null) : null;
    if (n !== asked) return;
    about = v;
    draw();
  }
  function draw() {
    const b = $('near'), c = chosen();
    b.hidden = !tab || !c && !tab.draft && OWN.test(tab.title);
    const lost = c && about && !about.found;
    b.replaceChildren(icon(busy ? 'clock' : lost ? 'warn' : 'tree', 14), el('span', { text: busy ? 'Читаю состав' : c ? head(c.title).replace(/^Внешн\S+ \S+ /, '') + (part(c.title) ? `, ${part(c.title).toLowerCase().replace(/^форма (.*)/, (_, n) => 'форма ' + part(c.title).slice(6))}` : '') : 'Контекст' }));
    b.classList.toggle('on', Boolean(c));
    b.title = lost ? `${c.title}: состав не найден. Выберите объект ещё раз` : c ? [c.title, about?.found && `Реквизитов: ${about.attrs}, табличных частей: ${about.sections.length}, форм: ${about.forms.length}`, about?.unknown > 0 && `Тип не определён у ${about.unknown}: нужна свежая выгрузка конфигурации`, about?.file, about?.live && 'Состав прочитан из подключённой базы', told.unapplied && 'В конфигураторе есть изменения, которых ещё нет в базе: обновите её (F7) или выгрузку', told.old && 'База обновлена после подключения: откройте её заново'].filter(Boolean).join('\n') : 'Для какой обработки, отчёта или объекта этот код. Подсказки покажут их реквизиты';
  }
  // Файл сохранили в конфигураторе: перечитываем сразу. Чтение запускает 1С и занимает несколько секунд.
  async function fresh() {
    const c = chosen();
    if (!c?.file || busy || document.hidden || Date.now() < wait) return;
    const t = setTimeout(() => { busy = true; draw(); }, 400);
    try {
      if (await call('outer.fresh', { file: c.file })) { clearTimeout(t); busy = false; Code.say('Файл сохранён в конфигураторе, состав перечитан'); await again(); }
    } catch (e) { wait = Date.now() + 60000; Code.say('Состав не перечитан: ' + e.message, true); }
    clearTimeout(t);
    if (busy) { busy = false; draw(); }
  }
  // Состав объектов конфигурации знает подключённая база.
  async function live() {
    if (!tab || !Base.on() || Base.working() || Runner.busy() || live.now) return;
    live.now = true;
    const v = await call('live', { title: now().title, text: Code.now().text }).catch(() => null);
    live.now = false;
    if (!v) return;
    const news = [];
    if (v.new.length) { news.push('Состав обновлён из базы: ' + v.new.join(', ')); Code.recheck(); load(); }
    if (v.unapplied && !told.unapplied) news.push('В конфигураторе есть изменения, которых ещё нет в базе. Закройте окно 1С с этой базой, обновите её (F7) и подключите снова, или обновите выгрузку');
    if (v.old && !told.old) news.push('База обновлена после подключения. Откройте её заново через кнопку «Контекст», и новый состав появится');
    if (v.alien && !told.alien) news.push(Base.server1() ? `Состав берётся из базы «${v.alien}» на сервере: выгрузка на этом компьютере от другой конфигурации` : `Подключена база «${v.alien}», а выгрузка от другой конфигурации: состав берётся из выгрузки`);
    if (news.length) Code.say(news.join('. '));
    told = v;
    draw();
  }
  async function outer(far, pc) {
    busy = true;
    draw();
    let id = null;
    if (far) Code.say(`Выберите файл в окне на сервере ${pc}. Потом помощник прочитает его состав, в первый раз это до минуты`);
    try { id = await call(far ? 'outer.far' : 'outer.open', { far }); } catch (e) { Code.say(e.message, true); }
    busy = false;
    draw();
    if (id) { const o = (await call('outer.list').catch(() => [])).find(o => o.id === id); if (o) put({ title: kindName(o), file: id }); }
  }
  const object = () => Palette.pick('Справочник, документ, обработка или другой объект конфигурации', (k, name) => put({ title: `${k} ${name}`, file: '' }));
  async function menu() {
    const c = chosen(), [list, servers] = await Promise.all([call('outer.list').catch(() => []), call('far.servers').catch(() => [])]), items = [];
    const there = servers.map(([id, pc]) => ['swap', 'Обработка или отчёт с сервера', `Файл .epf или .erf на ${pc}`, () => outer(id, pc)]), here = ['folder', servers.length ? 'Обработка или отчёт с этого компьютера' : 'Внешняя обработка или отчёт', 'Файл .epf или .erf', () => outer()];
    if (c && about?.found) {
      const p = part(c.title), at = t => () => put({ title: head(c.title) + (t && ': ' + t), file: c.file }), set = about.kind.startsWith('Регистр') ? 'Модуль набора записей' : 'Модуль объекта';
      items.push(kindName(about), ['spark', 'Определить по коду', 'Модуль объекта или формы', at(''), !p], ['code', set, 'Реквизиты без «Объект.»', at(set), p === set], ...about.forms.slice(0, 14).map(f => ['form', `Форма ${f}`, '', at(`Форма ${f}`), p === `Форма ${f}`]));
    }
    items.push('Выбрать', ...(S.far ? [...there, here] : [here, ...there]), ['tree', 'Объект конфигурации', 'Справочник, документ, отчёт, обработка', () => setTimeout(object, 60)]);
    const others = list.filter(o => o.id !== c?.file).slice(0, 6);
    if (others.length) items.push('Недавние', ...others.map(o => ['doc', o.name, o.file, () => put({ title: kindName(o), file: o.id })]));
    if (c && about?.found) items.push(['form', Fill.opens() ? 'Открыть форму в базе' : 'Взять значения с формы', 'Введённое увидите при наведении на реквизит', () => Fill.start()]);
    if (told.old) items.push(['again', 'Открыть базу заново', 'Чтобы увидеть новый состав', () => Base.again()]);
    if (c) items.push(null, ['close', 'Без контекста', '', () => put(null)], c.file && ['trash', 'Убрать из недавних', 'Сам файл останется', () => call('outer.remove', { file: c.file }).then(() => put(null), e => Code.say(e.message, true))]);
    openMenu($('near'), items.filter(i => i !== undefined && i !== '' && i !== false));
  }
  $('near').onclick = menu;
  setInterval(() => { if (!document.hidden) fresh(); }, 3000);
  addEventListener('focus', () => { fresh(); live(); });
  Base.heard(() => { const on = Base.on(); if (on && !base) live(); base = on; });
  // Пока помощник сам пишет файл, перечитывать его не нужно.
  async function work(f) {
    if (busy) throw new Error('Состав обработки ещё читается. Повторите через несколько секунд');
    busy = true;
    draw();
    try { return await f(); } finally { busy = false; await again(); }
  }
  return {
    now, put, work,
    // Открыли другую вкладку.
    front(t) {
      tab = t;
      about = null;
      told = {};
      if (t && !t.near && !(t.draft && !t.extra) && t.title !== 'модуль') t.near = (read('nearby') || {})[t.title] || null;
      draw();
      if (t) { tell(); load(); live(); }
    },
  };
})();
