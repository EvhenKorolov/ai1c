// Схемы: кто кого вызывает в модуле и откуда берёт данные запрос.
'use strict';
const Scheme = (() => {
  // Стили лежат в самом рисунке: с ними он сохраняется в файл.
  const STYLE = `
    text { font:13px "Segoe UI Variable Text","Segoe UI",sans-serif; fill:var(--ink); } .sub { font-size:11.5px; fill:var(--muted); }
    .box rect { fill:var(--surface); stroke:var(--line); stroke-width:1.2; } .box .mark { stroke:none; fill:var(--muted); } .box .name { font-weight:600; }
    .client .mark { fill:var(--blue); } .server .mark { fill:var(--green); } .both .mark, .temp .mark { fill:var(--amber); } .table .mark { fill:var(--violet); } .module .mark { fill:var(--coral); } .result .mark { fill:var(--blue); }
    .edge path { fill:none; stroke:var(--muted); stroke-width:1.3; } .edge .tip { fill:var(--muted); stroke:none; } .edge.soft path { stroke-dasharray:5 4; } .edge.soft .tip { stroke-dasharray:none; }
    .edge.hop path { stroke:var(--green); stroke-width:1.8; } .edge.hop .tip { fill:var(--green); stroke:none; } .edge.loop path { stroke:var(--coral); stroke-width:1.8; } .edge.loop .tip { fill:var(--coral); stroke:none; }
    .edge text { font-size:11.5px; fill:var(--muted); stroke:var(--pane); stroke-width:4px; paint-order:stroke; text-anchor:middle; } .edge.loop text { fill:var(--coral); }
    .box.here > rect:first-of-type { stroke:var(--edge); stroke-width:2.2; }`;
  const svg = (tag, attrs = {}, ...kids) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) if (v !== null && v !== undefined) e.setAttribute(k, v); e.append(...kids.filter(Boolean)); return e; };
  const pen = document.createElement('canvas').getContext('2d');
  const wide = (t, bold) => { pen.font = `${bold ? '600 13px' : '11.5px'} "Segoe UI Variable Text","Segoe UI",sans-serif`; return pen.measureText(t).width; };
  function cut(t, max, bold) { if (wide(t, bold) <= max) return t; while (t.length > 1 && wide(t + '…', bold) > max) t = t.slice(0, -1); return t + '…'; }
  // «РегистрНакопления.Продажи.Обороты»: имя крупно, вид объекта под ним.
  const split = t => { const i = t.indexOf('.'); return i < 0 ? [t, ''] : [t.slice(i + 1), t.slice(0, i).replace(/(?<=[а-яё])(?=[А-ЯЁ])/g, ' ').replace(/^[А-ЯЁ]|(?<= )[А-ЯЁ]/g, c => c.toLowerCase())]; };
  const mean = a => a.reduce((s, x) => s + x, 0) / a.length;

  // ---------- раскладка: слои слева направо ----------
  function place(nodes, edges) {
    const by = new Map(nodes.map(n => [n.id, n]));
    edges = edges.filter(e => e.a !== e.b && by.has(e.a) && by.has(e.b));
    // Вызовы по кругу разворачиваем только для раскладки.
    const out = new Map(nodes.map(n => [n.id, []])), seen = new Map(), back = new Set();
    edges.forEach(e => out.get(e.a).push(e));
    for (const n of nodes) {
      if (seen.has(n.id)) continue;
      const stack = [[n.id, 0]];
      seen.set(n.id, 1);
      while (stack.length) {
        const top = stack.at(-1), e = out.get(top[0])[top[1]++];
        if (!e) { seen.set(top[0], 2); stack.pop(); } else if (seen.get(e.b) === 1) back.add(e); else if (!seen.has(e.b)) { seen.set(e.b, 1); stack.push([e.b, 0]); }
      }
    }
    const links = edges.map(e => back.has(e) ? { e, a: e.b, b: e.a, turned: true } : { e, a: e.a, b: e.b });
    const next = new Map(nodes.map(n => [n.id, []])), wait = new Map(nodes.map(n => [n.id, 0])), rank = new Map(nodes.map(n => [n.id, 0]));
    links.forEach(l => { next.get(l.a).push(l.b); wait.set(l.b, wait.get(l.b) + 1); });
    const first = nodes.filter(n => !wait.get(n.id)).map(n => n.id), queue = [...first];
    for (let i = 0; i < queue.length; i++) for (const b of next.get(queue[i])) { rank.set(b, Math.max(rank.get(b), rank.get(queue[i]) + 1)); wait.set(b, wait.get(b) - 1); if (!wait.get(b)) queue.push(b); }
    // Начало ставим вплотную к тому, где оно нужно.
    first.forEach(id => { if (next.get(id).length) rank.set(id, Math.min(...next.get(id).map(b => rank.get(b))) - 1); });
    const low = Math.min(...rank.values()), layers = [];
    const put = (n, r) => { n.r = r; n.up = []; n.dn = []; (layers[r] ||= []).push(n); return n; };
    nodes.forEach(n => put(n, rank.get(n.id) - low));
    for (const l of links) {
      l.way = [by.get(l.a)];
      for (let r = l.way[0].r + 1; r < by.get(l.b).r; r++) l.way.push(put({ w: 0, h: 14, bend: true }, r));
      l.way.push(by.get(l.b));
      for (let i = 1; i < l.way.length; i++) { l.way[i - 1].dn.push(l.way[i]); l.way[i].up.push(l.way[i - 1]); }
    }
    const number = () => layers.forEach(l => l.forEach((n, i) => { n.i = i; }));
    number();
    for (let k = 0; k < 12; k++) {
      const side = k % 2 ? 'dn' : 'up', list = k % 2 ? [...layers].reverse() : layers;
      for (const l of list) { l.forEach(n => { n.want = n[side].length ? mean(n[side].map(x => x.i / 1)) : n.i; }); l.sort((a, b) => a.want - b.want); l.forEach((n, i) => { n.i = i; }); }
    }
    const GAP = 14;
    layers.forEach(l => { let y = 0; l.forEach(n => { n.y = y; y += n.h + GAP; }); });
    const mid = n => n.y + n.h / 2;
    for (let k = 0; k < 10; k++) {
      const side = k % 2 ? 'dn' : 'up';
      for (const l of k % 2 ? [...layers].reverse() : layers) {
        const want = l.map(n => (n[side].length ? mean(n[side].map(mid)) : mid(n)) - n.h / 2);
        let y = -Infinity;
        l.forEach((n, i) => { n.y = Math.max(want[i], y); y = n.y + n.h + GAP; });
        const shift = mean(l.map((n, i) => want[i] - n.y));
        l.forEach(n => { n.y += shift; });
      }
    }
    let x = 0;
    layers.forEach((l, r) => {
      const w = Math.max(...l.map(n => n.w)), label = Math.max(0, ...links.flatMap(k => k.way.slice(0, -1).some(n => n.r === r) ? [wide(k.e.label || '')] : []));
      l.forEach(n => { n.x = x; if (n.bend) n.w = w; });
      x += w + Math.max(56, Math.min(190, label + 40));
    });
    const top = Math.min(...layers.flat().map(n => n.y));
    layers.flat().forEach(n => { n.y -= top; });
    return { links, w: Math.max(...layers.flat().map(n => n.x + n.w)), h: Math.max(...layers.flat().map(n => n.y + n.h)) };
  }
  // Несвязанные части ставим друг под другом, одиночек собираем в сетку.
  function arrange(nodes, edges) {
    const boss = new Map(nodes.map(n => [n.id, n.id])), root = i => { while (boss.get(i) !== i) i = boss.get(i); return i; };
    edges.forEach(e => { if (boss.has(e.a) && boss.has(e.b)) boss.set(root(e.a), root(e.b)); });
    const parts = new Map();
    nodes.forEach(n => { const r = root(n.id); parts.has(r) ? parts.get(r).push(n) : parts.set(r, [n]); });
    const all = [...parts.values()].sort((a, b) => b.length - a.length), alone = all.filter(p => p.length === 1).flat(), links = [];
    let y = 0, w = 0;
    for (const p of all.filter(p => p.length > 1)) {
      const ids = new Set(p.map(n => n.id)), r = place(p, edges.filter(e => ids.has(e.a)));
      new Set([...p, ...r.links.flatMap(l => l.way)]).forEach(n => { n.y += y; });
      links.push(...r.links);
      y += r.h + 34;
      w = Math.max(w, r.w);
    }
    const line = Math.max(w, 640);
    let x = 0, label = null;
    if (alone.length) {
      if (y) { label = { y: y + 12 }; y += 24; }
      let h = 0;
      for (const n of alone) { if (x && x + n.w > line) { x = 0; y += h + 12; h = 0; } n.x = x; n.y = y; x += n.w + 12; h = Math.max(h, n.h); w = Math.max(w, n.x + n.w); }
      y += h;
    }
    return { links, label, w, h: Math.max(y - (alone.length ? 0 : 34), 1) };
  }

  // ---------- рисунок ----------
  function draw(box, g) {
    const key = JSON.stringify([g.nodes.map(n => [n.id, n.name, n.sub, n.kind, n.line]), g.edges, g.empty]);
    if (box.scheme?.key === key && box.contains(box.scheme.root)) return box.scheme.here(g.here);
    box.scheme?.watch.disconnect();
    if (!g.nodes.length) { box.scheme = null; box.replaceChildren(el('p', { text: g.empty })); return; }
    for (const n of g.nodes) { n.w = Math.round(Math.min(250, Math.max(110, Math.max(wide(n.name, true), wide(n.sub || '')) + 28))); n.h = n.sub ? 44 : 30; }
    const plan = arrange(g.nodes, g.edges), layer = svg('g'), pic = svg('svg', { tabindex: 0, role: 'group', 'aria-label': 'Схема' });
    const boxes = new Map(), lines = [];
    for (const { e, way, turned } of plan.links) {
      let d = '', from = null;
      const at = way.map(n => [n.x, n.x + n.w, n.y + n.h / 2]);
      if (turned) at.reverse();
      at.forEach(([l, r, y], i) => {
        const [enter, leave] = turned ? [r, l] : [l, r];
        if (i) { const c = (enter - from[0]) / 2; d += `M${from[0]} ${from[1]}C${from[0] + c} ${from[1]} ${enter - c} ${y} ${enter} ${y}`; }
        if (i && i < at.length - 1) d += `L${leave} ${y}`;
        from = [leave, y];
      });
      const end = at.at(-1), tx = turned ? end[1] : end[0], s = turned ? 1 : -1;
      const a = at[0], b = at[1], ax = turned ? a[0] : a[1], bx = turned ? b[1] : b[0];
      // Подпись ближе к тому концу, где линии уже разошлись.
      const far = plan.links.filter(l => l.e.a === e.a).length > plan.links.filter(l => l.e.b === e.b).length, lx = ax + (bx - ax) * (far ? 0.62 : 0.38), ly = a[2] + (b[2] - a[2]) * (far ? 0.76 : 0.24) - 4;
      const line = svg('g', { class: `edge ${e.kind || ''}` }, svg('path', { d }), svg('path', { class: 'tip', d: `M${tx} ${end[2]}l${s * 8} -4v8z` }), e.label && svg('text', { x: lx, y: ly }, e.label), e.about && svg('title', {}, e.about));
      lines.push([e, line]);
      layer.append(line);
    }
    if (plan.label) layer.append(svg('text', { class: 'sub', x: 0, y: plan.label.y }, 'Без связей с остальными'));
    for (const n of g.nodes) {
      const b = svg('g', { class: `box ${n.kind}`, tabindex: n.line === undefined ? null : 0, role: n.line === undefined ? 'img' : 'button', 'aria-label': [n.name, n.sub].filter(Boolean).join(', '), transform: `translate(${n.x} ${n.y})` },
        svg('rect', { width: n.w, height: n.h, rx: 9 }), svg('rect', { class: 'mark', x: 7, y: 8, width: 3.5, height: n.h - 16, rx: 1.7 }),
        svg('text', { class: 'name', x: 18, y: n.sub ? 19 : 20 }, cut(n.name, n.w - 26, true)), n.sub && svg('text', { class: 'sub', x: 18, y: 35 }, cut(n.sub, n.w - 26)), svg('title', {}, n.about || [n.name, n.sub].filter(Boolean).join('\n')));
      const near = on => { layer.classList.toggle('dim', on); if (!on) return layer.querySelectorAll('.lit').forEach(x => x.classList.remove('lit')); b.classList.add('lit'); for (const [e, l] of lines) if (e.a === n.id || e.b === n.id) { l.classList.add('lit'); boxes.get(e.a)?.classList.add('lit'); boxes.get(e.b)?.classList.add('lit'); } };
      const pick = () => { if (n.line !== undefined) g.go(n.line); };
      b.onpointerenter = () => near(true);
      b.onpointerleave = () => near(false);
      b.onfocus = () => near(true);
      b.onblur = () => near(false);
      b.onclick = () => { if (!moved) pick(); };
      b.onkeydown = e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); e.stopPropagation(); pick(); } };
      boxes.set(n.id, b);
      layer.append(b);
    }
    pic.append(svg('style', {}, STYLE), layer);
    // Сдвиг и масштаб.
    let k = 1, x = 0, y = 0, own = false, moved = false, held = null;
    const put = () => layer.setAttribute('transform', `translate(${x} ${y}) scale(${k})`), size = () => [pic.clientWidth || 1, pic.clientHeight || 1];
    const zoom = (f, cx = size()[0] / 2, cy = size()[1] / 2) => { const to = Math.min(2.5, Math.max(0.15, k * f)); x = cx - (cx - x) * to / k; y = cy - (cy - y) * to / k; k = to; own = true; put(); };
    const fit = whole => {
      const [w, h] = size(), full = Math.min(1.1, (w - 28) / plan.w, (h - 24) / plan.h);
      k = whole ? Math.max(0.15, full) : Math.max(0.62, full);
      x = Math.max(14, (w - plan.w * k) / 2);
      y = Math.max(12, (h - plan.h * k) / 2);
      // Целиком не влезло: показываем нужное место, а не угол.
      const n = k > full && g.nodes.find(n => n.id === g.here);
      if (n) { if (plan.w * k > w) x = Math.min(14, Math.max(w - 14 - plan.w * k, w / 2 - (n.x + n.w / 2) * k)); if (plan.h * k > h - 24) y = Math.min(12, Math.max(h - 12 - plan.h * k, h / 2 - (n.y + n.h / 2) * k)); }
      own = false;
      put();
    };
    pic.addEventListener('wheel', e => { e.preventDefault(); const r = pic.getBoundingClientRect(); zoom(Math.exp(-e.deltaY / 500), e.clientX - r.left, e.clientY - r.top); }, { passive: false });
    pic.onpointerdown = e => { if (e.button === 0) { held = [e.clientX - x, e.clientY - y, e.clientX, e.clientY]; moved = false; } };
    pic.onpointermove = e => { if (!held || !(e.buttons & 1)) return; if (!moved && Math.hypot(e.clientX - held[2], e.clientY - held[3]) < 5) return; if (!moved) { moved = true; pic.setPointerCapture(e.pointerId); } own = true; x = e.clientX - held[0]; y = e.clientY - held[1]; put(); };
    pic.onpointerup = pic.onpointercancel = () => { held = null; };
    pic.onkeydown = e => { const d = { ArrowLeft: [40, 0], ArrowRight: [-40, 0], ArrowUp: [0, 40], ArrowDown: [0, -40] }[e.key]; if (d) { x += d[0]; y += d[1]; own = true; put(); } else if (e.key === '+' || e.key === '=') zoom(1.2); else if (e.key === '-') zoom(1 / 1.2); else if (e.key === '0') fit(true); else return; e.preventDefault(); };
    const here = id => { g.here = id; boxes.forEach((b, i) => b.classList.toggle('here', i === id)); };
    const btn = (i, t, f) => el('button.tool', { title: t, 'aria-label': t, onclick: f }, icon(i, 16));
    const root = el('div.scheme', {}, el('div.under', {}, g.legend?.length > 0 && el('div.legend', {}, ...g.legend.map(([c, t]) => el('span', {}, el('i.' + c), t))), el('div.zoom', {}, btn('plus', 'Крупнее', () => zoom(1.25)), btn('minus', 'Мельче', () => zoom(0.8)), btn('expand2', 'Показать целиком', () => fit(true)), btn('save', 'Сохранить схему рисунком SVG', () => keep(layer, plan, g)))));
    root.prepend(pic);
    const watch = new ResizeObserver(() => { if (!own) fit(); });
    box.replaceChildren(root);
    box.scheme = { key, root, watch, here };
    here(g.here);
    watch.observe(pic);
  }
  function keep(layer, plan, g) {
    const copy = layer.cloneNode(true), look = getComputedStyle(document.body), P = 20;
    copy.setAttribute('transform', `translate(${P} ${P})`);
    copy.setAttribute('class', '');
    copy.querySelectorAll('[tabindex]').forEach(x => x.removeAttribute('tabindex'));
    copy.querySelectorAll('.lit, .here').forEach(x => x.classList.remove('lit', 'here'));
    const w = Math.ceil(plan.w + P * 2), h = Math.ceil(plan.h + P * 2), paint = t => t.replace(/var\((--\w+)\)/g, (_, v) => look.getPropertyValue(v).trim());
    const file = svg('svg', { width: w, height: h, viewBox: `0 0 ${w} ${h}` }, svg('style', {}, paint(STYLE)), svg('rect', { width: w, height: h, fill: paint('var(--pane)') }), copy);
    call('save', { name: g.file + '.svg', text: new XMLSerializer().serializeToString(file) }).then(n => n && g.say(`Схема сохранена: ${n}`)).catch(e => g.say(e.message, true));
  }

  // ---------- код ----------
  // Текст без строк и примечаний той же длины и сами строки.
  function strip(t) {
    let out = '';
    const texts = [];
    for (let i = 0; i < t.length;) {
      const c = t[i];
      if (c === '/' && t[i + 1] === '/') { let e = t.indexOf('\n', i); if (e < 0) e = t.length; out += ' '.repeat(e - i); i = e; }
      else if (c === '"') {
        let e = i + 1;
        for (; e < t.length; e++) { if (t[e] === '"') { if (t[e + 1] === '"') e++; else break; } else if (t[e] === '\n' && !/^\s*(\||\/\/)/.test(t.slice(e + 1, e + 400))) break; }
        texts.push([i, t.slice(i + 1, e)]);
        const stop = t[e] === '"' ? e + 1 : e;
        out += t.slice(i, stop).replace(/[^\n]/g, ' ');
        i = stop;
      } else { out += c; i++; }
    }
    return { code: out, texts };
  }
  const W = '[A-Za-zА-Яа-яЁё_][\\wА-Яа-яЁё]*';
  const MANAGERS = /^(справочники|документы|регистрысведений|регистрынакопления|регистрыбухгалтерии|регистрырасчета|обработки|отчеты|планывидовхарактеристик|планысчетов|планывидоврасчета|планыобмена|бизнеспроцессы|задачи|журналыдокументов|перечисления|константы|catalogs|documents|informationregisters|accumulationregisters|dataprocessors|reports|constants)$/i;
  // В запросе «Справочник.Товары», в коде «Справочники.Товары»: это одно и то же.
  const ONE = { справочники: 'Справочник', документы: 'Документ', регистрысведений: 'РегистрСведений', регистрынакопления: 'РегистрНакопления', регистрыбухгалтерии: 'РегистрБухгалтерии', регистрырасчета: 'РегистрРасчета', планывидовхарактеристик: 'ПланВидовХарактеристик', планысчетов: 'ПланСчетов', планывидоврасчета: 'ПланВидовРасчета', планыобмена: 'ПланОбмена', бизнеспроцессы: 'БизнесПроцесс', задачи: 'Задача', журналыдокументов: 'ЖурналДокументов', перечисления: 'Перечисление', константы: 'Константа', обработки: 'Обработка', отчеты: 'Отчет' };
  const TABLE = /(?:^|[^\wА-Яа-яЁё.&])((?:Справочник|Документ|РегистрСведений|РегистрНакопления|РегистрБухгалтерии|РегистрРасчета|ПланВидовХарактеристик|ПланСчетов|ПланВидовРасчета|ПланОбмена|БизнесПроцесс|Задача|ЖурналДокументов|Перечисление|Константа|Последовательность)\.[\wА-Яа-яЁё]+)/gi;
  // Это не общие модули: части формы и объекта, свойства платформы.
  const PLAIN = new Set('элементы объект параметры движения запрос метаданные символы список константы эта этотобъект этаформа библиотекакартинок библиотекастилей пользователиинформационнойбазы параметрысеанса хранилищеобщихнастроек хранилищенастроекданныхформ хранилищесистемныхнастроек хранилищепользовательскихнастроекотчетов хранилищевариантовотчетов фоновыезадания регламентныезадания сериализаторxdto фабрикаxdto расширенияконфигурации обменданными дополнительныесвойства отбор thisobject thisform items object parameters метаданныеобъекта рабочаядата критерииотбора полнотекстовыйпоиск внешниеобработки внешниеотчеты планыобмена'.split(' '));
  const PLAINCALL = new Set('добавить вставить удалить очистить количество выгрузить загрузить найти найтистроки найтипозначению найтипокоду найтипонаименованию получить установить записать прочитать свернуть сортировать итог выгрузитьколонку загрузитьколонку выбрать следующий выполнить закрыть открыть скопировать индекс сдвинуть вграница свойство пустая получитьобъект получитьэлементы найтипоидентификатору получитьидентификатор обновить показать подключить скрытьпоказать заполнитьзначениясвойств скопироватьколонки пометитьудаление выбран выгрузитьзначения загрузитьзначения отметить этоновый модифицированность начатьтранзакцию'.split(' '));
  function read(text) {
    const { code, texts } = strip(text), lines = code.split('\n'), raw = text.split('\n'), starts = [0];
    for (const l of lines) starts.push(starts.at(-1) + l.length + 1);
    const row = at => { let a = 0, b = lines.length; while (b - a > 1) { const m = (a + b) >> 1; if (starts[m] <= at) a = m; else b = m; } return a; };
    const methods = methodsOf({ getLinesContent: () => lines }), own = new Map(methods.map((m, i) => [m.name.toLowerCase(), i]));
    const nodes = methods.map((m, i) => {
      let where = '';
      for (let r = m.from - 2; r >= 0 && /^\s*(&|\/\/|$)/.test(raw[r]) && raw[r].trim(); r--) if (/^\s*&/.test(raw[r])) { const d = raw[r].trim().toLowerCase(); where ||= /^&(наклиентенасервере|atclientatserver)/.test(d) ? 'both' : /^&(наклиенте|atclient)/.test(d) ? 'client' : /^&(насервере|atserver)/.test(d) ? 'server' : ''; }
      return { id: 'm' + i, name: m.name, kind: where || 'plain', line: m.from - 1, last: m.to - 1, sub: [m.fn ? 'функция' : 'процедура', { client: 'на клиенте', server: 'на сервере', both: 'клиент и сервер' }[where]].filter(Boolean).join(', ') };
    });
    const edges = new Map(), extra = new Map();
    const link = (a, b, line, how) => { const k = a + '>' + b, e = edges.get(k) || { a, b, lines: [], loop: false, named: true, what: new Set() }; e.lines.push(line); e.loop ||= how.loop; e.named &&= Boolean(how.named); if (how.what) e.what.add(how.what); edges.set(k, e); };
    const far = (kind, name, line) => { const id = kind + name.toLowerCase(); if (!extra.has(id)) extra.set(id, { id, name, kind, line }); return id; };
    const outer = new Set([...code.matchAll(new RegExp(`^\\s*(?:Перем|Var)\\s+([^;]+);`, 'gim'))].flatMap(m => m[1].split(',').map(x => x.replace(/экспорт|export/i, '').trim().toLowerCase())));
    const scan = (me, from, to) => {
      const a = starts[from], b = Math.min(starts[to + 1] ?? code.length, code.length), body = code.slice(a, b), mine = new Set(outer);
      const head = me.id === 'body' ? '' : body.match(/\(([^)]*)\)/)?.[1] || '';
      head.split(',').forEach(p => mine.add(p.replace(/^\s*(знач|val)\s+/i, '').split('=')[0].trim().toLowerCase()));
      for (const m of body.matchAll(new RegExp(`(?<![.\\wА-Яа-яЁё])(${W})\\s*=`, 'g'))) mine.add(m[1].toLowerCase());
      for (const m of body.matchAll(new RegExp(`(?:Каждого|Each)\\s+(${W})`, 'gi'))) mine.add(m[1].toLowerCase());
      // Где внутри тела идут циклы.
      const marks = [...body.matchAll(/(?<![\wА-Яа-яЁё])(цикл|конеццикла|do|enddo)(?![\wА-Яа-яЁё])/gi)].map(m => [m.index, /^(цикл|do)$/i.test(m[1]) ? 1 : -1]), loop = at => marks.reduce((d, [i, v]) => i < at ? d + v : d, 0) > 0;
      const skip = me.id === 'body' ? 0 : body.indexOf('(');
      for (const m of body.matchAll(new RegExp(`(?<![\\wА-Яа-яЁё])(${W}(?:\\s*\\.\\s*${W})*)\\s*\\(`, 'g'))) {
        if (m.index < skip) continue;
        const before = body.slice(Math.max(0, m.index - 12), m.index);
        if (/\.\s*$/.test(before) || /(новый|new)\s+$/i.test(before)) continue;
        const path = m[1].split('.').map(x => x.trim()), low = path.map(x => x.toLowerCase()), line = row(a + m.index), how = { loop: loop(m.index) };
        const self = /^(этотобъект|этаформа|thisobject|thisform)$/.test(low[0]) ? 1 : 0;
        if (path.length === 1 + self && own.has(low[self])) { link(me.id, 'm' + own.get(low[self]), line, how); continue; }
        if (path.length === 1 || self) continue;
        if (MANAGERS.test(low[0])) { if (path.length > 2) link(me.id, far('table', (ONE[low[0]] || path[0]) + '.' + path[1], line), line, { ...how, what: path.slice(2).join('.') }); continue; }
        if (path.length === 2 && !mine.has(low[0]) && !PLAIN.has(low[0]) && !PLAINCALL.has(low[1])) link(me.id, far('module', path[0], line), line, { ...how, what: path[1] });
      }
      for (const m of body.matchAll(new RegExp(`(?<![.\\wА-Яа-яЁё])(?:Движения|RegisterRecords)\\.(${W})`, 'gi'))) { const line = row(a + m.index); link(me.id, far('table', 'Движения.' + m[1], line), line, { loop: loop(m.index), what: 'запись движений' }); }
      for (const [at, t] of texts) {
        if (at < a || at >= b) continue;
        const line = row(at);
        // Обработчик оповещения или ожидания передают именем.
        if (own.has(t.toLowerCase()) && me.id !== 'm' + own.get(t.toLowerCase())) link(me.id, 'm' + own.get(t.toLowerCase()), line, { named: true });
        if (/выбрать|select|соединение|из\s/i.test(t)) for (const m of t.matchAll(TABLE)) link(me.id, far('table', m[1], line), line, { loop: loop(at - a), what: 'запрос' });
      }
    };
    methods.forEach((m, i) => scan(nodes[i], m.from - 1, m.to - 1));
    // Код вне методов: он выполняется при создании модуля.
    const tail = methods.length ? methods.at(-1).to : 0;
    if (code.split('\n').slice(tail).join('').trim() && (methods.length || code.trim())) { const body = { id: 'body', name: 'Тело модуля', kind: 'plain', line: Math.max(0, lines.findIndex((l, i) => i >= tail && l.trim() && !/^\s*#/.test(l))), last: lines.length - 1 }; const n = edges.size; scan(body, tail, lines.length - 1); if (edges.size > n) nodes.push(body); }
    return { nodes, edges: [...edges.values()], extra: [...extra.values()] };
  }
  const opt = JSON.parse(localStorage.getItem('scheme') || '{"module":true,"table":true}');
  let last = { text: null };
  function code(box, text, line, file, go, say) {
    if (last.text !== text) last = { text, ...read(text) };
    const many = last.nodes.length > 25, near = opt.near ?? many, at = last.nodes.find(n => n.line <= line && line <= n.last) || last.nodes.findLast(n => n.line <= line) || last.nodes[0];
    let nodes = [...last.nodes, ...last.extra.filter(n => opt[n.kind])].map(n => ({ ...n })), edges = last.edges;
    if (near && at) {
      const keep = new Set([at.id]), walk = (from, to) => { const q = [at.id], seen = new Set(q); while (q.length) { const id = q.pop(); for (const e of edges) if (e[from] === id && !seen.has(e[to])) { seen.add(e[to]); keep.add(e[to]); q.push(e[to]); } } };
      walk('a', 'b');
      walk('b', 'a');
      nodes = nodes.filter(n => keep.has(n.id));
    }
    const by = new Map(nodes.map(n => [n.id, n]));
    edges = edges.filter(e => by.has(e.a) && by.has(e.b));
    for (const n of nodes) {
      const self = edges.some(e => e.a === n.id && e.b === n.id), what = new Set(edges.filter(e => e.b === n.id).flatMap(e => [...e.what]));
      if (self) n.sub += ', вызывает себя';
      if (what.size) { n.sub = [...what].join(', '); n.about = [n.name, ...what].join('\n'); }
      if (n.kind === 'table') { const [name, type] = split(n.name); n.name = name; n.sub = [type, ...what].filter(Boolean).join(', '); }
    }
    draw(box, {
      nodes, here: at?.id, go, say, file, empty: 'Напишите или откройте код с процедурами и функциями: здесь появится, кто кого вызывает.',
      edges: edges.map(e => {
        const hop = by.get(e.a).kind === 'client' && by.get(e.b).kind === 'server';
        return { a: e.a, b: e.b, kind: e.loop ? 'loop' : hop ? 'hop' : e.named ? 'soft' : '', label: e.loop ? (hop ? 'на сервер в цикле' : 'в цикле') : hop ? 'на сервер' : e.named ? 'по имени' : '', about: `${by.get(e.a).name} → ${by.get(e.b).name}${e.what.size ? ': ' + [...e.what].join(', ') : ''}\n${e.lines.length > 1 ? 'Строки' : 'Строка'} ${[...new Set(e.lines)].map(l => l + 1).join(', ')}` };
      }),
      legend: [['client', 'клиент'], ['server', 'сервер'], ['both', 'клиент и сервер'], ['module', 'другой модуль'], ['table', 'данные']].filter(([k]) => nodes.some(n => n.kind === k)),
    });
  }
  // Кнопки над схемой кода.
  function head(redraw) {
    const set = (k, v) => { opt[k] = v; localStorage.setItem('scheme', JSON.stringify(opt)); redraw(); }, near = opt.near ?? last.nodes?.length > 25;
    const chip = (i, on, t, title, f) => el('button.small', { 'aria-pressed': String(Boolean(on)), title, onclick: f }, icon(i, 14), t);
    return [chip('code', near, 'Вокруг метода', 'Только метод с кареткой: кто его вызывает и что вызывает он', () => set('near', !near)), chip('folder', opt.module, 'Другие модули', 'Вызовы общих модулей', () => set('module', !opt.module)), chip('data', opt.table, 'Данные', 'Таблицы из запросов, менеджеры и движения', () => set('table', !opt.table))];
  }

  // ---------- запрос ----------
  function query(box, tree, file, go, say) {
    const nodes = [], edges = new Map(), temps = new Map(), tables = new Map();
    const link = (a, b, label, about, soft) => { const k = a + '>' + b, e = edges.get(k) || { a, b, labels: new Set(), about: [], kind: soft ? 'soft' : '' }; if (label) e.labels.add(label); if (about) e.about.push(about); edges.set(k, e); };
    const add = n => { n.id = 'q' + nodes.length; nodes.push(n); return n.id; };
    const short = (n, t) => t ? `${n}: ${t.replace(/\s+/g, ' ')}` : '';
    function walk(q, name) {
      if (q.drops) { temps.delete(q.drops.toLowerCase()); return null; }
      const s = q.selects, fields = s[0]?.fields.length || 0, marks = [s.length > 1 && `объединение ${s.length}`, s.some(x => x.filter) && 'отбор', s.some(x => x.group) && 'группировка', q.order && 'порядок', q.totals && 'итоги'].filter(Boolean);
      const me = add({ name: q.temp || name, kind: q.temp ? 'temp' : name === 'Вложенный запрос' ? 'both' : 'result', line: q.line, sub: [`полей ${fields}`, ...marks].join(', '), about: [q.temp ? `Временная таблица ${q.temp}` : name, s[0] && `Поля: ${s[0].fields.map(f => f.name || f.expr).join(', ')}`, ...s.flatMap(x => [short('Отбор', x.filter), short('Группировка', x.group), short('Отбор групп', x.having)]), short('Порядок', q.order), short('Итоги', q.totals), short('Индекс', q.index)].filter(Boolean).join('\n') });
      s.forEach((x, i) => {
        for (const t of x.sources) {
          const join = t.join.trim().toLowerCase(), label = join === ',' ? 'все со всеми' : join || (x.sources.length > 1 ? 'основная' : ''), k = t.table.toLowerCase();
          let from = t.query ? walk(t.query, 'Вложенный запрос') : temps.get(k);
          if (!from) { from = tables.get(k) || add({ name: split(t.table)[0] || 'Источник', kind: 'table', line: t.line, about: t.table, sub: [split(t.table)[1], t.called ? t.args.filter(Boolean).length ? 'есть параметры' : 'без параметров' : ''].filter(Boolean).join(', ') }); tables.set(k, from); }
          link(from, me, label, [`${t.table || 'Вложенный запрос'}${t.alias ? ' как ' + t.alias : ''}${s.length > 1 ? `, часть ${i + 1}` : ''}`, label, short('Связь', t.on), t.called && t.args.length ? `Параметры: ${t.args.join(', ')}` : ''].filter(Boolean).join('\n'));
        }
        x.inner.forEach(n => { const id = walk(n, 'Вложенный запрос'); if (id) link(id, me, 'в условии', '', true); });
      });
      if (q.temp) temps.set(q.temp.toLowerCase(), me);
      return me;
    }
    (tree || []).forEach(q => { if (q.selects.length || q.drops) walk(q, 'Выборка'); });
    draw(box, { nodes, go, say, file, here: nodes.findLast(n => n.kind === 'result')?.id, empty: 'Напишите запрос: здесь появятся его таблицы, соединения и временные таблицы.', edges: [...edges.values()].map(e => ({ a: e.a, b: e.b, kind: e.kind, label: [...e.labels].join(', '), about: e.about.join('\n\n') })),
      legend: [['table', 'таблица базы'], ['temp', 'временная'], ['both', 'вложенный запрос'], ['result', 'выборка']].filter(([k]) => nodes.some(n => n.kind === k)) });
  }
  return { code, query, head, read };
})();
