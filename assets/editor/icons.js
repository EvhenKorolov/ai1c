// Значки панели: контуры 24×24, цвет берут от текста.
'use strict';
const PATHS = {
  bolt: 'M13 3L5 14h6l-1 7 8-11h-6z', spark: 'M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2zM19 16v4M17 18h4', palette: 'M12 3a9 9 0 100 18c1.500 0 2-1 1.500-2.200-.6-1.500.3-2.800 2-2.800H18a3 3 0 003-3c0-5.500-4-10-9-10zM7.500 12h.01M9.500 8h.01M14 7.500h.01M17 10.500h.01', plus: 'M12 5v14M5 12h14',
  help: 'M12 3a9 9 0 100 18 9 9 0 000-18zM9.500 9.500a2.500 2.500 0 115 0c0 1.700-2.500 2-2.500 4M12 16.800h.01', swap: 'M4 8h15M15 4l4 4-4 4M20 16H5M9 12l-4 4 4 4', play: 'M7 5l12 7-12 7z', tree: 'M5 4v14h5M5 10h5M13 7.500h7v5h-7zM13 15.500h7v5h-7z',
  chat: 'M4 5h16v11H9l-5 4z', split: 'M3 5h18v14H3zM12 5v14', code: 'M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16',
  pin: 'M9 3h6l-1 7 4 3v2H6v-2l4-3zM12 15v6', dock: 'M3 5h18v14H3zM15 5v14', compact: 'M4 12h11M11 8l4 4-4 4M20 5v14', expand: 'M20 12H9M13 8l-4 4 4 4M4 5v14',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5', gear: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5', close: 'M6 6l12 12M18 6L6 18',
  sun: 'M12 8a4 4 0 100 8 4 4 0 000-8zM12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.4 1.4M17.6 17.6L19 19M5 19l1.4-1.4M17.6 6.4L19 5', moon: 'M20 14.5A8 8 0 119.500 4 6.500 6.500 0 0020 14.500z',
  search: 'M11 4a7 7 0 100 14 7 7 0 000-14zM16 16l5 5', bulb: 'M9 18h6M10 21h4M12 3a6 6 0 00-4 10.500c.7.7 1 1.500 1 2.500h6c0-1 .3-1.800 1-2.500A6 6 0 0012 3z',
  wand: 'M5 19L16 8M14 4v3M20 10h-3M18.500 5.500l-2 2M8 5v2M7 6h2M19 15v2M18 16h2', doc: 'M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6', data: 'M12 4c4.400 0 7 1.200 7 2.800S16.400 9.600 12 9.600 5 8.400 5 6.800 7.600 4 12 4zM5 6.800v10.400C5 18.800 7.600 20 12 20s7-1.200 7-2.800V6.800M5 12c0 1.600 2.600 2.800 7 2.800s7-1.200 7-2.800',
  shield: 'M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6zM9 12l2 2 4-4', form: 'M4 4h16v16H4zM4 9h16M8 13h3M8 16.500h3M14 13h3', chart: 'M4 20V4M4 20h16M8 16v-4M12 16V8M16 16v-6',
  up: 'M12 19V5M6 11l6-6 6 6', down: 'M7 10l5 5 5-5', prev: 'M7 14l5-5 5 5', stop: 'M8 8h8v8H8z', get: 'M12 4v10M8 10l4 4 4-4M5 19h14', check: 'M5 13l4 4L19 7', warn: 'M12 4l9 16H3zM12 10v4M12 17v.5',
  info: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 11v5M12 8v.500', error: 'M12 3a9 9 0 100 18 9 9 0 000-18zM9 9l6 6M15 9l-6 6', copy: 'M9 9h11v11H9zM5 15H4V4h11v1', insert: 'M4 5h16M4 19h16M4 12h9M16 9l3 3-3 3',
  undo: 'M9 8H15a4.500 4.500 0 010 9H8M12 4L8 8l4 4', folder: 'M3 6h6l2 2h10v11H3z', open: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6', format: 'M4 6h16M8 10h12M8 14h12M4 18h16', window: 'M4 5h16v14H4zM4 9h16', file: 'M6 3h8l4 4v14H6zM14 3v4h4', lock: 'M6 11h12v9H6zM9 11V8a3 3 0 016 0v3', dots: 'M6 12h.01M12 12h.01M18 12h.01',
};
const NS = 'http://www.w3.org/2000/svg';
function icon(name, size = 18) {
  const s = document.createElementNS(NS, 'svg'), p = document.createElementNS(NS, 'path');
  s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('width', size); s.setAttribute('height', size); s.setAttribute('aria-hidden', 'true');
  s.classList.add('icon'); p.setAttribute('d', PATHS[name]); s.append(p);
  return s;
}
// Знак помощника: строки кода и каретка.
function logo(size) {
  const s = document.createElementNS(NS, 'svg');
  s.setAttribute('viewBox', '0 0 64 64'); s.setAttribute('width', size); s.setAttribute('height', size); s.setAttribute('aria-hidden', 'true'); s.classList.add('logo');
  for (const [x, y, w, h, c] of [[0, 0, 64, 64, 'tile'], [14, 18, 26, 6, 'l1'], [14, 30, 18, 6, 'l2'], [14, 42, 26, 6, 'l3'], [46, 14, 5, 36, 'caret']]) {
    const r = document.createElementNS(NS, 'rect');
    r.setAttribute('x', x); r.setAttribute('y', y); r.setAttribute('width', w); r.setAttribute('height', h); r.setAttribute('rx', c === 'tile' ? 15 : 2); r.classList.add(c);
    s.append(r);
  }
  return s;
}
// Элемент: el('button.primary', {onclick}, 'текст', узел)
function el(spec, props, ...kids) {
  const [tag, ...cls] = spec.split('.'), e = document.createElement(tag || 'div');
  if (cls.length) e.className = cls.join(' ');
  for (const [k, v] of Object.entries(props || {})) {
    if (k in e && typeof v !== 'string') e[k] = v; else if (k === 'text') e.textContent = v; else e.setAttribute(k, v);
  }
  if (tag === 'button') e.type = 'button';
  e.append(...kids.filter(k => k !== null && k !== undefined && k !== false));
  return e;
}
