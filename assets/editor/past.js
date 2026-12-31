// Прошлые разговоры: список поверх чата, поиск, продолжение, удаление.
'use strict';
const Past = (() => {
  let open = false, count = 0, timer, box, list, find, known = '';
  const day = t => new Date(t.getFullYear(), t.getMonth(), t.getDate());
  const DATE = new Intl.DateTimeFormat('ru', { day: 'numeric', month: 'long' }), YEAR = new Intl.DateTimeFormat('ru', { day: 'numeric', month: 'long', year: 'numeric' }), TIME = new Intl.DateTimeFormat('ru', { hour: '2-digit', minute: '2-digit' });
  const ago = at => Math.round((day(new Date()) - day(new Date(at))) / 864e5);
  const group = at => { const n = ago(at); return n <= 0 ? 'Сегодня' : n === 1 ? 'Вчера' : n < 7 ? 'На этой неделе' : n < 31 ? 'За месяц' : 'Раньше'; };
  const when = at => { const d = new Date(at), n = ago(at); return n <= 1 ? TIME.format(d) : d.getFullYear() === new Date().getFullYear() ? DATE.format(d) : YEAR.format(d); };
  function build() {
    find = el('input', { type: 'search', spellcheck: 'false', placeholder: 'Слова из вопроса или ответа', 'aria-label': 'Найти разговор' });
    find.addEventListener('input', () => { clearTimeout(timer); timer = setTimeout(load, 200); });
    list = el('div.pastlist', { role: 'list' });
    box = el('section', { id: 'past', hidden: true, 'aria-label': 'Прошлые разговоры' },
      el('div.bar', {}, find, el('button', { title: 'Начать новый разговор', onclick: () => { hide(); fresh(); } }, icon('plus', 16), 'Новый'), tool('close', 'Вернуться к чату', hide)), list);
    box.addEventListener('keydown', e => {
      if (e.key === 'Escape') { e.stopPropagation(); hide(); $('input').focus(); }
      const d = { ArrowDown: 1, ArrowUp: -1 }[e.key];
      if (!d) return;
      const all = [find, ...list.querySelectorAll('.talk')];
      e.preventDefault();
      all[Math.max(0, Math.min(all.length - 1, all.indexOf(document.activeElement.closest('.talk') || find) + d))].focus();
    });
    $('chat').append(box);
  }
  const fresh = () => { if (S.running) return; toChat(); send({ type: 'clear' }); };
  const pick = id => { if (S.running) return alarm('Дождитесь ответа модели или остановите её'); hide(); toChat(); if (id !== S.chat) send({ type: 'chat', id }); };
  function row(c) {
    const about = [when(c.at), `вопросов: ${c.asked}`, c.local ? c.place.replace(/^\w+:\/\//, '') : 'Claude'].filter(Boolean).join(' · ');
    const main = el('button.talk', { title: c.title, onclick: () => pick(c.id) }, el('b', { text: c.title || 'Без названия' }), el('small', { text: about }), c.found && el('small.found', { text: c.found }));
    const line = el('div.past' + (c.id === S.chat ? '.on' : ''), { role: 'listitem' }, main,
      tool('save', 'Сохранить в файл', () => call('chat.save', { name: c.id }).catch(e => alarm(e.message))),
      tool('trash', 'Удалить', () => {
        const no = el('button.small', { onclick: () => line.replaceWith(row(c)) }, icon('undo', 14), 'Оставить');
        line.replaceChildren(el('span.sure', { text: `Удалить «${c.title}»? Вернуть его будет нельзя` }), no,
          el('button.small.danger', { onclick: async () => { try { await wait(n => send({ type: 'forget', n, id: c.id })); load(); } catch (e) { alarm(e.message); line.replaceWith(row(c)); } } }, icon('trash', 14), 'Удалить'));
        no.focus();
      }));
    return line;
  }
  async function load() {
    const n = ++count, text = find.value.trim();
    let v;
    try { v = await call('chats', { text }); } catch (e) { return list.replaceChildren(el('div.blank', {}, el('p', { text: e.message }))); }
    if (n !== count) return;
    const out = [];
    let last = '';
    for (const c of v.list) {
      const g = group(c.at);
      if (g !== last) out.push(el('h4', { text: last = g }));
      out.push(row(c));
    }
    if (v.total > v.list.length) out.push(el('p', { text: `Показано ${v.list.length} из ${v.total}. Уточните поиск` }));
    if (!v.total) out.push(el('div.blank', {}, icon('clock', 30), el('p', { text: text ? 'С такими словами разговоров нет' : S.history ? 'Здесь появятся ваши разговоры. Они хранятся только на этом компьютере' : 'Сохранение разговоров выключено в настройках, раздел «Вид»' })));
    list.replaceChildren(...out);
  }
  function hide() { if (!open) return; open = false; box.hidden = true; $('chat').classList.remove('covered'); drawTop(); }
  function show() {
    if (S.view === 'code' && !home) send({ type: 'view', v: 'split' });
    if (!box) build();
    open = true;
    box.hidden = false;
    // Под списком ничего не должно ловить клавишу Tab.
    $('chat').classList.add('covered');
    find.value = '';
    list.replaceChildren();
    load();
    drawTop();
    find.focus();
  }
  return {
    show, hide, fresh, on: () => open, toggle: () => open ? hide() : show(),
    // Последние разговоры на первом экране.
    async recent() {
      const key = `${S.chat} ${S.history}`;
      if (known === key || M.length) return;
      known = key;
      const v = S.history ? await call('chats', { limit: 3 }).catch(() => null) : null, at = $('recent');
      at.hidden = !v?.total;
      if (v?.total) at.replaceChildren(el('small', { text: 'Продолжить разговор' }), ...v.list.map(c => el('button', { title: c.title, onclick: () => pick(c.id) }, icon('clock', 15), el('span', { text: c.title }), el('small', { text: ago(c.at) > 0 ? (ago(c.at) === 1 ? 'вчера' : when(c.at)) : when(c.at) }))),
        v.total > 3 && el('button.all', { onclick: show }, icon('clock', 14), `Все разговоры: ${v.total}`) || '');
    },
  };
})();
