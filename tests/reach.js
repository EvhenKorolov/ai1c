// node tests/reach.js: где переменная меняется и поля своих шаблонов.
const fs = require('fs'), vm = require('vm'), assert = require('assert'), path = require('path');
const dir = path.join(__dirname, '../assets/editor'), ctx = vm.createContext({ console, localStorage: { getItem: () => null, setItem() {} }, call: () => Promise.resolve([]), S: {} });
const read = f => fs.readFileSync(path.join(dir, f), 'utf8');
vm.runInContext(['bsl.js', 'blocks.js', 'craft.js', 'reach.js'].map(read).join('\n') + '\nthis.Hints = Hints; this.Own = Own;', ctx);
const { Hints, Own } = ctx;
const code = `Перем Общая;
Процедура А(Товар, Знач Цена)
	Сумма = Цена * 2; // Сумма
	Если Сумма = 5 Тогда Сумма = 6; КонецЕсли;
	Товар.Сумма = Сумма;
	Общая = "Сумма";
КонецПроцедуры
Процедура Б()
	Сумма = 1;
	Сообщить(Общая);
КонецПроцедуры`.split('\n');
const at = (l, c) => JSON.stringify(Hints.places(code, l, c).map(p => [p.line, p.col, p.write]));
assert.strictEqual(at(2, 2), '[[2,1,true],[3,6,false],[3,22,true],[4,15,false]]');
assert.strictEqual(at(1, 24), '[[1,24,true],[2,9,false]]');
assert.strictEqual(at(9, 11), '[[0,6,true],[5,1,true],[9,10,false]]');
assert.strictEqual(at(9, 2), '[]');
assert.strictEqual(Own.snippet('Запрос.УстановитьПараметр("<?"Имя">", <?"Значение", Тип>);\n$1 }<?>'), 'Запрос.УстановитьПараметр("${1:Имя}", ${2:Значение});\n\\$1 \\}$0');
assert.strictEqual(Own.snippet('<?> и <?>'), '$0 и ${1}');
console.log('ok');
