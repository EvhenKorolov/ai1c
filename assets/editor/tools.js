// Вкладки «Метаданные» и «Справка».
'use strict';
const Meta = (() => {
  let built = false, stale = true, kinds = {}, kind = '', sub = '', count = 0, current = null, timer;
  const fail = (box, e) => box.replaceChildren(el('div.blank', {}, el('p', { text: e.message }), /папку с выгрузкой/.test(e.message) && el('button.primary', { onclick: () => send({ type: 'settings' }) }, icon('folder', 16), 'Открыть настройки')));
  function build() {
    built = true;
    $('t-meta').append(el('div.bar', {}, el('input', { id: 'mfind', type: 'search', spellcheck: 'false', placeholder: 'Имя, синоним или вид объекта', 'aria-label': 'Найти объект' }), el('button.chip', { id: 'mkind' }), el('button.chip', { id: 'msub' })),
      el('div.browse', {}, el('div', { id: 'mlist', role: 'list' }), el('div', { id: 'mcard' })));
    $('mfind').addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(find, 150); });
    $('mkind').onclick = e => openMenu(e.currentTarget, [['tree', 'Все виды', '', () => { kind = ''; find(); }, !kind], null, ...Object.entries(kinds).map(([k, n]) => ['file', k, `объектов: ${n}`, () => { kind = k; find(); }, kind === k])]);
    $('msub').onclick = async e => {
      const b = e.currentTarget, list = await call('subsystems').catch(() => []);
      openMenu(b, [['tree', 'Все подсистемы', '', () => { sub = ''; find(); }, !sub], null, ...list.map(s => ['folder', s, '', () => { sub = s; find(); }, sub === s])]);
    };
    $('mcard').append(el('div.blank', {}, icon('tree', 30), el('p', { text: 'Выберите объект: реквизиты с типами, движения, права ролей, подписки и готовый код' })));
  }
  async function find() {
    const n = ++count;
    $('mkind').replaceChildren(icon('filter', 13), el('span', { text: kind || 'Все виды' }), icon('down', 13));
    $('msub').replaceChildren(icon('group', 13), el('span', { text: sub || 'Все подсистемы' }), icon('down', 13));
    try {
      const v = await call('objects', { text: $('mfind').value, kind, name: sub });
      if (n !== count) return;
      stale = false;
      kinds = v.kinds;
      $('mlist').replaceChildren(...v.list.map(([k, name, title]) => el('button.row' + (current === `${k}.${name}` ? '.on' : ''), { role: 'listitem', onclick: e => { $('mlist').querySelector('.on')?.classList.remove('on'); e.currentTarget.classList.add('on'); show(k, name); } }, el('span.what', {}, el('b', { text: name }), el('small', { text: title && title !== name ? `${k}, ${title}` : k })))),
        ...(v.total > v.list.length ? [el('p', { text: `Показано ${v.list.length} из ${v.total}. Уточните поиск` })] : v.total ? [] : [el('p', { text: 'Ничего не найдено.' })]));
    } catch (e) { if (n === count) fail($('mlist'), e); }
  }
  const attrs = (name, list, open) => list?.length > 0 && el('details', { open }, el('summary', { text: `${name}: ${list.length}` }), el('table', {}, ...list.map(a => el('tr', {}, el('td', { text: a.name, title: a.title || '' }), el('td', { text: a.types.join(', ') })))));
  const plain = (name, list, f) => list?.length > 0 && el('details', {}, el('summary', { text: `${name}: ${list.length}` }), ...list.map(f));
  const row = (a, b, f) => el('div.pair', {}, f ? el('button.link', { onclick: f, text: a }) : el('span', { text: a }), b && el('small', { text: b }));
  async function show(k, name) {
    current = `${k}.${name}`;
    const box = $('mcard');
    let o;
    try { o = await call('object', { kind: k, name }); } catch (e) { return fail(box, e); }
    if (current !== `${k}.${name}`) return;
    const jump = full => { const [a, b] = full.split('.'); return b && (() => show(a, b)); };
    const made = el('div.made', {}), used = el('div', {});
    const flags = !k.startsWith('Регистр') ? '' : [o.periodic && 'периодический', o.recorder && 'подчинён регистратору', k === 'РегистрНакопления' && (o.balance ? 'остатки' : 'обороты'), o.correspondence && 'корреспонденция'].filter(Boolean).join(', ');
    let doc = o.documents?.[0] || '';
    const write = async what => {
      try {
        const v = await call('register', { kind: k, name, what, doc });
        const block = (t, code, f) => el('div.block', {}, el('div.cap', {}, el('span', { text: t }), el('button.small', { onclick: () => send({ type: 'copy', text: code }) }, icon('copy', 14), 'Копировать'), el('button.small.primary', { onclick: f }, 'В редактор')), el('pre', {}, ...hl(code)));
        made.replaceChildren(...[v.query && block('Запрос', v.query, () => Query.open(v.query)), block('Код 1С', v.code, () => Code.put(v.code))].filter(Boolean));
      } catch (e) { made.replaceChildren(el('p.bad', { text: e.message })); }
      made.scrollIntoView({ block: 'nearest' });
    };
    const usage = async e => {
      const b = e.currentTarget;
      b.disabled = true;
      used.replaceChildren(el('p', { text: 'Ищу в модулях и описаниях' }));
      try {
        const v = await call('usage', { kind: k, name });
        used.replaceChildren(el('details', { open: true }, el('summary', { text: `Где используется: ${v.total}${v.partial ? ', поиск не закончен за 40 с' : ''}` }), ...v.list.map(([f, l, t]) => el('div.use', {}, el('small', { text: `${f}${f.endsWith('.bsl') ? ', строка ' + l : ''}` }), el('code', { text: t })))));
      } catch (x) { used.replaceChildren(el('p.bad', { text: x.message })); }
      b.disabled = false;
    };
    const object = ['Справочник', 'Документ', 'Обработка', 'Отчет'].includes(k), set = ['РегистрСведений', 'РегистрНакопления'].includes(k);
    const start = ctx => { localStorage.setItem('draftctx', JSON.stringify({ title: ctx, file: '' })); send({ type: 'draft' }); };
    box.replaceChildren(...[
      el('div.name', {}, el('span.badge', { 'data-tint': k.startsWith('Регистр') ? 'green' : 'blue' }, icon(k.startsWith('Регистр') ? 'data' : 'file', 20)), el('div', {}, el('b', { text: name }), el('small', { text: [k, o.title !== name && o.title, flags].filter(Boolean).join(', ') }))),
      el('div.row', {}, el('button.small', { onclick: usage }, icon('search', 14), 'Где используется'), (object || set) && el('button.small', { title: 'Новый код с подсказками по реквизитам этого объекта', onclick: () => start(`${k} ${name}: ${object ? 'Модуль объекта' : 'Модуль набора записей'}`) }, icon('plus', 14), object ? 'Писать модуль объекта' : 'Писать модуль набора')),
      o.actions?.length > 0 && el('div.gen', {}, el('small', { text: 'Готовый код' }), o.documents && el('button.chip', { title: 'Документ, из которого берутся значения', onclick: e => { const b = e.currentTarget; openMenu(b, [['close', 'Без документа', '', () => { doc = ''; b.lastChild.textContent = 'Без документа'; }, !doc], ...o.documents.map(d => ['doc', d, '', () => { doc = d; b.lastChild.textContent = d; }, d === doc])]); } }, icon('doc', 14), el('span', { text: doc || 'Без документа' })), el('div.row', {}, ...o.actions.map(([id, t]) => el('button.small', { onclick: () => write(id) }, t)))),
      made, used,
      attrs('Измерения', o.dims, true), attrs('Ресурсы', o.res, true), attrs('Реквизиты', o.attrs, true), ...(o.sections || []).map(s => attrs(`Табличная часть ${s.name}`, s.attrs)), plain('Предопределённые', o.fixed, f => row(f)),
      plain('Значения', o.values, v => row(typeof v === 'string' ? v : v.name, v.title)), plain('Таблицы для запросов', o.tables, t => row(`${k}.${name}.${t.name}`, t.args.join(', '))),
      plain('Методы', o.exports, m => row(m.name, m.params?.join(', '))), ...(o.rows || []).map(([a, b]) => row(a, b)),
      plain('Движения', o.moves, m => row(m, '', jump(m))), plain('Документы с движениями', o.documents, d => row(d, '', () => show('Документ', d))), plain('Владельцы', o.owners, m => row(m, '', jump(m))), plain('Формы', o.forms, f => row(f)),
      plain('Подписки на события', o.subscriptions, s => row(s.name, `${s.event}: ${s.handler}`)), plain('Права ролей', o.rights, r => row(r.role, r.rights.join(', ') + (r.limited ? '. С ограничением строк' : ''))), plain('Подсистемы', o.subsystems, s => row(s)),
    ].filter(Boolean));
    box.scrollTop = 0;
  }
  return { shown() { if (!built) build(); if (stale) find(); $('mfind').focus(); }, open: (k, name) => show(k, name), seek(q) { if (!built) build(); $('mfind').value = q; kind = sub = ''; find().then(() => { const b = $('mlist').querySelectorAll('button.row'); if (b.length && (b.length === 1 || b[0].querySelector('b').textContent.toLowerCase() === q.split('.').at(-1).trim().toLowerCase())) b[0].click(); }); }, reset() { stale = true; if (built && tab === 'meta') find(); } };
})();

