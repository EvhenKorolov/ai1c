// Палитра: любое действие, метод открытого кода или объект конфигурации по Ctrl+Shift+P. И первое знакомство с панелью.
'use strict';
const Palette = (() => {
  let box, input, list, rows = [], at = 0, count = 0, timer, back, wanted = null, whole = false;
  const right = f => () => { setHome(false); if (S.view === 'chat') send({ type: 'view', v: 'split' }); f(); };
  const actions = () => [
    ...S.actions.map(([n, about], i) => [ACT[i], n, about, () => act(i), S.running]),
    ['plus', 'Новый код', 'Чистый лист в редакторе', () => send({ type: 'draft' })],
    ['search', 'Получить модуль из конфигуратора', 'Открыть его в редакторе', () => take('module'), S.running],
    ['plus', 'Новый чат', '', Past.fresh, S.running],
    ['clock', 'Прошлые разговоры', 'Найти и продолжить', Past.show],
    ['search', 'Найти в коде конфигурации', 'Текст во всех модулях выгрузки', right(() => showTab('find'))],
    ['search', 'Найти метод по смыслу', 'Опишите словами, что делает код', () => Finder.near('')],
    ...Craft.list().map(([i, n, about, go]) => [i, n, about, right(() => setTimeout(go, 60))]),
    ...Code.shown() ? [['clock', 'История версий', 'Вернуть код целиком или один метод', right(() => Keep.start())], ['list', 'Задача по шагам', 'План и отдельная правка на каждый шаг', right(() => Code.panel('task'))], ['pencil', 'Список изменений', 'Все правки, замечания, описание доработки', right(() => Code.panel('edits'))], ['split', 'Второе окно кода', 'Другой модуль, вкладка или метод рядом', right(() => setTimeout(() => Twin.menu($('codetools')), 60))]] : [],
    ['eye', 'Что ушло модели', 'Журнал запросов и запреты', () => Sent.start()],
    ['shield', 'Проверить всю выгрузку', 'Ошибки, опасные и медленные места, забытые методы', right(Audit.run)],
    ...TABS.map(([id, n, i]) => [i, `Вкладка «${n}»`, '', right(() => showTab(id))]),
    ...[['home', 'Главная'], ['chat', 'Показать чат'], ['split', 'Показать чат и код'], ['code', 'Показать код']].map(([v, n]) => [v, n, '', () => turn(v), page() === v]),
    ['form', 'Создать обработку', 'По описанию', () => { send({ type: 'intent', v: 'processing' }); $('input').focus(); }, S.running],
    ['chart', 'Создать отчёт', 'По описанию', () => { send({ type: 'intent', v: 'report' }); $('input').focus(); }, S.running],
    ['folder', 'Разобрать готовую .epf или .erf', '', () => send({ type: 'samples' }), S.running],
    [S.dark ? 'sun' : 'moon', S.dark ? 'Светлая тема' : 'Тёмная тема', '', () => send({ type: 'theme' })],
    ['palette', 'Тема редактора и окна', 'Светлые и тёмные', right(() => setTimeout(() => $('themes').click(), 60))],
    ...S.monitors ? [['screens', S.screens ? 'Вернуть помощника к конфигуратору' : 'Два экрана', S.screens ? 'Снова на одном экране' : 'Конфигуратор на одном мониторе, помощник на другом', () => send({ type: 'screens' })]] : [],
    ...S.screens ? [['swap', 'Поменять экраны местами', 'Конфигуратор и помощник', () => send({ type: 'swap' })]] : [['compact', 'Свернуть в полоску', '', () => send({ type: 'compact', on: true })]],
    ['gear', 'Настройки', 'Модель, правила команды, вид', () => send({ type: 'settings' })],
    ['bulb', 'Знакомство с помощником', 'Показать подсказки ещё раз', Tour.show],
  ].filter(a => !a[4]);
  // Все слова запроса есть в строке. Начало имени важнее середины.
  const rank = (q, name, about = '') => {
    const n = name.toLowerCase(), all = n + ' ' + about.toLowerCase();
    return !q ? 1 : !q.split(/\s+/).every(w => all.includes(w)) ? 0 : n.startsWith(q) ? 4 : n.includes(q) ? 3 : 2;
  };
  const best = (q, a, max) => a.map(x => [rank(q, x[1], x[2]), x]).filter(x => x[0]).sort((a, b) => b[0] - a[0]).slice(0, max).map(x => x[1]);
  function draw(groups) {
    rows = [];
    list.replaceChildren(...groups.filter(g => g[1].length).flatMap(([name, items]) => [el('h4', { text: name }), ...items.map(a => {
      const n = rows.length;
      rows.push(a);
      return el('button', { id: 'pal' + n, role: 'option', tabindex: '-1', onclick: () => run(n), onpointermove: () => at !== n && mark(n) }, icon(a[0], 17), el('b', { text: a[1] }), a[2] && el('small', { text: a[2] }));
    })]));
    if (!rows.length) list.replaceChildren(el('p', { text: 'Ничего не найдено' }));
    mark(0);
  }
  function mark(n) {
    if (!rows.length) return input.removeAttribute('aria-activedescendant');
    at = (n + rows.length) % rows.length;
    list.querySelector('[aria-selected=true]')?.setAttribute('aria-selected', 'false');
    const b = $('pal' + at);
    b.setAttribute('aria-selected', 'true');
    b.scrollIntoView({ block: 'nearest' });
    input.setAttribute('aria-activedescendant', b.id);
  }
  function run(n) { const a = rows[n]; if (!a) return; hide(); a[3](); }
  function find() {
    const q = input.value.trim().toLowerCase(), n = ++count;
    if (wanted) return objects(q, n);
    const parts = [['Действия', best(q, actions(), q ? 8 : 40)]];
    const leaves = Code.leaves();
    if (leaves.length > 1) parts.push(['Открытый код', best(q, leaves.filter(t => !t.on).map(t => ['code', t.title, '', right(t.go)]), 8)]);
    const marks = Writing.list();
    if (marks.length) parts.push(['Закладки', best(q, marks.map(x => ['bookmark', (x.name || x.text).slice(0, 70), [x.about, x.method, `строка ${x.line}`].filter(Boolean).join(', '), right(() => { showTab('code'); Code.go(x.line); })]), 10)]);
    if (q.startsWith('/')) parts.push(['Команды чата', best(q, S.running ? [] : Slash.items(), 20)]);
    if (q) parts.push(['Методы открытого кода', best(q, Code.outline().map(m => ['code', m.name, `строка ${m.line}`, right(() => { showTab('code'); Code.go(m.line); })]), 12)]);
    // Точное начало имени метода нужнее, чем слово в описании действия.
    if (q && !parts[0][1].some(a => rank(q, a[1]) > 2)) parts.push(parts.shift());
    draw(parts);
    clearTimeout(timer);
    if (q.length > 1) timer = setTimeout(async () => {
      const v = await call('objects', { text: q }).catch(() => null);
      if (n !== count || !v?.list.length || box.hidden) return;
      const keep = at;
      draw([...parts, ['Объекты конфигурации', v.list.slice(0, 12).map(([k, name, title]) => ['tree', name, title && title !== name ? `${k}, ${title}` : k, right(() => { showTab('meta'); Meta.open(k, name); })])]]);
      mark(keep);
    }, 160);
  }
  // Выбор объекта конфигурации для другого места панели.
  function objects(q, n) {
    clearTimeout(timer);
    timer = setTimeout(async () => {
      const v = await call('objects', { text: q }).catch(e => ({ list: [], bad: e.message })), f = wanted;
      if (n !== count || box.hidden || !f) return;
      const list = v.list.filter(([k]) => k !== 'ОбщийМодуль' || whole).slice(0, 40);
      draw([['Объекты конфигурации', list.map(([k, name, title]) => ['tree', name, title && title !== name ? `${k}, ${title}` : k, () => f(k, name)])]]);
      if (v.bad) $('pallist').replaceChildren(el('p', { text: v.bad }));
    }, q ? 160 : 0);
  }
  function hide() { if (!box || box.hidden) return; box.hidden = true; count++; if (back?.isConnected) back.focus(); }
  function show(pick) {
    if (S.compact) return;
    wanted = typeof pick?.f === 'function' ? pick.f : null;
    whole = Boolean(pick?.whole);
    if (!box) {
      input = el('input', { type: 'text', spellcheck: 'false', role: 'combobox', 'aria-expanded': 'true', 'aria-controls': 'pallist', placeholder: 'Действие, метод или объект конфигурации', 'aria-label': 'Что найти' });
      list = el('div', { id: 'pallist', role: 'listbox' });
      box = el('div', { id: 'palette', hidden: true, onpointerdown: e => { if (e.target === box) hide(); } }, el('div.sheet', { role: 'dialog', 'aria-label': 'Палитра команд' }, input, list));
      input.addEventListener('input', find);
      box.addEventListener('keydown', e => {
        const d = { ArrowDown: 1, ArrowUp: -1, PageDown: 8, PageUp: -8 }[e.key];
        if (d) mark(Math.abs(d) > 1 ? Math.max(0, Math.min(rows.length - 1, at + d)) : at + d);
        else if (e.key === 'Enter' && !e.isComposing) run(at);
        else if (e.key === 'Escape' || e.key === 'Tab') hide();
        else return;
        e.preventDefault();
        e.stopPropagation();
      });
      document.body.append(box);
    }
    back = document.activeElement;
    input.placeholder = wanted ? pick.about : 'Действие, метод или объект конфигурации';
    box.hidden = false;
    input.value = '';
    find();
    input.focus();
  }
  addEventListener('keydown', e => {
    if (!e.ctrlKey || !e.shiftKey || e.altKey || e.code !== 'KeyP') return;
    e.preventDefault();
    e.stopPropagation();
    box && !box.hidden ? hide() : show();
  }, true);
  return { show, hide, pick: (about, f, whole = false) => show({ about, f, whole }) };
})();

