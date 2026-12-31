// Регулярные выражения для 1С: составить с AI, проверить на примере и получить готовый код.
'use strict';
const Regex = (() => {
  // Готовые: имя, выражение, пример, чем заменить.
  const READY = [
    ['Почта', String.raw`[\w.+-]+@[\w-]+(\.[\w-]+)+`, 'Пишите на info@example.com или sales@shop.example.ru'], ['Телефон', String.raw`(\+7|8)[\s(-]*(\d{3})[\s)-]*(\d{3})[\s-]*(\d{2})[\s-]*(\d{2})`, '+7 (900) 000-00-01, 8 900 000 00 02', '+7$2$3$4$5'],
    ['Дата', String.raw`(\d{2})\.(\d{2})\.(\d{4})`, 'Договор от 05.03.2026, срок до 31.12.2026', '$3$2$1'], ['Число', String.raw`-?\d+([.,]\d+)?`, 'Вес 12,5 кг, цена 990.00, остаток -3'], ['ИНН', String.raw`(?<!\d)(\d{12}|\d{10})(?!\d)`, 'ИНН 7700000000, счёт 40700000000000000000'],
    ['GUID', String.raw`[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}`, 'Ссылка 123e4567-e89b-12d3-a456-426614174000'], ['Штрихкод EAN-13', String.raw`(?<!\d)\d{13}(?!\d)`, 'Товар 4600000000017, код 12345'], ['Номер документа', String.raw`([А-ЯЁ]{2,4})-?0*(\d+)`, 'Реализация ЦБ-00000125 и УТ000045', '$1-$2'],
    ['В кавычках', String.raw`«([^»]*)»|"([^"]*)"`, 'ООО «Ромашка» и "Василёк"'], ['Лишние пробелы', String.raw`[ \t]{2,}`, 'Стол   письменный    белый', ' '], ['Теги HTML', String.raw`<[^>]+>`, '<b>Важно</b>: срок <i>сегодня</i>', ''], ['Пара ключ=значение', String.raw`(\w+)\s*=\s*([^;]*)`, 'Srvr=main;Ref=trade;'],
  ];
  const MODES = [['test', 'Проверить', 'check'], ['all', 'Найти все', 'search'], ['swap', 'Заменить', 'swap'], ['groups', 'Группы', 'braces']];

  // ---------- разбор ----------
  // Части выражения: { t: вид, s: текст }. Вид: esc, set, open, close, many, or, edge, any, text.
  function parts(p) {
    const out = [];
    for (let i = 0; i < p.length;) {
      const rest = p.slice(i);
      let m, t = 'text', s = p[i];
      if (p[i] === '\\') { s = rest.match(/^\\(?:[pP]\{[^}]*\}|x\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|u[0-9a-fA-F]{4}|k<\w+>|[1-9]\d?|[\s\S]|$)/)[0]; t = /^\\[bBAzZG]$/.test(s) ? 'edge' : 'esc'; }
      else if (p[i] === '[') {
        // Скобка сразу после «[» или «[^» это знак набора, а внутри бывают классы вида [:alpha:].
        let k = i + 1;
        if (p[k] === '^') k++;
        if (p[k] === ']') k++;
        while (k < p.length && p[k] !== ']') k += p[k] === '\\' ? 2 : p.startsWith('[:', k) && p.indexOf(':]', k) > 0 ? p.indexOf(':]', k) + 2 - k : 1;
        s = p.slice(i, k + 1); t = 'set';
      } else if ((m = rest.match(/^\((?:\?(?:[imsx-]+\)|[imsx-]*:|<?[=!]|>|P?<\w+>|#[^)]*\)))?/))) { s = m[0]; t = /\)$/.test(s) ? 'flag' : 'open'; }
      else if (p[i] === ')') t = 'close';
      else if ((m = rest.match(/^(?:[*+?]|\{\d+(?:,\d*)?\})[?+]?/))) { s = m[0]; t = 'many'; }
      else if (p[i] === '|') t = 'or'; else if (p[i] === '^' || p[i] === '$') t = 'edge'; else if (p[i] === '.') t = 'any';
      out.push({ t, s });
      i += s.length || 1;
    }
    return out;
  }
  const W = String.raw`\p{L}\p{M}\p{Nd}\p{Pc}`, POSIX = { alpha: '\\p{L}', digit: '\\p{Nd}', alnum: '\\p{L}\\p{Nd}', upper: '\\p{Lu}', lower: '\\p{Ll}', space: '\\s', punct: '\\p{P}' };
  const hex = c => '\\u{' + c.codePointAt(0).toString(16) + '}';
  // Экранированный знак 1С на языке браузера.
  function esc(s, inside) {
    const c = s[1];
    if (c === 'w') return inside ? W : `[${W}]`;
    if (c === 'W') return inside ? '' : `[^${W}]`;
    if (c === 'd') return '\\p{Nd}';
    if (c === 'D') return '\\P{Nd}';
    if (c === 'h') return inside ? ' \\t\\u00a0' : '[ \\t\\u00a0]';
    if (c === 'e' || c === 'a') return c === 'e' ? '\\u{1b}' : '\\u{7}';
    if (/^\\x\{/.test(s)) return '\\u' + s.slice(2);
    if (/^\\[sSnrtfvpPxuk1-9]/.test(s)) return s;
    return /[a-zа-яё]/i.test(c || '') ? null : hex(c);
  }
  // Как это выражение поймёт 1С: выражение браузера, флаги и предупреждения. how: new, встроенные функции; com, VBScript.
  function translate(p, how) {
    const warn = [], flags = new Set(), say = t => { if (!warn.includes(t)) warn.push(t); };
    let out = '';
    const list = parts(p);
    for (const [n, { t, s }] of list.entries()) {
      if (how === 'com') {
        if (/^\(\?<[=!]/.test(s)) throw Error('VBScript не умеет смотреть назад: (?<= и (?<! здесь не сработают');
        if (/^\(\?P?<\w/.test(s) || t === 'flag' || /^\(\?([imsx-]+:|>)/.test(s)) throw Error('VBScript не знает такую скобку: ' + s);
        if (/\\[pP]\{/.test(s)) throw Error('VBScript не знает \\p{…}: перечислите буквы, например [А-Яа-яЁё]');
        if (t === 'many' && /[*+?}]\+$/.test(s)) throw Error('VBScript не знает повтор ' + s);
        if (/\\[AzZhG]/.test(s)) throw Error('VBScript не знает ' + s);
        if (/\\[wWbB]/.test(s)) say('В VBScript \\w и \\b видят только латиницу. Для русских букв пишите [А-Яа-яЁё]');
        out += s;
        continue;
      }
      if (/^\(\?P?<\w/.test(s) || /^\\k</.test(s)) throw Error('1С не поддерживает именованные группы. Оставьте обычные скобки, номер группы считается слева');
      if (t === 'flag') { if (/^\(\?#/.test(s)) continue; if (out || /-|x/.test(s)) throw Error(`${s} проверить здесь нельзя: ставьте (?i), (?m) или (?s) в начало`); [...s.slice(2, -1)].forEach(f => flags.add(f)); continue; }
      if (/^\(\?[imsx-]+:/.test(s)) { say(`${s} здесь проверяется без своих флагов`); out += '(?:'; continue; }
      if (s === '(?>') { say('Атомарная группа здесь проверяется как обычная'); out += '(?:'; continue; }
      if (t === 'many') { if (/[*+?}]\+$/.test(s)) { say(`Жадный повтор ${s} без отката здесь проверяется как обычный`); out += s.slice(0, -1); } else out += s; continue; }
      if (t === 'edge' && s[0] === '\\') {
        if (s === '\\G') throw Error('\\G проверить здесь нельзя');
        const b = `(?:(?<=[${W}])(?![${W}])|(?<![${W}])(?=[${W}]))`;
        out += { '\\b': b, '\\B': `(?!${b})`, '\\A': '(?<![\\s\\S])', '\\z': '(?![\\s\\S])', '\\Z': '(?=\\n?(?![\\s\\S]))' }[s];
        continue;
      }
      if (t === 'esc') { const x = s === '\\' ? null : esc(s); if (x === null) throw Error(`Непонятный знак ${s}`); out += x; continue; }
      if (t === 'set') {
        if (!s.endsWith(']') || s.length < 3) throw Error('Не закрыта скобка [');
        if (/&&|--\[|(?<!\\)\[(?!:)/.test(s.slice(1, -1))) throw Error('Пересечение и вычитание наборов проверить здесь нельзя');
        let x = s[1] === '^' ? '[^' : '[';
        for (const m of s.slice(x.length, -1).matchAll(/\[:(\w+):\]|\\(?:[pP]\{[^}]*\}|x\{[0-9a-fA-F]+\}|x[0-9a-fA-F]{2}|u[0-9a-fA-F]{4}|[\s\S])|[\s\S]/g)) {
          if (m[1]) { if (!POSIX[m[1]]) throw Error(`Непонятный набор ${m[0]}`); x += POSIX[m[1]]; continue; }
          if (m[0] === '\\W') throw Error('\\W внутри набора проверить здесь нельзя');
          const e = m[0][0] === '\\' ? esc(m[0], true) : m[0] === '-' ? '-' : /[()[\]{}/|]/.test(m[0]) ? hex(m[0]) : m[0];
          if (e === null) throw Error(`Непонятный знак ${m[0]}`);
          x += e;
        }
        out += x + ']';
        continue;
      }
      out += t === 'text' && /[\]{}/]/.test(s) ? hex(s) : s;
    }
    return { source: out, flags: 'g' + (how === 'com' ? '' : 'u') + [...flags].join(''), warn };
  }

  // ---------- объяснение ----------
  const SAY = { '\\d': 'цифра', '\\D': 'не цифра', '\\w': 'буква, цифра или _', '\\W': 'не буква и не цифра', '\\s': 'пробел, табуляция или перенос', '\\S': 'не пробел', '\\b': 'граница слова', '\\B': 'не граница слова', '\\A': 'начало текста', '\\z': 'конец текста', '\\Z': 'конец текста', '\\h': 'пробел или табуляция', '\\n': 'перенос строки', '\\r': 'возврат каретки', '\\t': 'табуляция', '^': 'начало строки', $: 'конец строки', '.': 'любой знак', '|': 'или', ')': 'конец группы' };
  function explain(p) {
    const out = [], stack = [];
    let g = 0;
    for (const { t, s } of parts(p)) {
      if (t === 'text' && out.at(-1)?.t === 'text') { out.at(-1).s += s; continue; }
      const deep = t === 'close' ? Math.max(0, stack.length - 1) : stack.length;
      let a = SAY[s] || '';
      if (t === 'open') { a = s === '(' ? `группа ${++g}, значение $${g}` : s === '(?=' ? 'дальше идёт' : s === '(?!' ? 'дальше не идёт' : s === '(?<=' ? 'перед этим стоит' : s === '(?<!' ? 'перед этим не стоит' : 'группа без номера'; stack.push(1); }
      if (t === 'close') { a = 'конец группы'; stack.pop(); }
      if (t === 'set') a = (s[1] === '^' ? 'любой знак, кроме: ' : 'один из знаков: ') + s.slice(s[1] === '^' ? 2 : 1, -1).replace(/\\([^\wа-яё])/gi, '$1').replace(/\\d/g, ' цифры ').replace(/\\w/g, ' буквы и цифры ').replace(/\\s/g, ' пробелы ').trim();
      if (t === 'many') {
        const m = s.match(/^\{(\d+)(,?)(\d*)\}/);
        a = 'повтор: ' + (m ? (m[3] ? `от ${m[1]} до ${m[3]} раз` : m[2] ? `${m[1]} или больше раз` : `ровно ${m[1]}`) : { '*': 'сколько угодно раз или ни разу', '+': 'один раз или больше', '?': 'один раз или ни разу' }[s[0]]) + (/.\?$/.test(s) ? ', как можно короче' : '');
      }
      if (t === 'flag') a = 'настройки поиска';
      if (t === 'esc' && !a) a = /^\\[1-9]/.test(s) ? `то же, что в группе ${s.slice(1)}` : /^\\[pP]/.test(s) ? 'вид знаков ' + s.slice(2) : `знак ${s.slice(1)}`;
      out.push({ t, s, a, deep });
    }
    return out.map(x => x.t === 'text' ? { ...x, a: 'этот текст', deep: x.deep ?? 0 } : x);
  }

  // ---------- код для 1С ----------
  const quote = s => '"' + s.replace(/"/g, '""') + '"';
  const whole = (p, on) => on ? `^(?:${p})$` : p;
  function code({ pattern, mode, i, m, full, to, how, name = 'Текст' }) {
    const p = `Шаблон = ${quote(whole(pattern, full))};`;
    if (how === 'com') {
      const head = [`// VBScript.RegExp работает только в Windows`, `Выражение = Новый COMОбъект("VBScript.RegExp");`, `Выражение.Pattern = ${quote(whole(pattern, full))};`, `Выражение.Global = Истина;`, i && 'Выражение.IgnoreCase = Истина;', m && 'Выражение.MultiLine = Истина;'].filter(Boolean);
      if (mode === 'test') return [...head, '', `Если Выражение.Test(${name}) Тогда`, '\t', 'КонецЕсли;'].join('\n');
      if (mode === 'swap') return [...head, `Результат = Выражение.Replace(${name}, ${quote(to.replace(/\$0/g, '$$&'))});`].join('\n');
      return [...head, `Совпадения = Выражение.Execute(${name});`, '', 'Для Номер = 0 По Совпадения.Count() - 1 Цикл', '\tСовпадение = Совпадения.Item(Номер);', ...(mode === 'groups' ? ['\tДля НомерГруппы = 0 По Совпадение.SubMatches.Count() - 1 Цикл', '\t\tСообщить(Совпадение.SubMatches.Item(НомерГруппы));', '\tКонецЦикла;'] : ['\tСообщить(Совпадение.Value);']), 'КонецЦикла;'].join('\n');
    }
    const tail = m ? `, ${i ? 'Истина' : 'Ложь'}, Истина` : i ? ', Истина' : '';
    if (mode === 'test') return [p, `Если СтрНайтиПоРегулярномуВыражению(${name}, Шаблон${tail && ', , , ' + tail}).НачальнаяПозиция > 0 Тогда`, '\t', 'КонецЕсли;'].join('\n');
    if (mode === 'swap') return [p, `Результат = СтрЗаменитьПоРегулярномуВыражению(${name}, Шаблон, ${quote(to)}${tail});`].join('\n');
    return [p, `Для Каждого Совпадение Из СтрНайтиВсеПоРегулярномуВыражению(${name}, Шаблон${tail}) Цикл`, ...(mode === 'groups' ? ['\tДля Каждого Группа Из Совпадение.ПолучитьГруппы() Цикл', '\t\tСообщить(Группа.Значение);', '\tКонецЦикла;'] : ['\tСообщить(Совпадение.Значение);']), 'КонецЦикла;'].join('\n');
  }
  // Встроенные функции появились в 8.3.23.
  const modern = v => { const m = String(v || '').match(/8\.(\d+)\.(\d+)/); return !m || +m[1] > 3 || +m[1] === 3 && +m[2] >= 23; };

  // ---------- проверка ----------
  // Поиск идёт в отдельном потоке: неудачное выражение может считаться вечно, и поток можно остановить.
  const WORK = `onmessage = e => { const { source, flags, text, to } = e.data; try { const r = new RegExp(source, flags), out = []; let n = 0; for (const m of text.matchAll(r)) { n++; if (out.length < 300) out.push([m.index, m[0], m.slice(1).map(x => x ?? null)]); } postMessage({ n, out, to: to === null ? null : text.replace(r, (...a) => { const last = a.findIndex(x => typeof x === 'number'); return to.replace(/\\$(\\d)/g, (w, d) => +d < last ? a[+d] ?? '' : w); }) }); } catch (x) { postMessage({ error: x.message }); } };`;
  let link = null;
  function test(p, how, { i, m, full, text, to = null }) {
    let t;
    try { t = translate(whole(p, full), how); } catch (e) { return Promise.reject(e); }
    link ||= URL.createObjectURL(new Blob([WORK], { type: 'text/javascript' }));
    return new Promise((ok, no) => {
      const w = new Worker(link), end = f => v => { clearTimeout(timer); w.terminate(); f(v); };
      const timer = setTimeout(end(() => no(Error('Выражение считается слишком долго: в 1С оно подвесит сеанс. Уберите повтор внутри повтора'))), 1200);
      w.onmessage = e => end(e.data.error ? () => no(Error(human(e.data.error))) : ok)({ ...e.data, warn: t.warn });
      w.onerror = end(() => no(Error('Не удалось проверить выражение')));
      w.postMessage({ source: t.source, flags: t.flags + (i && !t.flags.includes('i') ? 'i' : '') + (m && !t.flags.includes('m') ? 'm' : ''), text, to });
    });
  }
  const human = s => /Unterminated group/i.test(s) ? 'Не закрыта скобка (' : /Unmatched '\)'/i.test(s) ? 'Лишняя скобка )' : /Nothing to repeat/i.test(s) ? 'Нечего повторять: перед *, + или ? ничего нет' : /character class/i.test(s) ? 'Ошибка в наборе [ ]' : /quantifier/i.test(s) ? 'Ошибка в повторе {от,до}' : /group/i.test(s) ? 'Нет группы с таким номером' : 'Ошибка в выражении: ' + s.replace(/^.*: /, '');

  // ---------- окно ----------
  const st = { pattern: '', text: '', to: '', mode: 'all', i: false, m: false, full: false, how: null, why: '' };
  let ui = null, turn = 0, asking = false, timer;
  function build() {
    const box = Sheet.make('regex', 'Регулярное выражение'), area = (id, label, rows, hint) => el('textarea', { id, rows, spellcheck: 'false', 'aria-label': label, placeholder: hint });
    ui = { wish: el('input', { id: 'rxwish', type: 'text', 'aria-label': 'Что искать', placeholder: 'Опишите словами: номер договора вида ДГ-2026/15' }), ai: el('button.primary', { type: 'submit' }), pattern: area('rxp', 'Регулярное выражение', 2, '(\\d{2})\\.(\\d{2})\\.(\\d{4})'), text: area('rxt', 'Текст для проверки', 5, 'Вставьте пример текста, совпадения подсветятся'), to: el('input', { type: 'text', 'aria-label': 'Чем заменить', placeholder: 'Чем заменить: $1 это первая группа', spellcheck: 'false' }),
      note: el('div.rxnote', { role: 'status' }), marks: el('div.rxmarks'), modes: el('div.seg', { role: 'radiogroup', 'aria-label': 'Что делать' }), chips: el('div.kinds'), out: el('pre.themed', { tabindex: '0', 'aria-label': 'Код для 1С' }), how: el('div.seg', { role: 'radiogroup', 'aria-label': 'Для какой платформы' }), why: el('div.rxwhy'), warn: el('div.rxwarn') };
    ui.put = el('button.primary', { onclick: () => { const t = ready(); Sheet.shut(); Code.put(t); } }, icon('insert', 15), 'Вставить в код');
    ui.copy = el('button', { onclick: () => { send({ type: 'copy', text: ready() }); note('Код скопирован'); } }, icon('copy', 15), 'Копировать');
    ui.more = el('button.small', { onclick: () => openMenu(ui.more, ['Готовые выражения', ...READY.map(([n, p, text, to]) => ['regex', n, p.length > 44 ? p.slice(0, 43) + '…' : p, () => { Object.assign(st, { pattern: p, text, to: to ?? '', why: '', full: false, i: false, m: false, mode: to !== undefined ? 'swap' : 'all' }); fill(); }])]) }, icon('list', 14), 'Готовые');
    const form = el('form.rxask', { onsubmit: e => { e.preventDefault(); compose(); } }, ui.wish, ui.ai);
    for (const k of ['pattern', 'text', 'to']) ui[k].addEventListener('input', () => { st[k] = k === 'pattern' ? ui[k].value.replace(/\n/g, '') : ui[k].value; if (k === 'pattern') st.why = ''; draw(); });
    ui.pattern.addEventListener('keydown', e => { if (e.key === 'Enter') e.preventDefault(); });
    const h = (i, t, ...more) => el('h3', {}, icon(i, 15), t, el('span.grow'), ...more);
    box.replaceChildren(form, el('div.two', {}, el('div', {}, h('regex', 'Выражение', ui.more), ui.pattern, ui.chips, ui.warn, h('list', 'Что оно значит'), ui.why), el('div', {}, h('doc', 'Пример текста'), ui.text, ui.modes, ui.to, ui.note, ui.marks)), h('code', 'Код для 1С', ui.how), ui.out, el('div.row.foot', {}, el('span.grow'), ui.copy, ui.put));
  }
  const ready = () => code({ ...st, how: st.how });
  function note(t, bad) { ui.note.textContent = t; ui.note.className = 'rxnote' + (bad ? ' bad' : ''); }
  function fill() { ui.pattern.value = st.pattern; ui.text.value = st.text; ui.to.value = st.to; draw(); }
  const seg = (box, all, on, pick) => box.replaceChildren(...all.map(([id, n, i, tip]) => el('button', { role: 'radio', 'aria-checked': String(id === on), title: tip || n, onclick: () => { pick(id); draw(); } }, i && icon(i, 14), n)));
  function draw() {
    seg(ui.modes, MODES, st.mode, v => st.mode = v);
    seg(ui.how, [['new', '8.3.23 и новее', 'spark', 'Встроенные функции СтрНайтиПоРегулярномуВыражению и другие'], ['com', 'Старее', 'clock', 'Через VBScript.RegExp, только в Windows']], st.how, v => st.how = v);
    ui.chips.replaceChildren(...[['i', 'Без регистра', 'format', 'Большие и маленькие буквы равны'], ['m', 'По строкам', 'list', '^ и $ это края каждой строки, а не всего текста'], ['full', 'Строка целиком', 'align', 'Весь текст должен подойти под выражение, без лишнего по краям']].map(([k, n, i, tip]) => el('button.chip' + (st[k] ? '.on' : ''), { title: tip, 'aria-pressed': String(st[k]), onclick: () => { st[k] = !st[k]; draw(); } }, icon(i, 14), n)));
    ui.to.hidden = st.mode !== 'swap';
    swap(ui.ai, icon(asking ? 'clock' : 'spark', 15), asking ? 'Составляю…' : st.pattern ? 'Изменить с AI' : 'Составить с AI');
    ui.ai.disabled = asking || S.running;
    ui.ai.title = S.running ? 'Модель занята ответом в чате' : '';
    ui.put.disabled = ui.copy.disabled = !st.pattern;
    ui.out.replaceChildren(...(st.pattern ? hl(ready()) : ['Здесь появится готовый код']));
    ui.why.replaceChildren(...(st.why ? [el('p', { text: st.why })] : []), ...(st.pattern ? [el('ul', {}, ...explain(st.pattern).slice(0, 80).map(x => el('li', { style: `--deep:${Math.min(x.deep, 5)}` }, el('code', { text: x.s.replace(/ /g, '␣') }), x.a)))] : [el('p', { text: 'Опишите, что найти, выберите готовое или напишите своё.' })]));
    clearTimeout(timer);
    timer = setTimeout(check, 120);
  }
  const swap = (b, ...kids) => b.replaceChildren(...kids);
  async function check() {
    const n = ++turn;
    swap(ui.marks); swap(ui.warn);
    if (!st.pattern) return note('');
    try {
      const r = await test(st.pattern, st.how, { ...st, to: st.mode === 'swap' ? st.to : null });
      if (n !== turn) return;
      swap(ui.warn, ...r.warn.map(t => el('p', {}, icon('warn', 14), t)));
      if (!st.text) return note('Выражение верное. Добавьте пример текста');
      note(r.n ? `Совпадений: ${r.n.toLocaleString('ru')}` : 'Совпадений нет', !r.n);
      const kids = [];
      if (st.mode === 'swap') kids.push(r.to);
      else {
        let at = 0;
        for (const [i, t] of r.out) { if (i > at) kids.push(st.text.slice(at, i)); if (t) kids.push(el('mark', { text: t })); at = i + t.length; }
        kids.push(st.text.slice(at));
      }
      swap(ui.marks, el('div.rxtext', {}, ...kids), ...(st.mode === 'groups' ? [el('ul', {}, ...r.out.slice(0, 20).map(([, t, g]) => el('li', {}, el('b', { text: t }), ...(g.length ? g.map((x, k) => el('span', {}, `$${k + 1} `, el('code', { text: x ?? 'пусто' }))) : [' скобок нет']))))] : []));
    } catch (e) { if (n === turn) note(e.message, true); }
  }
  // Модель составляет выражение и примеры к нему. Примеры проверяем сами, при ошибке просим исправить один раз.
  async function compose() {
    const wish = ui.wish.value.trim();
    if (!wish) return ui.wish.focus();
    if (asking || S.running) return;
    asking = true;
    draw();
    note('Модель составляет выражение');
    try {
      const arg = { text: wish, pattern: st.pattern, sample: st.text.slice(0, 1500), com: st.how === 'com', fault: '' };
      let a, bad;
      for (let k = 0; k < 2; k++) {
        a = await call('regex', arg);
        bad = await faults(a);
        if (!bad) break;
        Object.assign(arg, { pattern: a.pattern, fault: bad });
        note('Проверка нашла ошибку, модель исправляет');
      }
      Object.assign(st, { pattern: a.pattern, i: a.ignore_case, full: false, why: a.about + (bad ? ` Проверка не прошла: ${bad}` : a.good.length ? ' Проверено на примерах модели.' : '') });
      if (!st.text.trim()) st.text = [...a.good, ...a.bad].join('\n');
      ui.wish.value = '';
      asking = false;
      fill();
    } catch (e) { asking = false; draw(); clearTimeout(timer); note(e.message, true); }
  }
  async function faults(a) {
    try {
      const run = text => test(a.pattern, st.how, { i: a.ignore_case, m: false, full: false, text }), out = [];
      await run('');
      for (const t of a.good.slice(0, 6)) if (!(await run(t)).n) out.push(`должно найти, но не находит: ${t}`);
      for (const t of a.bad.slice(0, 6)) if ((await run(t)).n) out.push(`не должно находить, но находит: ${t}`);
      return out.join('; ');
    } catch (e) { return e.message; }
  }
  function show(p) {
    if (!ui) build();
    st.how ||= modern(S.platform) ? 'new' : 'com';
    if (p) Object.assign(st, { pattern: p, why: '' });
    fill();
    Sheet.show('regex', p ? ui.text : ui.wish);
  }
  // Строка в кавычках под кареткой, если это похоже на выражение.
  function under(line, col) {
    let a = -1;
    for (let i = 0; i < line.length; i++) {
      if (line[i] !== '"') continue;
      if (a < 0) { a = i; continue; }
      if (line[i + 1] === '"') { i++; continue; }
      if (col >= a && col <= i + 1) return line.slice(a + 1, i).replace(/""/g, '"');
      a = -1;
    }
    return '';
  }
  function fromCode() { const [l, c] = Code.caret(); const p = under(l, c); show(/[\\[(*+^$|]/.test(p) ? p : ''); }
  return { show, fromCode, core: { parts, translate, explain, code, modern, under, READY } };
})();
