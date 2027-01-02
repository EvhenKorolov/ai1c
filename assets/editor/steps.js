// Задача по шагам: план, по одной правке на шаг, проверка и отмена любого шага отдельно.
'use strict';
const Steps = (() => {
  // phase: '' нет задачи, ask план составляется, plan его правят, go идёт работа.
  const blank = () => ({ phase: '', text: '', home: '', list: [], at: -1 });
  let d = blank(), why = '', moving = false, seen = '';
  try { d = { ...blank(), ...JSON.parse(localStorage.getItem('steps') || '{}') }; } catch { /* прошлая задача не прочиталась */ }
  if (d.phase === 'ask') d.phase = '';
  d.list.forEach(s => { if (s.state === 'work' || s.state === 'offer') s.state = 'wait'; });
  function keep() {
    for (let i = -1; i < d.list.length; i++) {
      // Не хватило места: забываем тексты самых старых шагов, отменить их можно будет через историю.
      if (i >= 0) { delete d.list[i].before; delete d.list[i].after; }
      try { d.phase || d.text ? localStorage.setItem('steps', JSON.stringify(d)) : localStorage.removeItem('steps'); return; } catch { /* пробуем без них */ }
    }
  }
  const draw = () => { keep(); Code.steps(); };
  const here = () => Code.on() && Code.label(Code.me()) === d.home;
  const now = () => d.list[d.at];

  // ---------- план ----------
  async function plan() {
    const text = d.text.trim();
    if (!text) { why = 'Опишите задачу'; return draw(); }
    if (S.running) { why = 'Модель занята'; return draw(); }
    why = '';
    d.phase = 'ask'; d.home = Code.label(Code.me());
    const my = plan.now = {};
    draw();
    try {
      const l = await call('steps.plan', { text, doc: Code.now().text, ...Near.now() });
      if (plan.now !== my) return;
      d.list = l.map(s => ({ ...s, state: 'wait' })); d.at = -1; d.phase = 'plan';
    } catch (e) { if (plan.now !== my) return; d.phase = ''; why = e.message; }
    draw();
  }
  function halt() { plan.now = null; call('errand.stop'); d.phase = ''; draw(); }
  const move = (i, k) => { const [s] = d.list.splice(i, 1); d.list.splice(i + k, 0, s); draw(); };

  // ---------- шаг ----------
  // fix: шаг уже сделан, но проверка не прошла. Его начало не меняем, чтобы отмена вернула всё.
  async function go(i, fix = false) {
    why = '';
    if (!here()) { why = `Вернитесь на вкладку «${d.home}»: задача делается в ней`; return draw(); }
    if (S.running || Code.busy()) { why = 'Модель занята'; return draw(); }
    if (Code.offers()) { why = 'Сначала примите или отклоните правки в редакторе'; return draw(); }
    const s = d.list[i];
    let about;
    try { about = await call('steps.ask', { text: d.text, line: i, steps: d.list.map(({ title, what, method }) => ({ title, what, method })) }); } catch (e) { why = e.message; return draw(); }
    d.phase = 'go'; d.at = i;
    if (fix) {
      about += `\n\nЭтот шаг уже сделан, но проверка не прошла: ${s.said}\nИсправь код так, чтобы этой ошибки не было.`;
      Object.assign(s, { state: 'work', after: Code.now().text, fix: true });
    } else {
      Object.assign(s, { state: 'work', before: Code.now().text, after: '', ran: '', fix: false });
      Keep.add(`До шага ${i + 1}: ${s.title}`, s.before);
    }
    draw();
    // Метод уже есть: модель видит его целиком, а не весь модуль.
    const at = s.method ? Code.outline().find(m => m.name.toLowerCase() === s.method.toLowerCase()) : null;
    // Метода ещё нет: модель пишет только его, а место в модуле находит программа.
    const add = !at && /^[\wА-Яа-яЁёІіЇї]+$/.test(s.method || '');
    if (!Code.rework(at ? at.line - 1 : -1, about, `Шаг ${i + 1}: ${s.title}`, add)) { s.state = fix ? 'check' : 'wait'; why ||= 'Шаг не начат'; draw(); }
  }
  // Модель закончила: есть правки или нет.
  function answered(n) {
    const s = now();
    if (d.phase !== 'go' || s?.state !== 'work') return;
    s.state = n ? 'offer' : s.fix ? 'check' : 'wait';
    if (!n) why = 'Правок для этого шага нет. Причина видна в чате. Уточните шаг или пропустите его';
    draw();
  }
  // Правки приняли или отклонили прямо в редакторе.
  function beat() {
    const s = now();
    if (moving || d.phase !== 'go' || s?.state !== 'offer' || !here() || Code.offers() || Code.busy()) return;
    const text = Code.now().text;
    if (s.fix && text === s.after) { s.state = 'check'; why = 'Исправление отклонено, шаг остался прежним'; }
    else if (text === s.before) { s.state = 'wait'; why = 'Правки шага отклонены. Уточните шаг и повторите его'; }
    else { s.state = 'check'; s.after = text; s.ran = ''; Keep.add(`Шаг ${d.at + 1} принят: ${s.title}`, text); }
    draw();
  }
  function ran(ok, text) {
    const s = now();
    if (d.phase !== 'go' || s?.state !== 'check' || !here()) return;
    s.ran = ok ? 'ok' : 'bad';
    s.said = ok ? '' : String(text || '').split('\n')[0].slice(0, 200);
    draw();
  }
  async function tests(btn) {
    const text = Code.now().text, list = Probe.fresh(text), s = now();
    if (!list.length) { Code.say('Тестов для этих методов нет. Их создают на вкладке «Отладка»', true); return; }
    Base.need(btn, async () => {
      s.ran = 'go'; draw();
      try { const got = await Probe.pass(list, () => now() === s), bad = got.filter(t => !t.ok); s.ran = bad.length ? 'bad' : 'ok'; s.said = bad.length ? `не прошли тесты: ${bad.map(t => t.name).join(', ')}` : `тестов прошло: ${got.length}`; } catch (e) { s.ran = 'bad'; s.said = e.message; }
      draw();
    });
  }
  function next() {
    const s = now();
    // Пока шаг проверяли, код могли поправить руками: это тоже часть шага.
    if (here()) s.after = Code.now().text;
    s.state = 'done';
    const i = d.list.findIndex((x, k) => k > d.at && x.state === 'wait');
    if (i < 0) { d.at = -1; Code.say('Все шаги пройдены'); return draw(); }
    go(i);
  }
  async function undo(i) {
    const s = d.list[i];
    why = '';
    if (!here()) { why = `Вернитесь на вкладку «${d.home}»`; return draw(); }
    if (Code.offers() || Code.busy()) { why = 'Сначала примите или отклоните правки в редакторе'; return draw(); }
    if (s.before === undefined || !s.after) { why = 'Тексты этого шага уже не хранятся. Верните нужную версию через «Историю версий»'; return draw(); }
    const text = Code.now().text;
    try {
      const h = await call('undo.step', { text, what: s.before, doc: s.state === 'check' ? text : s.after });
      await Keep.add(`До отмены шага ${i + 1}`, text);
      moving = true;
      if (h.length) Code.apply(h);
      moving = false;
      Object.assign(s, { state: 'wait', after: '', ran: '', said: '' });
      if (d.at === i) d.at = -1;
      Code.say(`Шаг ${i + 1} отменён, остальные остались`);
    } catch (e) { moving = false; why = `Шаг ${i + 1}: ${e.message}`; }
    draw();
  }
  function over() { d = { ...blank(), text: '' }; why = ''; draw(); }

  // ---------- вид ----------
  const btn = (ic, t, f, main, more = {}) => el('button.small' + (main ? '.primary' : ''), { onclick: f, ...more }, icon(ic, 14), t);
  const STATE = { wait: '', work: 'модель пишет', offer: 'решите, принять ли правку', check: 'проверьте и идите дальше', done: 'готово', skip: 'пропущен' };
  function card(s, i) {
    const edit = d.phase === 'plan' || s.state === 'wait', open = d.at === i || s.open;
    const field = (k, t, tag, hint) => el('label', {}, el('span', { text: t }), el(tag, { ...(tag === 'textarea' ? { rows: 2 } : { type: 'text' }), spellcheck: 'false', value: s[k], placeholder: hint || '', oninput: e => { s[k] = e.target.value; keep(); } }));
    const mark = { done: 'check', skip: 'skip', check: s.ran === 'bad' ? 'error' : 'eye', work: 'spark', offer: 'pause' }[s.state];
    const acts = [];
    if (s.state === 'work') acts.push(el('span.running1', {}, el('i.pulse', {}), 'Модель пишет этот шаг'), btn('stop', 'Остановить', () => send({ type: 'stop' })));
    if (s.state === 'offer') acts.push(btn('check', 'Принять правки', () => Code.accept(), true), btn('close', 'Отклонить', () => Code.refuse()));
    if (s.state === 'check' && s.ran === 'bad') acts.push(btn('spark', 'Исправить', () => go(i, true), true, { title: 'Отправить модели этот шаг и текст ошибки' }));
    if (s.state === 'check') acts.push(btn('play', 'Выполнить', e => Runner.start(e.currentTarget), false, { title: 'Выполнить код в базе 1С' }), btn('bug', 'Тесты', e => tests(e.currentTarget)), btn('right', d.list.some((x, k) => k > i && x.state === 'wait') ? 'Дальше' : 'Завершить', next, s.ran !== 'bad'), btn('undo', 'Отменить шаг', () => undo(i)));
    if (s.state === 'done') acts.push(btn('undo', 'Отменить шаг', () => undo(i)));
    if (d.phase === 'go' && s.state === 'wait') acts.push(btn('play', d.at === i ? 'Повторить' : 'Сделать этот шаг', () => go(i), d.at === i || !now()), btn('skip', 'Пропустить', () => { s.state = 'skip'; draw(); }));
    if (s.state === 'skip') acts.push(btn('undo', 'Вернуть в план', () => { s.state = 'wait'; draw(); }));
    return el('details.step', { open: d.phase === 'plan' || open, 'data-state': s.state, 'data-ran': s.ran || '', ontoggle: e => { s.open = e.target.open; } },
      el('summary', {}, el('span.no', {}, mark ? icon(mark, 13) : String(i + 1)), el('b', { text: s.title || 'Без названия' }), el('small', { text: STATE[s.state] })),
      el('div.inner', {}, edit ? el('div.fields', {}, field('title', 'Шаг', 'input'), field('what', 'Что сделать', 'textarea', 'Подробности для модели'), field('method', 'Метод', 'input', 'Не обязательно')) : el('p', { text: s.what }),
        s.ran && el('p.ran', { 'data-of': s.ran }, icon(s.ran === 'ok' ? 'check' : s.ran === 'bad' ? 'error' : 'clock', 14), s.ran === 'ok' ? `Проверка прошла${s.said ? ', ' + s.said : ': код выполнился без ошибки'}` : s.ran === 'bad' ? `Проверка не прошла: ${s.said}` : 'Выполняю тесты'),
        el('div.row1', {}, ...acts, d.phase === 'plan' && i > 0 && el('button.tool', { title: 'Выше', 'aria-label': 'Переставить выше', onclick: () => move(i, -1) }, icon('prev', 15)), d.phase === 'plan' && i < d.list.length - 1 && el('button.tool', { title: 'Ниже', 'aria-label': 'Переставить ниже', onclick: () => move(i, 1) }, icon('down', 15)),
          d.phase === 'plan' && el('button.tool', { title: 'Убрать шаг', 'aria-label': 'Убрать шаг', onclick: () => { d.list.splice(i, 1); draw(); } }, icon('trash', 15)))));
  }
  function body() {
    const bad = why && el('div.warnbox', { role: 'alert' }, icon('warn', 17), el('span', { text: why }));
    if (d.phase === 'ask') return [bad, el('div.running', {}, el('i.pulse', {}), el('span', { text: 'Модель составляет план' }), btn('stop', 'Остановить', halt))].filter(Boolean);
    if (!d.phase) return [bad, el('form.task', { onsubmit: e => { e.preventDefault(); plan(); } }, el('label', {}, el('span', { text: 'Задача' }), el('textarea', { rows: 4, spellcheck: 'false', value: d.text, placeholder: 'Например: при проведении проверять остаток на складе и сообщать, каких товаров не хватает', oninput: e => { d.text = e.target.value; keep(); }, onkeydown: e => { if (e.key === 'Enter' && e.ctrlKey) { e.preventDefault(); plan(); } } })),
      el('div.row1', {}, el('button.small.primary', { type: 'submit' }, icon('list', 14), 'Составить план'), btn('plus', 'План вручную', () => { if (!d.text.trim()) { why = 'Опишите задачу'; return draw(); } why = ''; d.home = Code.label(Code.me()); d.list = [{ title: 'Шаг 1', what: '', method: '', state: 'wait' }]; d.phase = 'plan'; draw(); }), el('small', { text: 'Каждый шаг придёт отдельной правкой, её можно проверить и отменить' })))].filter(Boolean);
    const all = d.list.every(s => s.state === 'done' || s.state === 'skip'), first = d.list.findIndex(s => s.state === 'wait');
    return [bad, el('p.task1', {}, el('b', { text: 'Задача: ' }), d.text), !here() && el('div.warnbox.calm', {}, icon('info', 17), el('span', { text: `Задача делается на вкладке «${d.home}»` }), btn('code', 'Сделать в этой', () => { d.home = Code.label(Code.me()); d.list.forEach(s => { delete s.before; delete s.after; }); draw(); })),
      ...d.list.map(card),
      el('div.row1', {}, d.phase === 'plan' && btn('play', 'Начать', () => { if (!d.list.length) { why = 'В плане нет шагов'; return draw(); } go(0); }, true), d.phase === 'plan' && btn('plus', 'Добавить шаг', () => { d.list.push({ title: `Шаг ${d.list.length + 1}`, what: '', method: '', state: 'wait' }); draw(); }),
        d.phase === 'go' && all && btn('doc', 'Описание доработки', () => Edits.tell(), true), d.phase === 'go' && !all && !now() && first >= 0 && btn('play', `Продолжить с шага ${first + 1}`, () => go(first), true),
        btn('trash', d.phase === 'go' ? 'Закончить задачу' : 'Отменить план', over, false, { title: 'Код останется как есть' }))].filter(Boolean);
  }
  const left = () => d.phase === 'go' ? `${d.list.filter(s => s.state === 'done' || s.state === 'skip').length}/${d.list.length}` : '';
  return { body, beat, ran, answered, left, task: () => d.phase === 'go' ? d.text : '', sign: () => JSON.stringify([d.phase, d.at, why, d.home, here(), d.list.map(s => [s.state, s.ran]), d.list.length]) };
})();
