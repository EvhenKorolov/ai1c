// Вкладка «Журнал»: журнал регистрации выбранной базы. Файлы только читаются, модель не нужна.
'use strict';
const Journal = (() => {
  const LEVELS = [['E', 'Ошибки'], ['W', 'Предупреждения'], ['I', 'Сведения'], ['N', 'Примечания']];
  const SPANS = [['1', 'Сегодня'], ['2', 'Со вчера'], ['7', 'Неделя'], ['30', 'Месяц'], ['0', 'Всё время'], ['own', 'Свой срок']];
  const nf = n => n.toLocaleString('ru'), pad = n => String(n).padStart(2, '0');
  let built = false, going = false, found = null, failed = '', base = localStorage.getItem('logbase') || '', span = '7', levels = new Set(['E', 'W']), who = '', view = 'list', count = 0, dates = ['', ''];
  const day = d => `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}`;
  function range() {
    if (span === 'own') return [dates[0] ? dates[0].replaceAll('-', '') + '000000' : '0', dates[1] ? dates[1].replaceAll('-', '') + '235959' : '99991231235959'];
    const d = new Date();
    d.setDate(d.getDate() - Number(span) + 1);
    return [span === '0' ? '0' : day(d) + '000000', '99991231235959'];
  }
  const when = t => `${t.slice(6, 8)}.${t.slice(4, 6)}.${t.slice(0, 4)} ${t.slice(8, 10)}:${t.slice(10, 12)}:${t.slice(12, 14)}`;
  const label = b => /[\\/]/.test(b) ? b.split(/[\\/]/).filter(Boolean).slice(-2).join('\\') : b;
  function build() {
    built = true;
    $('t-log').append(el('form.bar', { onsubmit: e => { e.preventDefault(); going ? call('log.stop') : run(); } },
      el('button.pick', { type: 'button', id: 'jbase', onclick: e => pickBase(e.currentTarget, 'Журнал какой базы открыть', name => { base = name; localStorage.setItem('logbase', name); who = ''; run(); }) }),
      el('input', { id: 'jtext', type: 'search', spellcheck: 'false', placeholder: 'Текст, событие, объект', 'aria-label': 'Что найти в журнале' }), el('button.primary', { id: 'jgo' }), el('span', { id: 'jsave' })),
      el('div', { id: 'jhead' }), el('div', { id: 'jlist', role: 'list' }));
  }
  async function run() {
    if (!base) return $('jbase').click();
    const n = ++count, [from, to] = range();
    [going, failed] = [true, ''];
    draw();
    const watch = setInterval(async () => {
      const v = await call('log.progress').catch(() => null);
      if (n === count && going && v?.[1] && $('jbar')) $('jbar').style.width = `${Math.min(100, v[0] / v[1] * 100)}%`;
    }, 300);
    try { const v = await call('log', { name: base, from, to, levels: [...levels].join(''), text: $('jtext').value, user: who }); if (n === count) found = v; } catch (e) { if (n === count) [found, failed] = [null, e.message]; }
    clearInterval(watch);
    if (n !== count) return;
    going = false;
    if (view === 'same' && !found?.same.length) view = 'list';
    draw();
  }
  async function go(place) {
    try { const v = await call('log.place', { text: place }); Code.open({ title: v.title, text: v.text, writable: false, line: v.line }); } catch (e) { alarm(e.message); }
  }
  // В вопрос идут событие, текст и строки модуля. Имена пользователя и компьютера не передаются.
  async function explain(r) {
    let near = '';
    if (r[11][0]) try {
      const v = await call('log.place', { text: r[11][0] }), all = v.text.split('\n'), a = Math.max(0, v.line - 26);
      near = `\n\nКод рядом, ${v.title}, строки ${a + 1}–${Math.min(all.length, v.line + 15)}, ошибка в строке ${v.line}:\n\`\`\`bsl\n${all.slice(a, v.line + 15).join('\n')}\n\`\`\``;
    } catch { /* выгрузки нет, объясним по тексту */ }
    if (S.view === 'code') send({ type: 'view', v: 'split' });
    send({ type: 'order', name: 'Разбор записи журнала', text: `Разбери запись журнала регистрации 1С: что произошло, вероятная причина, как проверить и как исправить. Чего нельзя узнать из записи, так и скажи.\n\nСобытие: ${r[2]}${r[7] ? `\nОбъект: ${r[7]}` : ''}\nТекст:\n${r[6].slice(0, 3000) || 'пусто'}${near}`, edit: false, need: false, code: null });
  }
  function csv() {
    const cell = v => `"${String(v).replaceAll('"', '""')}"`, rows = found.list.map(r => [when(r[0]), LEVELS.find(l => l[0] === r[1])?.[1] || '', r[2], r[6], r[7], r[8], r[3], r[4], r[5], r[9]].map(cell).join(';'));
    call('save', { name: 'Журнал регистрации.csv', text: '\ufeff' + [['Время', 'Уровень', 'Событие', 'Комментарий', 'Метаданные', 'Данные', 'Пользователь', 'Приложение', 'Компьютер', 'Сеанс'].map(cell).join(';'), ...rows].join('\r\n') }).catch(e => alarm(e.message));
  }
  function row(r, times) {
    const first = r[6].split('\n').map(s => s.trim()).find(Boolean) || r[8] || r[7];
    const box = el('details.rec', { role: 'listitem', 'data-level': r[1] }, el('summary', {}, el('i.dot'), el('span.when', { text: times ? `${nf(times)} раз` : when(r[0]) }), el('span.what', {}, el('b', { text: r[2] }), first && el('span', { text: first })), el('small', { text: times ? `последняя ${when(r[0])}` : r[3] })));
    // Подробности строятся, когда запись раскрыли: в списке их бывает тысяча.
    box.addEventListener('toggle', () => {
      if (!box.open || box.children.length > 1) return;
      const facts = [['Время', when(r[0])], ['Пользователь', r[3]], ['Приложение', r[4]], ['Компьютер', r[5]], ['Метаданные', r[7]], ['Данные', r[8]], ['Сеанс', r[9] || ''], ['Транзакция', { U: 'Не завершена', C: 'Зафиксирована', R: 'Отменена' }[r[10]] || '']].filter(f => f[1]);
      box.append(el('div.more', {}, r[6] && el('pre', { text: r[6] }), el('dl', {}, ...facts.flatMap(([k, v]) => [el('dt', { text: k }), el('dd', { text: String(v) })])),
        el('div.kinds', {}, ...[...new Set(r[11])].slice(0, 6).map(p => el('button.small', { title: 'Открыть строку модуля из выгрузки', onclick: () => go(p) }, icon('code', 14), p.replace(/[{}]/g, ''))),
          'EW'.includes(r[1]) && el('button.small', { disabled: S.running, title: 'Событие, текст и строки модуля уйдут выбранной модели. Имена пользователя и компьютера не передаются', onclick: () => explain(r) }, icon('spark', 14), 'Разобрать с AI'),
          el('button.small', { onclick: () => navigator.clipboard.writeText([when(r[0]), r[2], r[7], r[6]].filter(Boolean).join('\n')) }, icon('copy', 14), 'Копировать'))));
    });
    return box;
  }
  function draw() {
    const head = $('jhead'), list = $('jlist');
    $('jbase').replaceChildren(icon('data', 16), el('span', { text: base ? label(base) : 'Выбрать базу' }));
    $('jbase').title = base || 'Из списка баз 1С или папка';
    $('jgo').replaceChildren(icon(going ? 'stop' : 'search', 16), el('span', { text: going ? 'Остановить' : 'Показать' }));
    $('jsave').replaceChildren(...(found?.list.length && !going ? [tool('save', 'Сохранить показанное для Excel', csv)] : []));
    const pickSpan = el('button.pick', { onclick: e => openMenu(e.currentTarget, SPANS.map(([id, t]) => ['clock', t, '', () => { span = id; id === 'own' ? draw() : run(); }, id === span])) }, icon('clock', 15), el('span', { text: SPANS.find(s => s[0] === span)[1] }));
    const pickUser = (found?.users.length > 1 || who) && el('button.pick', { onclick: e => openMenu(e.currentTarget, [[null, 'Все пользователи', '', () => { who = ''; run(); }, !who], null, ...(found?.users || [who]).map(u => [null, u, '', () => { who = u; run(); }, u === who])]) }, icon('user', 14), el('span', { text: who || 'Все пользователи' }));
    const date = i => el('input', { type: 'date', value: dates[i], 'aria-label': i ? 'По какой день' : 'С какого дня', onchange: e => { dates[i] = e.target.value; } });
    head.replaceChildren(...[
      base && el('div.kinds', {}, pickSpan, span === 'own' && date(0), span === 'own' && date(1), pickUser, ...LEVELS.map(([id, t], i) => el('button.chip' + (levels.has(id) ? '.on' : ''), { 'aria-pressed': String(levels.has(id)), 'data-level': id, onclick: () => { levels.has(id) ? levels.delete(id) : levels.add(id); if (!levels.size) levels = new Set(LEVELS.map(l => l[0])); run(); } }, el('i.dot'), t, found && el('small', { text: nf(found.count[i]) })))),
      failed && el('p.bad', { text: failed }),
      going && el('div.track', {}, el('i', { id: 'jbar' })),
      found && !going && el('div.kinds', {}, found.same.length > 0 && el('div.seg', { role: 'radiogroup', 'aria-label': 'Как показать' }, ...[['list', 'По времени', 'clock'], ['same', 'Повторяющиеся', 'copy']].map(([v, t, i]) => el('button', { role: 'radio', 'aria-checked': String(v === view), onclick: () => { view = v; draw(); } }, icon(i, 14), t))),
        el('small', { role: 'status', text: `${found.stopped ? 'Остановлено. ' : ''}${view === 'same' ? `Повторяющихся ошибок и предупреждений: ${found.same.length}` : found.total > found.list.length ? `Показаны последние ${nf(found.list.length)} из ${nf(found.total)}` : `Записей: ${nf(found.total)}`}` }))].filter(Boolean));
    if (going) return;
    if (!found) return list.replaceChildren(failed ? '' : el('div.blank', {}, icon('clock', 30), el('p', { text: 'Журнал регистрации базы: ошибки, кто и что менял, какие ошибки повторяются чаще всего. Из ошибки можно перейти к строке модуля. Журнал только читается' }), !base && el('button.primary', { onclick: () => $('jbase').click() }, icon('data', 16), 'Выбрать базу')));
    list.replaceChildren(...(view === 'same' ? found.same.map(([n, r]) => row(r, n)) : found.list.map(r => row(r))), found.total ? '' : el('div.blank', {}, icon('check', 30), el('p', { text: 'За этот срок таких записей нет' })));
    list.scrollTop = 0;
  }
  return { shown() { if (!built) { build(); draw(); } if (!going) $('jtext').focus(); }, run(text) { showTab('log'); if (text) $('jtext').value = text; if (!going) run(); } };
})();
