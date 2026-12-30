// Новые темы: код и окно читаются на своём фоне. Запуск: node tests/themes.js
'use strict';
const assert = require('node:assert/strict'), fs = require('node:fs'), path = require('node:path'), vm = require('node:vm');
const box = vm.createContext({});
vm.runInContext(fs.readFileSync(path.join(__dirname, '../assets/editor/themes.js'), 'utf8') + ';globalThis.T = { THEMES, FULL, LIGHT, contrast, windowOf };', box);
const { THEMES, FULL, LIGHT, contrast, windowOf } = box.T;
for (const id of Object.keys(FULL)) {
  const [name, bg, ...words] = THEMES[id];
  words.forEach((c, i) => assert.ok(contrast(c, bg) >= (i === 2 ? 3.9 : 4.5), `${name}: ${c} на ${bg}`));
}
for (const id of Object.keys(THEMES)) {
  const v = windowOf(id), least = (a, b, n) => assert.ok(contrast(v[a], v[b]) >= n, `${THEMES[id][0]}: ${a} на ${b}, ${contrast(v[a], v[b]).toFixed(2)}`);
  Object.values(v).forEach(c => assert.match(c, /^[0-9a-f]{6}([0-9a-f]{2})?$/));
  least('ink', 'raised', 6.9); least('muted', 'raised', 4.5); least('ink', 'surface', 6.9); least('onaccent', 'accent', 4.5); least('bad', 'pane', 4.5);
}
assert.ok(LIGHT.every(id => THEMES[id]));
console.log('темы: всё верно');
