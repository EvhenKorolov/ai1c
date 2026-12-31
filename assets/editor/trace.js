// Ход кода: что и где менялось при запуске, чем два запуска отличаются и откуда взялось значение.
'use strict';
const Trail = (() => {
  const ID = '[a-zа-яё_][\\wа-яё]*', PATH = `${ID}(?:\\s*\\.\\s*${ID})*`, END = '(?![\\wа-яё])';
  const HEAD = /^(?:(?:асинх|async)\s+)?(процедура|функция|procedure|function|перем|var)\s/i;
  const CLOSE = new RegExp(`^(иначе|попытка|исключение|конец[а-я]+|else|try|except|end[a-z]+)${END}\\s*;?$`, 'i');
  const WORDS = new Set(BSL.words.concat(BSL.values).map(w => w.toLowerCase()));
  // Методы, которые меняют саму коллекцию или объект.
  const CHANGE = 'добавить|вставить|удалить|очистить|сортировать|свернуть|загрузитьколонку|заполнитьзначения|сдвинуть|установить|установитьпараметр|add|insert|delete|clear|sort|groupby|loadcolumn|fillvalues|move|set|setparameter';
  // Функции без последствий: их результат можно вычислить ещё раз.
  const PURE = new Set('окр цел строка число дата булево формат макс мин лев прав сред стрдлина сокрлп сокрл сокрп врег нрег год месяц день час минута секунда началодня конецдня началомесяца конецмесяца началогода конецгода стрзаменить стрнайти найти пустаястрока значениезаполнено типзнч тип round int string number date boolean format max min left right mid strlen trimall upper lower year month day valueisfilled typeof type'.split(' '));
  const tidy = s => s.replace(/\s*\.\s*/g, '.').trim();

  // Тот же текст без содержимого строк и примечаний, знак в знак.
  function masked(lines) {
    let inside = false;
    return lines.map(line => {
      let out = '', i = 0;
      if (inside) {
        const lead = line.match(/^\s*/)[0];
        if (/^\s*\/\//.test(line)) return ' '.repeat(line.length);
        if (line[lead.length] !== '|') inside = false; else { out = lead + '|'; i = out.length; }
      }
      while (i < line.length) {
        const c = line[i];
        if (inside) { if (c === '"' && line[i + 1] === '"') { out += '  '; i += 2; continue; } if (c === '"') inside = false; out += c === '"' ? '"' : ' '; i++; continue; }
        if (c === '/' && line[i + 1] === '/') { out += ' '.repeat(line.length - i); break; }
        if (c === "'") { const e = line.indexOf("'", i + 1), to = e < 0 ? line.length : e + 1; out += ' '.repeat(to - i); i = to; continue; }
        if (c === '"') inside = true;
        out += c;
        i++;
      }
      return out;
    });
  }
  // Строка, на которой 1С может остановиться: первая строка оператора, не комментарий и не заголовок.
  function real(m, line) {
    const total = m.getLineCount(), text = n => m.getLineContent(n + 1), bare = n => text(n).replace(/\/\/.*$/, '').trim(), blank = n => !bare(n) || /^[&#~]/.test(bare(n));
    let n = line;
    while (n < total && (blank(n) || HEAD.test(bare(n)))) n++;
    if (n >= total) return -1;
    for (let i = n; i > 0; i--) {
      let p = i - 1;
      while (p >= 0 && blank(p)) p--;
      if (p < 0 || !text(i).trim().startsWith('|') && /(;|:|(^|[^\wа-яё])(тогда|цикл|иначе|попытка|исключение|экспорт|then|do|else|try|except|export|конец[а-я]+|end[a-z]+))$/i.test(bare(p))) return i;
      // Скобка закрывает заголовок метода.
      if (/\)$/.test(bare(p))) { let h = p; while (h > 0 && !HEAD.test(bare(h)) && !/;$/.test(bare(h))) h--; if (HEAD.test(bare(h))) return i; }
      if (HEAD.test(bare(i))) return n;
    }
    return 0;
  }

  // Части через запятую верхнего уровня: [начало, конец].
  function commas(m) {
    const out = [];
    let depth = 0, from = 0;
    for (let i = 0; i <= m.length; i++) {
      const c = m[i];
      if ('([{'.includes(c || ' ') && c) depth++; else if (c && ')]}'.includes(c)) depth--;
      if (i === m.length || c === ',' && !depth) { out.push([from, i]); from = i + 1; }
    }
    return out;
  }
  const closing = (m, at) => { let d = 0; for (let i = at; i < m.length; i++) { if (m[i] === '(') d++; else if (m[i] === ')' && !--d) return i; } return m.length; };
  // Вызовы внутри выражения: имя и доводы.
  function calls(src, m) {
    const out = [];
    for (const x of m.matchAll(new RegExp(`(?<![\\wа-яё.)\\]])(${PATH})\\s*\\(`, 'gi'))) {
      const name = tidy(x[1]);
      if (WORDS.has(name.toLowerCase()) || /(^|\s)(новый|new)\s+$/i.test(m.slice(0, x.index))) continue;
      const at = x.index + x[0].length - 1, to = closing(m, at), inner = m.slice(at + 1, to);
      out.push({ name, args: inner.trim() ? commas(inner).map(([a, b]) => src.slice(at + 1 + a, at + 1 + b).trim()) : [] });
    }
    return out;
  }
  // Имена, из которых складывается выражение.
  function deps(src) {
    const m = masked(src.split('\n')).join('\n'), out = [];
    for (const x of m.matchAll(new RegExp(`(?<![\\wа-яё.)\\]&])(${PATH})(\\s*\\()?`, 'gi'))) {
      let name = tidy(x[1]);
      if (x[2]) { if (!name.includes('.')) continue; name = name.slice(0, name.lastIndexOf('.')); }
      if (/(^|\s)(новый|new)\s+$/i.test(m.slice(0, x.index)) || WORDS.has(name.toLowerCase()) || out.some(o => o.toLowerCase() === name.toLowerCase())) continue;
      out.push(name);
    }
    return out;
  }
  const pure = src => { const m = masked(src.split('\n')).join('\n'); return !src.includes('\n') && !new RegExp(`(^|[^\\wа-яё])(новый|new|ждать|await)${END}`, 'i').test(m) && calls(src, m).every(c => PURE.has(c.name.toLowerCase())) && !/[)\]]\s*\.\s*[a-zа-яё_][\wа-яё]*\s*\(/i.test(m); };

  // Что делает оператор: присваивания, возврат, вызовы.
  function info(src) {
    const all = masked(src.split('\n')).join('\n'), out = { sets: [], calls: calls(src, all), ret: null, each: null };
    let from = 0;
    for (const piece of all.split(';')) {
      let a = from, m = piece;
      from += piece.length + 1;
      const cut = n => { a += n; m = m.slice(n); };
      for (;;) {
        cut(m.match(/^\s*/)[0].length);
        const x = m.match(new RegExp(`^(если|иначеесли|if|elsif)${END}[\\s\\S]*?(?<![\\wа-яё])(тогда|then)${END}`, 'i')) || m.match(new RegExp(`^(иначе|попытка|исключение|else|try|except)${END}`, 'i'));
        if (x) { cut(x[0].length); continue; }
        const each = m.match(new RegExp(`^(?:для\\s+каждого|for\\s+each)\\s+(${ID})\\s+(?:из|in)\\s([\\s\\S]*?)(?:(?<![\\wа-яё])(?:цикл|do)${END}|$)`, 'i')), count = !each && m.match(new RegExp(`^(?:для|for)\\s+(${ID})\\s*=\\s*([\\s\\S]*?)(?:(?<![\\wа-яё])(?:цикл|do)${END}|$)`, 'i'));
        const loop = each || count;
        if (!loop) break;
        const at = a + m.indexOf(loop[2], loop[1].length + 4), rhs = src.slice(at, at + loop[2].length).trim();
        out.sets.push({ name: loop[1], rhs, loop: true });
        if (each) out.each = [loop[1], tidy(rhs)];
        cut(loop[0].length);
      }
      const back = m.match(new RegExp(`^(возврат|return)${END}`, 'i'));
      if (back) { const e = src.slice(a + back[0].length, a + m.length).trim(); if (e) out.ret = e; continue; }
      const lhs = m.match(new RegExp(`^${PATH}`, 'i'));
      if (lhs && !WORDS.has(tidy(lhs[0]).toLowerCase())) {
        let i = lhs[0].length, d = 0;
        while (i < m.length && (d || m[i] !== '=')) { if ('(['.includes(m[i])) d++; else if (')]'.includes(m[i])) d--; else if (!d && !/[\s.\wа-яё]/i.test(m[i])) break; i++; }
        if (m[i] === '=' && !d) { let name = tidy(lhs[0]); if (/^\s*\(/.test(m.slice(lhs[0].length)) && name.includes('.')) name = name.slice(0, name.lastIndexOf('.')); out.sets.push({ name, rhs: src.slice(a + i + 1, a + m.length).trim() }); }
      }
    }
    for (const x of all.matchAll(new RegExp(`(?<![\\wа-яё.)\\]])(${PATH})\\s*\\.\\s*(?:${CHANGE})\\s*\\(`, 'gi'))) { const at = x.index + x[0].length - 1; out.sets.push({ name: tidy(x[1]), rhs: src.slice(at + 1, closing(all, at)).trim(), grow: true }); }
    return out;
  }

  // Методы и операторы модуля.
  function parse(text) {
    const lines = text.replace(/\r/g, '').split('\n'), m = masked(lines), model = { getLineCount: () => m.length, getLineContent: n => m[n - 1], getLinesContent: () => lines };
    const heads = methodsOf(model).map(x => {
      let h = '', i = x.from - 1;
      for (; i < Math.min(x.to, x.from + 30); i++) { h += m[i] + '\n'; if (/\)/.test(m[i])) break; }
      const a = h.indexOf('('), inner = h.slice(a + 1, closing(h, a)), params = inner.trim() ? commas(inner).map(([p, q]) => inner.slice(p, q).trim()).map(p => ({ name: p.replace(/^(знач|val)\s+/i, '').split('=')[0].trim(), copy: /^(знач|val)\s/i.test(p) })).filter(p => p.name) : [];
      return { ...x, low: x.name.toLowerCase(), params, out: /\)\s*(экспорт|export)/i.test(h) };
    });
    const exec = [];
    for (let i = 0; i < m.length; i++) if (m[i].trim() && real(model, i) === i && !HEAD.test(m[i].trim())) exec.push(i);
    const ops = exec.map((l, k) => {
      const method = heads.find(h => h.from <= l + 1 && l + 1 <= h.to) || null, to = Math.min(exec[k + 1] ?? m.length, method ? method.to : m.length);
      const src = lines.slice(l, to).filter(x => !/^\s*[#&]/.test(x)).join('\n').trimEnd();
      return { line: l, src, method, close: CLOSE.test(m[l].trim()) };
    });
    return { lines, methods: heads, ops };
  }

  const MANAGERS = { Справочники: 'Справочник', Документы: 'Документ', Перечисления: 'Перечисление', ПланыВидовХарактеристик: 'ПланВидовХарактеристик', ПланыСчетов: 'ПланСчетов', ПланыВидовРасчета: 'ПланВидовРасчета', БизнесПроцессы: 'БизнесПроцесс', Задачи: 'Задача', ПланыОбмена: 'ПланОбмена', РегистрыНакопления: 'РегистрНакопления', РегистрыСведений: 'РегистрСведений', РегистрыБухгалтерии: 'РегистрБухгалтерии', РегистрыРасчета: 'РегистрРасчета', Отчеты: 'Отчет', Обработки: 'Обработка' };
  const LOW = new Map(Object.entries(MANAGERS).map(([k, v]) => [k.toLowerCase(), v]));
  // Модуль, в котором лежит вызванный метод: «Модуль.Метод» или «Справочники.Имя.Метод».
  function home(name) {
    const p = name.split('.');
    if (p.length === 1) return { title: null, method: p[0] };
    if (p.length === 2) return { title: `Общий модуль ${p[0]}`, method: p[1] };
    const kind = p.length === 3 && LOW.get(p[0].toLowerCase());
    return kind ? { title: `${kind} ${p[1]}: Модуль менеджера`, method: p[2] } : null;
  }
  // За какими строками следить: весь код из редактора и методы, которые он вызывает.
  async function plan(text, get, deep = 4) {
    const mods = new Map([['', parse(text)]]), missing = new Set(), want = [], taken = new Map();
    const load = async title => {
      if (mods.has(title)) return mods.get(title);
      if (missing.has(title) || mods.size > 15) return null;
      const t = await get(title).catch(() => null);
      if (typeof t !== 'string') { missing.add(title); return null; }
      mods.set(title, parse(t));
      return mods.get(title);
    };
    const find = async (title, name) => { const h = home(name), at = h && (h.title === null ? title : h.title), mod = h && await load(at), m = mod?.methods.find(x => x.low === h.method.toLowerCase()); return m && (h.title === null || m.out) ? { title: at, m } : null; };
    want.push({ title: '', m: null, n: 0 });
    mods.get('').methods.forEach(m => want.push({ title: '', m, n: 0 }));
    const lines = new Map(), info1 = new Map();
    for (let w; (w = want.shift());) {
      const id = w.title + '|' + (w.m?.low || '');
      if (taken.has(id) || taken.size > 80) continue;
      taken.set(id, w);
      const mod = mods.get(w.title), ops = mod.ops.filter(o => (o.method || null) === w.m);
      const vars = new Set((w.m?.params || []).map(p => p.name.toLowerCase()));
      const infos = ops.map(o => info(o.src));
      infos.forEach(i => i.sets.forEach(s => vars.add(s.name.toLowerCase())));
      for (let k = 0; k < ops.length; k++) {
        const o = ops[k], i = infos[k], set = i.sets.map(s => s.name), now = [];
        for (const c of i.calls) {
          if (PURE.has(c.name.toLowerCase()) || vars.has(c.name.split('.')[0].toLowerCase())) continue;
          const f = await find(w.title, c.name);
          if (!f) continue;
          if (w.n < deep) want.push({ ...f, n: w.n + 1 });
          // Переменную, которую передали в метод, он мог изменить.
          c.args.forEach((a, n) => { if (new RegExp(`^${ID}$`, 'i').test(a) && f.m.params[n] && !f.m.params[n].copy && !WORDS.has(a.toLowerCase())) set.push(a); });
        }
        if (k === 0 && w.m) now.push(...w.m.params.map(p => p.name));
        if (i.ret && pure(i.ret)) now.push(i.ret);
        const key = w.title + '|' + o.line, uniq = l => l.filter((n, x) => l.findIndex(y => y.toLowerCase() === n.toLowerCase()) === x);
        if (!lines.has(w.title)) lines.set(w.title, []);
        lines.get(w.title).push({ line: o.line, now: uniq(now).slice(0, 12), set: uniq(set).slice(0, 8) });
        info1.set(key, { src: o.src.trim().slice(0, 600), params: k === 0 && w.m ? w.m.params.map(p => p.name) : [], ret: i.ret });
      }
    }
    // После последней строки значения последнего оператора ещё видны.
    lines.get('')?.push({ line: mods.get('').lines.length, now: [], set: [] });
    return { plan: [...lines].map(([title, l]) => ({ title, lines: l })), info: info1, missing: [...missing] };
  }

  // Записи движка в ровный список: вход в метод, изменение, возврат, ошибка.
  function flat(list, known) {
    const out = [], src = {};
    for (const r of list) {
      const key = r.t + '|' + r.l, i = known.get(key), base = { t: r.t, m: r.m, d: r.d, l: r.l };
      if (i) src[key] = i.src;
      if (r.error) out.push({ ...base, k: 'bad', n: '', y: '', v: r.error, h: '' });
      for (const [n, y, v, h] of r.v) out.push({ ...base, k: !r.now ? 'set' : i?.params.includes(n) ? 'in' : 'out', n, y, v, h });
    }
    return { atoms: out, src };
  }

  // ---------- сравнение ----------
  const name1 = a => `${a.k === 'set' ? '' : a.k}|${a.t}|${a.m}|${a.n}`.toLowerCase(), same = (a, b) => a.y === b.y && a.v === b.v && (a.h || '') === (b.h || '');
  function compare(a, b, limit = 60) {
    const x = a.atoms, y = b.atoms, kx = x.map(name1), ky = y.map(name1), out = [];
    let i = 0, j = 0;
    while ((i < x.length || j < y.length) && out.length < limit) {
      if (i < x.length && j < y.length && kx[i] === ky[j]) { if (!same(x[i], y[j])) out.push({ kind: 'value', a: i, b: j }); i++; j++; continue; }
      // Пути разошлись. Ищем ближайшее место, откуда они снова идут вместе.
      let best = null;
      for (let s = 1; s <= 600 && !best; s++) for (let p = 0; p <= s; p++) {
        const u = i + p, w = j + s - p;
        if (u > x.length || w > y.length) continue;
        const run = Math.min(3, x.length - u, y.length - w);
        if (run > 0 ? Array.from({ length: run }, (_, q) => kx[u + q] === ky[w + q]).every(Boolean) : u === x.length && w === y.length) { best = [u, w]; break; }
      }
      const [u, w] = best || [x.length, y.length];
      out.push({ kind: 'path', a: i, b: j, na: u - i, nb: w - j });
      i = u; j = w;
    }
    return out;
  }

  // ---------- откуда значение ----------
  const near = (n, want) => { n = n.toLowerCase(); want = want.toLowerCase(); return n === want || n.startsWith(want + '.') || want.startsWith(n + '.'); };
  function cause(run, start) {
    const { atoms, src } = run, seen = new Set(), cache = new Map();
    let left = 40;
    const op = a => { const k = a.t + '|' + a.l; if (!cache.has(k)) cache.set(k, info(src[k] || '')); return cache.get(k); };
    // Строки коллекции, которую обходит цикл, меняют и саму коллекцию.
    const alias = new Map();
    for (const [k, s] of Object.entries(src)) { const e = info(s).each; if (e) { const t = k.slice(0, k.lastIndexOf('|')); alias.set(t, [...(alias.get(t) || []), e]); } }
    const hits = (b, want) => near(b.n, want) || (alias.get(b.t) || []).some(([v, from]) => b.n.toLowerCase().startsWith(v.toLowerCase() + '.') && near(from, want));
    const home1 = (a, b) => a.t === b.t && a.m === b.m && a.d === b.d;
    // Прошлая запись об этом имени в том же вызове метода.
    function prev(i, want) {
      const a = atoms[i];
      for (let j = i - 1; j >= 0; j--) {
        const b = atoms[j];
        if (b.d > a.d) continue;
        if (!home1(a, b)) return -1;
        if ((b.k === 'set' || b.k === 'in') && hits(b, want)) return j;
        if (b.k === 'in' && !(j && atoms[j - 1].k === 'in' && home1(atoms[j - 1], b))) return -1;
      }
      return -1;
    }
    // Последнее, что записано внутри вызванного метода.
    function inner(i, method, pick) {
      const a = atoms[i], low = method.toLowerCase();
      for (let j = i - 1; j >= 0 && atoms[j].d >= a.d; j--) { const b = atoms[j]; if (b.d === a.d) { if (b.l !== a.l || !home1(a, b)) return -1; continue; } if (b.d === a.d + 1 && b.m.toLowerCase() === low && pick(b)) return j; }
      return -1;
    }
    const params = (t, m) => [...new Set(atoms.filter(b => b.k === 'in' && b.t === t && b.m === m).map(b => b.n))];
    function node(i, depth) {
      if (i < 0 || seen.has(i) || left-- <= 0) return null;
      seen.add(i);
      const a = atoms[i], kids = [], add = j => { const n = node(j, depth + 1); if (n) kids.push(n); };
      const from = (e, at) => deps(e).forEach(d => { if (d.toLowerCase() !== a.n.toLowerCase()) add(prev(at, d)); });
      if (depth >= 9) return { i, kids };
      if (a.k === 'in') {
        // Значение пришло из вызывающего кода.
        const j = atoms.findIndex((b, k) => k > i && b.d < a.d), up = j >= 0 && atoms[j].d === a.d - 1 ? atoms[j] : null, c = up && op(up).calls.find(c => c.name.split('.').at(-1).toLowerCase() === a.m.toLowerCase()), n = params(a.t, a.m).indexOf(a.n);
        if (c?.args[n]) deps(c.args[n]).forEach(d => { for (let k = i - 1; k >= 0; k--) { const b = atoms[k]; if (b.d > up.d) continue; if (!home1(b, up)) break; if (hits(b, d) && b.k !== 'out') { add(k); break; } } });
        return { i, kids };
      }
      if (a.k === 'out') { from(a.n, i); into(a.n, i); return { i, kids }; }
      const o = op(a), s = o.sets.filter(s => s.name.toLowerCase() === a.n.toLowerCase());
      function into(e, at) { const m = masked(e.split('\n')).join('\n'); for (const c of calls(e, m)) add(inner(at, c.name.split('.').at(-1), b => b.k === 'out')); }
      s.forEach(x => { from(x.rhs, i); into(x.rhs, i); });
      if (!s.length) for (const c of o.calls) { const n = c.args.findIndex(x => x.toLowerCase() === a.n.toLowerCase()), short = c.name.split('.').at(-1); if (n < 0) continue; const first = inner(i, short, () => true), p = first >= 0 && params(atoms[first].t, atoms[first].m)[n]; if (p) add(inner(i, short, b => b.k === 'set' && hits(b, p))); }
      // Накопление: до первого значения, которое задано не этой же строкой.
      if (!s.length || s.some(x => x.grow || deps(x.rhs).some(d => d.toLowerCase() === a.n.toLowerCase()))) { let j = prev(i, a.n); const steps = [i]; while (j >= 0 && atoms[j].l === a.l && atoms[j].k === 'set') { steps.unshift(j); j = prev(j, a.n); } add(j); return { i, kids, steps }; }
      return { i, kids };
    }
    return node(start, 0);
  }
  // Последнее значение имени: в этом методе и не ниже строки, если она известна.
  function last(run, want, t = null, m = null, line = Infinity) {
    let any = -1;
    for (let i = run.atoms.length - 1; i >= 0; i--) {
      const a = run.atoms[i];
      if (a.k === 'out' || a.k === 'bad' || !near(a.n, want) || t !== null && a.t !== t || m !== null && a.m.toLowerCase() !== m.toLowerCase()) continue;
      if (a.l <= line) return i;
      if (any < 0) any = i;
    }
    return any;
  }
  // Что в значении настораживает.
  function odd(run, i) {
    const a = run.atoms[i];
    if (a.v.startsWith('‹')) return 'не вычислилось';
    if (a.y === 'Неопределено' || a.y === 'Null') return 'не заполнено';
    if (a.k !== 'out' && a.y) { const b = run.atoms.slice(0, i).findLast(b => b.t === a.t && b.m === a.m && b.n === a.n && b.k !== 'out' && b.y); if (b && b.y !== a.y && b.y !== 'Неопределено') return `сменился тип: ${b.y} → ${a.y}`; }
    if (a.y === 'Число' && a.v === '0') return 'ноль';
    if (a.y === 'Число' && /^[-−]/.test(a.v)) return 'меньше нуля';
    if (/, элементов: 0$/.test(a.v)) return 'пусто';
    if (a.y === 'Строка' && !a.v.trim()) return 'пустая строка';
    return '';
  }

  // Настораживающие значения до этого места, по одному на строку и имя. Нули, заданные в самом коде, не в счёт.
  function oddities(run, end, max = 8) {
    const out = [], told = new Set();
    for (let i = 0; i <= end && out.length < max; i++) {
      const a = run.atoms[i], key = name1(a) + a.l;
      if (told.has(key) || !odd(run, i)) continue;
      const s = a.k === 'set' && info(run.src[a.t + '|' + a.l] || '').sets.find(s => s.name.toLowerCase() === a.n.toLowerCase());
      if (s && !s.grow && !s.loop && (!deps(s.rhs).length || /^(новый|new)(?![\wа-яё])/i.test(s.rhs))) continue;
      told.add(key);
      out.push(i);
    }
    return out;
  }

  // ---------- выполненные строки ----------
  // Весь код или только методы, в которых выполнилось хоть что-то.
  function covered(text, hits, whole) {
    const p = parse(text), done = new Set(hits.map(h => h[0])), live = o => !o.close, met = new Set(p.ops.filter(o => done.has(o.line)).map(o => o.method));
    const ops = p.ops.filter(o => live(o) && (whole || met.has(o.method)));
    return { yes: ops.filter(o => done.has(o.line)).map(o => o.line), no: ops.filter(o => !done.has(o.line)).map(o => o.line), methods: [...met].filter(Boolean).map(m => m.name), total: ops.length };
  }

  // ---------- тест ----------
  // Метод вместе с теми методами модуля, которые он вызывает.
  function closure(text, name) {
    const p = parse(text), take = new Set(), add = n => { const m = p.methods.find(x => x.low === n.toLowerCase()); if (!m || take.has(m)) return; take.add(m); p.ops.filter(o => o.method === m).forEach(o => info(o.src).calls.forEach(c => { if (!c.name.includes('.')) add(c.name); })); };
    add(name);
    return p.methods.filter(m => take.has(m)).map(m => { let a = m.from - 1; while (a > 0 && /^\s*&/.test(p.lines[a - 1])) a--; return p.lines.slice(a, m.to).join('\n'); }).join('\n\n');
  }
  return { masked, real, info, parse, plan, flat, compare, cause, last, odd, oddities, covered, closure, deps, pure, home };
})();
