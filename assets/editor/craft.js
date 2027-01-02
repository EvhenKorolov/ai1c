// Мастерская кода: обёртки, вынос в метод, переименование, выравнивание, данные в код и шаблоны после точки.
'use strict';
const Craft = (() => {
  const NAME = /(?<![\wа-яё])[a-zа-яё_][\wа-яё]*/gi, ID = /^[a-zа-яё_][\wа-яё]*$/i, KEY = new RegExp('^(' + BSLWORDS + ')$', 'i');
  const HEAD = /^\s*(?:асинх\s+|async\s+)?(процедура|функция|procedure|function)\s+([\wа-яё]+)\s*\(/i;

  // ---------- разбор ----------
  // Тот же текст, но строки в кавычках, даты и комментарии заменены пробелами. Места остаются прежними.
  function mask(lines) {
    let text = false;
    return lines.map(line => {
      const out = line.split('');
      if (text && /^\s*\/\//.test(line)) return ' '.repeat(line.length);
      for (let i = 0; i < line.length; i++) {
        if (line[i] === '"') { text = !text; continue; }
        if (text) out[i] = ' ';
        else if (line[i] === '/' && line[i + 1] === '/') { out.fill(' ', i); break; }
        else if (line[i] === "'") { const e = line.indexOf("'", i + 1); if (e < 0) break; out.fill(' ', i, e + 1); i = e; }
      }
      return out.join('');
    });
  }
  // Имена строки: не слова языка и не то, что стоит после точки.
  const names = line => [...line.matchAll(NAME)].filter(m => !KEY.test(m[0]) && !/[.&#]\s*$/.test(line.slice(0, m.index)) && !/^\s*[#&~]/.test(line)).map(m => ({ name: m[0], low: m[0].toLowerCase(), at: m.index, call: /^\s*\(/.test(line.slice(m.index + m[0].length)) }));
  const SET = /(?:^|;|(?<![\wа-яё])(?:тогда|цикл|попытка|иначе|исключение|then|do|try|else|except)(?![\wа-яё]))\s*([a-zа-яё_][\wа-яё]*)\s*=/gi;
  const LOOP = /(?<![\wа-яё])(?:для\s+каждого|для|for\s+each|for)\s+([a-zа-яё_][\wа-яё]*)/gi;
  const DECL = /^\s*(?:перем|var)\s+([^;]+)/i;
  function assigned(line) {
    const out = [...line.matchAll(SET)].concat([...line.matchAll(LOOP)]).map(m => m[1]).filter(n => !KEY.test(n));
    const d = line.match(DECL);
    return d ? out.concat(d[1].split(',').map(x => x.trim().split(/\s/)[0]).filter(x => ID.test(x))) : out;
  }
  // Методы: строки начала и конца с нуля, имена параметров.
  function methods(m) {
    const out = [];
    let now = null;
    m.forEach((l, i) => {
      const h = l.match(HEAD);
      if (h) {
        let all = l.slice(h[0].length), to = i;
        while (!all.includes(')') && to < m.length - 1 && to - i < 60) all += ' ' + m[++to];
        now = { name: h[2], from: i, body: to + 1, to: m.length - 1, params: all.split(')')[0].split(',').map(p => p.trim().replace(/^(знач|val)\s+/i, '').match(/^[\wа-яё]+/i)?.[0]).filter(Boolean) };
        out.push(now);
      }
      if (now && /^\s*(конецпроцедуры|конецфункции|endprocedure|endfunction)(?![\wа-яё])/i.test(l)) { now.to = i; now = null; }
    });
    return out;
  }
  // Свои имена метода: параметры, объявленные и те, которым присвоили значение.
  function locals(m, x) {
    const own = new Map(x.params.map(p => [p.toLowerCase(), p]));
    for (let i = x.body; i < x.to; i++) for (const n of assigned(m[i])) if (!own.has(n.toLowerCase())) own.set(n.toLowerCase(), n);
    const all = methods(m);
    m.forEach((l, i) => { if (DECL.test(l) && !all.some(o => i >= o.from && i <= o.to)) for (const n of assigned(l)) if (!x.params.some(p => p.toLowerCase() === n.toLowerCase())) own.delete(n.toLowerCase()); });
    return own;
  }

  // ---------- вынести в метод ----------
  // Возвращает { lines, at, text } или бросает понятную причину. from и to: строки выделения с нуля, включительно.
  function extract(lines, from, to, name) {
    const m = mask(lines), all = methods(m), x = all.find(o => from >= o.body && to < o.to);
    if (!x) throw Error('Выделите строки внутри одной процедуры или функции');
    if (!ID.test(name) || KEY.test(name)) throw Error('Имя должно начинаться с буквы и состоять из букв, цифр и подчёркиваний');
    if (all.some(o => o.name.toLowerCase() === name.toLowerCase())) throw Error(`Метод ${name} уже есть в этом модуле`);
    while (from < to && !lines[from].trim()) from++;
    while (to > from && !lines[to].trim()) to--;
    const rows = Blocks.read(lines);
    if (rows[from].text || rows[to + 1]?.text) throw Error('Выделение начинается или кончается внутри текста в кавычках');
    const last = m[to].trim();
    if (!/;$/.test(last) && last) throw Error('Выделите целые команды, до точки с запятой');
    const before = m.slice(x.body, from).findLast(l => l.trim())?.trim() || '';
    if (before && !/(;|(?<![\wа-яё])(тогда|цикл|попытка|иначе|исключение|then|do|try|else|except))$/i.test(before) && !/^[#&~]/.test(before)) throw Error('Выделение начинается посередине команды');
    const stack = [];
    for (let i = from; i <= to; i++) {
      for (const w of rows[i].words) {
        if (w.d > 0) stack.push(w.kind);
        else if (w.d < 0 ? stack.pop() !== w.kind : stack.at(-1) !== w.kind) throw Error('Выделите блок целиком: от начала условия или цикла до его конца');
      }
      if (/(?<![\wа-яё.])(возврат|return)(?![\wа-яё])/i.test(m[i])) throw Error('Внутри есть Возврат: он вышел бы только из нового метода');
      if (/(?<![\wа-яё.])(прервать|продолжить|break|continue)(?![\wа-яё])/i.test(m[i]) && !stack.includes('loop')) throw Error('Внутри есть Прервать или Продолжить от внешнего цикла');
    }
    if (stack.length) throw Error('Выделите блок целиком: от начала условия или цикла до его конца');
    const own = locals(m, x), uses = (a, b) => new Set(m.slice(a, b).flatMap(l => names(l).filter(n => !n.call).map(n => n.low)));
    const inside = uses(from, to + 1), head = uses(x.body, from), tail = uses(to + 1, x.to), params = new Set(x.params.map(p => p.toLowerCase()));
    const sets = new Set(m.slice(from, to + 1).flatMap(assigned).map(n => n.toLowerCase()));
    // Внутри цикла строки выше выполнятся ещё раз и увидят новые значения.
    const open = [];
    for (let i = x.body; i < from; i++) for (const w of rows[i].words) if (w.kind === 'loop') w.d > 0 ? open.push(1) : open.pop();
    const known = n => params.has(n) || head.has(n), after = n => tail.has(n) || params.has(n) || open.length > 0 && head.has(n);
    const mine = [...inside].filter(n => own.has(n));
    let out = mine.filter(n => sets.has(n) && after(n));
    // Параметр, который только меняют внутри, вернуть обязан вызов: он мог прийти по ссылке.
    const give = mine.filter(n => known(n) || open.length && tail.has(n) && !sets.has(n)), one = out.length === 1 && !params.has(out[0]);
    const list = [...give, ...(one ? [] : out.filter(n => !give.includes(n)))].map(n => own.get(n));
    const pad = Blocks.pad(lines[from]), call = `${name}(${list.join(', ')});`;
    const fresh = one ? [] : out.filter(n => !known(n)).map(n => `${pad}${own.get(n)} = Неопределено;`);
    const sel = lines.slice(from, to + 1), inner = r => r.map((l, i) => !l.trim() ? '' : rows[from + i].text ? l : '\t' + (l.startsWith(pad) ? l.slice(pad.length) : l.trimStart()));
    let up = x.from;
    while (up > 0 && /^\s*&/.test(m[up - 1])) up--;
    const over = lines.slice(up, x.from).filter(l => /^\s*&(на|at)/i.test(l)).map(l => l.trim());
    const text = ['', ...over, `${one ? 'Функция' : 'Процедура'} ${name}(${list.join(', ')})`, '', ...inner(sel), '', ...(one ? [`\tВозврат ${own.get(out[0])};`, ''] : []), one ? 'КонецФункции' : 'КонецПроцедуры'];
    return { from, to, call: [...fresh, pad + (one ? `${own.get(out[0])} = ` : '') + call], after: x.to, text, one, list };
  }

  // ---------- переименовать ----------
  // Места имени под кареткой: { places: [[строка, начало, длина]], what }.
  function rename(lines, line, col, to) {
    const m = mask(lines), all = methods(m), w = [...m[line].matchAll(NAME)].find(x => col >= x.index && col <= x.index + x[0].length);
    if (!w || KEY.test(w[0])) throw Error('Поставьте каретку на имя переменной или метода');
    const low = w[0].toLowerCase(), self = /(^|[^\wа-яё.])(этотобъект|этаформа|thisobject|thisform)\s*\.\s*$/i, dotted = (l, i) => /\.\s*$/.test(l.slice(0, i));
    if (dotted(m[line], w.index) && !self.test(m[line].slice(0, w.index))) throw Error('Это имя принадлежит другому объекту, здесь его менять нельзя');
    if (to !== undefined && (!ID.test(to) || KEY.test(to))) throw Error('Имя должно начинаться с буквы и состоять из букв, цифр и подчёркиваний');
    const places = [], find = (a, b, ok) => { for (let i = a; i <= b; i++) for (const x of m[i].matchAll(NAME)) if (x[0].toLowerCase() === low && !/^\s*[#&]/.test(m[i]) && ok(m[i], x)) places.push([i, x.index, x[0].length]); };
    const called = (l, x) => /^\s*\(/.test(l.slice(x.index + x[0].length)), clash = (set, where) => { if (to && to.toLowerCase() !== low && set.has(to.toLowerCase())) throw Error(`Имя ${to} уже занято ${where}`); };
    const method = all.find(x => x.name.toLowerCase() === low), here = all.find(x => line >= x.from && line <= x.to), own = here && locals(m, here);
    const free = (l, x) => !dotted(l, x.index) && !called(l, x);
    if (method && (called(m[line], { index: w.index, 0: w[0] }) || !own?.has(low))) {
      clash(new Set(all.map(x => x.name.toLowerCase())), 'другим методом');
      find(0, m.length - 1, (l, x) => called(l, x) && (!dotted(l, x.index) || self.test(l.slice(0, x.index))));
      // Имя обработчика передают и строкой: ОписаниеОповещения, ПодключитьОбработчикОжидания.
      lines.forEach((l, i) => { for (const x of l.matchAll(/"([a-zа-яё_][\wа-яё]*)"/gi)) if (x[1].toLowerCase() === low && m[i][x.index] === '"' && /(ОписаниеОповещения|ОбработчикОжидания|УстановитьДействие|Обработчик|Действие)/i.test(l)) places.push([i, x.index + 1, x[1].length]); });
      return { name: method.name, what: 'Метод', places: places.sort((a, b) => a[0] - b[0] || a[1] - b[1]) };
    }
    if (own?.has(low)) {
      clash(new Set([...own.keys(), ...m.slice(here.from, here.to + 1).flatMap(l => names(l).filter(n => !n.call).map(n => n.low))]), 'в этом методе');
      find(here.from, here.to, free);
      return { name: own.get(low), what: here.params.some(p => p.toLowerCase() === low) ? 'Параметр' : 'Переменная', places };
    }
    const wide = m.some((l, i) => DECL.test(l) && !all.some(o => i >= o.from && i <= o.to) && assigned(l).some(n => n.toLowerCase() === low));
    if (!wide) throw Error('Это имя описано не в этом модуле: реквизит, общий модуль или свойство платформы');
    clash(new Set(m.flatMap(l => names(l).filter(n => !n.call).map(n => n.low))), 'в этом модуле');
    m.forEach((l, i) => { const o = all.find(o => i >= o.from && i <= o.to); if (!o || !locals(m, o).has(low)) find(i, i, free); });
    return { name: w[0], what: 'Переменная модуля', places };
  }

  // ---------- выровнять ----------
  // Знаки «=» соседних присваиваний становятся в один столбец.
  function align(lines) {
    const m = mask(lines), at = m.map(l => { const x = l.match(/^\s*[a-zа-яё_][\wа-яё.[\]]*\s*(?==)/i); return x && !/^\s*(если|if|пока|while|возврат|return)(?![\wа-яё])/i.test(l) ? x[0].length : -1; }), out = [...lines];
    for (let i = 0; i < lines.length; i++) {
      if (at[i] < 0) continue;
      let k = i;
      while (k + 1 < lines.length && at[k + 1] >= 0 && Blocks.pad(lines[k + 1]) === Blocks.pad(lines[i])) k++;
      const left = lines.slice(i, k + 1).map((l, n) => l.slice(0, at[i + n]).trimEnd()), wide = Math.max(...left.map(l => l.length));
      left.forEach((l, n) => { out[i + n] = l.padEnd(wide) + ' = ' + lines[i + n].slice(at[i + n] + 1).trimStart(); });
      i = k;
    }
    return out;
  }

  // ---------- данные в код ----------
  const quote = s => '"' + String(s).replace(/"/g, '""').split(/\r?\n/).join('\n\t|') + '"';
  const good = (s, or) => { const x = String(s).trim().replace(/[^\wа-яё]+(.)?/gi, (_, c) => (c || '').toUpperCase()).replace(/^(\d)/, '_$1'); return ID.test(x) && !KEY.test(x) ? x[0].toUpperCase() + x.slice(1) : or; };
  const TURN = {
    json: { name: 'JSON', icon: 'braces', hint: '{ "Номер": 15, "Товары": [{ "Код": "А-1", "Цена": 10.5 }] }', about: 'Структуры и массивы с теми же данными', run(t) {
      let v;
      try { v = JSON.parse(t); } catch (e) { throw Error('Это не JSON: ' + e.message.replace(/ in JSON.*| \(line.*/, '')); }
      const out = [], used = new Set(), fresh = n => { let x = n, i = 2; while (used.has(x.toLowerCase())) x = n + i++; used.add(x.toLowerCase()); return x; };
      const plain = x => x === null ? 'Неопределено' : typeof x === 'boolean' ? (x ? 'Истина' : 'Ложь') : typeof x === 'number' ? (Number.isInteger(x) && Math.abs(x) < 1e21 ? String(x) : Math.abs(x) >= 1e-6 && Math.abs(x) < 1e21 ? String(x) : x.toFixed(20).replace(/0+$/, '')) : quote(x);
      const put = (x, name) => {
        if (x === null || typeof x !== 'object') return plain(x);
        if (used.size > 3000) throw Error('Слишком много данных для кода: читайте их в 1С через ЧтениеJSON');
        const n = fresh(name), list = Array.isArray(x), map = !list && !Object.keys(x).every(k => ID.test(k));
        out.push(`${n} = Новый ${list ? 'Массив' : map ? 'Соответствие' : 'Структура'};`);
        for (const [k, y] of list ? x.map(y => [null, y]) : Object.entries(x)) { const s = put(y, list ? good(name.replace(/(ы|и|а)$/i, ''), 'Элемент') + 'Элемент' : good(k, 'Значение')); out.push(list ? `${n}.Добавить(${s});` : `${n}.Вставить(${quote(k)}, ${s});`); }
        return n;
      };
      if (v === null || typeof v !== 'object') return `Данные = ${plain(v)};`;
      put(v, 'Данные');
      return out.join('\n');
    } },
    table: { name: 'Таблица', icon: 'table', hint: 'Код\tТовар\tЦена\nА-1\tСтол\t1 500,50', about: 'Строки из Excel: первая это имена колонок', run(t) {
      const rows = t.replace(/\r/g, '').split('\n').filter(l => l.trim()).map(l => l.split(t.includes('\t') ? '\t' : ';').map(c => c.trim()));
      if (rows.length < 2) throw Error('Нужны заголовки и хотя бы одна строка');
      if (rows.length > 501) throw Error('В код поместится до 500 строк. Больше удобнее читать из файла');
      const seen = new Set(), cols = rows[0].map((c, i) => { let n = good(c, 'Колонка' + (i + 1)), k = 2; while (seen.has(n.toLowerCase())) n = n.replace(/\d*$/, '') + k++; seen.add(n.toLowerCase()); return n; });
      const NUM = /^-?\d{1,3}([  ]\d{3})*([.,]\d+)?$|^-?\d+([.,]\d+)?$/, nums = cols.map((_, i) => rows.slice(1).some(r => r[i]) && rows.slice(1).every(r => !r[i] || NUM.test(r[i]) && !/^-?0\d/.test(r[i]) && r[i].replace(/\D/g, '').length < 16));
      const out = ['Таблица = Новый ТаблицаЗначений;', ...cols.map((c, i) => `Таблица.Колонки.Добавить("${c}"${nums[i] ? ', Новый ОписаниеТипов("Число")' : ''});`)];
      for (const r of rows.slice(1)) out.push('', 'НоваяСтрока = Таблица.Добавить();', ...cols.map((c, i) => r[i] ? `НоваяСтрока.${c} = ${nums[i] ? r[i].replace(/[  ]/g, '').replace(',', '.') : quote(r[i])};` : '').filter(Boolean));
      return out.join('\n');
    } },
    list: { name: 'Список', icon: 'list', hint: 'А-1\nА-2\nА-3', about: 'Каждая строка станет элементом массива', run(t) {
      const l = t.replace(/\r/g, '').split(/\n|;|,(?=\s|$)/).map(x => x.trim()).filter(Boolean);
      if (!l.length) throw Error('Список пуст');
      const nums = l.every(x => /^-?\d+(\.\d+)?$/.test(x) && !/^-?0\d/.test(x) && x.length < 16);
      return ['Список = Новый Массив;', ...l.map(x => `Список.Добавить(${nums ? x : quote(x)});`)].join('\n');
    } },
    text: { name: 'Текст', icon: 'doc', hint: 'Любой текст, запрос или шаблон\nв несколько строк', about: 'Литерал со знаками «|» и двойными кавычками', run: t => 'Текст =\n\t' + quote(t.replace(/\s+$/, '')) + ';' },
    back: { name: 'Из кода', icon: 'undo', hint: '"ВЫБРАТЬ\n|\t""А"" КАК Поле"', about: 'Обычный текст без знаков «|» и лишних кавычек', run(t) {
      const a = t.indexOf('"');
      if (a < 0) throw Error('В тексте нет строки в кавычках');
      let out = '', i = a + 1;
      for (; i < t.length; i++) { if (t[i] !== '"') out += t[i]; else if (t[i + 1] === '"') { out += '"'; i++; } else break; }
      return out.replace(/\r/g, '').split('\n').filter((l, n) => !n || !/^\s*\/\//.test(l)).map((l, n) => n ? l.replace(/^\s*\|/, '') : l).join('\n');
    } },
  };

  // ---------- шаблоны после точки ----------
  // «Товары.длякаждого» превращается в цикл по таблице. Возвращает { from, expr, start } или null.
  function owner(line, col) {
    const m = mask([line])[0], part = m.slice(0, col).match(/\.\s*[\wа-яё]*$/i);
    if (!part) return null;
    let i = part.index - 1;
    const end = i;
    while (i >= 0) {
      const c = m[i];
      if (/[\wа-яё.]/i.test(c)) { i--; continue; }
      if (c === ')' || c === ']') { let d = 0; for (; i >= 0; i--) { if (m[i] === ')' || m[i] === ']') d++; if (m[i] === '(' || m[i] === '[') d--; if (!d) break; } if (d) return null; i--; continue; }
      break;
    }
    const expr = line.slice(i + 1, end + 1);
    return /^[a-zа-яё_]/i.test(expr) && !KEY.test(expr) && !/^\d/.test(expr) ? { from: i + 1, expr, start: !m.slice(0, i + 1).trim() } : null;
  }
  const AFTER = [
    ['если', 'Если … Тогда', 'Если @ Тогда\n\t$0\nКонецЕсли;', 1], ['неесли', 'Если Не … Тогда', 'Если Не @ Тогда\n\t$0\nКонецЕсли;', 1], ['заполнено', 'Если ЗначениеЗаполнено(…)', 'Если ЗначениеЗаполнено(@) Тогда\n\t$0\nКонецЕсли;', 1], ['незаполнено', 'Если Не ЗначениеЗаполнено(…)', 'Если Не ЗначениеЗаполнено(@) Тогда\n\t$0\nКонецЕсли;', 1],
    ['неопределено', 'Если … = Неопределено', 'Если @ = Неопределено Тогда\n\t$0\nКонецЕсли;', 1], ['длякаждого', 'Для Каждого … Из …', 'Для Каждого ${1:Строка} Из @ Цикл\n\t$0\nКонецЦикла;', 1], ['перем', 'Имя = …', '${1:Имя} = @;$0', 1], ['возврат', 'Возврат …', 'Возврат @;$0', 1],
    ['сообщить', 'Сообщить(…)', 'Сообщить(@);$0', 1], ['попытка', 'Попытка … Исключение', 'Попытка\n\t@;\nИсключение\n\t$0\nКонецПопытки;', 1], ['встроку', 'Строка(…)', 'Строка(@)$0', 0], ['тип', 'ТипЗнч(…)', 'ТипЗнч(@)$0', 0], ['вскобки', '(…)', '(@)$0', 0],
  ];
  const safe = s => s.replace(/[\\$}]/g, '\\$&');
  function after(line, col) {
    const o = owner(line, col);
    return o ? { from: o.from, items: AFTER.filter(a => o.start || !a[3]).map(([label, about, body]) => ({ label, about, body: body.replace('@', () => safe(o.expr)) })) } : null;
  }

  // ---------- окружить ----------
  const AROUND = [
    ['Если', 'warn', 'Если ${1:Условие} Тогда\n@\nКонецЕсли;'], ['Если с Иначе', 'warn', 'Если ${1:Условие} Тогда\n@\nИначе\n\t$0\nКонецЕсли;'],
    ['Попытка', 'shield', 'Попытка\n@\nИсключение\n\tЗаписьЖурналаРегистрации("${1:Событие}", УровеньЖурналаРегистрации.Ошибка,,, ПодробноеПредставлениеОшибки(ИнформацияОбОшибке()));\n\tВызватьИсключение;\nКонецПопытки;'],
    ['Транзакция', 'lock', 'НачатьТранзакцию();\nПопытка\n@\n\tЗафиксироватьТранзакцию();\nИсключение\n\tОтменитьТранзакцию();\n\tЗаписьЖурналаРегистрации("${1:Событие}", УровеньЖурналаРегистрации.Ошибка,,, ПодробноеПредставлениеОшибки(ИнформацияОбОшибке()));\n\tВызватьИсключение;\nКонецПопытки;'],
    ['Для Каждого', 'again', 'Для Каждого ${1:Строка} Из ${2:Таблица} Цикл\n@\nКонецЦикла;'], ['Пока', 'again', 'Пока ${1:Условие} Цикл\n@\nКонецЦикла;'],
    ['Замер времени', 'clock', 'НачалоЗамера = ТекущаяУниверсальнаяДатаВМиллисекундах();\n=\nСообщить(СтрШаблон("${1:Замер}: %1 мс", ТекущаяУниверсальнаяДатаВМиллисекундах() - НачалоЗамера));'], ['#Область', 'folder', '#Область ${1:Имя}\n\n=\n\n#КонецОбласти'], ['#Если Сервер', 'data', '#Если ${1:Сервер Или ТолстыйКлиентОбычноеПриложение Или ВнешнееСоединение} Тогда\n=\n#КонецЕсли'],
  ];
  // Готовый текст: «@» это строки глубже на отступ, «=» как были.
  function around(lines, body) {
    const rows = Blocks.read(lines), first = lines.find(l => l.trim()) || '', pad = Blocks.pad(first);
    const put = more => lines.map((l, i) => safe(!l.trim() ? '' : rows[i].text ? l : pad + more + (l.startsWith(pad) ? l.slice(pad.length) : l.trimStart()))).join('\n');
    return body.split('\n').map(l => l === '@' ? put('\t') : l === '=' ? put('') : l && pad + l).join('\n');
  }

  // ---------- редактор ----------
  let monaco, editor, hooks;
  const ready = () => { if (hooks.locked() || hooks.offers()) { hooks.say('Сначала примите или отклоните прошлые правки', true); return false; } return true; };
  const all = () => editor.getModel().getLinesContent();
  // Выделенные строки целиком, с единицы. Без выделения строка каретки.
  function picked() { const s = editor.getSelection(); return [s.startLineNumber, s.endColumn === 1 && s.endLineNumber > s.startLineNumber ? s.endLineNumber - 1 : s.endLineNumber]; }
  const whole = (a, b) => new monaco.Range(a, 1, b, editor.getModel().getLineMaxColumn(b));
  function change(edits) { editor.pushUndoStop(); editor.executeEdits('ai1c.craft', edits); editor.pushUndoStop(); editor.focus(); }
  function snippet(range, body) {
    editor.focus();
    editor.setSelection(range);
    editor.pushUndoStop();
    // Отступы уже наши: редактор не должен добавлять свои.
    editor.getContribution('snippetController2').insert(body, { adjustWhitespace: false });
    editor.pushUndoStop();
  }
  const near = () => $('codetools').querySelector('[data-craft]') || $('codetools');
  function surround() {
    if (!ready()) return;
    const [a, b] = picked();
    openMenu(near(), [`Окружить: ${a === b ? `строка ${a}` : `строки ${a}–${b}`}`, ...AROUND.map(([t, i, body]) => [i, t, '', () => snippet(whole(a, b), around(all().slice(a - 1, b), body))])]);
  }
  // Короткий вопрос об имени поверх редактора.
  function askName(title, value, about, done) {
    const was = $('nameask');
    was?.remove();
    const input = el('input', { type: 'text', spellcheck: 'false', 'aria-label': title }), why = el('small', { role: 'alert' });
    const shut = () => { box.remove(); editor.focus(); };
    const box = el('form', { id: 'nameask', onsubmit: e => { e.preventDefault(); try { done(input.value.trim()); shut(); } catch (x) { why.textContent = x.message; why.className = 'bad'; input.focus(); } } },
      el('b', { text: title }), input, why, el('div.row', {}, el('button.small.primary', { type: 'submit' }, icon('check', 14), 'Готово'), el('button.small', { onclick: shut }, icon('close', 14), 'Отмена')));
    why.textContent = about;
    box.addEventListener('keydown', e => { if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); shut(); } });
    input.value = value;
    $('panes').append(box);
    const p = editor.getScrolledVisiblePosition(editor.getPosition()), w = $('panes').clientWidth, h = $('panes').clientHeight;
    box.style.left = Math.max(8, Math.min(p?.left ?? 40, w - box.offsetWidth - 14)) + 'px';
    box.style.top = Math.max(8, Math.min((p?.top ?? 20) + (p?.height ?? 20) + 6, h - box.offsetHeight - 8)) + 'px';
    input.focus();
    input.select();
  }
  function toMethod() {
    if (!ready()) return;
    const [a, b] = picked();
    try { extract(all(), a - 1, b - 1, 'НовыйМетодПроба'); } catch (e) { return hooks.say(e.message, true); }
    askName('Имя нового метода', 'НовыйМетод', `Строк: ${b - a + 1}. Параметры и возврат подберутся сами`, name => {
      const r = extract(all(), a - 1, b - 1, name), end = r.after + 1, m = editor.getModel();
      change([{ range: whole(r.from + 1, r.to + 1), text: r.call.join('\n') }, { range: new monaco.Range(end, m.getLineMaxColumn(end), end, m.getLineMaxColumn(end)), text: '\n' + r.text.join('\n') }]);
      hooks.say(`Готово: ${r.one ? 'функция' : 'процедура'} ${name}`);
    });
  }
  function newName() {
    if (!ready()) return;
    const p = editor.getPosition();
    let r;
    try { r = rename(all(), p.lineNumber - 1, p.column - 1); } catch (e) { return hooks.say(e.message, true); }
    askName(`${r.what} ${r.name}`, r.name, `Мест в этом модуле: ${r.places.length}${r.what === 'Метод' ? '. Вызовы из других модулей не изменятся' : ''}`, name => {
      if (name === r.name) return;
      const x = rename(all(), p.lineNumber - 1, p.column - 1, name);
      change(x.places.map(([l, c, n]) => ({ range: new monaco.Range(l + 1, c + 1, l + 1, c + 1 + n), text: name })));
      hooks.say(`Заменено мест: ${x.places.length}`);
    });
  }
  function line() {
    if (!ready()) return;
    const [a, b] = picked(), was = all().slice(a - 1, b), now = align(was);
    if (now.join('\n') === was.join('\n')) return hooks.say(a === b ? 'Выделите строки с присваиваниями' : 'Здесь уже ровно');
    change([{ range: whole(a, b), text: now.join('\n') }]);
  }

  // ---------- окно «Данные в код» ----------
  let box, kind = 'json';
  function convert(k) {
    kind = k || kind;
    const s = Code.shown() && editor ? editor.getModel().getValueInRange(editor.getSelection(), 1) : '';
    box ||= Sheet.make('turn', 'Данные в код');
    let ready = '';
    const src = el('textarea', { spellcheck: 'false', 'aria-label': 'Исходные данные' }), out = el('pre.themed', { tabindex: '0', 'aria-label': 'Готовый код' }), note = el('small');
    const put = el('button.primary', { onclick: () => { Sheet.shut(); Code.put(ready); } }, icon('insert', 15), 'Вставить в код'), copy = el('button', { onclick: () => { send({ type: 'copy', text: ready }); note.textContent = 'Скопировано'; } }, icon('copy', 15), 'Копировать');
    const seg = el('div.seg', { role: 'radiogroup', 'aria-label': 'Что превратить' });
    const draw = () => {
      seg.replaceChildren(...Object.entries(TURN).map(([id, t]) => el('button', { role: 'radio', 'aria-checked': String(id === kind), title: t.about, onclick: () => { kind = id; draw(); src.focus(); } }, icon(t.icon, 14), t.name)));
      src.placeholder = TURN[kind].hint;
      ready = '';
      let bad = '';
      if (src.value.trim()) try { ready = TURN[kind].run(src.value); } catch (e) { bad = e.message; }
      out.replaceChildren(...(kind === 'back' ? [ready] : hl(ready)));
      note.textContent = bad || TURN[kind].about;
      note.className = bad ? 'bad' : '';
      put.disabled = copy.disabled = !ready;
    };
    src.value = s;
    src.addEventListener('input', draw);
    box.replaceChildren(seg, el('div.two', {}, src, out), el('div.row', {}, note, el('span.grow'), copy, put));
    draw();
    Sheet.show('turn', src);
  }

  const items = () => [
    ['regex', 'Регулярное выражение', 'По описанию или своё, с проверкой', () => Regex.show()], ['braces', 'Данные в код', 'JSON, таблица Excel, список, текст', () => convert()],
    ['insert', 'Свои шаблоны', 'С полями, из файла .st или с нуля', () => Own.start()],
  ];
  const deeds = () => [
    ['wrap', 'Окружить', 'Ctrl+Alt+T: Попытка, Если, Транзакция', () => setTimeout(surround, 60)], ['extract', 'Вынести в метод', 'Ctrl+Alt+M', toMethod], ['rename', 'Переименовать', 'Shift+F6, в этом модуле', newName], ['align', 'Выровнять по «=»', 'Ctrl+Alt+=', line],
    ['arrows', 'Изменить параметры метода', 'И показать все вызовы, которые сломаются', () => Reach.start()], ...Reach.left() ? [['tree', 'Вызовы в других модулях', `Из прошлой замены: ${Reach.left()}`, () => Reach.again()]] : [],
    ['save', 'Выделенное в шаблон', 'Свой шаблон с полями', () => Own.fromCode()],
  ];
  return {
    core: { mask, methods, names, extract, rename, align, turn: TURN, after, around, AROUND }, after, surround, convert,
    askName,
    menu: btn => openMenu(btn, ['Изменить код', ...deeds(), 'Создать', ...items()]),
    // Для палитры: правки доступны, только когда код открыт.
    list: () => [...items(), ...(Code.shown() ? deeds() : [])],
    setup(m, e, h) {
      [monaco, editor, hooks] = [m, e, h];
      const K = m.KeyMod, C = m.KeyCode, act = (id, label, key, run, order) => e.addAction({ id, label, keybindings: key, contextMenuGroupId: '1_craft', contextMenuOrder: order, run });
      act('ai1c.wrap', 'Окружить…', [K.CtrlCmd | K.Alt | C.KeyT], () => setTimeout(surround, 60), 1);
      act('ai1c.extract', 'Вынести в метод', [K.CtrlCmd | K.Alt | C.KeyM], toMethod, 2);
      act('ai1c.rename', 'Переименовать', [K.Shift | C.F6], newName, 3);
      act('ai1c.align', 'Выровнять по «=»', [K.CtrlCmd | K.Alt | C.Equal], line, 4);
      act('ai1c.reach', 'Изменить параметры метода…', [K.CtrlCmd | C.F6], () => Reach.start(), 5);
      act('ai1c.own', 'Выделенное в шаблон', [], () => Own.fromCode(), 6);
      act('ai1c.regex', 'Регулярное выражение…', [], () => Regex.fromCode(), 5);
    },
  };
})();

// Окно мастерской поверх панели: одно на все инструменты.
const Sheet = (() => {
  let over = null, back = null;
  const boxes = {};
  function shut() { if (over) over.hidden = true; const f = free; free = null; f?.(); back?.isConnected && back.focus(); back = null; }
  let free = null;
  function make(id, title, ic) {
    if (!over) {
      over = el('div', { id: 'craft', hidden: true });
      over.addEventListener('pointerdown', e => { if (e.target === over) shut(); });
      over.addEventListener('keydown', e => {
        if (e.key === 'Escape' && !document.querySelector('#menu:popover-open')) { e.preventDefault(); e.stopPropagation(); shut(); }
        if (e.key !== 'Tab') return;
        const all = [...over.querySelectorAll('button:not(:disabled), input, textarea, [tabindex="0"]')].filter(x => x.checkVisibility()), i = all.indexOf(document.activeElement);
        if (e.shiftKey ? i === 0 : i === all.length - 1) { e.preventDefault(); all.at(e.shiftKey ? -1 : 0).focus(); }
      });
      document.body.append(over);
    }
    const body = el('div.body');
    boxes[id] = el('section', { role: 'dialog', 'aria-modal': 'true', 'aria-label': title }, el('header', {}, icon(ic || { turn: 'braces', store: 'form', deliver: 'check' }[id] || 'regex', 18), el('h2', { text: title }), el('span.grow'), el('button.tool', { title: 'Закрыть (Esc)', 'aria-label': 'Закрыть', onclick: shut }, icon('close', 17))), body);
    return body;
  }
  // gone вызывают, когда окно закрылось.
  function show(id, focus, gone = null) { const f = free; free = gone; f?.(); if (over.hidden) back = document.activeElement; over.replaceChildren(boxes[id]); over.hidden = false; focus?.focus(); }
  return { make, show, shut };
})();
