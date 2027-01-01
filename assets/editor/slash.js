// Команды в поле ввода: /найти, /ревью и свои из настроек. Список открывается, когда сообщение начинается с «/».
'use strict';
const Slash = (() => {
  // У действий из ряда кнопок есть короткие имена, порядок тот же.
  const ACTS = ['объясни', 'ошибки', 'улучши', 'описание', 'запрос'];
  const PROMPTS = [
    ['ревью', 'shield', 'Проверка кода перед сдачей', 'Проведи ревью этого кода как опытный разработчик 1С. По порядку: ошибки логики, работа с данными и блокировки, запросы в цикле и лишние обращения к серверу, права и безопасность, обработка ошибок, понятность. Для каждого замечания: важность, место в коде, чем опасно и как исправить. Хорошее не перечисляй. Если замечаний нет, так и скажи.', false, true],
    ['стандарты', 'check', 'Сверить со стандартами разработки 1С', 'Проверь этот код на соответствие стандартам разработки 1С: имена, структура модуля и области, описание экспортных методов, тексты запросов, клиент-серверное взаимодействие, транзакции и исключения, тексты сообщений. Называй только то, что действительно нарушено, номера стандартов не выдумывай. Для каждого нарушения покажи исправленный фрагмент.', false, true],
    ['исправь', 'wand', 'Исправить найденные замечания', 'Исправь в этом коде замечания, поведение не меняй:\n{diagnostics}', true, true],
  ];
  const right = f => { setHome(false); if (S.view === 'chat') send({ type: 'view', v: 'split' }); f(); };
  const RUN = [
    ['найти', 'search', 'Текст в коде всей конфигурации', 'текст', q => Finder.go(q)],
    ['смысл', 'search', 'Найти метод по описанию, без точного имени', 'что делает код', q => Finder.near(q)],
    ['где', 'search', 'Где вызывается метод или имя', 'имя', q => Finder.go(q, 'word code')],
    ['объект', 'tree', 'Состав объекта конфигурации', 'имя', q => right(() => { showTab('meta'); Meta.seek(q); })],
    ['справка', 'help', 'Синтакс-помощник платформы', 'метод или тип', q => right(() => Syntax.word(q))],
    ['проверка', 'shield', 'Проверить всю выгрузку', '', () => right(Audit.run)],
    ['сдать', 'check', 'Проверка открытого кода перед сдачей, без модели', '', () => right(() => Deliver.start())],
    ['журнал', 'clock', 'Журнал регистрации базы', 'текст', q => right(() => Journal.run(q))],
    ['расширения', 'puzzle', 'Сверить и слить расширения', '', () => right(() => showTab('ext'))],
    ['новый', 'plus', 'Новый чат', '', () => Past.fresh()],
  ];
  // Каждая: { name, icon, about, need, own, run(слова после имени) }.
  function all() {
    const order = (name, text, edit, need) => q => ask(name, text, edit, need, q);
    const base = [
      ...S.actions.map(([title, about, text, edit], i) => ({ name: ACTS[i] || title.toLowerCase(), icon: ACT[i], about, busy: true, run: order(ACTS[i] || title, text, edit, true) })),
      ...PROMPTS.map(([name, ic, about, text, edit, need]) => ({ name, icon: ic, about, busy: true, run: order(name, text, edit, need) })),
      ...RUN.map(([name, ic, about, want, run]) => ({ name, icon: ic, about, want, busy: name === 'новый', run })),
    ];
    const own = (S.commands || []).filter(c => c.name && c.text.trim() && !base.some(b => b.name === c.name.toLowerCase()));
    return [...own.map(c => ({ name: c.name.toLowerCase(), icon: 'spark', about: c.about || 'Своя команда', own: true, busy: true, want: c.text.includes('{query}') ? 'текст' : '', run: order(c.name, c.text, c.edit, c.edit || /\{(code|diagnostics)\}/.test(c.text)) })), ...base];
  }
  function ask(name, text, edit, need, q) {
    const title = `/${name}${q ? ' ' + q : ''}`;
    if (need && Code.offers()) return Code.say('Сначала примите или отклоните прошлые правки', true), false;
    const notes = Code.on() ? Code.told() : [];
    if (text.includes('{diagnostics}') && !notes.length) return alarm(Code.on() ? 'В открытом коде замечаний нет' : 'Сначала откройте код в редакторе: замечания берутся оттуда'), false;
    const had = text.includes('{query}');
    // Подставляем за один проход: в словах человека скобки ничего не значат.
    let t = text.replace(/\{(query|code|diagnostics)\}/g, (_, k) => k === 'query' ? q : k === 'code' ? '«приложенный код»' : notes.slice(0, 40).join('\n'));
    if (q && !had) t += `\n\nУточнение: ${q}`;
    send({ type: 'order', name: title, text: t.trim(), edit, need, code: need && Code.on() ? Code.now() : null });
  }
  const parse = t => { const m = /^\/([\p{L}\p{N}_-]*)(?:\s+([\s\S]*))?$/u.exec(t.trimStart()); return m && { name: m[1].toLowerCase(), rest: (m[2] || '').trim(), open: !/\s/.test(t.trimStart()) }; };

  // ---------- список над полем ----------
  let box, rows = [], at = 0, off = '';
  const shown = () => Boolean(box && !box.hidden);
  function hide() { if (!box) return; box.hidden = true; $('input').removeAttribute('aria-activedescendant'); $('input').setAttribute('aria-expanded', 'false'); }
  function mark(n) {
    at = (n + rows.length) % rows.length;
    [...box.querySelectorAll('button')].forEach((b, i) => b.setAttribute('aria-selected', String(i === at)));
    box.querySelectorAll('button')[at].scrollIntoView({ block: 'nearest' });
    $('input').setAttribute('aria-activedescendant', 'sl' + at);
  }
  function pick(n) {
    const c = rows[n];
    hide();
    $('input').value = `/${c.name} `;
    $('input').focus();
    grow();
    if (!c.want) submit();
  }
  function typed() {
    const t = $('input').value, p = parse(t);
    if (t !== off) off = '';
    if (!p?.open || off) return hide();
    rows = all().filter(c => c.name.startsWith(p.name));
    if (!rows.length) rows = all().filter(c => c.name.includes(p.name));
    if (!rows.length) return hide();
    if (!box) {
      box = el('div', { id: 'slash', role: 'listbox', 'aria-label': 'Команды' });
      $('composer').prepend(box);
      $('input').setAttribute('role', 'combobox');
      $('input').setAttribute('aria-controls', 'slash');
      $('input').addEventListener('blur', () => setTimeout(() => { if (document.activeElement !== $('input')) hide(); }, 150));
    }
    box.replaceChildren(...rows.map((c, i) => el('button', { id: 'sl' + i, role: 'option', tabindex: '-1', onmousedown: e => e.preventDefault(), onclick: () => pick(i), onpointermove: () => at !== i && mark(i) }, icon(c.icon, 16), el('b', { text: `/${c.name}` }), c.want && el('i', { text: c.want }), el('small', { text: c.about }))));
    // Высокое поле ввода оставляет сверху мало места: список не должен уйти за край окна.
    box.style.maxHeight = Math.max(120, Math.min(330, $('composer').getBoundingClientRect().top - 14)) + 'px';
    box.hidden = false;
    $('input').setAttribute('aria-expanded', 'true');
    mark(0);
  }
  return {
    typed, hide,
    // Клавиши списка. true: клавиша уже обработана.
    key(e) {
      if (!shown()) return false;
      const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (d) mark(at + d);
      else if (e.key === 'Enter' && !e.shiftKey && !e.isComposing || e.key === 'Tab') pick(at);
      else if (e.key === 'Escape') { off = $('input').value; hide(); }
      else return false;
      e.preventDefault();
      return true;
    },
    // Выполнить, если сообщение это команда. Незнакомое слово после «/» уходит модели как обычный текст.
    run(t) {
      const p = parse(t), c = p && all().find(c => c.name === p.name);
      if (!c) return false;
      hide();
      if (c.busy && S.running) return true;
      if (c.want && !p.rest) { alarm(`После /${c.name} напишите, что нужно: ${c.want}`); return true; }
      if (own) { own = null; drawTop(); }
      if (c.run(p.rest) !== false && !c.busy) { asked.at(-1) !== t && asked.push(t); on.sent(); }
      return true;
    },
    items: () => all().map(c => [c.icon, `/${c.name}`, c.about, () => { $('input').value = `/${c.name} `; $('input').focus(); grow(); if (!c.want) submit(); }]),
  };
})();