// Знакомство: несколько подсказок рядом с тем, о чём они говорят.
const Tour = (() => {
  const STEPS = [
    ['views', 'Чат, код или всё вместе', 'Домик открывает главную с карточками. Рядом чат, код или всё вместе: слева разговор с моделью, справа редактор, запросы, метаданные и справка. Ширину меняет граница между ними.'],
    ['host', 'Код из конфигуратора', 'Откройте модуль в конфигураторе и нажмите «Получить код». Готовые правки вернутся в модуль одной кнопкой.'],
    ['input', 'Спросите обычными словами', 'Enter отправляет вопрос, «/» открывает список команд. Стрелка вверх возвращает прошлый, под каждым вопросом есть «Изменить» и «Спросить ещё раз».'],
    ['intent', 'Что сделать с просьбой', 'Помощник сам решает, ответить или поправить код. Здесь можно выбрать точно: ответ, правка, обработка или отчёт.'],
    ['tools', 'Разговоры и настройки', 'Часы открывают прошлые разговоры, кнопка с ползунками настройки, там же записываются правила вашей команды. Любое действие находит Ctrl+Shift+P.'],
  ];
  let box, n = 0, steps = [], asked = false;
  function end() {
    if (!box) return;
    box.remove();
    box = null;
    removeEventListener('resize', place);
    send({ type: 'toured' });
    $('input').focus();
  }
  function place() {
    if (!box) return;
    const r = $(steps[n][0]).getBoundingClientRect(), hole = box.querySelector('.hole'), card = box.querySelector('.card1'), pad = 6;
    Object.assign(hole.style, { left: r.left - pad + 'px', top: r.top - pad + 'px', width: r.width + pad * 2 + 'px', height: r.height + pad * 2 + 'px' });
    const w = card.offsetWidth, h = card.offsetHeight, below = r.bottom + 16 + h < innerHeight;
    card.style.left = Math.max(10, Math.min(innerWidth - w - 10, r.left + r.width / 2 - w / 2)) + 'px';
    card.style.top = Math.max(10, below ? r.bottom + 16 : r.top - h - 16) + 'px';
  }
  function draw() {
    const [, name, text] = steps[n], last = n === steps.length - 1;
    const next = el('button.primary', { onclick: () => { if (last) return end(); n++; draw(); } }, icon(last ? 'check' : 'right', 15), last ? 'Готово' : 'Дальше');
    box.querySelector('.card1').replaceChildren(el('b', { text: name }), el('p', { text }), el('div.row', {}, el('small.grow', { text: `${n + 1} из ${steps.length}` }), !last && el('button', { onclick: end }, icon('skip', 15), 'Пропустить'), next));
    place();
    next.focus();
  }
  function show() {
    if (box) return;
    steps = STEPS.filter(([id]) => { const r = $(id).getBoundingClientRect(); return r.width > 0 && r.height > 0; });
    if (!steps.length) return;
    n = 0;
    box = el('div', { id: 'tour', role: 'dialog', 'aria-modal': 'true', 'aria-label': 'Знакомство с помощником', onkeydown: e => {
      if (e.key === 'Escape') { e.stopPropagation(); end(); }
      if (e.key !== 'Tab') return;
      const all = [...box.querySelectorAll('button')], i = all.indexOf(document.activeElement);
      e.preventDefault();
      all[(i + (e.shiftKey ? -1 : 1) + all.length) % all.length].focus();
    } }, el('i.hole'), el('div.card1'));
    document.body.append(box);
    addEventListener('resize', place);
    draw();
  }
  // Сам показывается один раз, когда панель уже видна и ничем не занята.
  return { show, offer() { if (asked || !S.tour || S.compact || page() === 'code' || S.running || M.length || document.body.classList.contains('wait')) return; asked = true; setTimeout(() => { if (!S.compact && !M.length) show(); else asked = false; }, 900); } };
})();
