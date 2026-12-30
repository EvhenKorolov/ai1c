// Значения с формы обработки: открыть её в базе, подсказать, что заполнить, прочитать введённое.
'use strict';
const Fill = (() => {
  // step: opening, fill, lost, fail. Полоса живёт, пока открыт тот же контекст.
  let step = '', why = '', busy = false, open = false, whose = '', got = '';
  const now = () => Near.now(), id = () => now().file + '|' + now().title.split(': ')[0];
  const name = () => now().title.split(': ')[0] || 'обработка';
  const own = () => /^(Внешн|Обработка|Отч)/.test(now().title);
  const ask = what => call(what, { title: now().title, file: now().file, text: Code.now().text });
  const list = l => l.length > 6 ? l.slice(0, 6).join(', ') + ` и ещё ${l.length - 6}` : l.join(', ');
  function draw() {
    const b = $('fill');
    if (step && whose !== id()) step = '';
    b.hidden = !step;
    if (!step) return;
    const lack = Shapes.lack(), btn = (text, f, main) => el('button.small' + (main ? '.primary' : ''), { text, onclick: f, disabled: busy });
    const what = {
      opening: `Открываю форму в базе: ${name()}`,
      fill: lack.length ? `Заполните на форме в 1С: ${list(lack)}. После последнего поля нажмите Tab и вернитесь сюда` : `${got || 'Значения взяты'}. Можно изменить их на форме и вернуться сюда`,
      lost: own() ? `Форма закрыта: ${name()}. Откройте её, чтобы ввести значения` : `Откройте в базе ${name()} и заполните${lack.length ? ': ' + list(lack) : ' нужные поля'}. Затем возьмите значения`,
      fail: why,
    }[step];
    b.className = step === 'fail' ? 'bad' : '';
    b.replaceChildren(icon(step === 'opening' ? 'clock' : step === 'fail' ? 'warn' : 'form', 16), el('span', { text: what }),
      ...step === 'opening' ? [] : [step === 'fill' ? btn('Показать форму', start) : own() && btn('Открыть форму', start, true), (step === 'fill' || !own()) && btn('Взять значения', () => read(true), true)].filter(Boolean),
      el('button.tool', { title: 'Скрыть', 'aria-label': 'Скрыть', onclick: () => { step = ''; draw(); } }, icon('close', 14)));
  }
  const fail = e => { step = 'fail'; why = 'Форма не открылась. ' + e.message.split('\n').slice(0, 2).join(' '); draw(); };
  function start() {
    if (busy) return;
    if (!now().title) return Code.say('Выберите обработку или отчёт кнопкой «Контекст»: без этого неизвестно, какую форму открыть', true);
    Base.need($('near'), show);
  }
  async function show() {
    whose = id();
    // Документ или справочник человек выбирает в базе сам.
    if (!own()) return read(true);
    busy = true; step = 'opening'; draw();
    // Функция могла ещё выполняться: форма откроется после неё.
    await Shapes.quiet();
    try { const v = await ask('form.open'); busy = false; open = true; step = 'fill'; took(v); } catch (e) { busy = false; fail(e); }
  }
  function took(v) {
    got = `Прочитано полей: ${v.count}`;
    draw();
    if (v.changed) Shapes.check(0);
  }
  // Сами читаем, только если форму открывали отсюда: чужие окна без просьбы не трогаем.
  async function read(asked) {
    if (busy || !Base.on() || !asked && (!open || whose !== id() || Base.working() || Runner.busy() || Shapes.quiet())) return;
    if (asked) whose = id();
    busy = true;
    if (asked) draw();
    try {
      const v = await ask('form.read');
      busy = false;
      if (v) { open = true; if (asked || step === 'lost') step = 'fill'; took(v); } else { open = false; if (asked || step === 'fill') step = 'lost'; draw(); }
    } catch (e) { busy = false; if (asked) fail(e); else draw(); }
  }
  addEventListener('focus', () => setTimeout(read, 150));
  Base.heard(() => { if (!Base.on()) { open = false; if (step && !busy) step = ''; draw(); } });
  return { start, draw, opens: own };
})();
