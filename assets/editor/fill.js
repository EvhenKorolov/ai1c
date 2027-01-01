// Значения с формы обработки: открыть её в базе, подсказать, что заполнить, прочитать введённое.
'use strict';
const Fill = (() => {
  // step: opening, fill, lost, fail. Полоса живёт, пока открыт тот же контекст.
  let step = '', why = '', busy = false, again = false, open = false, whose = '', got = '', began = 0, at = 'queue', tick, shown = false, dropped = false;
  const now = () => Near.now(), id = () => now().file + '|' + now().title.split(': ')[0];
  const name = () => now().title.split(': ')[0] || 'обработка';
  const own = () => /^(Внешн|Обработка|Отч)/.test(now().title);
  const ask = (what, asked) => call(what, { asked, again: what === 'form.open' && again, title: now().title, file: now().file, text: Code.now().text });
  const list = l => l.length > 6 ? l.slice(0, 6).join(', ') + ` и ещё ${l.length - 6}` : l.join(', ');
  // Полоса говорит, чего ждём: иначе долгое открытие похоже на зависание.
  function opening() {
    const s = Math.floor((Date.now() - began) / 1000), t = s < 3 ? '' : `, ${s} с`;
    if (s < 3) return `Открываю форму в базе: ${name()}`;
    if (at === 'queue') return `1С ещё не взялась за форму${t}. Она выполняет прошлый код или ждёт ответа в своём окне. Код можно прервать там клавишами Ctrl+Break`;
    if (at === 'make') return `1С готовит форму ${name()}${t}. Если 1С что-то спросила, ответьте в её окне`;
    return `1С открывает форму ${name()}${t}. Если 1С что-то спросила, ответьте в её окне`;
  }
  async function watch() {
    clearTimeout(tick);
    if (step !== 'opening') return;
    at = await call('form.step').catch(() => at);
    if (step !== 'opening') return;
    // Вопрос 1С не виден, пока её окно свёрнуто. Показываем его один раз.
    if (!shown && at !== 'queue' && Date.now() - began > 5000) { shown = true; call('form.bring').catch(() => {}); }
    draw();
    tick = setTimeout(watch, 1000);
  }
  const drop = () => { dropped = true; call('con.stop'); };
  function draw() {
    const b = $('fill');
    if (step && whose !== id()) step = '';
    b.hidden = !step;
    if (!step) return;
    const lack = Shapes.lack(), btn = (i, text, f, main) => el('button.small' + (main ? '.primary' : ''), { onclick: f, disabled: busy }, icon(i, 14), text);
    const what = {
      opening: opening(),
      fill: lack.length ? `Заполните на форме в 1С: ${list(lack)}. После последнего поля нажмите Tab и вернитесь сюда` : `${got || 'Значения взяты'}. Можно изменить их на форме и вернуться сюда`,
      lost: own() ? `Форма закрыта: ${name()}. Откройте её, чтобы ввести значения` : `Откройте в базе ${name()} и заполните${lack.length ? ': ' + list(lack) : ' нужные поля'}. Затем возьмите значения`,
      fail: why,
    }[step];
    b.className = step === 'fail' ? 'bad' : '';
    b.replaceChildren(icon(step === 'opening' ? 'clock' : step === 'fail' ? 'warn' : 'form', 16), el('span', { text: what }),
      ...step === 'opening' ? [el('button.small', { onclick: () => call('form.bring').catch(() => {}) }, icon('window', 14), 'Показать 1С'), el('button.small', { onclick: drop }, icon('close', 14), 'Отменить')] : [step === 'fill' ? btn('eye', 'Показать форму', start) : own() && btn('form', 'Открыть форму', start, true), (step === 'fill' || !own()) && btn('get', 'Взять значения', () => read(true), true)].filter(Boolean),
      el('button.tool', { title: 'Скрыть', 'aria-label': 'Скрыть', onclick: () => { if (step === 'opening') drop(); step = ''; draw(); } }, icon('close', 14)));
  }
  const fail = e => { step = 'fail'; why = 'Форма не открылась. ' + e.message.split('\n').slice(0, 2).join(' '); draw(); };
  // fresh: файл обработки записан заново, открытую форму нужно заменить новой.
  function start(fresh) {
    if (busy) return;
    again = fresh === true;
    if (!now().title) return Code.say('Выберите обработку или отчёт кнопкой «Контекст»: без этого неизвестно, какую форму открыть', true);
    Base.need($('near'), show);
  }
  async function show() {
    whose = id();
    // Документ или справочник человек выбирает в базе сам.
    if (!own()) return read(true);
    busy = true; step = 'opening'; began = Date.now(); at = 'queue'; shown = dropped = false;
    draw();
    tick = setTimeout(watch, 1000);
    // Функция, которую база сейчас выполняет, без значений формы всё равно не нужна.
    await Shapes.yield();
    if (dropped) { busy = false; step = ''; return draw(); }
    try { const v = await ask('form.open'); busy = false; open = true; again = false; step = 'fill'; took(v); } catch (e) { busy = false; if (dropped) { step = ''; draw(); } else fail(e); }
    Shapes.check(0);
  }
  function took(v) {
    got = `Прочитано полей: ${v.count}`;
    draw();
    if (v.changed) { Shapes.check(0); Values.refresh(); }
  }
  // Сами читаем, только если форму открывали отсюда: чужие окна без просьбы не трогаем.
  async function read(asked) {
    if (busy || !Base.on() || !asked && (!open || whose !== id() || Base.working() || Runner.busy() || Shapes.quiet())) return;
    if (asked) whose = id();
    busy = true;
    if (asked) draw();
    try {
      const v = await ask('form.read', Boolean(asked));
      busy = false;
      if (v) { open = true; if (asked || step === 'lost') step = 'fill'; took(v); } else { open = false; if (asked || step === 'fill') step = 'lost'; draw(); }
    } catch (e) { busy = false; if (asked) fail(e); else draw(); }
  }
  addEventListener('focus', () => setTimeout(read, 150));
  Base.heard(() => { if (!Base.on()) { open = false; if (step && !busy) step = ''; draw(); } });
  return { start, draw, opens: own };
})();
