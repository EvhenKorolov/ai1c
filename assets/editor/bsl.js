// Встроенный язык 1С для Monaco: подсветка, сворачивание, подсказки имён.
'use strict';
const BSL = {
  words: ('если тогда иначеесли иначе конецесли для каждого из по цикл конеццикла пока процедура функция конецпроцедуры конецфункции ' +
    'перем возврат попытка исключение конецпопытки вызватьисключение новый экспорт знач и или не прервать продолжить асинх ждать выполнить ' +
    'добавитьобработчик удалитьобработчик перейти if then elsif else endif for each in to do enddo while procedure function endprocedure endfunction ' +
    'var return try except endtry raise new export val and or not break continue async await execute goto').split(' '),
  values: 'истина ложь неопределено null true false undefined'.split(' '),
  show: ('Если Тогда ИначеЕсли Иначе КонецЕсли Для Каждого Из По Цикл КонецЦикла Пока Процедура Функция КонецПроцедуры КонецФункции ' +
    'Перем Возврат Попытка Исключение КонецПопытки ВызватьИсключение Новый Экспорт Знач Прервать Продолжить Истина Ложь Неопределено').split(' '),
};
const BSLWORDS = BSL.words.concat(BSL.values).join('|');

function setupBsl(monaco, names) {
  monaco.languages.register({ id: 'bsl' });
  monaco.languages.setMonarchTokensProvider('bsl', {
    ignoreCase: true,
    keywords: BSL.words,
    values: BSL.values,
    asks: 'выбрать различные первые разрешенные поместить индексировать для изменения из левое правое полное внутреннее внешнее соединение по где сгруппировать имеющие упорядочить автоупорядочивание итоги общие объединить все как и или не в иерархии между подобно спецсимвол есть null истина ложь неопределено выбор когда тогда иначе конец выразить ссылка возр убыв уничтожить добавить количество сумма минимум максимум среднее естьnull значение датавремя представление select distinct top allowed into index from left right full inner outer join on where group by having order totals union all as and or not in between like is true false undefined case when then else end cast refs asc desc drop count sum min max avg isnull value'.split(' '),
    tokenizer: {
      root: [
        [/\/\/.*$/, 'comment'],
        [/^\s*#.*$/, 'directive'],
        [/&[a-zа-яё]+/, 'directive'],
        [/\.\s*[a-zа-яё_][\wа-яё]*(?=\s*\()/, 'call'],
        [/\.\s*[a-zа-яё_][\wа-яё]*/, 'identifier'],
        [/[a-zа-яё_][\wа-яё]*(?=\s*\()/, { cases: { '@keywords': 'keyword', '@values': 'keyword', '@default': 'call' } }],
        [/[a-zа-яё_][\wа-яё]*/, { cases: { '@keywords': 'keyword', '@values': 'keyword', '@default': 'identifier' } }],
        [/\d+(\.\d+)?/, 'number'],
        [/'[^']*'/, 'number'],
        [/"(?=\s*(выбрать|select|уничтожить|drop)(?![\wа-яё]))/, 'string', '@query'],
        [/"/, 'string', '@string'],
        [/[-+*/%=<>()[\];,.?:]/, 'delimiter'],
      ],
      // Текст запроса внутри строки: слова языка запросов и параметры видны отдельно.
      query: [
        [/^\s*\/\/.*$/, 'comment'],
        [/\/\/[^"]*$/, 'comment'],
        [/""[^"]*""/, 'string'],
        [/""/, 'string'],
        [/"/, 'string', '@pop'],
        [/&[a-zа-яё_][\wа-яё]*/, 'string.param'],
        [/\.\s*[a-zа-яё_][\wа-яё]*/, 'string'],
        [/[a-zа-яё_][\wа-яё]*/, { cases: { '@asks': 'string.query', '@default': 'string' } }],
        [/[^"&\w.а-яё\/]+/, 'string'],
        [/./, 'string'],
      ],
      string: [
        [/^\s*\|\s*(?=(выбрать|select)(?![\wа-яё]))/, 'string', '@query'],
        [/^\s*\/\/.*$/, 'comment'],
        [/""/, 'string'],
        [/"/, 'string', '@pop'],
        [/[^"]+/, 'string'],
      ],
    },
  });
  monaco.languages.setLanguageConfiguration('bsl', {
    comments: { lineComment: '//' },
    brackets: [['(', ')'], ['[', ']']],
    autoClosingPairs: [{ open: '(', close: ')' }, { open: '[', close: ']' }, { open: '"', close: '"', notIn: ['string', 'comment'] }],
    // Сворачивает writing.js, а эти слова дают подписи на карте кода.
    folding: { markers: { start: /^\s*(#область|#region|(асинх\s+)?(процедура|функция|procedure|function)\s)/i, end: /^\s*(#конецобласти|#endregion|конецпроцедуры|конецфункции|endprocedure|endfunction)/i } },
    onEnterRules: [
      { beforeText: /^\s*\|.*$/, action: { indentAction: monaco.languages.IndentAction.None, appendText: '|' } },
      { beforeText: /^\s*(если|иначеесли|иначе|для|пока|попытка|исключение|процедура|функция|асинх)(?![\wа-яё])(?!.*конец)/i, action: { indentAction: monaco.languages.IndentAction.Indent } },
    ],
  });
  hints(monaco, names);
}

const SNIPPETS = [
  ['если', 'Если ... Тогда', 'Если ${1:Условие} Тогда\n\t$0\nКонецЕсли;'], ['длякаждого', 'Для Каждого ... Из', 'Для Каждого ${1:Строка} Из ${2:Таблица} Цикл\n\t$0\nКонецЦикла;'], ['дляпо', 'Для ... По', 'Для ${1:Индекс} = 0 По ${2:Количество} - 1 Цикл\n\t$0\nКонецЦикла;'],
  ['попытка', 'Попытка ... Исключение', 'Попытка\n\t$1\nИсключение\n\tЗаписьЖурналаРегистрации("${2:Событие}", УровеньЖурналаРегистрации.Ошибка,,, ПодробноеПредставлениеОшибки(ИнформацияОбОшибке()));\n\tВызватьИсключение;\nКонецПопытки;'],
  ['процедура', 'Процедура', '// ${1:Описание}\n//\nПроцедура ${2:Имя}(${3})\n\n\t$0\n\nКонецПроцедуры'], ['функция', 'Функция', '// ${1:Описание}\n//\n// Возвращаемое значение:\n//   ${2:Тип} - ${3:что возвращает}\n//\nФункция ${4:Имя}(${5})\n\n\t$0\n\n\tВозврат ${6:Результат};\n\nКонецФункции'],
  ['запрос', 'Запрос с выборкой', 'Запрос = Новый Запрос;\nЗапрос.Текст =\n\t"ВЫБРАТЬ\n\t|\t${1:Поле}\n\t|ИЗ\n\t|\t${2:Таблица} КАК ${3:Т}";\nЗапрос.УстановитьПараметр("${4:Имя}", ${5:Значение});\n\nВыборка = Запрос.Выполнить().Выбрать();\nПока Выборка.Следующий() Цикл\n\t$0\nКонецЦикла;'],
  ['область', '#Область', '#Область ${1:Имя}\n\n$0\n\n#КонецОбласти'],
];
const DIRECTIVES = ['&НаКлиенте', '&НаСервере', '&НаСервереБезКонтекста', '&НаКлиентеНаСервере', '&НаКлиентеНаСервереБезКонтекста', '&Перед("")', '&После("")', '&Вместо("")', '&ИзменениеИКонтроль("")'];
const METHOD = /^\s*(?:асинх\s+)?(процедура|функция|procedure|function)\s+([\wа-яё]+)\s*(\([^)]*\)?)/i;

// Методы модуля: имя, заголовок, строки с единицы.
function methodsOf(model) {
  const out = [];
  let m = null;
  model.getLinesContent().forEach((l, i) => {
    const h = l.match(METHOD);
    if (h) m = { name: h[2], args: h[3], fn: /^(ф|f)/i.test(h[1]), from: i + 1, to: i + 1, col: l.indexOf(h[2]) + 1 };
    if (m && /^\s*(конецпроцедуры|конецфункции|endprocedure|endfunction)/i.test(l)) { m.to = i + 1; out.push(m); m = null; }
  });
  if (m) out.push(m);
  return out;
}

// Ответ программы в список Monaco.
function suggest(monaco, items, range) {
  const K = monaco.languages.CompletionItemKind;
  const kinds = { variable: K.Variable, function: K.Function, method: K.Method, property: K.Property, field: K.Field, class: K.Class, module: K.Module, value: K.EnumMember, keyword: K.Keyword };
  const seen = new Set();
  return items.filter(i => !seen.has(i.label.toLowerCase()) && seen.add(i.label.toLowerCase())).map(i => ({
    label: { label: i.label, description: i.type || '' }, kind: kinds[i.kind] ?? K.Text, range, documentation: i.about || undefined, filterText: i.label, sortText: (i.near ? '0' : '1') + i.label.toLowerCase(),
    insertText: i.call ? i.label + '($0)' : i.method ? i.label + '()' : i.label, insertTextRules: i.call ? monaco.languages.CompletionItemInsertTextRule.InsertAsSnippet : 0,
    command: i.call ? { id: 'editor.action.triggerParameterHints', title: '' } : undefined,
  }));
}
function signatureOf(v) {
  return v && { value: { activeSignature: 0, activeParameter: v.active, signatures: [{ label: v.label, documentation: v.about, parameters: v.params.map(p => ({ label: p.label, documentation: p.about })) }] }, dispose() {} };
}

function hints(monaco, names) {
  const L = monaco.languages, arg = (model, pos) => { const t = Outer.title(model), w = t === null && Twin.whose(model); return { text: model.getValue(1), title: t ?? (w ? w.title : Code.context()), file: w ? w.file : !t || /^Внешн/.test(t) ? Code.nearfile() : '', line: pos.lineNumber - 1, col: pos.column - 1 }; };
  const ask = (what, model, pos) => call(what, arg(model, pos)).catch(() => null);
  const mine = model => model.getLanguageId() === 'bsl';
  // Оценки и состав таблиц известны только для открытого кода.
  const front = model => model === Code.editor()?.getModel();
  L.registerCompletionItemProvider('bsl', {
    triggerCharacters: ['.', '&', '"'],
    async provideCompletionItems(model, pos) {
      const line = model.getLineContent(pos.lineNumber).slice(0, pos.column - 1), part = line.match(/&?[\wа-яё]*$/i)[0];
      const range = new monaco.Range(pos.lineNumber, pos.column - part.length, pos.lineNumber, pos.column), K = L.CompletionItemKind;
      if (/^\s*&/.test(line)) return { suggestions: DIRECTIVES.map(label => ({ label, kind: K.Keyword, insertText: label, range })) };
      const r = await ask('complete', model, pos), dot = /\.\s*[\wа-яё]*$/i.test(line);
      const list = suggest(monaco, r?.items || [], range);
      // В кавычках нужны только имена полей и ключей.
      if (r?.inside || line.replace(/""/g, '').split('"').length % 2 === 0) return { suggestions: list };
      // Шаблоны после точки: «Товары.длякаждого» станет циклом. Они ниже настоящих полей и методов.
      if (dot) {
        const a = Craft.after(line, pos.column - 1), whole = a && new monaco.Range(pos.lineNumber, a.from + 1, pos.lineNumber, pos.column), typed = a && line.slice(a.from).replace(/[\wа-яё]*$/i, '');
        if (a) list.push(...a.items.map((x, i) => ({ label: { label: x.label, description: x.about }, kind: K.Snippet, insertText: x.body, insertTextRules: L.CompletionItemInsertTextRule.InsertAsSnippet, filterText: typed + x.label, range: whole, sortText: '9' + String(i).padStart(2, '0') })));
      }
      if (dot && !list.some(i => i.kind !== K.Snippet)) {
        const owner = line.match(/([\wа-яё]+)\s*\.\s*[\wа-яё]*$/i);
        list.push(...(owner && names()[owner[1].toLowerCase()] || []).map(n => ({ label: n, kind: K.Class, insertText: n, range })));
      }
      if (!dot && !r?.query) {
        const have = new Set(list.map(i => i.label.label.toLowerCase()));
        list.push(...BSL.show.filter(w => !have.has(w.toLowerCase())).map(w => ({ label: w, kind: K.Keyword, insertText: w, range, sortText: '2' + w })));
        list.push(...Own.items(monaco, range));
        list.push(...SNIPPETS.map(([label, detail, insertText]) => ({ label: { label, description: detail }, kind: K.Snippet, insertText, insertTextRules: L.CompletionItemInsertTextRule.InsertAsSnippet, range, sortText: '3' + label })));
      }
      return { suggestions: list };
    },
  });
  Hints.setup(monaco, arg);
  L.registerSignatureHelpProvider('bsl', { signatureHelpTriggerCharacters: ['(', ','], provideSignatureHelp: async (model, pos) => signatureOf(await ask('signature', model, pos)) });
  L.registerHoverProvider('bsl', {
    async provideHover(model, pos) {
      const live = await Debug.hover(model, pos);
      if (live) return live;
      const v = await ask('hover', model, pos), w = model.getWordAtPosition(pos), d = w && !Outer.title(model) && Shapes.held(w.word, pos.lineNumber - 1);
      const look = d && { value: `[${d.text.replace(/[[\]]/g, '')}](command:ai1c.data?${encodeURIComponent(JSON.stringify([d.key]))})`, isTrusted: { enabledCommands: ['ai1c.data'] } };
      // Тип переменной неясен, а данные уже есть.
      if (!v) return d ? { range: new monaco.Range(pos.lineNumber, w.startColumn, pos.lineNumber, w.endColumn), contents: [look] } : null;
      const [l, c, n] = v.span, contents = [{ value: '```bsl\n' + v.code + '\n```' }];
      if (v.keys?.length) contents.push({ value: v.keys.map(k => '- `' + k + '`').join('\n') });
      if (typeof v.value === 'string') contents.push({ value: 'На форме: `' + v.value.replaceAll('`', "'") + '`' });
      else if (v.ask) contents.push({ value: '[Взять значение с формы](command:ai1c.fill)', isTrusted: { enabledCommands: ['ai1c.fill'] } });
      if (look) contents.push(look);
      if (v.about) contents.push({ value: v.about });
      return { range: new monaco.Range(l + 1, c + 1, l + 1, c + 1 + n), contents };
    },
  });
  L.registerDocumentSymbolProvider('bsl', {
    provideDocumentSymbols: model => methodsOf(model).map(m => ({ name: m.name, detail: m.args, kind: m.fn ? L.SymbolKind.Function : L.SymbolKind.Method, tags: [], range: new monaco.Range(m.from, 1, m.to, model.getLineMaxColumn(m.to)), selectionRange: new monaco.Range(m.from, m.col, m.from, m.col + m.name.length) })),
  });
  // Свой метод ищем в этом же тексте. После точки он свой только у самого объекта или формы.
  const own = (model, pos) => {
    const w = model.getWordAtPosition(pos), before = w && model.getLineContent(pos.lineNumber).slice(0, w.startColumn - 1);
    if (!w || /\.\s*$/.test(before) && !/(^|[^\wа-яё.])(этотобъект|этаформа|thisobject|thisform)\s*\.\s*$/i.test(before)) return null;
    return methodsOf(model).find(m => m.name.toLowerCase() === w.word.toLowerCase());
  };
  // Monaco ищет определение и просто при наведении с Ctrl. Вслух говорим, только если о переходе просили.
  let asked = 0;
  const mark = () => { asked = Date.now(); };
  // Monaco говорит только «не найдено». Причину, которую назвал помощник, показываем в той же подсказке.
  let why = '', since = 0;
  function explain(text) {
    why = text; since = Date.now();
    for (const e of monaco.editor.getEditors()) {
      const c = e.getContribution('editor.contrib.messageController');
      if (!c || c.explains) continue;
      const show = c.showMessage.bind(c);
      c.explains = true;
      c.showMessage = (m, pos) => { const mine = why && Date.now() - since < 3000; show(mine ? why : m, pos); why = ''; };
    }
  }
  addEventListener('keydown', e => { if (e.key === 'F12') mark(); }, true);
  addEventListener('mousedown', e => { if (e.ctrlKey) mark(); }, true);
  L.registerDefinitionProvider('bsl', {
    async provideDefinition(model, pos) {
      const m = own(model, pos);
      if (m) return { uri: model.uri, range: new monaco.Range(m.from, m.col, m.from, m.col + m.name.length) };
      try {
        const v = await call('definition', arg(model, pos));
        return v && { uri: Outer.keep(v), range: new monaco.Range(v.line + 1, v.col + 1, v.line + 1, v.col + 1 + v.len) };
      } catch (e) { explain(e.message); if (!S.running) Code.say(e.message); if (Date.now() - asked < 15000) { asked = 0; trouble(e.message, 'find'); } return null; }
    },
  });
  // Дополнение серым текстом. Само появляется только с локальной моделью: код никуда не уходит.
  L.registerInlineCompletionsProvider('bsl', {
    async provideInlineCompletions(model, pos, ctx, token) {
      const none = { items: [] }, asked = ctx.triggerKind === L.InlineCompletionTriggerKind.Explicit;
      if (!mine(model) || S.running || !asked && (!Code.ghost() || !S.local || model.getLineContent(pos.lineNumber).slice(pos.column - 1).trim())) return none;
      if (!asked) await new Promise(r => setTimeout(r, S.lite ? 1300 : 600));
      if (token.isCancellationRequested) return none;
      const at = model.getOffsetAt(pos), t = model.getValue(1);
      const stop = new Promise(r => token.onCancellationRequested(() => r('')));
      const calm = Code.think(pos);
      const text = await Promise.race([stop, call('ghost', { prefix: t.slice(Math.max(0, at - 6000), at), suffix: t.slice(at, at + 2000) }).catch(e => { if (asked) Code.say(e.message, true); return ''; })]).finally(calm);
      return text.trim() ? { items: [{ insertText: text.trimEnd(), range: new monaco.Range(pos.lineNumber, pos.column, pos.lineNumber, pos.column) }] } : none;
    },
    freeInlineCompletions() {},
  });
  // Над методами: сколько раз они обращаются к базе.
  const changed = new monaco.Emitter();
  Code.onspeed = () => changed.fire();
  Shapes.onlens(() => changed.fire());
  monaco.editor.registerCommand('ai1c.shape', (_, key) => Shapes.press(key));
  // Подсказка со ссылкой своё дело сделала.
  const hide = () => monaco.editor.getEditors().forEach(e => e.getContribution('editor.contrib.contentHover')?._hideWidgets?.());
  monaco.editor.registerCommand('ai1c.data', (_, key) => { hide(); Shapes.see(key); });
  monaco.editor.registerCommand('ai1c.fill', () => {
    hide();
    Fill.start();
  });
  L.registerCodeLensProvider('bsl', {
    onDidChange: changed.event,
    provideCodeLenses: model => ({ lenses: (front(model) ? Shapes.lenses() : []).map(w => ({ range: new monaco.Range(w.line + 1, 1, w.line + 1, 1), command: { id: w.look ? 'ai1c.data' : w.fill ? 'ai1c.fill' : 'ai1c.shape', title: w.title, arguments: [w.key] } })).concat((front(model) ? Code.costs() : []).map(c => ({ range: new monaco.Range(c.line + 1, 1, c.line + 1, 1), command: { id: 'ai1c.speed', title: `Обращений к базе: ${c.formula}, оценка ${c.score}` } }))), dispose() {} }),
  });
  L.registerCodeActionProvider('bsl', {
    provideCodeActions(model, range, ctx) {
      const actions = ctx.markers.flatMap(m => m.source === 'скорость'
        ? [{ title: 'Сделать быстрее с AI', kind: 'quickfix', diagnostics: [m], command: { id: 'ai1c.faster', title: '', arguments: [m.startLineNumber] } }, { title: 'Показать быстрый вариант', kind: 'quickfix', diagnostics: [m], command: { id: 'ai1c.speed', title: '' } }]
        : [{ title: 'Исправить с AI', kind: 'quickfix', diagnostics: [m], command: { id: 'ai1c.repair', title: '', arguments: [m.startLineNumber, m.message] } }]);
      return { actions, dispose() {} };
    },
  });
}

// Языки запросов: 1С и SQL. Цвета берут из тех же тем.
const SDBL = 'выбрать разрешенные различные первые поместить из как внутреннее левое правое полное внешнее соединение по где сгруппировать имеющие упорядочить возр убыв итоги общие объединить все и или не в есть null между подобно спецсимвол выбор когда тогда иначе конец ссылка иерархии иерархия уничтожить индексировать для изменения автоупорядочивание выразить истина ложь неопределено набору группирующим наборам добавить уникально'.split(' ');
const SQL = 'select distinct top from as inner left right full outer cross join on where group by having order asc desc union all and or not in is null between like case when then else end with insert into values update set delete limit offset fetch next rows only create table temporary temp drop alter index view over partition exists any declare begin commit rollback returning using merge apply lateral recursive if row_number true false primary key default references constraint exec execute'.split(' ');
function setupQuery(monaco) {
  const L = monaco.languages;
  for (const [id, keywords] of [['sdbl', SDBL], ['sql', SQL]]) {
    L.register({ id });
    L.setMonarchTokensProvider(id, {
      ignoreCase: true, keywords,
      tokenizer: {
        root: [[/(--|\/\/).*$/, 'comment'], [/\/\*/, 'comment', '@note'], [/[&@:#$]+[a-zа-яё_][\wа-яё]*/, 'directive'], [/\.\s*[a-zа-яё_][\wа-яё]*/, 'identifier'],
          [/[a-zа-яё_][\wа-яё]*/, { cases: { '@keywords': 'keyword', '@default': 'identifier' } }], [/\d+(\.\d+)?/, 'number'], [/N?'/, 'string', '@quote'], id === 'sql' ? [/"[^"]*"|`[^`]*`|\[[^\]]*\]/, 'identifier'] : [/"(?:[^"]|"")*"/, 'string'], [/[-+*/%=<>()[\]{},.;|]/, 'delimiter']],
        note: [[/[^*]+/, 'comment'], [/\*\//, 'comment', '@pop'], [/\*/, 'comment']],
        quote: [[/[^']+/, 'string'], [/''/, 'string'], [/'/, 'string', '@pop']],
      },
    });
    L.setLanguageConfiguration(id, { comments: { lineComment: id === 'sql' ? '--' : '//' }, brackets: [['(', ')']], autoClosingPairs: [{ open: '(', close: ')' }] });
    const show = keywords.map(w => w.toUpperCase());
    L.registerCompletionItemProvider(id, {
      triggerCharacters: ['.', '&'],
      async provideCompletionItems(model, pos) {
        const line = model.getLineContent(pos.lineNumber).slice(0, pos.column - 1), part = line.match(/&?[\wа-яё]*$/i)[0], range = new monaco.Range(pos.lineNumber, pos.column - part.length, pos.lineNumber, pos.column);
        const items = id === 'sdbl' ? await call('query.complete', { text: model.getValue(1), line: pos.lineNumber - 1, col: pos.column - 1 }).catch(() => []) : [];
        const words = /[.&][\wа-яё]*$/i.test(line) ? [] : show.map(w => ({ label: w, kind: L.CompletionItemKind.Keyword, insertText: w, range, sortText: '2' + w }));
        return { suggestions: [...suggest(monaco, items, range), ...words] };
      },
    });
  }
  L.registerSignatureHelpProvider('sdbl', { signatureHelpTriggerCharacters: ['(', ','], provideSignatureHelp: async (model, pos) => signatureOf(await call('query.signature', { text: model.getValue(1), line: pos.lineNumber - 1, col: pos.column - 1 }).catch(() => null)) });
}
