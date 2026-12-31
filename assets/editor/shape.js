// Состав того, что возвращают функции. Если по тексту он не виден, функцию выполняет подключённая база.
'use strict';
const Shapes = (() => {
  // Ключ меняется вместе с текстом функции: после правки опасная функция снова ждёт разрешения.
  const failed = new Map(), agreed = new Set(), ran = new Set();
  // Данные последнего запуска. Живут, пока открыта страница.
  const kept = new Map();
  let every = [], shown = null;
  let list = [], timer, turn = 0, run = null, looking = false;
  let onlens = () => {};
  // Кнопка стоит и над функцией, и над строкой, где её вызывают. Читающую подключённая база выполнит сама.
  function title(w) {
    if (run?.key === w.key) return 'Узнаю колонки, подождите';
    if (failed.has(w.key)) return `▶ Выполнить ещё раз. Не вышло: ${failed.get(w.key).split('\n')[0].slice(0, 90)}`;
    if (w.risk.length) return `▶ Выполнить с откатом. Не только читает: ${w.risk.join(', ')}`;
    if (blind(w) && Base.on()) return '▶ Узнать колонки без значений формы';
    return Base.opening() ? 'Открываю базу, чтобы узнать колонки' : Base.on() ? '▶ Узнать колонки' : '▶ Узнать колонки: подключить базу';
  }
  const lenses = () => list.filter(w => run?.key === w.key || !Base.on() || !ready(w)).flatMap(w => {
    const at = [...new Set([w.line, ...w.calls])].map(line => ({ line, title: title(w), key: w.key }));
    // Рядом с вызовом: какие поля формы нужны функции и что в них сейчас.
    const form = w.lack.length ? `✎ Заполнить на форме: ${w.lack.join(', ')}` : w.have.length ? `✎ С формы: ${w.have.join(', ')}` : '';
    return form ? at.concat(w.calls.map(line => ({ line, title: form.length > 140 ? form.slice(0, 140) + '…' : form, fill: true }))) : at;
  });
  // Кнопка просмотра над вызовом: ТЗ = Получить(…).
  const brief = d => d.columns ? rowsOf(d.total ?? d.rows.length) : d.text || d.type;
  const looks = () => every.filter(w => run?.key !== w.key && (kept.has(w.key) || w.known)).flatMap(w => w.calls.map(line => ({ line, look: true, key: w.key, title: kept.has(w.key) ? `▤ Показать данные: ${brief(kept.get(w.key).data).slice(0, 80)}` : w.risk.length ? `▤ Выполнить с откатом и показать данные. Не только читает: ${w.risk.join(', ')}` : '▤ Выполнить и показать данные' })));
  const auto = () => localStorage.getItem('shapes') !== 'off';
  const allowed = w => agreed.has(w.key);
  const ready = w => !failed.has(w.key) && !ran.has(w.key) && (allowed(w) || auto() && w.used && !w.risk.length && !blind(w));
  // С пустыми датами функция может перебирать всю базу и надолго её занять: сначала форма.
  const blind = w => w.opens && w.lack.length > 0 && !w.seen;
  const open = () => list.filter(w => !failed.has(w.key));
  function check(ms = 1500) {
    clearTimeout(timer);
    timer = setTimeout(look, ms);
  }
  async function look() {
    if (run || looking) return check(1000);
    if (!Code.shown()) { list = every = []; return draw(); }
    const my = ++turn, c = Near.now(), text = Code.now().text;
    looking = true;
    const v = await call('shape', { title: c.title, file: c.file, text }).catch(() => []);
    looking = false;
    if (my !== turn) return;
    every = v;
    list = v.filter(w => !w.known);
    if (kept.size > 40) for (const k of [...kept.keys()].slice(0, 20)) kept.delete(k);
    draw();
    const w = Base.on() && (every.find(w => w.known && wish === w.key) || list.find(ready));
    if (!w) return;
    // Код человека важнее: ждём, пока база освободится.
    if (Base.working() || Runner.busy() || document.hidden) return check(2500);
    go(w, c, text);
  }
  async function go(w, c, text) {
    let again = false;
    run = { name: w.name, key: w.key };
    run.done = (async () => {
      try {
        const said = await call('shape.run', { title: c.title, file: c.file, text, key: w.key, agreed: allowed(w) });
        // Один и тот же текст второй раз сам не запускается.
        ran.add(w.key);
        if (said) {
          const s = said.said;
          if (said.data) kept.set(w.key, { data: { ...said.data, name: w.name }, at: new Date(), have: w.have, lack: w.lack });
          Code.say(`${w.name}: ${w.known ? 'данные получены' : `состав известен. ${s.length > 160 ? s.slice(0, 160) + '…' : s}`}`);
          if (wish === w.key) { shown = { key: w.key, name: w.name }; wish = ''; Code.panel('data'); }
          Code.recheck();
        }
      } catch (e) {
        // Уступили форме: с её значениями функция запустится снова.
        if (run.yielded) return;
        if (/ещё не закончился|не подключена/.test(e.message)) again = true;
        else { if (wish === w.key) { wish = ''; shown = { key: w.key, name: w.name }; Code.panel('data'); } failed.set(w.key, e.message); Code.say(`Состав ${w.name} не узнан: ${e.message.split('\n')[0]}`); }
      }
    })();
    draw();
    await run.done;
    run = null;
    draw();
    check(again ? 2500 : 200);
  }
  function draw() {
    // Кнопки над функциями рисует Monaco.
    onlens();
    Fill.draw();
    Code.data();
    const b = $('shape'), left = open(), bad = list.filter(w => failed.has(w.key));
    b.hidden = !run && !left.length && !bad.length;
    if (b.hidden) return;
    const text = run ? 'Узнаю состав' : left.length ? Base.on() ? `Узнать состав: ${left.length}` : Base.opening() ? 'Открываю базу' : 'Состав: нужна база' : 'Состав не узнан';
    b.replaceChildren(icon(run || left.length && Base.opening() ? 'clock' : left.length ? 'spark' : 'warn', 14), el('span', { text }));
    b.setAttribute('aria-label', text);
    b.title = run ? `База выполняет ${run.name} с откатом, чтобы узнать состав результата. Нажмите, чтобы не ждать` : 'Редактор не видит по тексту, что возвращают: ' + list.map(w => w.name).join(', ');
  }
  // Человек сам решил выполнить функцию.
  function ask(w) {
    failed.delete(w.key);
    ran.delete(w.key);
    agreed.add(w.key);
    // Когда база откроется, функция выполнится сама.
    if (Base.on()) check(0); else if (Base.opening()) Code.say(Base.opening()); else connect();
  }
  // Посмотреть содержимое результата внизу. Если его ещё нет, функцию выполнит база.
  let wish = '';
  function see(key, again) {
    const w = every.find(w => w.key === key);
    if (!w) return;
    shown = { key, name: w.name };
    if (kept.has(key) && !again) return Code.panel('data');
    failed.delete(key); ran.delete(key); agreed.add(key);
    wish = key;
    Code.panel('data');
    if (Base.on()) check(0); else if (Base.opening()) Code.say(Base.opening()); else connect();
  }
  // Вкладка «Данные» внизу редактора.
  function body() {
    const l = every.filter(w => kept.has(w.key) || w.known);
    if (!shown || !every.some(w => w.key === shown.key)) shown = l.find(w => shown && w.name === shown.name) || l.find(w => kept.has(w.key)) || shown;
    if (!shown) return [el('p', { text: 'Здесь видно, что вернула функция: строки таблицы, поля структуры, ключи соответствия. Нажмите «▤ Показать данные» над строкой вызова.' })];
    const { key, name } = shown, k = kept.get(key), bad = failed.get(key), live = every.some(w => w.key === key);
    const out = [];
    if (run?.key === key || wish === key) out.push(el('div.running', {}, el('i.pulse', {}), el('span', { text: Base.on() ? `База выполняет ${name}` : Base.opening() || 'Подключите базу, чтобы выполнить функцию' }), Base.on() && el('button.small', { onclick: () => { wish = ''; call('con.stop'); } }, icon('stop', 14), 'Не ждать')));
    else if (bad) out.push(el('div.fail', {}, icon('error', 16), el('pre', { text: bad })));
    if (k) out.push(el('p.fact', { text: `${name}, ${k.at.toLocaleTimeString('ru', { hour: '2-digit', minute: '2-digit' })}. ${k.have.length ? `С формы: ${k.have.join(', ')}. ` : ''}${k.lack.length ? `Не заполнены: ${k.lack.join(', ')}. ` : ''}Изменения в базе отменены.` }), valueView(k.data, true));
    else if (!out.length) out.push(el('p', { text: live ? `Чтобы увидеть, что возвращает ${name}, её нужно выполнить в базе. Изменения отменятся.` : `Функция ${name} изменилась, прежние данные к ней не относятся.` }));
    return out;
  }
  const head = () => {
    const l = every.filter(w => kept.has(w.key) || w.known), w = shown && every.find(w => w.key === shown.key);
    return [l.length > 1 && el('button.chip', { title: 'Чьи данные показать', onclick: e => openMenu(e.currentTarget, ['Что вернула функция', ...l.map(w => ['table', w.name, kept.has(w.key) ? brief(kept.get(w.key).data) : 'Ещё не выполнялась', () => { shown = { key: w.key, name: w.name }; Code.panel('data'); }, w.key === shown?.key])]) }, icon('table', 14), el('span', { text: shown?.name || 'Выбрать' })) || '', w && el('button.small.look', { disabled: Boolean(run), title: 'Выполнить в базе с откатом ещё раз', onclick: () => see(w.key, true) }, icon('play', 14), kept.has(w.key) ? 'Обновить' : 'Выполнить') || ''];
  };
  // Чьё значение в переменной: ТЗ = Получить(…) или Для Каждого Строка Из ТЗ.
  function held(name, line) {
    const text = Code.now().text.split('\n'), low = name.toLowerCase();
    for (let i = Math.min(line, text.length - 1); i >= 0; i--) {
      const loop = text[i].match(/^\s*(?:для\s+каждого|for\s+each)\s+([\wа-яё]+)\s+(?:из|in)\s+([\wа-яё]+)\s+(?:цикл|do)/i);
      if (loop && loop[1].toLowerCase() === low && loop[2].toLowerCase() !== low) return held(loop[2], i);
      const set = text[i].match(/^\s*([\wа-яё]+)\s*=/i);
      if (set && set[1].toLowerCase() === low) return every.find(w => w.calls.includes(i));
      if (/^\s*(процедура|функция|procedure|function)\s/i.test(text[i])) return;
    }
  }
  const connect = () => Base.choose($('shape'), () => check(0));
  const why = w => w.risk.length ? `откат может не всё отменить: ${w.risk.join(', ')}` : 'только читает данные';
  function menu() {
    const b = $('shape');
    if (run) return call('con.stop');
    if (Base.opening()) return openMenu(b, [Base.opening(), ['close', 'Отменить', 'Не подключать базу', Base.drop]]);
    // Без базы нужен только её выбор.
    if (!Base.on()) return connect();
    openMenu(b, [
      'Выполнить в базе с откатом и запомнить колонки',
      ...list.map(w => [failed.has(w.key) ? 'warn' : 'play', w.name, failed.get(w.key)?.split('\n')[0] || (w.risk.length ? `Сама не запустится, ${why(w)}` : 'Только читает данные'), () => ask(w)]),
      null,
      ['form', 'Значения с формы', 'Открыть форму в базе и взять введённое', () => Fill.start()],
      ['spark', 'Выполнять самому', 'Только те, что лишь читают данные', () => { localStorage.setItem('shapes', auto() ? 'off' : 'on'); check(0); }, auto()],
    ]);
  }
  $('shape').onclick = menu;
  let was = false, told = false;
  Base.heard(() => {
    const on = Base.on(), opening = Boolean(Base.opening()) && !$('shape').hidden;
    draw();
    // В узком окне у кнопки виден только значок, поэтому пишем и внизу.
    if (opening !== told) { told = opening; Code.say(opening ? 'Открываю базу. Войдите в неё в окне 1С' : ''); }
    if (on !== was) { was = on; if (on) check(300); }
  });
  // Перерисовка сбросила бы отбор и порядок в таблице, поэтому только при переменах.
  const sign = () => ['data', shown?.key, kept.get(shown?.key)?.at.getTime(), run?.key, wish, failed.get(shown?.key), Base.on(), Base.opening(), every.some(w => w.key === shown?.key)].join('|');
  return { check, see, sign, body, head, held: (n, l) => { const w = held(n, l); return w && { key: w.key, text: kept.has(w.key) ? `Показать данные: ${brief(kept.get(w.key).data)}` : 'Выполнить и показать данные' }; }, lenses: () => lenses().concat(looks()), press: key => { const w = list.find(w => w.key === key); if (w) ask(w); }, onlens: f => { onlens = f; }, quiet: () => run?.done,
    // Больше не ждать функцию. Саму её 1С всё равно доведёт до конца.
    yield: () => { if (!run) return; run.yielded = true; return call('con.stop'); }, lack: () => [...new Set(list.flatMap(w => w.lack))] };
})();
