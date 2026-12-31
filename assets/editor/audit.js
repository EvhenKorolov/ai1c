// Вкладка «Проверка»: ошибки, медленные места и забытые методы всей выгрузки.
'use strict';
const Audit = (() => {
  const KINDS = { risk: ['Опасно', 'Код из переменных, пароли в тексте, незакрытые транзакции, проглоченные ошибки'], error: ['Ошибки', 'Вызовы несуществующих методов и ошибки в запросах'], slow: ['Медленно', 'Запросы в цикле, чтение через точку, поиск без индекса'], unused: ['Не используются', 'Имя метода не встречается в модулях, формах, заданиях и подписках. Перед удалением проверьте внешние обработки'] };
  let built = false, going = false, found = null, kind = 'error', failed = '';
  function build() {
    built = true;
    $('t-audit').append(el('form.bar', { onsubmit: e => { e.preventDefault(); going ? call('audit.stop') : run(); } },
      el('input', { id: 'afind', type: 'search', spellcheck: 'false', placeholder: 'Вся конфигурация или часть имени объекта', 'aria-label': 'Какие объекты показать' }), el('button.primary', { id: 'ago' }), el('span', { id: 'asave' })),
      el('div', { id: 'ahead' }), el('div', { id: 'alist', role: 'list' }));
  }
  async function run() {
    going = true;
    failed = '';
    draw();
    const job = call('audit', { name: $('afind').value });
    const watch = setInterval(async () => {
      const v = await call('audit.progress').catch(() => null);
      if (!going || !v?.[1]) return;
      $('abar').style.width = `${v[0] / v[1] * 100}%`;
      $('anow').textContent = `Проверено файлов: ${v[0].toLocaleString('ru')} из ${v[1].toLocaleString('ru')}`;
    }, 400);
    try {
      found = await job;
      kind = found.kinds.find(k => k.total)?.id || 'error';
    } catch (e) { failed = e.message; }
    clearInterval(watch);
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
    $('ago').replaceChildren(icon(going ? 'stop' : 'shield', 16), going ? 'Остановить' : found ? 'Проверить снова' : 'Проверить');
    $('afind').disabled = going;
    $('asave').replaceChildren(...(found && !going && found.kinds.some(k => k.total) ? [tool('save', 'Сохранить отчёт для Excel', () => call('audit.save').catch(e => { failed = e.message; draw(); }))] : []));
    const head = $('ahead'), list = $('alist');
    if (going) {
      head.replaceChildren(el('div.track', {}, el('i', { id: 'abar' })), el('small', { id: 'anow', role: 'status', text: 'Читаю список модулей' }));
      return list.replaceChildren();
    }
    head.replaceChildren(...[failed && el('p.bad', { text: failed }), failed && /папку с выгрузкой/.test(failed) && el('button', { onclick: () => send({ type: 'settings' }) }, icon('folder', 16), 'Открыть настройки'),
      found && el('div.seg', { role: 'radiogroup', 'aria-label': 'Вид замечаний' }, ...found.kinds.map(k => el('button', { role: 'radio', 'aria-checked': String(k.id === kind), onclick: () => { kind = k.id; draw(); } }, icon({ risk: 'shield', error: 'error', slow: 'clock', unused: 'trash' }[k.id], 14), KINDS[k.id][0], el('small', { text: k.total.toLocaleString('ru') })))),
      found && el('small', { text: `${KINDS[kind][1]}. Модулей: ${found.modules.toLocaleString('ru')}${found.failed ? `, не разобрано файлов: ${found.failed}` : ''}` })].filter(Boolean));
    if (!found) return list.replaceChildren(failed ? '' : el('div.blank', {}, icon('shield', 30), el('p', { text: 'Проверка всех модулей выгрузки: ошибки, опасные и медленные места, методы, которые никто не вызывает. Модель для этого не нужна, файлы не меняются' })));
    const k = found.kinds.find(k => k.id === kind), out = [];
    let last = null, box;
    for (const [title, path, line, level, text, method] of k.list) {
      if (path !== last) { last = path; out.push(box = el('details', { open: out.length < 6 }, el('summary', { title: path }, el('b', { text: title }), el('small', { text: '' })))); }
      box.append(el('button.note', { role: 'listitem', onclick: () => open(path, line) }, el('i.dot', { 'data-level': String(level) }), el('span', { text }), el('small', { text: `${method && kind !== 'unused' ? method + ', ' : ''}строка ${line + 1}` })));
    }
    out.forEach(d => { d.querySelector('summary small').textContent = d.children.length - 1; });
    if (k.total > k.list.length) out.push(el('p', { text: `Показано ${k.list.length} из ${k.total.toLocaleString('ru')}. Все строки есть в отчёте для Excel, либо укажите часть имени объекта` }));
    if (!k.total) out.push(el('div.blank', {}, icon('check', 30), el('p', { text: 'Здесь замечаний нет' })));
    list.replaceChildren(...out);
    list.scrollTop = 0;
  }
  return { shown() { if (!built) { build(); draw(); } if (!going) $('afind').focus(); }, run() { showTab('audit'); if (!going) run(); } };
})();