const Syntax = (() => {
  let built = false, version = '', error = '', timer, count = 0;
  const wrong = () => error ? el('p.bad', { text: error }) : null;
  function build() {
    built = true;
    $('t-help').append(el('div.bar', {}, el('input', { id: 'hfind', type: 'search', spellcheck: 'false', placeholder: 'Метод, свойство или тип: СтрНайти, ТаблицаЗначений.Найти', 'aria-label': 'Найти в справке' }), el('small', { id: 'hver' })), el('div', { id: 'hlist' }));
    $('hfind').addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(find, 150); });
  }
  async function find() {
    const q = $('hfind').value.trim(), n = ++count;
    $('hver').textContent = version && `Платформа ${version}`;
    if (!q || error) return $('hlist').replaceChildren(wrong() || el('div.blank', {}, icon('help', 30), el('p', { text: 'Справка платформы, которая стоит на этом компьютере. В редакторе: Ctrl+F1 на слове' })));
    const v = await call('help', { text: q }).catch(e => ({ list: [], failed: e.message }));
    if (n !== count) return;
    const params = m => m.params.map(p => p.optional ? `[${p.name}]` : p.name).join(', ');
    $('hlist').replaceChildren(...[v.failed && el('p.bad', { text: v.failed }), v.kind && el('div.kind', {}, el('b', { text: `${v.kind.name} (${v.kind.en})` }), v.kind.about && el('p', { text: v.kind.about })),
      ...v.list.map((m, i) => el('details', { open: i === 0 && v.list.length < 4 }, el('summary', {}, el('b', { text: (m.owner ? m.owner + '.' : '') + m.name }), el('small', { text: m.method ? `(${params(m)})` : m.types.join(', ') })),
        el('p', { text: m.about }), m.params.length > 0 && el('table', {}, ...m.params.map(p => el('tr', {}, el('td', { text: p.name + (p.optional ? ', необязательный' : '') }), el('td', { text: [p.types.join(', '), p.about].filter(Boolean).join('. ') })))),
        m.types.length > 0 && el('p', { text: `${m.method ? 'Возвращает' : 'Тип'}: ${m.types.join(', ')}` }), el('small', { text: [m.en, m.server && m.client ? 'сервер и клиент' : m.server ? 'только сервер' : m.client ? 'только клиент' : ''].filter(Boolean).join(', ') }))),
      !v.kind && !v.list.length && !v.failed && el('p', { text: 'Ничего не найдено.' })].filter(Boolean));
  }
  return {
    shown() { if (!built) build(); find(); $('hfind').focus(); },
    word(w) { if (!built) build(); $('hfind').value = w; showTab('help'); },
    state(m) { version = m.version || ''; error = m.error || ''; if (built) find(); },
  };
})();
