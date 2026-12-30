// Блоки кода: где начинаются и кончаются процедуры, условия и циклы. На этом держатся
// автоматическое окончание, отступы, сворачивание и закладки.
'use strict';
const Blocks = (() => {
  const OPEN = { если: 'if', if: 'if', для: 'loop', for: 'loop', пока: 'loop', while: 'loop', попытка: 'try', try: 'try', процедура: 'proc', procedure: 'proc', функция: 'func', function: 'func' };
  const SHUT = { конецесли: 'if', endif: 'if', конеццикла: 'loop', enddo: 'loop', конецпопытки: 'try', endtry: 'try', конецпроцедуры: 'proc', endprocedure: 'proc', конецфункции: 'func', endfunction: 'func' };
  const MID = { иначе: 'if', else: 'if', иначеесли: 'if', elsif: 'if', исключение: 'try', except: 'try' };
  const END = { if: ['КонецЕсли;', 'EndIf;'], loop: ['КонецЦикла;', 'EndDo;'], try: ['КонецПопытки;', 'EndTry;'], proc: ['КонецПроцедуры', 'EndProcedure'], func: ['КонецФункции', 'EndFunction'],
    region: ['#КонецОбласти', '#EndRegion'], pre: ['#КонецЕсли', '#EndIf'], insert: ['#КонецВставки', '#EndInsert'], delete: ['#КонецУдаления', '#EndDelete'] };
  const SHARP = [[/^#\s*(область|region)(?![\wа-яё])/i, 'region', 1], [/^#\s*(конецобласти|endregion)/i, 'region', -1], [/^#\s*(если|if)(?![\wа-яё])/i, 'pre', 1], [/^#\s*(конецесли|endif)/i, 'pre', -1],
    [/^#\s*(вставка|insert)/i, 'insert', 1], [/^#\s*(конецвставки|endinsert)/i, 'insert', -1], [/^#\s*(удаление|delete)/i, 'delete', 1], [/^#\s*(конецудаления|enddelete)/i, 'delete', -1]];
  const method = k => k === 'proc' || k === 'func', sharp = k => k === 'region' || k === 'pre' || k === 'insert' || k === 'delete';
  const pad = l => l.match(/^[\t ]*/)[0];

  // По строкам: слова блоков, последнее слово кода, начата ли строка внутри текста в кавычках.
  function read(lines) {
    let text = false;
    return lines.map(line => {
      const out = { words: [], last: '', text, note: false, code: '' }, t = line.trimStart();
      if (!text && t.startsWith('#')) {
        const s = SHARP.find(s => s[0].test(t));
        if (s) out.words.push({ kind: s[1], d: s[2], word: t.slice(1).trim(), at: line.length - t.length });
        out.code = '#';
        return out;
      }
      if (t.startsWith('//')) { out.note = true; return out; }
      let code = '';
      for (let i = 0; i < line.length; i++) {
        const c = line[i];
        if (c === '"') { text = !text; code += '"'; } else if (!text && c === '/' && line[i + 1] === '/') break; else code += text ? ' ' : c;
      }
      out.code = code.trim();
      for (const m of code.matchAll(/(\.\s*)?([a-zа-яё_][\wа-яё]*)/gi)) {
        const w = m[2].toLowerCase(), at = m.index + (m[1] || '').length;
        if (!m[1] && Object.hasOwn(OPEN, w)) out.words.push({ kind: OPEN[w], d: 1, word: m[2], at });
        else if (!m[1] && Object.hasOwn(SHUT, w)) out.words.push({ kind: SHUT[w], d: -1, word: m[2], at });
        else if (!m[1] && Object.hasOwn(MID, w)) out.words.push({ kind: MID[w], d: 0, word: m[2], at });
      }
      out.last = (out.code.match(/([a-zа-яё_][\wа-яё]*|\S)$/i)?.[0] || '').toLowerCase();
      return out;
    });
  }

  // Все блоки: строки начала, середин и конца с нуля. У незакрытого конца нет.
  function pairs(rows) {
    const out = [], stack = [];
    rows.forEach((r, line) => r.words.forEach(w => {
      if (w.d > 0) {
        // Новая процедура начинается только после прошлой: значит, прошлую не закрыли.
        if (method(w.kind)) while (stack.some(b => !sharp(b.kind))) stack.pop();
        const b = { kind: w.kind, word: w.word, from: line, mids: [], to: -1 };
        stack.push(b);
        out.push(b);
        return;
      }
      const i = stack.findLastIndex(b => b.kind === w.kind);
      if (i < 0 || !sharp(w.kind) && !method(w.kind) && stack.slice(i).some(b => method(b.kind) && b.kind !== w.kind)) return;
      if (w.d === 0) { stack[i].mids.push(line); return; }
      stack[i].to = line;
      if (sharp(w.kind)) stack.splice(i, 1); else for (let k = stack.length - 1; k >= i; k--) if (k === i || !sharp(stack[k].kind)) stack.splice(k, 1);
    }));
    return out;
  }

  // Чем закончить блок, начатый строкой n: { indent, lines }. null, если всё закрыто или заголовок не дописан.
  function ending(lines, n) {
    const rows = read(lines), r = rows[n];
    if (!r || r.text || r.note) return null;
    const first = r.words[0], head = r.code.toLowerCase();
    let kind, own;
    if (r.code === '#') {
      if (!first || first.d < 1) return null;
      kind = first.kind;
      own = n;
    } else if (/^(тогда|then|цикл|do|попытка|try|иначе|else|исключение|except)$/.test(r.last)) {
      const all = pairs(rows.slice(0, n + 1)).filter(b => b.to < 0 && !sharp(b.kind)), b = all.at(-1);
      if (!b || method(b.kind)) return null;
      kind = b.kind;
      own = b.from;
    } else if (/(\)|\)\s*(экспорт|export))$/.test(head)) {
      const b = pairs(rows.slice(0, n + 1)).filter(b => b.to < 0).at(-1);
      if (!b || !method(b.kind)) return null;
      // Скобка закрывает именно заголовок, а не вызов в теле.
      const text = rows.slice(b.from, n + 1).map(r => r.code).join(' ');
      let depth = 0, closed = 0;
      for (const c of text) { if (c === '(') depth++; if (c === ')' && --depth === 0) closed++; }
      if (depth || closed !== 1) return null;
      kind = b.kind;
      own = b.from;
    } else return null;
    // Считаем начала и концы этого вида в том же методе: лишнее начало и есть незакрытое.
    let a = 0, z = rows.length;
    if (!sharp(kind)) {
      const isHead = r => r.words.some(w => method(w.kind) && w.d > 0), isEnd = r => r.words.some(w => method(w.kind) && w.d < 0);
      if (method(kind)) a = own; else for (let i = n; i > 0; i--) if (isHead(rows[i])) { a = i; break; }
      for (let i = n + 1; i < rows.length; i++) if (isHead(rows[i])) { z = i; break; } else if (isEnd(rows[i])) { z = i + 1; break; }
    }
    let open = 0;
    for (const w of rows.slice(a, z).flatMap(r => r.words)) if (w.kind === kind) open += w.d;
    if (open < 1) return null;
    const word = pairs(rows.slice(0, n + 1)).findLast(b => b.from === own && b.kind === kind)?.word || '', en = /^[a-z]/i.test(word) ? 1 : 0, indent = pad(lines[own]);
    const tail = kind === 'try' && /^(попытка|try)$/.test(r.last) ? [[`${indent}Исключение`, `${indent}Except`][en], `${indent}\t${['ВызватьИсключение;', 'Raise;'][en]}`] : [];
    return { indent, deeper: !sharp(kind), lines: [...tail, indent + END[kind][en]] };
  }

  // Отступ строки n, если на ней одно слово конца или середины блока: как у начала этого блока.
  function aligned(lines, n) {
    const rows = read(lines.slice(0, n + 1)), r = rows[n], w = r.words[0];
    if (r.text || !w || w.d > 0 || r.words.length > 1 || w.at !== pad(lines[n]).length) return null;
    const rest = r.code.slice(r.code === '#' ? r.code.length : w.word.length);
    if (rest && rest !== ';') return null;
    const b = w.d < 0 ? pairs(rows).find(b => b.to === n && b.kind === w.kind) : pairs(rows).findLast(b => b.mids.includes(n));
    return b ? pad(lines[b.from]) : null;
  }

  // Расставить отступы в строках [from, to] по вложенности. Перенос длинной команды и текст запроса сдвигаются вместе с её началом.
  function indent(lines, from, to) {
    const rows = read(lines), out = lines.slice(), stack = [];
    let whole = true, shift = ['', ''];
    const move = l => pad(l).startsWith(shift[0]) ? shift[1] + l.slice(shift[0].length) : l;
    for (let i = 0; i <= Math.min(to, lines.length - 1); i++) {
      const r = rows[i], l = lines[i], first = r.words[0], inside = i >= from;
      if (r.code === '#') { if (inside) out[i] = l.trimStart(); continue; }
      if (!l.trim()) { if (inside && !r.text) out[i] = ''; continue; }
      if (r.note && !r.text || whole) {
        const own = first && first.at === pad(l).length && first.d < 1 ? stack.findLast(b => b.kind === first.kind) : null;
        const deep = own ? own.pad : stack.length ? stack.at(-1).pad + '\t' : '';
        const want = r.note && /^\s*\/\/\s*[{}+<>]/.test(l) ? pad(l) : deep;
        if (inside) out[i] = want + l.trimStart();
        if (!r.note) shift = [pad(l), pad(out[i])];
      } else if (inside) out[i] = move(l);
      if (r.note && !r.text) continue;
      for (const w of r.words) {
        if (w.d > 0) stack.push({ kind: w.kind, pad: shift[1] });
        if (w.d < 0) { const k = stack.findLastIndex(b => b.kind === w.kind); if (k >= 0) stack.length = k; }
      }
      const quoted = rows[i + 1]?.text;
      if (r.code) whole = !quoted && (/^(;|тогда|then|цикл|do|попытка|try|иначе|else|исключение|except|конецпроцедуры|endprocedure|конецфункции|endfunction)$/.test(r.last)
        || r.code.startsWith('&') || r.code.startsWith('~') || method(stack.at(-1)?.kind) && first && method(first.kind) && /(\)|\)\s*(экспорт|export))$/i.test(r.code));
    }
    return out;
  }

  // Что можно свернуть, строки с единицы. У веток условия своя складка у каждой.
  function folds(lines) {
    const rows = read(lines), out = [], add = (a, b, kind) => { if (b > a) out.push({ start: a + 1, end: b + 1, kind }); };
    for (const b of pairs(rows)) {
      if (b.to < 0) continue;
      if (method(b.kind) || sharp(b.kind)) { add(b.from, b.to, sharp(b.kind) ? 'region' : ''); continue; }
      const cuts = [b.from, ...b.mids, b.to];
      cuts.slice(1).forEach((c, i) => add(cuts[i], c - 1, ''));
    }
    const run = (is, least, kind) => { for (let i = 0; i < rows.length; i++) if (is(i)) { let k = i; while (k + 1 < rows.length && is(k + 1)) k++; if (k - i >= least) add(i, k, kind); i = k; } };
    run(i => rows[i].note && !rows[i].text, 2, 'comment');
    // Длинный текст запроса: от строки с кавычкой до последней строки текста.
    run(i => rows[i].text || rows[i + 1]?.text, 3, '');
    return out.sort((a, b) => a.start - b.start || b.end - a.end);
  }

  return { read, pairs, ending, aligned, indent, folds, pad, isEnd: t => Object.values(END).some(e => e.some(w => w.replace(';', '').toLowerCase() === t.trim().replace(/;$/, '').toLowerCase())) };
})();
if (typeof module === 'object') module.exports = Blocks;
