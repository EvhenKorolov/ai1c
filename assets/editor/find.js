// Вкладка «Поиск»: текст во всех модулях выгрузки или методы по смыслу вопроса, без модели.
'use strict';
const Finder = (() => {
  const KINDS = [['word', 'Слово целиком', 'Не показывать имена, в которых слово только часть'], ['code', 'Без комментариев', 'Пропускать пояснения после //'], ['case', 'Регистр', 'Различать большие и маленькие буквы'], ['regex', 'Выражение', 'Искать по регулярному выражению']];
  let built = false, how = new Set(), found = null, failed = '', going = false, count = 0, mode = 'text', near = null, picked = null, thinking = false;
  function build() {
    built = true;
    $('t-find').append(el('form.bar', { onsubmit: e => { e.preventDefault(); run(); } },
      el('input', { id: 'ffind', type: 'search', spellcheck: 'false', placeholder: 'Текст в коде всей конфигурации', 'aria-label': 'Что найти в коде' }),
      el('input', { id: 'fonly', type: 'search', spellcheck: 'false', placeholder: 'Во всех модулях', title: 'Слова из названия модуля, например «документ заказ»', 'aria-label': 'В каких модулях искать' }), el('button.primary', { id: 'fgo', 'aria-label': 'Найти' }, icon('search', 16), el('span', { text: 'Найти' }))),
      el('div', { id: 'fhead' }), el('div', { id: 'flist', role: 'list' }));
  }
  // Поиск по смыслу. Первый раз читает все модули, дальше отвечает сразу.
  async function sense(text, n, again) {
    [going, failed, picked, thinking] = [true, '', null, false];
    draw();
    const watch = setInterval(async () => {
      const v = await call('sense.progress').catch(() => null);
      if (n === count && going && v?.[1] && $('fnow')) $('fnow').textContent = `Читаю модули: ${v[0].toLocaleString('ru')} из ${v[1].toLocaleString('ru')}. Так только в первый раз`;
    }, 400);
    try { const v = await call('sense', { text, name: $('fonly').value, kind: again ? 'again' : '' }); if (n === count) near = v; } catch (e) { if (n === count) [near, failed] = [null, e.message]; }
    clearInterval(watch);
    if (n !== count) return;
    going = false;
    draw();
  }
  async function choose() {
    const n = count, list = near.list.slice(0, 30);
    [thinking, failed] = [true, ''];
    draw();
    try { const v = await call('sense.ai', { text: $('ffind').value.trim(), list: list.map(h => [h[3], h[0], h[4]]) }); if (n === count) picked = v; } catch (e) { if (n === count) failed = e.message; }
    if (n !== count) return;
    thinking = false;
    draw();
  }
  async function run(again) {
    const text = $('ffind').value.trim(), n = ++count;
    if (!text) return $('ffind').focus();
    // Вставлена ошибка 1С: сразу открываем её строку.
    if (/\{[^{}]*[\p{L}\d_]+\.[\p{L}\d_.]+\(\d+/u.test(text)) {
      try { const v = await call('log.place', { text }); return Code.open({ title: v.title, text: v.text, writable: false, line: v.line }); } catch (e) { failed = e.message; return draw(); }
    }
    if (mode === 'near') return sense(text, n, again === true);
    [going, failed] = [true, ''];
    draw();
    try {
      const v = await call('find', { text, name: $('fonly').value, kind: [...how].join(' ') });
      if (n !== count) return;
      found = v;
    } catch (e) { if (n !== count) return; [found, failed] = [null, e.message]; }
    going = false;
    draw();
  }
  async function open(path, line) {
    try {
      const v = await call('audit.open', { name: path });
      Code.open({ title: v.title, text: v.text, writable: false, line: line + 1 });
    } catch (e) { failed = e.message; draw(); trouble(failed); }
  }
  function set(m) { if (m === mode) return; mode = m; count++; going = thinking = false; failed = ''; tune(); $('ffind').value.trim() ? run() : draw(); $('ffind').focus(); }
  function tune() { $('ffind').placeholder = mode === 'near' ? 'Что делает код: «сумма прописью», «отправка письма клиенту»' : 'Текст в коде всей конфигурации'; }
  const modes = () => el('div.seg', { role: 'radiogroup', 'aria-label': 'Как искать' }, ...[['text', 'По тексту', 'search'], ['near', 'По смыслу', 'bulb']].map(([m, t, i]) => el('button', { role: 'radio', 'aria-checked': String(mode === m), onclick: () => set(m) }, icon(i, 14), t)));
  const setup = () => el('button', { onclick: () => send({ type: 'settings' }) }, icon('folder', 16), 'Открыть настройки');
  function drawNear(nf, list) {
    $('fhead').replaceChildren(...[el('div.kinds', {}, modes(), near && !going && el('button.chip', { title: 'Если модули менялись, а выгрузка целиком не обновлялась', onclick: () => run(true) }, icon('again', 14), 'Перечитать модули')),
      failed && el('p.bad', { text: failed }), failed && /папку с выгрузкой/.test(failed) && setup(),
      going ? el('div.kinds', {}, el('small', { id: 'fnow', role: 'status', text: 'Ищу подходящие методы' }), el('button.small', { onclick: () => call('sense.stop') }, icon('stop', 14), 'Остановить'))
        : near && el('div.kinds', {}, el('small', { role: 'status', text: near.list.length ? `Похожих методов: ${nf(near.list.length)}, просмотрено ${nf(near.methods)}` : 'Ничего похожего. Попробуйте другие слова' }),
          near.list.length > 2 && el('button.small', { disabled: thinking || S.running, title: S.local ? 'Модель на этом компьютере выберет из найденного самое подходящее' : 'Имена методов и их описания уйдут выбранной модели', onclick: choose }, icon('spark', 14), thinking ? 'Модель выбирает' : 'Отобрать с AI'))].filter(Boolean));
    if (going) return;
    if (!near) return list.replaceChildren(failed ? '' : el('div.blank', {}, icon('search', 30), el('p', { text: 'Опишите обычными словами, что должен делать код. Имя метода знать не нужно. Поиск идёт на этом компьютере, из чата: /смысл вопрос' })));
    const row = h => el('button.sense', { role: 'listitem', title: h[1], onclick: () => open(h[1], h[2]) }, el('i', { style: `--k:${h[5]}%`, title: `Близость к вопросу: ${h[5]} из 100` }), el('span', {}, el('b', { text: h[3] }), h[4] && el('span', { text: h[4] }), el('small', { text: `${h[0]}, строка ${h[2] + 1}${h[6] ? ', экспорт' : ''}` })));
    const best = picked?.map(i => near.list[i]).filter(Boolean) || [];
    list.replaceChildren(...[picked && (best.length ? el('h4', { text: 'Выбор модели' }) : el('p', { text: 'Модель не нашла среди этих методов подходящего' })), ...best.map(row), best.length > 0 && el('h4', { text: 'Остальные' }), ...near.list.filter(h => !best.includes(h)).map(row)].filter(Boolean));
    list.scrollTop = 0;
  }
  function draw() {
    const nf = n => n.toLocaleString('ru'), list = $('flist');
    if (mode === 'near') return drawNear(nf, list);
    $('fhead').replaceChildren(...[
      el('div.kinds', {}, modes(), ...KINDS.map(([k, name, about]) => el('button.chip' + (how.has(k) ? '.on' : ''), { title: about, 'aria-pressed': String(how.has(k)), onclick: () => { how.has(k) ? how.delete(k) : how.add(k); found && $('ffind').value.trim() ? run() : draw(); } }, icon({ word: 'rename', code: 'code', case: 'format', regex: 'regex' }[k], 14), name))),
      failed && el('p.bad', { text: failed }), failed && /папку с выгрузкой/.test(failed) && el('button', { onclick: () => send({ type: 'settings' }) }, icon('folder', 16), 'Открыть настройки'),
      going ? el('small', { role: 'status', text: 'Ищу в модулях' }) : found && el('small', { role: 'status', text: found.total ? `Строк: ${nf(found.total)}, модулей: ${nf(found.modules)}${found.partial ? '. За минуту просмотрены не все модули' : ''}` : found.partial ? 'За минуту ничего не нашлось, просмотрены не все модули' : 'Ничего не найдено' }),
    ].filter(Boolean));
    if (going) return;
    if (!found) return list.replaceChildren(failed ? '' : el('div.blank', {}, icon('search', 30), el('p', { text: 'Поиск по коду всех модулей выгрузки. Модель для этого не нужна. Из чата: /найти текст или /где ИмяМетода' })));
    const out = [];
    let last = null, box;
    for (const [title, path, line, text, [a, b]] of found.list) {
      if (path !== last) { last = path; out.push(box = el('details', { open: out.length < 12 }, el('summary', { title: path }, el('b', { text: title }), el('small', {})))); }
      box.append(el('button.hit', { role: 'listitem', onclick: () => open(path, line) }, el('small', { text: line + 1 }), el('code', {}, text.slice(0, a), el('mark', { text: text.slice(a, b) }), text.slice(b))));
    }
    out.forEach(d => { d.querySelector('summary small').textContent = d.children.length - 1; });
    if (found.total > found.list.length) out.push(el('p', { text: `Показано ${nf(found.list.length)} строк из ${nf(found.total)}. Уточните текст или модуль` }));
    list.replaceChildren(...out);
    list.scrollTop = 0;
  }
  return {
    shown() { if (!built) { build(); draw(); } $('ffind').focus(); },
    // Открыть вкладку и сразу искать. kinds: включённые условия.
    go(text, kinds = '') { setHome(false); if (S.view === 'chat') send({ type: 'view', v: 'split' }); showTab('find'); mode = 'text'; tune(); how = new Set(kinds.split(' ').filter(Boolean)); $('ffind').value = text; $('fonly').value = ''; run(); },
    near(text) { setHome(false); if (S.view === 'chat') send({ type: 'view', v: 'split' }); showTab('find'); mode = 'near'; near = null; tune(); draw(); $('ffind').value = text || ''; $('fonly').value = ''; if (text) run(); },
  };
})();
