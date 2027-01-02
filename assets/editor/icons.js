// Значки панели: контуры 24×24, цвет берут от текста.
'use strict';
const PATHS = {
  bolt: 'M13 3L5 14h6l-1 7 8-11h-6z', spark: 'M12 3l2 6 6 2-6 2-2 6-2-6-6-2 6-2zM19 16v4M17 18h4', palette: 'M12 3a9 9 0 100 18c1.500 0 2-1 1.500-2.200-.6-1.500.3-2.800 2-2.800H18a3 3 0 003-3c0-5.500-4-10-9-10zM7.500 12h.01M9.500 8h.01M14 7.500h.01M17 10.500h.01', plus: 'M12 5v14M5 12h14',
  help: 'M12 3a9 9 0 100 18 9 9 0 000-18zM9.500 9.500a2.500 2.500 0 115 0c0 1.700-2.500 2-2.500 4M12 16.800h.01', arrows: 'M4 8h15M15 4l4 4-4 4M20 16H5M9 12l-4 4 4 4', play: 'M7 5l12 7-12 7z', tree: 'M5 4v14h5M5 10h5M13 7.500h7v5h-7zM13 15.500h7v5h-7z',
  minus: 'M5 12h14', bookmark: 'M7 4h10v16l-5-4-5 4z', right: 'M10 7l5 5-5 5', again: 'M19 12a7 7 0 11-2.200-5.100M19 4v5h-5', pencil: 'M4 20l1-4L16.500 4.500l3 3L8 19zM14 7l3 3', keys: 'M3 7h18v10H3zM7 10.500h.01M11 10.500h.01M15 10.500h.01M18 10.500h.01M8 14h8', left: 'M14 7l-5 5 5 5', graph: 'M3 9h6v6H3zM15 3h6v6h-6zM15 15h6v6h-6zM9 12h3M15 6h-3v12h3', shrink: 'M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5', expand2: 'M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5',
  home: 'M4 11l8-7 8 7M6 9.500V20h12V9.500M10 20v-6h4v6', chat: 'M4 5h16v11H9l-5 4z', split: 'M3 5h18v14H3zM12 5v14', code: 'M8 7l-5 5 5 5M16 7l5 5-5 5M14 4l-4 16',
  screens: 'M2 6h9v8H2zM13 6h9v8h-9zM6.5 14v4M17.5 14v4M4 18h5M15 18h5', pin: 'M9 3h6l-1 7 4 3v2H6v-2l4-3zM12 15v6', dock: 'M3 5h18v14H3zM15 5v14', compact: 'M4 12h11M11 8l4 4-4 4M20 5v14', expand: 'M20 12H9M13 8l-4 4 4 4M4 5v14',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5', gear: 'M4 7h9M17 7h3M4 17h3M11 17h9M15 4.5v5M9 14.5v5', close: 'M6 6l12 12M18 6L6 18',
  sun: 'M12 8a4 4 0 100 8 4 4 0 000-8zM12 2v2M12 20v2M2 12h2M20 12h2M5 5l1.4 1.4M17.6 17.6L19 19M5 19l1.4-1.4M17.6 6.4L19 5', moon: 'M20 14.5A8 8 0 119.500 4 6.500 6.500 0 0020 14.500z',
  search: 'M11 4a7 7 0 100 14 7 7 0 000-14zM16 16l5 5', bulb: 'M9 18h6M10 21h4M12 3a6 6 0 00-4 10.500c.7.7 1 1.500 1 2.500h6c0-1 .3-1.800 1-2.500A6 6 0 0012 3z',
  wand: 'M3.500 18L14 7.500l2.500 2.500L6 20.500zM11.500 10l2.500 2.500M19 3v4M17 5h4M7 4v3M5.500 5.500h3M19.500 14v3M18 15.500h3', doc: 'M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6', data: 'M12 4c4.400 0 7 1.200 7 2.800S16.400 9.600 12 9.600 5 8.400 5 6.800 7.600 4 12 4zM5 6.800v10.400C5 18.800 7.600 20 12 20s7-1.200 7-2.800V6.800M5 12c0 1.600 2.600 2.800 7 2.800s7-1.200 7-2.800',
  shield: 'M12 3l7 3v5c0 5-3 8-7 10-4-2-7-5-7-10V6zM9 12l2 2 4-4', form: 'M4 4h16v16H4zM4 9h16M8 13h3M8 16.500h3M14 13h3', chart: 'M4 20V4M4 20h16M8 16v-4M12 16V8M16 16v-6',
  up: 'M12 19V5M6 11l6-6 6 6', down: 'M7 10l5 5 5-5', prev: 'M7 14l5-5 5 5', stop: 'M8 8h8v8H8z', get: 'M12 4v10M8 10l4 4 4-4M5 19h14', check: 'M5 13l4 4L19 7', warn: 'M12 4l9 16H3zM12 10v4M12 17v.5',
  info: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 11v5M12 8v.500', error: 'M12 3a9 9 0 100 18 9 9 0 000-18zM9 9l6 6M15 9l-6 6', copy: 'M9 9h11v11H9zM5 15H4V4h11v1', insert: 'M4 5h16M4 19h16M4 12h9M16 9l3 3-3 3',
  swap: 'M3 5h8v11H3zM13 5h8v11h-8zM8 20h8M14 18l2 2-2 2M10 18l-2 2 2 2', minimize: 'M6 13h12', maximize: 'M6 6h12v12H6z', restore: 'M9 9V5h10v10h-4M5 9h10v10H5z', eye: 'M2.500 12S6 5.500 12 5.500 21.500 12 21.500 12 18 18.500 12 18.500 2.500 12 2.500 12zM12 9.200a2.800 2.800 0 100 5.600 2.800 2.800 0 000-5.600z', clock: 'M12 3a9 9 0 100 18 9 9 0 000-18zM12 7v5l3.500 2', plug: 'M9 3v5M15 3v5M6 8h12v3a6 6 0 01-12 0zM12 17v4', table: 'M3 5h18v14H3zM3 10h18M3 14.500h18M9 5v14', lock: 'M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 017 0v3', unlock: 'M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 016.800-1.200', save: 'M4 4h13l3 3v13H4zM8 4v5h7V4M8 20v-6h8v6',
  // Значки функций: расширения, регулярные выражения, обёртка, вынос в метод, имя, выравнивание, данные в код, лёгкий режим.
  puzzle: 'M10 4.500a2 2 0 014 0V6h4v4h1.500a2 2 0 010 4H18v5H6v-4.500h1.500a2 2 0 000-4H6V6h4z', regex: 'M15.500 4v9M11.600 6.300l7.800 4.400M19.400 6.300l-7.800 4.400M5 16h3.500v3.500H5z', wrap: 'M8 4H5v16h3M16 4h3v16h-3M9.500 9.500h5M9.500 14.500h5', extract: 'M4 4h9v6H4zM11 15h9v5h-9zM7 10v7.500h4M9 15.500l2 2-2 2',
  rename: 'M4 7h9M4 17h9M4 7v10M17 4v16M14.500 4h5M14.500 20h5M20.500 7v10', align: 'M4 7h5M4 12h8M4 17h4M15 5v14M18 7h3M18 12h3M18 17h3', braces: 'M9 4H7.500A2.500 2.500 0 005 6.500V10l-2 2 2 2v3.500A2.500 2.500 0 007.500 20H9M15 4h1.500A2.500 2.500 0 0119 6.500V10l2 2-2 2v3.500a2.500 2.500 0 01-2.500 2.500H15', tools: 'M14.500 6.500a4 4 0 015-3.800l-2.500 2.500 1.800 1.800 2.500-2.500a4 4 0 01-5.300 4.800L8 17.300a2.200 2.200 0 11-3-3l8-8z', leaf: 'M5 19c0-9 5-14 15-14 0 10-5 15-13 14M5 21c1-5 4-8 9-10', skip: 'M5 6l7 6-7 6zM13 6l7 6-7 6z', list: 'M9 6h11M9 12h11M9 18h11M4.500 6h.01M4.500 12h.01M4.500 18h.01', user: 'M12 4a4 4 0 100 8 4 4 0 000-8zM4.500 20c.8-4 3.700-6 7.500-6s6.700 2 7.500 6', mail: 'M3 6h18v12H3zM3 7l9 7 9-7', filter: 'M4 5h16l-6 8v6l-4-2v-4z', group: 'M4 5h10v7H4zM10 12v6h10v-8h-6',
  bug: 'M9 7a3 3 0 016 0M7.5 9.500h9v5a4.500 4.500 0 01-9 0zM12 9.500V19M3.500 8.500L7.500 11M20.500 8.500L16.500 11M3 14.500h4.500M16.500 14.500H21M4.500 20l3.500-3M19.500 20L16 17', pause: 'M8 5v14M16 5v14', over: 'M4 13a8 8 0 0114.500-4.500M19 4v5h-5M12 17v.500M12 20v.01', into: 'M12 3v10M8 9.500l4 4 4-4M12 19v.500', out: 'M12 14V4M8 7.500l4-4 4 4M12 19v.500',
  undo: 'M9 8H15a4.500 4.500 0 010 9H8M12 4L8 8l4 4', folder: 'M3 6h6l2 2h10v11H3z', open: 'M14 4h6v6M20 4l-9 9M18 14v6H4V6h6', format: 'M4 6h16M8 10h12M8 14h12M4 18h16', window: 'M4 5h16v14H4zM4 9h16', file: 'M6 3h8l4 4v14H6zM14 3v4h4', dots: 'M4.200 12a1.300 1.300 0 102.600 0 1.300 1.300 0 10-2.600 0zM10.700 12a1.300 1.300 0 102.600 0 1.300 1.300 0 10-2.600 0zM17.200 12a1.300 1.300 0 102.600 0 1.300 1.300 0 10-2.600 0z',
};
const NS = 'http://www.w3.org/2000/svg';
function icon(name, size = 18) {
  const s = document.createElementNS(NS, 'svg'), p = document.createElementNS(NS, 'path');
  s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('width', size); s.setAttribute('height', size); s.setAttribute('aria-hidden', 'true');
  s.classList.add('icon'); p.setAttribute('d', PATHS[name]); s.append(p);
  return s;
}
// Знак ИИшницы: белок, желток, строки кода и каретка. Рисунок тот же, что в installer/icon.py.
const EGG = 'M12 14C15.0 11.3 20.2 8.5 24 8C27.8 7.5 31.3 11.2 35 11C38.7 10.8 42.5 6.3 46 7C49.5 7.7 54.7 11.8 56 15C57.3 18.2 53.7 22.2 54 26C54.3 29.8 58.2 33.7 58 38C57.8 42.3 56.0 49.5 53 52C50.0 54.5 44.0 52.2 40 53C36.0 53.8 32.7 57.2 29 57C25.3 56.8 21.5 54.0 18 52C14.5 50.0 9.2 48.2 8 45C6.8 41.8 11.3 36.5 11 33C10.7 29.5 5.8 27.2 6 24C6.2 20.8 9.0 16.7 12 14z';
function logo(size) {
  const s = document.createElementNS(NS, 'svg');
  for (const [k, v] of Object.entries({ viewBox: '0 0 64 64', width: size, height: size, 'aria-hidden': 'true', class: 'logo' })) s.setAttribute(k, v);
  const add = (tag, attrs, to = s) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); to.append(e); return e; };
  add('rect', { width: 64, height: 64, rx: 15, class: 'tile' });
  add('path', { d: 'M28 28L55 55', class: 'grip' });
  add('circle', { cx: 28, cy: 28, r: 24.5, fill: '#34312c' });
  add('circle', { cx: 28, cy: 28, r: 21, fill: '#211f1c' });
  const egg = add('g', { transform: 'translate(8.2 8.2) scale(.62)' });
  add('path', { d: EGG, fill: '#fffdf6' }, egg);
  add('circle', { cx: 40, cy: 39, r: 13, fill: '#ff961a', class: 'yolk' }, egg);
  add('circle', { cx: 35.8, cy: 34.4, r: 3.2, fill: '#ffd9a0' }, egg);
  for (const [x, y, width, height] of [[14, 17, 21, 7], [14, 30, 10, 7]]) add('rect', { x, y, width, height, rx: 1.7, class: 'line' }, egg);
  return s;
}
// Та же яичница на сковородке, вид сверху: для первого экрана.
const STEAM = ['M54 24c-5-6 5-10 0-17', 'M74 20c-5-6 5-10 0-17', 'M94 24c-5-6 5-10 0-17'];
function pan(width) {
  const s = document.createElementNS(NS, 'svg');
  for (const [k, v] of Object.entries({ viewBox: '0 0 220 150', width, 'aria-hidden': 'true', class: 'logo pan' })) s.setAttribute(k, v);
  const add = (tag, attrs, to = s) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(attrs)) e.setAttribute(k, v); to.append(e); return e; };
  add('rect', { x: 124, y: 78, width: 90, height: 17, rx: 8.5, class: 'handle' });
  add('circle', { cx: 204, cy: 86.5, r: 3.4, class: 'eye' });
  add('circle', { cx: 74, cy: 86, r: 61, class: 'rim' });
  add('circle', { cx: 74, cy: 86, r: 54, class: 'base' });
  const egg = add('g', { transform: 'translate(30 42) scale(1.38)' });
  add('path', { d: EGG, transform: 'translate(0 1.8)', fill: '#d9a900' }, egg);
  add('path', { d: EGG, fill: '#fffdf6' }, egg);
  add('circle', { cx: 41, cy: 39, r: 11, fill: '#ff9a1f' }, egg);
  add('circle', { cx: 37.5, cy: 35, r: 2.6, fill: '#ffd9a0' }, egg);
  for (const [x, y, width, height, c] of [[15, 17, 20, 5, 'line'], [15, 27, 11, 5, 'line'], [15, 37, 9, 5, 'line'], [41, 13, 4, 13, 'caret']]) add('rect', { x, y, width, height, rx: 1.6, class: c }, egg);
  for (const d of STEAM) add('path', { d, class: 'steam' });
  return s;
}
// Элемент: el('button.primary', {onclick}, 'текст', узел)
function el(spec, props, ...kids) {
  const [tag, ...cls] = spec.split('.'), e = document.createElement(tag || 'div');
  if (cls.length) e.className = cls.join(' ');
  for (const [k, v] of Object.entries(props || {})) {
    if (k in e && (typeof v !== 'string' || k === 'value' && tag === 'textarea')) e[k] = v; else if (k === 'text') e.textContent = v; else e.setAttribute(k, v);
  }
  if (tag === 'button') e.type = props?.type || 'button';
  e.append(...kids.filter(k => k !== null && k !== undefined && k !== false));
  return e;
}
// Заменить содержимое, только если оно изменилось: иначе пропадёт щелчок по кнопке, которую перерисовали под мышью.
function swap(box, ...kids) {
  const sig = kids.map(k => typeof k === 'string' ? k : k.outerHTML).join('\n');
  if (box.sig === sig) return;
  box.sig = sig;
  box.replaceChildren(...kids);
}
// Развернуть нижнюю панель на всю вкладку и вернуть обратно. Esc тоже возвращает.
const sizeBtn = (on, f) => el('button.tool' + (on ? '.on' : ''), { title: on ? 'Вернуть обычный размер (Esc)' : 'Развернуть на всю вкладку', 'aria-label': on ? 'Вернуть обычный размер' : 'Развернуть на всю вкладку', 'aria-pressed': String(on), 'data-size': '', onclick: f }, icon(on ? 'shrink' : 'expand2', 16));
addEventListener('keydown', e => { if (e.key !== 'Escape' || e.defaultPrevented || document.querySelector(':popover-open, dialog[open], #palette:not([hidden])')) return; const b = [...document.querySelectorAll('.whole [data-size]')].find(x => x.checkVisibility()); if (b) { e.preventDefault(); b.click(); } });
// Верхняя кромка нижней панели: тянется мышью или стрелками до самого верха, двойной щелчок возвращает размер.
function lift(panel, key) {
  const bar = el('div.lift', { role: 'separator', tabindex: '0', 'aria-orientation': 'horizontal', 'aria-label': 'Высота нижней панели', title: 'Потяните вверх или вниз. Двойной щелчок вернёт размер' });
  const above = panel.previousElementSibling, room = () => above.offsetHeight + panel.offsetHeight;
  const set = share => {
    panel.classList.toggle('lifted', share > 0);
    above.classList.toggle('pressed', share > 0);
    panel.style.setProperty('--grow', share * 100);
    above.style.setProperty('--grow', Math.max(1, 100 - share * 100));
    share ? localStorage.setItem(key, share) : localStorage.removeItem(key);
  };
  const to = px => set(Math.max(0.1, Math.min(1, px / room())));
  panel.prepend(bar);
  bar.onpointerdown = e => { bar.setPointerCapture(e.pointerId); e.preventDefault(); };
  bar.onpointermove = e => { if (bar.hasPointerCapture(e.pointerId)) to(panel.getBoundingClientRect().bottom - e.clientY); };
  bar.ondblclick = () => set(0);
  bar.onkeydown = e => { const d = { ArrowUp: 40, ArrowDown: -40 }[e.key]; if (d) { e.preventDefault(); to(panel.offsetHeight + d); } };
  set(+localStorage.getItem(key) || 0);
  return () => set(0);
}
