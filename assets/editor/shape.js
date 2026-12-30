// Состав того, что возвращают функции. Если по тексту он не виден, функцию выполняет подключённая база.
'use strict';
const Shapes = (() => {
  // Ключ меняется вместе с текстом функции: после правки опасная функция снова ждёт разрешения.
  const failed = new Map(), agreed = new Set(), ran = new Set();
  let list = [], timer, turn = 0, run = null, looking = false;
  let onlens = () => {};
  // Кнопка стоит и над функцией, и над строкой, где её вызывают. Читающую подключённая база выполнит сама.
  function title(w) {
    if (run?.key === w.key) return 'Узнаю колонки, подождите';
    if (failed.has(w.key)) return `▶ Выполнить ещё раз. Не вышло: ${failed.get(w.key).split('\n')[0].slice(0, 90)}`;
    if (w.risk.length) return `▶ Выполнить с откатом. Не только читает: ${w.risk.join(', ')}`;
    return Base.opening() ? 'Открываю базу, чтобы узнать колонки' : Base.on() ? '▶ Узнать колонки' : '▶ Узнать колонки: подключить базу';
  }
  const lenses = () => list.filter(w => run?.key === w.key || !Base.on() || !ready(w)).flatMap(w => {
    const at = [...new Set([w.line, ...w.calls])].map(line => ({ line, title: title(w), key: w.key }));
    // Рядом с вызовом: какие поля формы нужны функции и что в них сейчас.
    const form = w.lack.length ? `✎ Заполнить на форме: ${w.lack.join(', ')}` : w.have.length ? `✎ С формы: ${w.have.join(', ')}` : '';
    return form ? at.concat(w.calls.map(line => ({ line, title: form.length > 140 ? form.slice(0, 140) + '…' : form, fill: true }))) : at;
  });
  const auto = () => localStorage.getItem('shapes') !== 'off';
  const allowed = w => agreed.has(w.key);
  const ready = w => !failed.has(w.key) && !ran.has(w.key) && (allowed(w) || auto() && w.used && !w.risk.length);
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
    run = { name: w.name, key: w.key };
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
    Fill.draw();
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
  return { check, lenses, press: key => { const w = list.find(w => w.key === key); if (w) ask(w); }, onlens: f => { onlens = f; }, quiet: () => run?.done, lack: () => [...new Set(list.flatMap(w => w.lack))] };
})();
