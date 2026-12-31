// Вкладка «Расширения»: сверка расширений с конфигурацией и слияние. Исходные файлы не меняются.
'use strict';
const Merge = (() => {
  const LEVELS = [['1', 'Споры', 'Перехват не сработает или два расширения мешают друг другу'], ['2', 'Проверить', 'Сработает, но типовой код изменился или порядок выполнения важен'], ['3', 'Новое', 'Объекты, которых в конфигурации нет'], ['0', 'Подходит', 'Перехваты, с которыми всё в порядке']];
  const nf = n => n.toLocaleString('ru');
  const HOW = [['plain', 'Модули для конфигурации', 'Код расширений станет обычным кодом, без перехватов'], ['ext', 'Обновить расширения', 'Подогнать «Изменение и контроль» под нынешнюю конфигурацию'], ['one', 'Одно расширение из нескольких', 'Модули и состав объектов в одной папке']];
  let built = false, going = false, found = null, failed = '', done = null, level = '1', count = 0;
  let dirs = (() => { try { return JSON.parse(localStorage.getItem('exts')) || []; } catch { return []; } })();
  const keep = () => localStorage.setItem('exts', JSON.stringify(dirs));
  function build() {
    built = true;
    $('t-ext').append(el('div.bar', { id: 'xbar' }), el('div', { id: 'xhead' }), el('div', { id: 'xlist', role: 'list' }));
  }
  const add = async list => { const fresh = list.filter(p => p && !dirs.includes(p)); if (!fresh.length) return; dirs.push(...fresh); keep(); await run(); };
  const drop = p => { dirs = dirs.filter(d => d !== p); keep(); found = null; failed = ''; dirs.length ? run() : draw(); };
  async function more(btn) {
    const near = (await call('ext.near').catch(() => [])).filter(p => !dirs.includes(p));
    openMenu(btn, [near.length ? 'Рядом с выгрузкой конфигурации' : null, ...near.map(p => ['folder', p.split(/[\\/]/).pop(), p, () => add([p])]), near.length ? null : null, ['folder', 'Выбрать папку', 'Выгрузка расширения в файлы', async () => add([await call('ext.folder')])]].filter((x, i) => x || i > 0 && near.length));
  }
  async function run() {
    const n = ++count;
    [going, failed, done] = [true, '', null];
    draw();
    try { const v = await call('ext', { text: dirs.join('\n') }); if (n === count) { found = v; level = LEVELS.map(l => l[0]).find(l => v.count[l]) || '1'; } } catch (e) { if (n === count) [found, failed] = [null, e.message]; }
    if (n !== count) return;
    going = false;
    draw();
  }
  async function open(rel, line, how, ext) {
    try {
      if (how) { const v = await call('ext.preview', { text: how === 'ext' ? ext : dirs.join('\n'), name: rel, kind: how }); return v.hunks.length ? Code.open({ ...v, writable: false, line: null }) : alarm('В этом модуле менять нечего'); }
      const v = await call('ext.open', { text: ext, name: rel });
      Code.open({ title: v.title, text: v.text, writable: false, line: line + 1 });
    } catch (e) { alarm(e.message); }
  }
  async function save(how) {
    [going, failed, done] = [true, '', null];
    draw();
    try { const v = await call('ext.save', { text: dirs.join('\n'), kind: how }); if (v) done = v; } catch (e) { failed = e.message; }
    going = false;
    draw();
  }
  function draw() {
    const list = $('xlist'), nameOf = p => found?.exts.find(e => e.path === p)?.name || p.split(/[\\/]/).pop();
    $('xbar').replaceChildren(...dirs.map(p => el('span.chip.file', { title: p }, icon('folder', 14), el('span', { text: nameOf(p) }), el('button.tool', { title: 'Убрать из списка', 'aria-label': `Убрать ${nameOf(p)} из списка`, onclick: () => drop(p) }, icon('close', 12)))),
      el('button' + (dirs.length ? '.small' : '.primary'), { disabled: going, onclick: e => more(e.currentTarget) }, icon('plus', 15), 'Добавить расширение'), el('span.grow'),
      ...(dirs.length ? [tool('again', 'Сверить снова', run), el('button.primary', { disabled: going || !found, title: 'Результат ляжет в новую папку, исходные файлы не изменятся', onclick: e => openMenu(e.currentTarget, ['Что записать в новую папку', ...HOW.filter(h => h[0] !== 'one' || dirs.length > 1).map(([id, t, about]) => ['save', t, about, () => save(id)])]) }, icon('swap', 15), el('span', { text: 'Слить' }))] : []));
    $('xhead').replaceChildren(...[
      going && el('small', { role: 'status', text: 'Сверяю модули и объекты' }), failed && el('p.bad', { text: failed }),
      failed && /папку с выгрузкой/.test(failed) && el('button', { onclick: () => send({ type: 'settings' }) }, icon('folder', 16), 'Открыть настройки'),
      done && el('p.good', { role: 'status', text: `Готово, записано изменённых модулей: ${nf(done[1])}. Список спорных мест лежит там же, в файле «Отчёт о слиянии.txt»` }), done && el('small', { text: done[0] }),
      found && !going && el('div.seg', { role: 'radiogroup', 'aria-label': 'Что показать' }, ...LEVELS.map(([id, t]) => el('button', { role: 'radio', 'aria-checked': String(id === level), onclick: () => { level = id; draw(); } }, t, el('small', { text: nf(found.count[id]) })))),
      found && !going && el('small', { text: LEVELS.find(l => l[0] === level)[2] })].filter(Boolean));
    if (going) return;
    if (!found) return list.replaceChildren(failed ? '' : el('div.blank', {}, icon('puzzle', 30), el('p', { text: 'Добавьте выгрузку расширения в файлы. Помощник сверит её с конфигурацией: какие перехваты больше не сработают, где типовой код изменился, какие расширения мешают друг другу. Затем покажет общий код и запишет его в новую папку' })));
    const out = [], rows = found.list.filter(r => String(r[0]) === level);
    let last = null, box;
    for (const [lv, ext, title, rel, line, kind, target, text] of rows) {
      const path = found.exts.find(e => e.name === ext)?.path, code = rel.endsWith('.bsl');
      if (rel !== last) {
        last = rel;
        out.push(box = el('details', { open: out.length < 12 }, el('summary', { title: rel }, el('b', { text: code ? title : target.split('.').slice(0, 2).join('.') }), el('span.grow'),
          code && el('button.small', { title: 'Каким станет модуль конфигурации вместе с кодом расширений', onclick: e => { e.preventDefault(); open(rel, 0, 'plain'); } }, icon('puzzle', 13), 'Общий код'))));
      }
      box.append(el('button.note', { role: 'listitem', disabled: !code, onclick: () => open(rel, line, '', path) }, el('i.dot', { 'data-level': String(lv) }), el('span', {}, el('b', { text: `${kind}: ${target}` }), el('br'), text), el('small', { text: found.exts.length > 1 ? ext : code ? `строка ${line + 1}` : '' })));
      if (code && kind === 'Изменение и контроль' && lv !== 0) box.append(el('button.small.fixup', { onclick: () => open(rel, 0, 'ext', path) }, icon('wand', 13), 'Показать обновлённый модуль расширения'));
    }
    if (!rows.length) out.push(el('div.blank', {}, icon('check', 30), el('p', { text: level === '1' ? 'Споров нет' : 'Здесь пусто' })));
    if (found.total > found.list.length) out.push(el('p', { text: `Показано ${nf(found.list.length)} из ${nf(found.total)}. Полный список будет в отчёте рядом с результатом` }));
    list.replaceChildren(...out);
    list.scrollTop = 0;
  }
  return { shown() { if (!built) { build(); draw(); if (dirs.length) run(); } } };
})();
