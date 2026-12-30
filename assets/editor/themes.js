// Темы оформления редактора кода. Для светлой и тёмной панели тема запоминается отдельно.
'use strict';
// Название, фон, текст, слова языка, комментарий, строка, число, директива, имя, знаки.
const THEMES = {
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
const LIGHT = ['light', 'vs', 'github', 'one', 'solar', 'gruv', 'hcl'];
const mix = (a, b, k) => [0, 2, 4].map(i => Math.round(parseInt(a.slice(i, i + 2), 16) * (1 - k) + parseInt(b.slice(i, i + 2), 16) * k).toString(16).padStart(2, '0')).join('');
// Яркость и контраст по WCAG. Цвет, который плохо виден на фоне, подтягиваем к цвету текста.
const light1 = h => [0, 2, 4].map(i => parseInt(h.slice(i, i + 2), 16) / 255).map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4).reduce((s, v, i) => s + v * [.2126, .7152, .0722][i], 0);
const contrast = (a, b) => { const [x, y] = [light1(a), light1(b)]; return (Math.max(x, y) + .05) / (Math.min(x, y) + .05); };
function legible(color, back, text, least = 4.6) {
  const end = contrast(text, back) >= least ? text : light1(back) > .18 ? '000000' : 'ffffff';
  for (let k = 0; k < 1; k += .1) { const c = mix(color, end, k); if (contrast(c, back) >= least) return c; }
  return end;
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
  function paint(id) {
    const [, bg, fg, k, c, s, , d, n] = THEMES[id], light = LIGHT.includes(id);
    // Правки, старый текст и списки рядом с кодом берут цвета той же темы.
    const vars = { pane: bg, ink: fg, muted: mix(bg, fg, .62), raised: mix(bg, fg, .09), hover: mix(bg, fg, .17), line: mix(bg, fg, .15), add: mix(bg, light ? '2fae5c' : '3fae68', light ? .17 : .24), del: mix(bg, 'e5534b', light ? .15 : .25), k, c, s, d, n };
    document.querySelectorAll('.themed').forEach(e => Object.entries(vars).forEach(([v, x]) => e.style.setProperty('--' + v, '#' + x)));
    monaco?.editor.setTheme('ai1c-' + id);
  }
  return {
    setup(m) {
      monaco = m;
      for (const [id, [, bg, fg, keyword, comment, string, number, directive, identifier, delimiter, base]] of Object.entries(THEMES)) {
        const light = LIGHT.includes(id), c = (k, to = fg) => '#' + mix(bg, to, k);
        const colors = { 'editor.background': '#' + bg, 'editor.foreground': '#' + fg, 'editorLineNumber.foreground': c(.42), 'editorLineNumber.activeForeground': c(.85), 'editor.lineHighlightBackground': c(.045), 'editor.lineHighlightBorder': '#00000000', 'editorStickyScroll.background': c(.03), 'editorStickyScrollHover.background': c(.08),
          'editorCursor.foreground': '#' + fg, ...popups(id), 'editorGhostText.foreground': c(.5), 'editorIndentGuide.background1': c(.12), 'editorCodeLens.foreground': c(.55),
          'editorIndentGuide.activeBackground1': c(.34), 'editorGutter.background': '#' + bg, 'editorGutter.foldingControlForeground': c(.5), 'editor.foldBackground': c(.06), 'editorBracketMatch.background': c(.16), 'editorBracketMatch.border': '#00000000', 'editor.wordHighlightBackground': c(.12), 'editor.wordHighlightStrongBackground': c(.18), 'editorOverviewRuler.border': '#00000000',
          'minimap.background': c(.02), 'minimapSlider.background': c(.5) + '22', 'minimapSlider.hoverBackground': c(.5) + '3a', 'minimapSlider.activeBackground': c(.5) + '4a', 'scrollbar.shadow': '#00000000', 'scrollbarSlider.background': c(.5) + '3a', 'scrollbarSlider.hoverBackground': c(.5) + '66', 'scrollbarSlider.activeBackground': c(.5) + '88' };
        if (!base) colors['editor.selectionBackground'] = '#' + mix(bg, light ? '3b82f6' : '5b9bf0', light ? .24 : .36);
        monaco.editor.defineTheme('ai1c-' + id, { base: base || (light ? 'vs' : 'vs-dark'), inherit: true, colors,
          rules: Object.entries({ keyword, comment, string, number, directive, identifier, delimiter }).map(([token, foreground]) => ({ token, foreground })) });
      }
      paint(chosen());
    },
    follow(d) { dark = d; paint(chosen()); },
    menu(btn) {
      const row = id => {
        const [name, bg, fg, k, c, , , d, n] = THEMES[id], dot = x => el('i', { style: `background:#${x}` });
        return [el('span.swatch', { style: `background:#${bg};--b:#${mix(bg, fg, .25)}`, 'aria-hidden': 'true' }, dot(k), dot(n), dot(c), dot(d)), name, '', () => { localStorage.setItem(key(), id); paint(id); }, id === chosen(), () => paint(id)];
      };
      openMenu(btn, ['Светлые темы', ...LIGHT.map(row), 'Тёмные темы', ...Object.keys(THEMES).filter(t => !LIGHT.includes(t)).map(row)], () => paint(chosen()));
    },
  };
})();
