// Проверки поверх отладчика: запись хода и сравнение запусков, источник значения, выполненные строки, тесты.
'use strict';
const Probe = (() => {
  const read = (k, or) => { try { return JSON.parse(localStorage.getItem(k)) ?? or; } catch { return or; } };
  const say = (t, bad) => Code.say(t, bad), draw = () => Debug.draw(true);
  const FIELDS = ['k', 't', 'm', 'd', 'l', 'n', 'y', 'v', 'h'];
  let phase = '', picked = [null, null], cause = null, cover = null, draft = null, checking = '', serial = 0;
  const tests = read('tests', []), marks = new Map();
  const runs = read('trails', []).map(r => ({ ...r, atoms: r.atoms.map(a => Object.fromEntries(FIELDS.map((f, i) => [f, f === 't' || f === 'm' ? r.words[a[i]] : a[i]]))) }));
  function keep() {
    // Место на странице ограничено, поэтому самые старые записи уходят первыми.
    while (runs.length > 8) runs.pop();
    for (;;) {
      const list = runs.map(r => { const words = [], w = s => { const i = words.indexOf(s); return i < 0 ? words.push(s) - 1 : i; }; return { ...r, atoms: r.atoms.map(a => FIELDS.map(f => f === 't' || f === 'm' ? w(a[f]) : a[f])), words }; });
      try { localStorage.setItem('trails', JSON.stringify(list)); return; } catch { if (runs.length < 2) return say('Запись видна до закрытия программы: на диске для неё нет места'); runs.pop(); }
    }
  }
  const keepTests = () => { try { localStorage.setItem('tests', JSON.stringify(tests)); } catch { say('Тест не сохранился: на странице закончилось место', true); } };
  const source = title => call('dbg.source', { title, file: Near.now().file }).then(v => v.text);
  const idle = async () => { for (let i = 0; i < 240 && Runner.busy(); i++) await new Promise(r => setTimeout(r, 250)); if (Runner.busy()) throw new Error('Код ещё выполняется. Дождитесь его окончания'); };
  // Отпустить остановленный код и дождаться его конца.
  async function release() {
    if (Debug.stopped()) await call('dbg.mute', { on: true });
    await idle();
  }

  // ---------- запись хода ----------
  const label = c => { const l = c.text.split('\n').find(x => x.trim() && !/^\s*(\/\/|&|#)/.test(x))?.trim() || 'Код'; return l.length > 60 ? l.slice(0, 60) + '…' : l; };
  async function record(after) {
    if (phase) return say('Запись уже идёт');
    try { await release(); } catch (e) { return say(e.message, true); }
    let plan = null;
    Debug.start([], {
      async before(c) {
        phase = 'Готовлю запись';
        draw();
        plan = await Trail.plan(c.text, source);
        await call('dbg.trace', { plan: plan.plan, file: Near.now().file });
        phase = 'Записываю ход кода. Он работает медленнее обычного';
        draw();
      },
      async after(result, c) {
        const got = await call('dbg.traced').catch(() => null);
        phase = '';
        if (!got || !plan) return draw();
        const flat = Trail.flat(got.list, plan.info), run = { id: Date.now(), at: Date.now(), base: Base.name(), name: label(c), code: c.text, from: c.from, cut: got.cut, error: result?.error?.text?.slice(0, 300) || '', ...flat };
        if (!run.atoms.length) { say('Записать нечего: ни одна переменная не получила значения', true); return draw(); }
        runs.unshift(run);
        keep();
        const old = runs.slice(1).find(r => r.name === run.name) || runs.slice(1).find(r => r.code.split('\n')[0] === c.text.split('\n')[0]);
        picked = [old?.id || null, run.id];
        cause = null;
        say(run.cut ? 'Код большой: записаны первые проходы каждой строки, не весь ход' : 'Ход кода записан');
        draw();
        after?.(run);
      },
    });
  }
  const byId = id => runs.find(r => r.id === id);
  const where = (r, a) => `${a.t || 'Код из редактора'}${a.m ? ', ' + a.m : ''}, строка ${a.l + (a.t ? 0 : r.from) + 1}`;
  const value = a => `${a.v}${a.y && a.y !== a.v && !a.v.startsWith(a.y) ? ` (${a.y})` : ''}`;
  const link = (r, a) => el('button.row', { title: where(r, a), onclick: () => Debug.reveal(a.t, a.l + (a.t ? 0 : r.from)) }, el('span.ln', { text: a.l + (a.t ? 0 : r.from) + 1 }), el('span.what', { text: (r.src[a.t + '|' + a.l] || '').split('\n')[0] }), el('small', { text: a.t ? `${a.t}${a.m ? ', ' + a.m : ''}` : a.m || 'код из редактора' }));
  const title = a => a.k === 'bad' ? 'Ошибка' : a.k === 'out' ? `Возврат ${a.m}` : a.n;
  function versus() {
    const [a, b] = picked.map(byId);
    if (!a || !b || a === b) return [];
    const list = Trail.compare(a, b), out = [];
    if (a.code !== b.code) out.push(el('p', { text: 'Код этих запусков отличается, поэтому часть различий может быть из-за правок.' }));
    if (!list.length) return [...out, el('p.fact', { text: `Различий нет: совпали все значения, их ${b.atoms.length}.` })];
    const one = x => {
      const p = a.atoms[x.a], q = b.atoms[x.b];
      if (x.kind === 'value') return el('div.diff', {}, el('div', {}, el('b', { text: title(q) }), el('span', { text: p.v === q.v && p.y === q.y ? `${q.v}: содержимое отличается` : `${value(p)} → ${value(q)}` }), el('button.small', { title: 'Показать, откуда взялось это значение во втором запуске', onclick: () => trace(b, x.b) }, 'Откуда')), link(b, q));
      const side = (r, at, n, t) => n ? el('div.way', {}, el('small', { text: t }), link(r, r.atoms[at])) : el('div.way', {}, el('small', { text: `${t}: этого шага нет` }));
      return el('div.diff', {}, el('div', {}, el('b', { text: 'Код пошёл другим путём' })), side(a, x.a, x.na, 'Первый запуск'), side(b, x.b, x.nb, 'Второй запуск'));
    };
    out.push(el('div.firstdiff', {}, el('h4', { text: 'Впервые разошлись здесь' }), one(list[0])));
    if (list.length > 1) out.push(el('details.var', {}, el('summary', {}, el('b', { text: 'Дальше' }), el('span.val', { text: `различий: ${list.length - 1}${list.length >= 60 ? ' и больше' : ''}` })), ...list.slice(1).map(one)));
    return out;
  }
  const when = t => new Date(t).toLocaleString('ru', { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit', second: '2-digit' });
  const pickRun = i => el('select', { 'aria-label': i ? 'Второй запуск' : 'Первый запуск', onchange: e => { picked[i] = Number(e.target.value) || null; cause = null; draw(); } }, el('option', { value: '', text: 'Не выбран' }), ...runs.map(r => el('option', { value: r.id, selected: picked[i] === r.id, text: `${when(r.at)}, ${r.base}: ${r.name}` })));

  // ---------- откуда значение ----------
  function trace(run, i) { cause = { run, i, tree: Trail.cause(run, i) }; Code.panel('dbg'); draw(); document.querySelector('.dbg [data-id=cause]')?.scrollIntoView({ block: 'nearest' }); }
  function branch(run, n, top) {
    const a = run.atoms[n.i], bad = Trail.odd(run, n.i), many = n.steps?.length > 1 ? `Проходов: ${n.steps.length}: ${n.steps.slice(-6).map(j => run.atoms[j].v).join(', ')}` : '';
    const head = [el('b', { text: title(a) }), el('span.val', { text: value(a), title: a.v }), bad && el('span.odd', { text: bad })];
    return el('div.origin', {}, el('div.var', {}, ...head), link(run, a), many && el('small.passes', { text: many }), n.kids.length ? el('div.nest', {}, ...n.kids.map(k => branch(run, k))) : top || a.k !== 'in' ? '' : el('small.passes', { text: 'Пришло параметром' }));
  }
  // Имя, метод и строка, для которых ищут источник.
  async function why(name, t, method, line) {
    const c = Code.piece1(), fresh = runs.find(r => r.code === c.text && r.base === Base.name());
    const see = run => { const own = t ? line : line - run.from, i = Trail.last(run, name, t, method, own); if (i < 0) return say(`«${name}» при этом запуске не получала значения. Ищу в коде, который выполняется из редактора, и в методах, которые он вызывает`, true); trace(run, i); };
    if (fresh) return see(fresh);
    say(`Выполню код с записью и найду, откуда взялось «${name}»`);
    record(see);
  }
  function ask(run, tree) {
    if (S.running) return say('Модель занята', true);
    const lines = [], go = (n, d) => { const a = run.atoms[n.i]; lines.push(`${'  '.repeat(d)}${title(a)} = ${value(a)}. ${where(run, a)}: ${(run.src[a.t + '|' + a.l] || '').replace(/\s+/g, ' ').slice(0, 200)}`); n.kids.forEach(k => go(k, d + 1)); };
    go(tree, 0);
    if (S.view === 'code') send({ type: 'view', v: 'split' });
    send({ type: 'send', text: `Код 1С выполнен с записью всех изменений переменных. Ниже цепочка, из которой сложилось значение «${title(run.atoms[tree.i])}»: сначала само значение, с отступом то, от чего оно зависит.\n\n${lines.join('\n')}\n\nКод:\n${run.code.slice(0, 6000)}\n\nОбъясни коротко, на каком шаге значение могло стать неверным и что исправить. Если подозрительного нет, так и скажи.`, code: null });
  }

  // ---------- выполненные строки ----------
  async function lines(on, own) {
    if (on) { await call('dbg.measure', { on: true }); return; }
    phase = 'Собираю выполненные строки';
    draw();
    try {
      await call('dbg.measure', { on: false });
      const list = await call('dbg.covered'), out = [];
      for (const x of list.slice(0, 60)) {
        const text = x.title ? await source(x.title).catch(() => null) : own?.text;
        if (typeof text === 'string') out.push({ title: x.title, from: x.title ? 0 : own.from, model: x.title ? null : own.model, ...Trail.covered(text, x.lines, !x.title), count: new Map(x.lines.map(([l, n]) => [l, n])) });
      }
      cover = { list: out.filter(x => x.total).sort((a, b) => Boolean(a.title) - Boolean(b.title) || a.yes.length / a.total - b.yes.length / b.total), lost: list.length - out.length };
      if (!cover.list.length) say('Выполненных строк нет: база ничего не делала', true);
    } finally { phase = ''; }
    paintAll();
    draw();
  }
  async function covering() {
    if (phase) return say('Дождитесь конца прошлой проверки');
    try { await release(); } catch (e) { return say(e.message, true); }
    Debug.start([], {
      async before() { await call('dbg.mute', { on: true }); await lines(true); phase = 'Отмечаю выполненные строки'; draw(); },
      async after(_, c) { try { await lines(false, { text: c.text, from: c.from, model: Code.editor().getModel() }); } catch (e) { say(e.message, true); } phase = ''; await call('dbg.mute', { on: false }).catch(() => {}); draw(); },
    });
  }
  function paint(m) {
    if (!m || m.isDisposed() || m.getLanguageId() !== 'bsl') return;
    const t = Outer.title(m), x = cover?.list.find(x => x.title ? x.title === t : x.model === m), total = m.getLineCount(), R = Debug.monaco()?.Range;
    const mark = (l, cls, text) => ({ range: new R(l + x.from + 1, 1, l + x.from + 1, 1), options: { linesDecorationsClassName: cls, lineNumberHoverMessage: { value: text } } });
    marks.set(m, m.deltaDecorations(marks.get(m) || [], !x ? [] : [...x.yes.map(l => mark(l, 'covyes', `Выполнялась: ${timesOf(x.count.get(l))}`)), ...x.no.map(l => mark(l, 'covno', 'Не выполнялась ни разу'))].filter(d => d.range.startLineNumber <= total)));
  }
  const paintAll = () => Debug.monaco()?.editor.getModels().forEach(paint);

  // ---------- тесты ----------
  const PLURAL = { Справочник: 'Справочники', Документ: 'Документы', Перечисление: 'Перечисления', ПланВидовХарактеристик: 'ПланыВидовХарактеристик', ПланСчетов: 'ПланыСчетов', ПланВидовРасчета: 'ПланыВидовРасчета', БизнесПроцесс: 'БизнесПроцессы', Задача: 'Задачи', ПланОбмена: 'ПланыОбмена', РегистрНакопления: 'РегистрыНакопления', РегистрСведений: 'РегистрыСведений', РегистрБухгалтерии: 'РегистрыБухгалтерии', РегистрРасчета: 'РегистрыРасчета', Отчет: 'Отчеты', Обработка: 'Обработки' };
  async function make() {
    const f = Debug.frame();
    if (!f) return say('Тест снимается с остановленного кода. Поставьте точку в начале метода и нажмите F5', true);
    try {
      const t = f.own ? '' : f.title, text = t ? await source(t) : Debug.last().text, p = Trail.parse(text), m = p.methods.find(x => x.low === f.method.toLowerCase());
      if (!m) throw new Error('Остановитесь внутри процедуры или функции: тест проверяет один метод');
      const own = t.match(/^Общий модуль (\S+)$/), man = t.match(/^(\S+) (\S+): Модуль менеджера$/);
      if (t && !own && !man) throw new Error('Тест можно снять с кода из редактора, общего модуля и модуля менеджера. Методу формы или объекта нужна сама форма или объект');
      const direct = t && m.out, name = direct ? (own ? own[1] : `${PLURAL[man[1]] || man[1]}.${man[2]}`) + '.' + m.name : m.name;
      const set = [], bad = [];
      for (const x of m.params) { const l = await call('dbg.code', { level: f.level, text: x.name }).catch(e => (bad.push(e.message), [])); set.push(...l); }
      if (bad.length) throw new Error('Тест не получится: ' + bad.join('; '));
      const first = p.ops.find(o => o.method === m), body = `${set.join('\n')}${set.length ? '\n' : ''}${m.fn ? 'РезультатТеста = ' : ''}${name}(${m.params.map(x => x.name).join(', ')});${m.fn ? '' : `\nРезультатТеста = Новый Структура;${m.params.filter(x => !x.copy).map(x => `\nРезультатТеста.Вставить("${x.name}", ${x.name});`).join('')}`}`;
      const code = (direct ? '' : Trail.closure(text, m.name) + '\n\n') + body, risks = await call('dbg.danger', { text: code }).catch(() => []);
      draft = { id: Date.now(), name: m.name, title: t, code, base: Base.name(), risks, late: first && first.line !== f.line, fn: m.fn };
      Code.panel('dbg');
      draw();
      document.querySelector('.dbg [data-id=tests]')?.scrollIntoView({ block: 'nearest' });
    } catch (e) { say(e.message, true); }
  }
  const HASH = '\nХешТеста = Новый ХешированиеДанных(ХешФункция.SHA256);\nХешТеста.Добавить(ЗначениеВСтрокуВнутр(РезультатТеста));\nОтпечатокТеста = Строка(ХешТеста.ХешСумма);';
  const PLAIN = '\nВидТеста = ТипЗнч(РезультатТеста);\nЕсли ВидТеста = Тип("Число") Или ВидТеста = Тип("Булево") Или ВидТеста = Тип("Дата") Или ВидТеста = Тип("Строка") Тогда\n\tТекстТеста = XMLСтрока(РезультатТеста);\nИначе\n\tТекстТеста = Строка(РезультатТеста);\nКонецЕсли;';
  // Метод выполняется с откатом: в базе тест ничего не меняет.
  async function attempt(code) {
    // База может как раз узнавать состав функции.
    await Shapes.quiet();
    const r = await call('con.code', { text: code + HASH + PLAIN, line: code.split('\n').length - 1, args: [], rollback: true, limit: 100, timed: false, client: false });
    if (r.error) return { error: r.error.text };
    const v = n => r.vars.find(x => x.name.toLowerCase() === n.toLowerCase()), x = v('РезультатТеста');
    if (!v('ОтпечатокТеста')) return { error: 'База не вернула результат' };
    return { hash: v('ОтпечатокТеста').text, type: x?.type || 'Неопределено', text: x?.columns ? `${x.type}, ${rowsOf(x.total ?? x.rows.length)}` : /^(Число|Булево|Дата|Строка)$/.test(x?.type) ? v('ТекстТеста').text : x?.text || x?.type || 'Неопределено', view: x, ms: r.ms };
  }
  async function finish() {
    const d = draft;
    checking = d.id;
    draw();
    try {
      await release();
      const r = await attempt(d.code);
      if (r.error) throw new Error('Метод не выполнился: ' + r.error);
      tests.unshift({ id: d.id, name: d.name, title: d.title, code: d.code, base: d.base, hash: r.hash, type: r.type, text: r.text.slice(0, 2000), at: Date.now() });
      keepTests();
      draft = null;
      say(`Тест «${d.name}» сохранён`);
    } catch (e) { say(e.message, true); }
    if (Debug.on()) await call('dbg.mute', { on: false }).catch(() => {});
    checking = '';
    Code.panel('dbg');
    draw();
  }
  // Тесты для проверки перед сдачей. Код из редактора берём нынешний, а не тот, что был при записи теста.
  function fresh(text) {
    const p = Trail.parse(text), END = /^\s*(конецпроцедуры|конецфункции)/i;
    return tests.flatMap(t => {
      if (t.title) return [t];
      if (!p.methods.some(m => m.low === t.name.toLowerCase())) return [];
      const l = t.code.split('\n'), end = l.findLastIndex(x => END.test(x));
      return [{ ...t, code: Trail.closure(text, t.name) + '\n' + l.slice(end + 1).join('\n') }];
    });
  }
  async function pass(list, go) {
    const out = [], live = Debug.on();
    if (live) await call('dbg.mute', { on: true }).catch(() => {});
    try {
      for (const t of list) {
        if (!go()) break;
        const r = await attempt(t.code).catch(e => ({ error: e.message }));
        out.push({ name: t.name, ok: !r.error && r.hash === t.hash, error: r.error || '', want: t.text.slice(0, 120), text: (r.text || '').slice(0, 120) });
      }
    } finally { if (live) await call('dbg.mute', { on: false }).catch(() => {}); }
    return out;
  }
  async function check(list) {
    if (checking || !list.length) return;
    Code.panel('dbg');
    if (Debug.stopped()) return say('Сначала закончите остановку: Shift+F5', true);
    const my = ++serial;
    Base.need(document.querySelector('.dbg [data-id=tests] summary button') || $('codetools'), async () => {
      if (Debug.on()) await call('dbg.mute', { on: true }).catch(() => {});
      for (const t of list) {
        if (my !== serial) break;
        checking = t.id;
        draw();
        const r = await attempt(t.code).catch(e => ({ error: e.message }));
        t.last = { ok: !r.error && r.hash === t.hash, at: Date.now(), error: r.error || '', text: (r.text || '').slice(0, 2000), type: r.type || '' };
      }
      checking = '';
      if (Debug.on()) await call('dbg.mute', { on: false }).catch(() => {});
      keepTests();
      const bad = list.filter(t => !t.last?.ok).length;
      say(bad ? `Не прошло тестов: ${bad} из ${list.length}` : `Все тесты прошли: ${list.length}`, Boolean(bad));
      draw();
    }, !Base.on());
  }
  // Тест обычным кодом: его можно перенести куда угодно.
  function written(t) {
    const simple = { Число: () => t.text, Булево: () => t.text === 'true' ? 'Истина' : 'Ложь', Дата: () => `'${t.text.replace(/\D/g, '')}'`, Строка: () => `"${t.text.replace(/"/g, '""').replace(/\n/g, '\n|')}"` }[t.text.length < 1900 ? t.type : ''];
    return `// Тест метода ${t.name}${t.title ? ` (${t.title})` : ''}, база «${t.base}»\n${t.code}${simple ? '' : HASH}\n\nЕсли ${simple ? `РезультатТеста <> ${simple()}` : `ОтпечатокТеста <> "${t.hash}"`} Тогда\n\tВызватьИсключение "Тест не прошёл: ${t.name}";\nКонецЕсли;\nСообщить("Тест прошёл: ${t.name}");\n`;
  }
  function testRow(t) {
    const l = t.last, state = checking === t.id ? 'again' : !l ? 'clock' : l.ok ? 'check' : 'error';
    return el('div', {}, el('div.bprow.test', { 'data-ok': l ? String(l.ok) : '' }, icon(state, 15), el('button', { title: 'Открыть тест обычным кодом', onclick: () => Code.open({ title: `Тест ${t.name}`, text: '', fill: written(t), writable: true, draft: true, extra: true, line: written(t).split('\n').length }) }, el('span.what', { text: t.name }), el('small', { text: `${t.title || 'код из редактора'}, ${t.base}` })),
      el('button.tool', { title: 'Проверить', 'aria-label': `Проверить ${t.name}`, disabled: Boolean(checking), onclick: () => check([t]) }, icon('play', 14)), el('button.tool', { title: 'Удалить тест', 'aria-label': `Удалить тест ${t.name}`, onclick: () => { const i = tests.indexOf(t); tests.splice(i, 1); keepTests(); draw(); say(`Тест «${t.name}» удалён`); } }, icon('close', 13))),
    l && !l.ok ? el('div.testbad', {}, el('span', { text: l.error || `Ожидалось: ${t.text}${t.text === l.text ? '. Содержимое отличается' : ''}` }), !l.error && el('span', { text: `Получено: ${l.text}` })) : '');
  }

  // ---------- вид ----------
  function nodes(section) {
    const out = [], btn = (i, t, f, off, hint) => el('button.small', { disabled: off, title: hint || '', onclick: e => { e.preventDefault(); f(e); } }, icon(i, 14), t);
    if (phase) out.push(el('div.running', {}, el('i.pulse', {}), el('span', { text: phase })));
    if (cause) {
      const { run, tree, i } = cause, odd = Trail.oddities(run, i);
      out.push(section('cause', `Откуда значение: ${title(run.atoms[i])}`, [branch(run, tree, true), odd.length ? el('h4', { text: 'По пути настораживает' }) : '', ...odd.map(j => el('div.origin', {}, el('div.var', {}, el('b', { text: title(run.atoms[j]) }), el('span.val', { text: value(run.atoms[j]) }), el('span.odd', { text: Trail.odd(run, j) })), link(run, run.atoms[j]))), run.cut && el('p', { text: 'Записан не весь ход кода, цепочка может быть неполной.' }), el('div.row1', {}, btn('spark', 'Спросить модель', () => ask(run, tree)), btn('again', 'Записать заново', () => record()))], btn('close', 'Убрать', () => { cause = null; draw(); })));
    }
    if (runs.length) out.push(section('runs', `Запуски: ${runs.length}`, [el('div.versus1', {}, pickRun(0), pickRun(1)), ...versus(), runs[0].cut && el('p', { text: 'У последнего запуска записаны первые 100 проходов каждой строки.' })], btn('close', 'Очистить', () => { runs.length = 0; picked = [null, null]; cause = null; keep(); draw(); })));
    if (cover) out.push(section('cover', 'Выполненные строки', [...cover.list.map(x => el('div.bprow.cover', {}, el('button', { title: x.methods.length ? `Методы: ${x.methods.join(', ')}` : '', onclick: () => Debug.reveal(x.title, (x.no[0] ?? x.yes[0]) + x.from, x.model) }, el('span.what', { text: x.title || 'Код из редактора' }), el('small', { text: `${x.yes.length} из ${x.total}` }), el('i', {}, el('u', { style: `width:${Math.round(x.yes.length / x.total * 100)}%` })), el('b', { text: `${Math.floor(x.yes.length / x.total * 100)}%` })))), el('p', { text: `У модулей базы посчитаны только методы, которые вызывались.${cover.lost ? ` Модулей без текста в выгрузке: ${cover.lost}.` : ''}` })], btn('close', 'Убрать', () => { cover = null; paintAll(); draw(); })));
    if (draft || tests.length) out.push(section('tests', `Тесты: ${tests.length}`, [draft && el('div.dbgstop', {}, icon('check', 16), el('div', {}, el('b', { text: `Новый тест: ${draft.name}` }), el('span', { text: `Параметры записаны${draft.late ? ' такими, какие они сейчас: код уже прошёл часть метода' : ''}. Чтобы узнать правильный ответ, закончу текущую остановку и выполню метод ещё раз. Изменения в базе отменятся.${draft.risks.length ? ` Не отменится: ${draft.risks.join(', ')}.` : ''}` }), el('span.row1', {}, btn('check', 'Выполнить и сохранить', finish, Boolean(checking)), btn('close', 'Отмена', () => { draft = null; draw(); }, Boolean(checking))))), ...tests.map(testRow)], tests.length ? btn('play', 'Проверить все', () => check([...tests]), Boolean(checking)) : ''));
    return out;
  }
  function tools(st) {
    const live = Debug.stopped(), on = Debug.on();
    return ['Проверки', ['list', 'Записать ход кода', 'Все значения переменных. Два запуска можно сравнить', () => record()], ['check', 'Показать выполненные строки', 'Выполнить код и отметить, что работало, а что ни разу', covering],
      on && (st?.measuring ? ['stop', 'Закончить и показать строки', 'Отметить всё, что база выполнила с начала записи', () => lines(false, Debug.last()).catch(e => say(e.message, true))] : ['eye', 'Следить за строками всей базы', 'Поработайте в базе, потом закончите здесь же', () => lines(true).then(() => say('Поработайте в базе и выберите «Закончить и показать строки»'), e => say(e.message, true))]),
      live && ['save', 'Сделать тест из остановки', 'Параметры и результат текущего метода', make], tests.length && ['play', `Проверить тесты: ${tests.length}`, '', () => check([...tests])]].filter(Boolean);
  }
  return { nodes, tools, record, covering, make, why, paint, check, fresh, pass, sign: () => [phase, runs.length, picked, cause?.i, cause?.run.id, cover?.list.length, draft?.id, checking, tests.map(t => t.last?.at || 0), tests.length], tests: () => tests.length };
})();
