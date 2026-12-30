// Вкладка «Поиск»: текст во всех модулях выгрузки, без модели.
'use strict';
const Finder = (() => {
  const KINDS = [['word', 'Слово целиком', 'Не показывать имена, в которых слово только часть'], ['code', 'Без комментариев', 'Пропускать пояснения после //'], ['case', 'Регистр', 'Различать большие и маленькие буквы'], ['regex', 'Выражение', 'Искать по регулярному выражению']];
  let built = false, how = new Set(), found = null, failed = '', going = false, count = 0;
  function build() {
    built = true;
    $('t-find').append(el('form.bar', { onsubmit: e => { e.preventDefault(); run(); } },
      el('input', { id: 'ffind', type: 'search', spellcheck: 'false', placeholder: 'Текст в коде всей конфигурации', 'aria-label': 'Что найти в коде' }),
      el('input', { id: 'fonly', type: 'search', spellcheck: 'false', placeholder: 'Во всех модулях', title: 'Слова из названия модуля, например «документ заказ»', 'aria-label': 'В каких модулях искать' }), el('button.primary', { id: 'fgo', 'aria-label': 'Найти' }, icon('search', 16), el('span', { text: 'Найти' }))),
      el('div', { id: 'fhead' }), el('div', { id: 'flist', role: 'list' }));
  }
  async function run() {
    const text = $('ffind').value.trim(), n = ++count;
    if (!text) return $('ffind').focus();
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
  function draw() {
    const nf = n => n.toLocaleString('ru'), list = $('flist');
    $('fhead').replaceChildren(...[
      el('div.kinds', {}, ...KINDS.map(([k, name, about]) => el('button.chip' + (how.has(k) ? '.on' : ''), { title: about, 'aria-pressed': String(how.has(k)), text: name, onclick: () => { how.has(k) ? how.delete(k) : how.add(k); found && $('ffind').value.trim() ? run() : draw(); } }))),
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
    go(text, kinds = '') { if (S.view === 'chat') send({ type: 'view', v: 'split' }); showTab('find'); how = new Set(kinds.split(' ').filter(Boolean)); $('ffind').value = text; $('fonly').value = ''; run(); },
  };
})();
