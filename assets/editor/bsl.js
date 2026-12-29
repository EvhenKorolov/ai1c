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
    tokenizer: {
      root: [
        [/\/\/.*$/, 'comment'],
        [/^\s*#.*$/, 'directive'],
        [/&[a-zа-яё]+/, 'directive'],
        [/\.\s*[a-zа-яё_][\wа-яё]*/, 'identifier'],
        [/[a-zа-яё_][\wа-яё]*/, { cases: { '@keywords': 'keyword', '@values': 'keyword', '@default': 'identifier' } }],
        [/\d+(\.\d+)?/, 'number'],
        [/'[^']*'/, 'number'],
        [/"/, 'string', '@string'],
        [/[-+*/%=<>()[\];,.?:]/, 'delimiter'],
      ],
      string: [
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
    folding: { markers: { start: /^\s*(#область|#region|(асинх\s+)?(процедура|функция)\s)/i, end: /^\s*(#конецобласти|#endregion|конецпроцедуры|конецфункции)/i } },
    onEnterRules: [
      { beforeText: /^\s*\|.*$/, action: { indentAction: monaco.languages.IndentAction.None, appendText: '|' } },
      { beforeText: /^\s*(если|иначеесли|иначе|для|пока|попытка|исключение|процедура|функция|асинх)(?![\wа-яё])(?!.*конец)/i, action: { indentAction: monaco.languages.IndentAction.Indent } },
    ],
  });
  const K = monaco.languages.CompletionItemKind;
  monaco.languages.registerCompletionItemProvider('bsl', {
    triggerCharacters: ['.'],
    provideCompletionItems(model, pos) {
      const line = model.getLineContent(pos.lineNumber).slice(0, pos.column - 1);
      const part = line.match(/[\wа-яё]*$/i)[0];
      const range = new monaco.Range(pos.lineNumber, pos.column - part.length, pos.lineNumber, pos.column);
      const item = (label, kind) => ({ label, kind, insertText: label, range });
      const owner = line.slice(0, line.length - part.length).match(/([\wа-яё]+)\s*\.\s*$/i);
      if (owner) {
        const list = names()[owner[1].toLowerCase()] || [];
        return { suggestions: list.map(n => item(n, K.Class)) };
      }
      const own = new Set();
      const re = /^\s*(?:асинх\s+)?(?:процедура|функция)\s+([\wа-яё]+)/gim;
      for (let m; (m = re.exec(model.getValue()));) own.add(m[1]);
      return { suggestions: [...BSL.show.map(w => item(w, K.Keyword)), ...[...own].map(w => item(w, K.Function))] };
    },
  });
  // Цвета как в редакторе конфигуратора и в панели помощника.
  const rules = c => Object.entries(c).map(([token, foreground]) => ({ token, foreground }));
  monaco.editor.defineTheme('ai1c-light', { base: 'vs', inherit: true, colors: { 'editor.background': '#ffffff', 'editorLineNumber.foreground': '#a9aaa2', 'editor.lineHighlightBackground': '#f7f6ee', 'editorStickyScroll.background': '#fbfbf7' },
    rules: rules({ keyword: 'c80000', comment: '007a00', string: '33342f', number: '33342f', directive: '8a4b00', identifier: '0000c0', delimiter: 'c80000' }) });
  monaco.editor.defineTheme('ai1c-dark', { base: 'vs-dark', inherit: true, colors: { 'editor.background': '#1b1d20', 'editorLineNumber.foreground': '#5d6167', 'editor.lineHighlightBackground': '#23262a', 'editorStickyScroll.background': '#202226' },
    rules: rules({ keyword: 'e58fb8', comment: '83a67c', string: 'd9c48f', number: 'd9c48f', directive: 'e0a46c', identifier: '8fbfea', delimiter: 'e58fb8' }) });
}
