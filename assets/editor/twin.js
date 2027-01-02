// Второе окно кода рядом с основным: другая вкладка, соседний модуль, метод под кареткой. Только просмотр.
'use strict';
const Twin = (() => {
  let monaco, box = null, head, pane, view = null, differ = null, compared = false, place, now = null, models = [], own = null;
  const on = () => Boolean(now);
  function build(m) {
    monaco = m;
    head = el('div.head');
    pane = el('div.pane');
    box = el('section', { id: 'twin', hidden: true, 'aria-label': 'Второе окно кода' }, head, pane);
    $('panes').append(box);
    view = m.editor.create(pane, { ...Code.options(), readOnly: true, model: null });
    Debug.equip?.(view, false);
  }
  // src: { title, tab } или { title, text, path, file, line, method }.
  function put(src) {
    Code.ready(m => {
      if (!box) build(m);
      halt();
      const old = own;
      own = null;
      now = src;
      if (src.tab) view.setModel(src.tab.model);
      else { own = m.editor.createModel(src.text, 'bsl'); own.updateOptions({ tabSize: 4, insertSpaces: false }); view.setModel(own); }
      old?.dispose();
      box.hidden = false;
      $('panes').classList.add('twins');
      if (src.line !== undefined) { view.setPosition({ lineNumber: src.line + 1, column: 1 }); view.revealLineNearTop(src.line + 1, 1); }
      draw();
    });
  }
  function halt() {
    // Редактор сравнения только прячем: если его уничтожить, у Monaco ломаются подсказки в остальных.
    differ?.setModel(null);
    compared = false;
    models.forEach(m => m.dispose());
    models = [];
    $('panes').classList.remove('compared');
  }
  function shut() {
    if (!on()) return;
    halt();
    now = null;
    view.setModel(null);
    own?.dispose();
    own = null;
    box.hidden = true;
    $('panes').classList.remove('twins');
    Code.focus();
  }
  function draw() {
    const b = (ic, t, f, more = {}) => el('button.tool' + (more.on ? '.on' : ''), { title: t, 'aria-label': t, ...(more.on === undefined ? {} : { 'aria-pressed': String(more.on) }), onclick: f }, icon(ic, 16));
    head.replaceChildren(el('button.small', { 'aria-haspopup': 'menu', title: 'Выбрать, что показать рядом', onclick: e => menu(e.currentTarget) }, icon('split', 14), el('span', { text: now.title })), el('small', { text: 'только просмотр' }), el('span.grow'),
      b('arrows', compared ? 'Закончить сравнение' : now.method ? 'Сравнить метод с тем, где каретка' : 'Сравнить: общая прокрутка и отличия', compare, { on: compared }), b('swap', 'Поменять местами: этот код станет основным', flip), b('close', 'Закрыть второе окно', shut));
  }
  const range = (lines, line) => Craft.core.methods(Craft.core.mask(lines)).find(x => line >= x.from && line <= x.to);
  function compare() {
    if (compared) { halt(); return draw(); }
    let a = Code.now().text, b = view.getModel().getValue(1), what = '';
    if (now.method) {
      const l = a.split('\n'), r = b.split('\n'), x = range(l, Code.now().at), y = range(r, view.getPosition().lineNumber - 1) || range(r, now.line);
      if (!x || !y) return Code.say('Поставьте каретку внутрь своего метода, который нужно сравнить', true);
      a = l.slice(x.from, x.to + 1).join('\n'); b = r.slice(y.from, y.to + 1).join('\n');
      what = `${x.name} и ${y.name}`;
    }
    if (!place) box.append(place = el('div.cmp', {}));
    compared = true;
    $('panes').classList.add('compared');
    models = [a, b].map(t => monaco.editor.createModel(t, 'bsl'));
    differ ||= monaco.editor.createDiffEditor(place, { ...Code.options(), readOnly: true, renderSideBySide: true, useInlineViewWhenSpaceIsLimited: true, renderSideBySideInlineBreakpoint: 560, renderOverviewRuler: true });
    differ.setModel({ original: models[0], modified: models[1] });
    draw();
    Code.say(a === b ? 'Код одинаковый' : what ? `Слева ваш метод, справа второй: ${what}` : 'Слева ваш код, справа второй');
  }
  function flip() {
    const src = now, was = Code.me(), t = Code.tabs().find(t => t === src.tab || !src.tab && Code.label(t) === src.title);
    if (src.tab === was) return Code.say('Это тот же код: поменять местами нечего');
    shut();
    if (t) Code.to(t); else Code.open({ title: src.title, text: src.text, writable: false, near: src.file ? { title: src.title, file: src.file } : undefined, line: (src.line ?? 0) + 1 });
    if (was && Code.tabs().includes(was) && Code.me() !== was) put({ title: Code.label(was), tab: was });
  }
  async function method() {
    const c = Code.now(), [, col] = Code.caret(), p = Code.editor().getPosition();
    try {
      const v = await call('definition', { text: c.text, title: Code.context(), file: Code.nearfile(), line: p.lineNumber - 1, col });
      if (v) return put({ title: v.title, text: v.text, line: v.line, method: true });
    } catch (e) { return Code.say(e.message, true); }
    Code.say('Поставьте каретку на вызов метода другого модуля', true);
  }
  async function menu(btn) {
    const near = Near.now(), list = await call('twin.list', near).catch(() => []), others = Code.tabs().filter(t => t !== Code.me());
    const open = ([path, title]) => call('twin.open', { name: path, file: near.file }).then(v => put({ ...v, path, file: near.file }), e => Code.say(e.message, true));
    openMenu(btn, ['Показать рядом', ['search', 'Метод под кареткой', 'Вызов метода из другого модуля', method], ['code', 'Этот же код', 'Другое место того же модуля', () => put({ title: Code.label(Code.me()), tab: Code.me() })],
      ...others.length ? ['Вкладки', ...others.map(t => ['code', Code.label(t), '', () => put({ title: Code.label(t), tab: t }), now?.tab === t])] : [],
      ...list.length ? ['Модули этого объекта', ...list.slice(0, 20).map(x => ['tree', near.file ? x[1] : x[1].split(': ').slice(1).join(': ') || x[1], '', () => open(x), now?.path === x[0]])] : [],
      ...on() ? [null, ['close', 'Закрыть второе окно', '', shut]] : []]);
  }
  return { menu, put, shut, on, method,
    // Чей это код: подсказки второго окна берут реквизиты его объекта, а не основного.
    whose(model) { if (!now || model !== view.getModel() || model === Code.editor()?.getModel()) return null; const t = now.tab; return t ? t.near || (t.draft && !t.extra ? null : { title: t.title, file: '' }) : { title: now.title, file: now.file || '' }; },
    // Вкладку закрывают: её текста больше не будет.
    gone(t) { if (now?.tab === t) shut(); } };
})();
