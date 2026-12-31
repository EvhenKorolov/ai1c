// Темы редактора кода и всего окна. Для светлой и тёмной панели тема запоминается отдельно.
'use strict';
// Название, фон, текст, слова языка, комментарий, строка, число, директива, имя, знаки.
const THEMES = {
  kitchen: ['ИИшница', 'fffdf6', '2f2a22', 'b4381c', '7d766a', '4d7a1f', '9a5b00', '8a4fb0', '1d5fa8', '6d6558'],
  latte: ['Капучино', 'eff1f5', '4c4f69', '8839ef', '7c7f93', '2f8a20', 'c2410c', 'b45f06', '1e66f5', '6c6f85'],
  dawn: ['Розовый рассвет', 'faf4ed', '4f4970', 'b0446a', '8a8399', 'a05a00', 'b4553f', '7c6499', '286983', '797593'],
  paper: ['Бумага', 'f7f6f2', '37352f', '9f2f2d', '84817a', '346538', '8a5a00', '6b4aa0', '1f5f8b', '6f6c65'],
  ice: ['Лёд', 'f6fafe', '24364b', '0b63ce', '738296', '0f7f6d', 'b3420c', '7a3fc0', '15507f', '5a6b80'],
  sakura: ['Сакура', 'fff5f7', '4a3640', 'c2255c', '9a7f89', '2b7a5b', 'b5530a', '8a3ffc', '3b5bdb', '7a616b'],
  mint: ['Мята', 'f2fbf6', '1f3b33', '0b7a5c', '6f8f84', '8a5a00', 'b23b6b', '6a45c2', '1565a8', '557067'],
  lavender: ['Лаванда', 'f8f6ff', '352f4d', '6b3fd4', '857da6', '2f7d4f', 'b4490f', 'b0307e', '2a62c4', '6a6288'],
  dunes: ['Дюны', 'fbf3e4', '47382a', 'b5521b', '8f7f69', '567118', 'a3345c', '7b4fb0', '1f6f82', '7d6b55'],
  kitchend: ['ИИшница ночью', '1d1a17', 'f3ebdd', 'ffc83d', '978c7e', 'a9cf86', 'f5a462', 'ff8f73', '9ecbea', 'b9ad9c'],
  mocha: ['Мокко', '1e1e2e', 'cdd6f4', 'cba6f7', '7f849c', 'a6e3a1', 'fab387', 'f9e2af', '89b4fa', '9399b2'],
  pine: ['Розовая сосна', '191724', 'e0def4', 'eb8fa9', '8782a5', 'f6c177', 'ebbcba', 'c4a7e7', '9ccfd8', '908caa'],
  kanagawa: ['Канагава', '1f1f28', 'dcd7ba', 'b49ad8', '8a887a', '98bb6c', 'd68aa6', 'e6c384', '8fb0ea', '9cabca'],
  forest: ['Лес', '2b3339', 'd8ccb0', 'e68183', '8f9c93', 'a9c47f', 'd9a0be', 'ddbd7f', '83c0b8', 'a1aea4'],
  mirage: ['Мираж', '1f2430', 'cfcdc5', 'ffae66', '808a99', 'c6ee85', 'd8b9ff', 'ffd580', '78d0f5', 'a8b0ba'],
  graphite: ['Графит', '16181d', 'e4e7ec', '6ea8fe', '828a97', '7fd1a5', 'e8b26a', 'd59bf6', 'b9cdf2', '9aa3b2'],
  neon: ['Неон', '0f1020', 'e8e9ff', 'ff6ac1', '7d80a8', '5af0b0', 'ffb454', 'b79cff', '6fd3ff', 'a0a4d0'],
  synth: ['Синтвейв', '241b2f', 'f4eeff', 'ff7edb', '8a7fa8', 'ffb067', 'f97e72', '72f1b8', '5cf0ee', 'b6a6d8'],
  matrix: ['Матрица', '050d07', 'b9f5c4', '3dff7a', '4f8f60', 'b6ff5c', '8effd0', 'e4ff70', '7dffa8', '5fc47a'],
  amberd: ['Янтарный терминал', '140d04', 'ffd9a0', 'ffb000', '967548', 'ffe08a', 'ff8c42', 'ff6f3c', 'ffc766', 'c99a5a'],
  ocean: ['Глубина', '071a2b', 'cfe6f5', '4fc3f7', '6488a3', '7fe0c3', 'ffb38a', 'c3a6ff', '8ad4ff', '8fb0c7'],
  sunset: ['Закат', '2a1726', 'ffe3d3', 'ff8a5c', 'a3808f', 'ffd166', 'ff6b9a', 'c9a0ff', 'ffb3a7', 'cfa3a8'],
  aurora: ['Северное сияние', '0f1b24', 'd7ecec', '64e3b0', '6f8e9b', 'b5e48c', 'f2a65a', 'c792ea', '7cc6fe', '9ab8c2'],
  space: ['Космос', '0b0d1f', 'dfe3ff', '9d8cff', '757ba8', '8be9c9', 'ffb86b', 'ff7ac6', '7fb2ff', 'a3a9d6'],
  velvet: ['Чёрный бархат', '000000', 'e6e6e6', '82aaff', '7d7d7d', 'c3e88d', 'f78c6c', 'c792ea', '89ddff', 'a6a6a6'],
  festive: ['Новогодняя', '10241c', 'f4efe0', 'ff7b7b', '82998c', 'ffd479', 'ffb1a0', 'ffe08a', '9fe0b4', 'b7c9bb'],
  espresso: ['Эспрессо', '211814', 'eadccf', 'e0a070', '96806f', 'b9c98a', 'e08f7a', 'd7b98e', '9fc3c9', 'b8a394'],
  blueprint: ['Чертёж', '0d2b52', 'e3efff', 'ffd866', '8aa7cf', 'a8e6ff', 'ffab91', 'c5b3ff', '9fd0ff', 'a9c3e6'],
  light: ['Конфигуратор', 'ffffff', '1f201d', 'c80000', '007a00', '33342f', '33342f', '8a4b00', '0000c0', 'c80000'],
  vs: ['Visual Studio', 'ffffff', '1b1b1b', '0000ff', '008000', 'a31515', '098658', '7a3e9d', '001080', '3b3b3b'],
  github: ['GitHub', 'ffffff', '1f2328', 'cf222e', '6e7781', '0a3069', '0550ae', '8250df', '1f2328', '57606a'],
  one: ['One Light', 'fafafa', '383a42', 'a626a4', '85868c', '3f8a3e', '986801', 'b07400', '3568d8', '383a42'],
  solar: ['Solarized', 'fdf6e3', '586e75', '6b7a00', '84908f', '1f7d76', 'c22d73', 'cb4b16', '1f74b0', '586e75'],
  gruv: ['Gruvbox', 'fbf1c7', '3c3836', '9d0006', '857465', '79740e', '8f3f71', 'af3a03', '076678', '504945'],
  hcl: ['Контрастная', 'ffffff', '000000', '8b0000', '005000', '3d2200', '3d2200', '4b0082', '00008b', '000000', 'hc-light'],
  dark: ['Конфигуратор', '1b1d20', 'ececea', 'e58fb8', '83a67c', 'd9c48f', 'd9c48f', 'e0a46c', '8fbfea', 'e58fb8'],
  vsd: ['Visual Studio', '1e1e1e', 'd4d4d4', '569cd6', '6a9955', 'ce9178', 'b5cea8', 'c586c0', '9cdcfe', 'd4d4d4'],
  githubd: ['GitHub', '0d1117', 'e6edf3', 'ff7b72', '8b949e', 'a5d6ff', '79c0ff', 'd2a8ff', 'e6edf3', '9ea7b3'],
  oned: ['One Dark', '282c34', 'abb2bf', 'c678dd', '858b96', '98c379', 'd19a66', 'e5c07b', '61afef', 'abb2bf'],
  monokai: ['Monokai', '272822', 'f8f8f2', 'f92672', '948f7a', 'e6db74', 'ae81ff', 'fd971f', 'f8f8f2', 'f8f8f2'],
  dracula: ['Dracula', '282a36', 'f8f8f2', 'ff79c6', '7f8fc4', 'f1fa8c', 'bd93f9', 'ffb86c', '8be9fd', 'f8f8f2'],
  nord: ['Nord', '2e3440', 'd8dee9', '81a1c1', '8390a8', 'a3be8c', 'b48ead', 'ebcb8b', '88c0d0', 'd8dee9'],
  tokyo: ['Tokyo Night', '1a1b26', 'c0caf5', 'bb9af7', '737da6', '9ece6a', 'ff9e64', 'e0af68', '7aa2f7', '89ddff'],
  solard: ['Solarized', '002b36', '93a1a1', '98aa00', '6c8088', '2aa198', 'e05597', 'e0632f', '3d9ade', '93a1a1'],
  gruvd: ['Gruvbox', '282828', 'ebdbb2', 'fb4934', '9d8e7e', 'b8bb26', 'd3869b', 'fe8019', '83a598', 'ebdbb2'],
  hcd: ['Контрастная', '000000', 'ffffff', 'ffd700', '7ee787', 'ffb27a', 'ffb27a', 'ff9bff', '8fd3ff', 'ffffff', 'hc-black'],
};
// Темы, которые красят и окно: цвет вызова метода, слова запроса в строке, цвет кнопок.
const FULL = { kitchen: ['8a5a00', 'b4381c', 'ffd43b'], latte: ['0b7285', '8839ef', 'a8c1ff'], dawn: ['2f7f86', 'b0446a', 'f3bfa8'], paper: ['7a4f00', '9f2f2d', 'e6d3a3'], ice: ['6a3fc0', '0b63ce', '8cc4ff'], kitchend: ['ffb08f', 'ffc83d', 'ffd43b'], mocha: ['94e2d5', 'cba6f7', 'cba6f7'], pine: ['ebbcba', 'eb8fa9', 'f6c177'], kanagawa: ['e6c384', 'b49ad8', 'e6c384'], forest: ['ddbd7f', 'e68183', 'a9c47f'], mirage: ['ffd580', 'ffae66', 'ffcc66'], graphite: ['8fdcff', '6ea8fe', '8ab8ff'], neon: ['7ff5ff', 'ff6ac1', 'ff8fd0'], sakura: ['a61e6b', 'c2255c', 'ffa8c0'], mint: ['006d77', '0b7a5c', '7fd8b4'], lavender: ['8a2f9e', '6b3fd4', 'c4b0ff'], dunes: ['8a5a00', 'b5521b', 'f2b872'], synth: ['fede5d', 'ff7edb', 'ff7edb'], matrix: ['c8ffb0', '3dff7a', '3dff7a'], amberd: ['ffe9b8', 'ffb000', 'ffb000'], ocean: ['5eead4', '4fc3f7', '4fc3f7'], sunset: ['ffd9a0', 'ff8a5c', 'ff9a6c'], aurora: ['a0f0ed', '64e3b0', '64e3b0'], space: ['c7b8ff', '9d8cff', '9d8cff'], velvet: ['ffcb6b', '82aaff', '82aaff'], festive: ['ffe9a8', 'ff7b7b', 'ffcf5a'], espresso: ['f0cfa0', 'e0a070', 'e0a070'], blueprint: ['ffe9a3', 'ffd866', 'ffd866'] };
const LIGHT = ['kitchen', 'latte', 'dawn', 'paper', 'ice', 'sakura', 'mint', 'lavender', 'dunes', 'light', 'vs', 'github', 'one', 'solar', 'gruv', 'hcl'];
const mix = (a, b, k) => [0, 2, 4].map(i => Math.round(parseInt(a.slice(i, i + 2), 16) * (1 - k) + parseInt(b.slice(i, i + 2), 16) * k).toString(16).padStart(2, '0')).join('');
// Яркость и контраст по WCAG. Цвет, который плохо виден на фоне, подтягиваем к цвету текста.
const light1 = h => [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16) / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0);
const contrast = (a, b) => { const [x, y] = [light1(a), light1(b)]; return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
function legible(color, back, text, least = 4.6) {
  const end = contrast(text, back) >= least ? text : light1(back) > .18 ? '000000' : 'ffffff';
  for (let k = 0; k < 1; k += .1) { const c = mix(color, end, k); if (contrast(c, back) >= least) return c; }
  return end;
}
// У новых тем слова кода читаются на своём фоне не хуже 4,6 к 1.
for (const id of Object.keys(FULL)) { const t = THEMES[id]; for (let i = 3; i < 10; i++) t[i] = legible(t[i], t[1], t[2], i === 4 ? 4 : 4.6); FULL[id][0] = legible(FULL[id][0], t[1], t[2]); FULL[id][1] = legible(FULL[id][1], t[1], t[2]); }
// Цвета всего окна из темы редактора.
function windowOf(id) {
  const [, bg, fg, k, c, s, , d, n] = THEMES[id], light = LIGHT.includes(id), to = (x, z) => mix(bg, x, z);
  const accent = FULL[id]?.[2] || (light ? mix(k, 'ffffff', .55) : k), raised = to(fg, light ? .085 : .1), hover = to(fg, light ? .15 : .17), good = light ? '1f7a3c' : '83d398', bad = light ? 'b3261e' : 'ff9d93', warn = light ? '8a5a00' : 'f0bd57', info = light ? '2f62a8' : '8db9f2';
  return { bg: light ? to(fg, .045) : mix(bg, '000000', .22), pane: bg, surface: light ? mix(bg, 'ffffff', .65) : to(fg, .05), raised, hover, line: to(fg, .15), ink: legible(fg, raised, fg, 7), muted: legible(to(fg, .62), raised, fg, 4.6), add: to(light ? '2fae5c' : '3fae68', light ? .17 : .24), del: to('e5534b', light ? .15 : .25),
    ok: legible(good, raised, fg), bad: legible(bad, raised, fg), badbg: to('e5534b', light ? .1 : .18), warn: legible(warn, raised, fg), info: legible(info, raised, fg), accent, accent2: mix(accent, light ? '000000' : bg, .08), onaccent: [mix(accent, '000000', .84), 'ffffff', '000000'].reduce((a, b) => contrast(a, accent) >= 4.6 || contrast(a, accent) >= contrast(b, accent) ? a : b), edge: light ? legible(mix(accent, '000000', .25), bg, fg, 3) : accent, glow: accent + '3a', k, c, s, d, n };
}
// Списки подсказок, всплывающие окна и меню редактора: всё читается в любой теме.
function popups(id) {
  const [, bg, fg, k, , s, , d, n] = THEMES[id], back = mix(bg, fg, .05), on = mix(bg, fg, .2), over = mix(bg, fg, .11), h = x => '#' + x;
  const text = legible(fg, back, fg, 7), chosen = legible(fg, on, fg, 7), hit = legible(n === fg ? k : n, over, fg), hitOn = legible(n === fg ? k : n, on, fg);
  const icons = { method: d, function: d, class: s, module: s, field: n, property: n, variable: k, keyword: k, enumeratorMember: s, snippet: fg, text: fg };
  return {
    'editorSuggestWidget.background': h(back), 'editorSuggestWidget.border': h(mix(bg, fg, .3)), 'editorSuggestWidget.foreground': h(text), 'editorSuggestWidget.highlightForeground': h(hit), 'editorSuggestWidget.focusHighlightForeground': h(hitOn),
    'editorSuggestWidget.selectedBackground': h(on), 'editorSuggestWidget.selectedForeground': h(chosen), 'editorSuggestWidget.selectedIconForeground': h(chosen), 'editorSuggestWidgetStatus.foreground': h(text),
    'list.hoverBackground': h(over), 'list.hoverForeground': h(text), 'list.focusBackground': h(on), 'list.focusForeground': h(chosen), 'list.activeSelectionBackground': h(on), 'list.activeSelectionForeground': h(chosen), 'list.inactiveSelectionBackground': h(over), 'list.highlightForeground': h(hit), 'list.focusHighlightForeground': h(hitOn),
    'editorHoverWidget.background': h(back), 'editorHoverWidget.foreground': h(text), 'editorHoverWidget.border': h(mix(bg, fg, .3)), 'editorHoverWidget.highlightForeground': h(hit), 'textCodeBlock.background': h(over), 'textLink.foreground': h(hit), 'textLink.activeForeground': h(hit),
    'editorWidget.background': h(back), 'editorWidget.foreground': h(text), 'editorWidget.border': h(mix(bg, fg, .3)), 'foreground': h(text), 'descriptionForeground': h(legible(mix(back, fg, .7), back, fg)), 'widget.shadow': '#00000055',
    'quickInput.background': h(back), 'quickInput.foreground': h(text), 'quickInputList.focusBackground': h(on), 'quickInputList.focusForeground': h(chosen), 'quickInputList.focusIconForeground': h(chosen), 'pickerGroup.foreground': h(hit), 'input.background': h(bg), 'input.foreground': h(legible(fg, bg, fg, 7)), 'input.placeholderForeground': h(legible(mix(bg, fg, .6), bg, fg)), 'input.border': h(mix(bg, fg, .3)),
    'menu.background': h(back), 'menu.foreground': h(text), 'menu.selectionBackground': h(on), 'menu.selectionForeground': h(chosen), 'menu.separatorBackground': h(mix(bg, fg, .2)), 'menu.border': h(mix(bg, fg, .3)),
    ...Object.fromEntries(Object.entries(icons).map(([t, c]) => [`symbolIcon.${t}Foreground`, h(legible(c, back, fg, 3.2))])),
  };
}

const Theme = (() => {
  let monaco = null, dark = false;
  const key = () => dark ? 'theme-dark' : 'theme-light';
  const chosen = () => { const t = localStorage.getItem(key()); return THEMES[t] ? t : dark ? 'dark' : 'light'; };
  // Красит ли тема всё окно. Новые темы красят, пока человек не решил иначе.
  const whole = id => (localStorage.getItem('whole') ?? (FULL[id] ? '1' : '0')) === '1' && LIGHT.includes(id) !== dark;
  let sent = '';
  function dress(id) {
    const vars = whole(id) ? windowOf(id) : null, own = document.body.style, mine = S.accent && S.accent !== 'yellow';
    for (const v of ['bg', 'pane', 'surface', 'raised', 'hover', 'line', 'ink', 'muted', 'add', 'del', 'ok', 'bad', 'badbg', 'warn', 'info', 'k', 'c', 's', 'd', 'n', 'accent', 'accent2', 'onaccent', 'edge', 'glow']) {
      if (vars && !(mine && ['accent', 'accent2', 'onaccent', 'edge', 'glow'].includes(v))) own.setProperty('--' + v, '#' + vars[v]); else own.removeProperty('--' + v);
    }
    const sig = JSON.stringify([vars, dark]);
    if (sig !== sent) { sent = sig; send({ type: 'skin', v: vars, dark }); }
  }
  function paint(id) {
    dress(id);
    const [, bg, fg, k, c, s, , d, n] = THEMES[id], light = LIGHT.includes(id);
    // Правки, старый текст и списки рядом с кодом берут цвета той же темы.
    const vars = { pane: bg, ink: fg, muted: mix(bg, fg, .62), raised: mix(bg, fg, .09), hover: mix(bg, fg, .17), line: mix(bg, fg, .15), add: mix(bg, light ? '2fae5c' : '3fae68', light ? .17 : .24), del: mix(bg, 'e5534b', light ? .15 : .25), k, c, s, d, n };
    document.querySelectorAll('.themed').forEach(e => Object.entries(vars).forEach(([v, x]) => e.style.setProperty('--' + v, '#' + x)));
    monaco?.editor.setTheme('ai1c-' + id);
  }
  function take(id) {
    // Тема другой яркости, которая красит окно, переключает и само окно.
    const light = LIGHT.includes(id), full = (localStorage.getItem('whole') ?? (FULL[id] ? '1' : '0')) === '1';
    if (full && light === dark) { localStorage.setItem(light ? 'theme-light' : 'theme-dark', id); return send({ type: 'theme' }); }
    localStorage.setItem(key(), id);
    paint(id);
  }
  return {
    take,
    setup(m) {
      monaco = m;
      for (const [id, [, bg, fg, keyword, comment, string, number, directive, identifier, delimiter, base]] of Object.entries(THEMES)) {
        const light = LIGHT.includes(id), [call, query] = FULL[id] || [identifier, ['light', 'dark'].includes(id) || base ? string : keyword], c = (k, to = fg) => '#' + mix(bg, to, k);
        const colors = { 'editor.background': '#' + bg, 'editor.foreground': '#' + fg, 'editorLineNumber.foreground': c(.42), 'editorLineNumber.activeForeground': c(.85), 'editor.lineHighlightBackground': c(.045), 'editor.lineHighlightBorder': '#00000000', 'editorStickyScroll.background': c(.03), 'editorStickyScrollHover.background': c(.08),
          'editorCursor.foreground': '#' + fg, ...popups(id), 'editorGhostText.foreground': c(.5), 'editorIndentGuide.background1': c(.12), 'editorCodeLens.foreground': c(.55),
          'editorIndentGuide.activeBackground1': c(.34), 'editorGutter.background': '#' + bg, 'editorGutter.foldingControlForeground': c(.5), 'editor.foldBackground': c(.06), 'editorBracketMatch.background': c(.16), 'editorBracketMatch.border': '#00000000', 'editor.wordHighlightBackground': c(.12), 'editor.wordHighlightStrongBackground': c(.18), 'editorOverviewRuler.border': '#00000000',
          'minimap.background': c(.02), 'minimapSlider.background': c(.5) + '22', 'minimapSlider.hoverBackground': c(.5) + '3a', 'minimapSlider.activeBackground': c(.5) + '4a', 'scrollbar.shadow': '#00000000', 'scrollbarSlider.background': c(.5) + '3a', 'scrollbarSlider.hoverBackground': c(.5) + '66', 'scrollbarSlider.activeBackground': c(.5) + '88' };
        if (!base) colors['editor.selectionBackground'] = '#' + mix(bg, light ? '3b82f6' : '5b9bf0', light ? .24 : .36);
        monaco.editor.defineTheme('ai1c-' + id, { base: base || (light ? 'vs' : 'vs-dark'), inherit: true, colors,
          rules: Object.entries({ keyword, comment, string, number, directive, identifier, delimiter, call, 'string.query': query, 'string.param': directive }).map(([token, foreground]) => ({ token, foreground })) });
      }
      paint(chosen());
    },
    follow(d) { dark = d; paint(chosen()); },
    menu(btn) {
      const row = id => {
        const [name, bg, fg, k, c, , , d, n] = THEMES[id], dot = x => el('i', { style: `background:#${x}` });
        return [el('span.swatch', { style: `background:#${bg};--b:#${mix(bg, fg, .25)}`, 'aria-hidden': 'true' }, dot(k), dot(n), dot(c), dot(d)), name, '', () => take(id), id === chosen(), () => paint(id)];
      };
      const on = whole(chosen());
      openMenu(btn, [['palette', on ? 'Красить только редактор' : 'Красить всё окно', on ? 'Окно вернётся к обычным цветам' : 'Окно возьмёт цвета выбранной темы', () => { localStorage.setItem('whole', on ? '0' : '1'); paint(chosen()); }, false, () => paint(chosen())], 'Светлые темы', ...LIGHT.map(row), 'Тёмные темы', ...Object.keys(THEMES).filter(t => !LIGHT.includes(t)).map(row)], () => paint(chosen()));
    },
  };
})();
