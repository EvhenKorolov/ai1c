// Состав того, что возвращают функции. Если по тексту он не виден, функцию выполняет подключённая база.
'use strict';
const Shapes = (() => {
  // Ключ меняется вместе с текстом функции: после правки опасная функция снова ждёт разрешения.
  const failed = new Map(), agreed = new Set(), ran = new Set();
  let list = [], timer, turn = 0, run = null, looking = false;
  let onlens = () => {};
  // Кнопка над функцией: для опасных, неудавшихся и когда самому выполнять запрещено.
  const lenses = () => run ? [] : list.filter(w => !ready(w)).map(w => ({ line: w.line, title: failed.has(w.key) ? `▶ Выполнить ещё раз. Не вышло: ${failed.get(w.key).split('\n')[0].slice(0, 90)}` : `▶ Выполнить с откатом${w.risk.length ? '. Не только читает: ' + w.risk.join(', ') : ' и узнать состав'}`, key: w.key }));
  const auto = () => localStorage.getItem('shapes') !== 'off';
  const allowed = w => agreed.has(w.key);
  const ready = w => !failed.has(w.key) && !ran.has(w.key) && (allowed(w) || auto() && !w.risk.length);
  const open = () => list.filter(w => !failed.has(w.key));
  function check(ms = 1500) {
    clearTimeout(timer);
    timer = setTimeout(look, ms);
  }
  async function look() {
    if (run || looking) return check(1000);
    if (!Code.shown()) { list = []; return draw(); }
    const my = ++turn, c = Near.now(), text = Code.now().text;
    looking = true;
    const v = await call('shape', { title: c.title, file: c.file, text }).catch(() => []);
    looking = false;
    if (my !== turn) return;
    list = v;
    draw();
    const w = Base.on() && list.find(ready);
    if (!w) return;
    // Код человека важнее: ждём, пока база освободится.
    if (Base.working() || Runner.busy() || document.hidden) return check(2500);
    go(w, c, text);
  }
  async function go(w, c, text) {
    let again = false;
    run = { name: w.name };
    run.done = (async () => {
      try {
        const said = await call('shape.run', { title: c.title, file: c.file, text, key: w.key, agreed: allowed(w) });
        // Один и тот же текст второй раз сам не запускается.
        ran.add(w.key);
        if (said) { Code.say(`${w.name}: состав известен. ${said.length > 160 ? said.slice(0, 160) + '…' : said}`); Code.recheck(); }
      } catch (e) {
        if (/ещё не закончился|не подключена/.test(e.message)) again = true;
        else { failed.set(w.key, e.message); Code.say(`Состав ${w.name} не узнан: ${e.message.split('\n')[0]}`); }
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
    const b = $('shape'), left = open(), bad = list.filter(w => failed.has(w.key));
    b.hidden = !run && !left.length && !bad.length;
    if (b.hidden) return;
    const text = run ? 'Узнаю состав' : left.length ? Base.on() ? `Узнать состав: ${left.length}` : 'Состав: нужна база' : 'Состав не узнан';
    b.replaceChildren(icon(run ? 'clock' : left.length ? 'spark' : 'warn', 14), el('span', { text }));
    b.setAttribute('aria-label', text);
    b.title = run ? `База выполняет ${run.name} с откатом, чтобы узнать состав результата. Нажмите, чтобы не ждать` : 'Редактор не видит по тексту, что возвращают: ' + list.map(w => w.name).join(', ');
  }
  // Человек сам решил выполнить функцию.
  function ask(w) {
    failed.delete(w.key);
    ran.delete(w.key);
    agreed.add(w.key);
    if (Base.on()) check(0); else setTimeout(() => Base.choose($('shape'), () => check(0)), 60);
  }
  const why = w => w.risk.length ? `откат может не всё отменить: ${w.risk.join(', ')}` : 'только читает данные';
  function menu() {
    const b = $('shape');
    if (run) return call('con.stop');
    openMenu(b, [
      'Выполнить в базе с откатом и запомнить колонки',
      ...list.map(w => [failed.has(w.key) ? 'warn' : 'play', w.name, failed.get(w.key)?.split('\n')[0] || (w.risk.length ? `Сама не запустится, ${why(w)}` : 'Только читает данные'), () => ask(w)]),
      null,
      !Base.on() && ['play', 'Подключить базу', 'Функции выполняет она', () => setTimeout(() => Base.choose(b, () => check(0)), 60)],
      ['spark', 'Выполнять самому', 'Только те, что лишь читают данные', () => { localStorage.setItem('shapes', auto() ? 'off' : 'on'); check(0); }, auto()],
    ].filter(i => i !== false));
  }
  $('shape').onclick = menu;
  let was = false;
  Base.heard(() => { const on = Base.on(); if (on !== was) { was = on; draw(); if (on) check(300); } });
  return { check, lenses, press: key => { const w = list.find(w => w.key === key); if (w) ask(w); }, onlens: f => { onlens = f; }, quiet: () => run?.done };
})();
