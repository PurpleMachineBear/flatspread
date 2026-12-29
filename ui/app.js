'use strict';
const $ = id => document.getElementById(id), all = q => [...document.querySelectorAll(q)];
const el = (t, c, x) => { const e = document.createElement(t); if (c) e.className = c; if (x != null) e.textContent = x; return e; };
const icon = n => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use'); u.setAttribute('href', '#i-' + n); s.append(u); return s; };
// What the app remembers comes with the page and goes back to the app.
const kept = document.documentElement.dataset;
const keep = (k, v) => { kept[k] = v; return api('settings', { [k]: v }).catch(() => {}); };
const mac = /Mac/.test(navigator.platform);
let bookId = kept.book || '', S = null, live = false, told = false;

// The photos of the open book by all their names. A photo that was taken again has those of the ones
// before it, and the first of them all is the name of its page: that one never changes. All that is
// kept in here about pages goes by it.
let here = new Map(), away = new Map(), whole = []; // whole: all in their order, with those that were taken out
const shot = id => here.get(id), nth = id => here.has(id) ? S.book.shots.indexOf(here.get(id)) : -1;
function index(b) {
  here = new Map(); away = new Map(); whole = [...b?.shots || []];
  const note = (map, s) => { s.page = s.under?.at(-1) || s.id; for (const n of [s.id, ...s.under || [], ...s.also || []]) map.set(n, s); };
  for (const s of whole) note(here, s);
  for (const { at, shot } of [...b?.removed || []].sort((a, b) => a.at - b.at)) { whole.splice(at, 0, shot); note(away, shot); }
}
// The nearest photo that is there `before` or `after` which one was taken out
const beyond = (id, way) => { const i = whole.indexOf(away.get(id)); return i < 0 ? undefined : (way === 'before' ? whole.slice(i + 1) : whole.slice(0, i).reverse()).find(s => here.has(s.id)); };

// Whether the focus is where it is because somebody put it there, or came along with the mouse.
// A screen reader moves it and presses without any key or mouse that the page could see.
let keyed = true, struck = -1e9;

// Talking to the app
const ERR = {
  'scanner is not connected': 'The scanner is not connected.',
  'scanner disconnected': 'The scanner was disconnected. Please check the USB cable.',
  'scanner not found or held by another program': 'No scanner found, or the maker’s software is using it. Please check power and USB cable, and quit that software.',
  'pages are still being processed': 'Some pages are still in progress. Please try again once they are done.',
  'no pages to export': 'There are no pages to export.',
  'the folder for exports is not there': 'The folder for exports is not there any more. Choose another one, or connect its disk.',
  'authorization cancelled': 'Permission was cancelled, so the scanner is not connected.',
  'part of the photo was lost on the way': 'Part of this photo was lost on the way. Please check the page and retake it if needed.',
  'photo too large': 'The photo is larger than 80 MB and cannot be imported.',
  'the book was changed by another program': 'Another program has changed this book. Please restart Flatspread before going on.',
  'processing stopped the program twice': 'This photo stopped the program twice and is now skipped. The original is still there.',
  'invalid request': 'The app received a request that it does not understand.',
  'the scanner bridge did not start': 'The part that talks to the scanner did not start. Please try again.',
  'not found': 'This item was not found. It may have been removed.',
  'another export is still running': 'Another export is still running.',
  'the export was stopped': 'The export was stopped.',
  'photos could not be saved yet': 'Photos could not be saved yet.',
  'no room for more photos': 'There is no more room for photos, not even in memory. Please make some room on the disk.',
  'the book has pages': 'There are pages in this book by now, so it stays.',
};
const say = m => ERR[m] ? t(ERR[m])
  : /^no page found/.test(m) ? t('No page found. Please keep the whole page in view, on a surface of another color.')
  : /os error 28|No space left/.test(m) ? t('The disk is full. Please make some room.')
  : /os error 2\b/.test(m) ? t('A file of this book is missing.')
  : /os error (1|13|30)\b/.test(m) ? t('The folder with the books cannot be written to.')
  : /^(Failed to fetch|Load failed|NetworkError)/.test(m) ? t('This file could not be read, or the app does not answer.')
  : m === 'unreadable' ? t('The file is damaged, or of a kind that cannot be read here. JPEG and PNG can.')
  : /^jpeg/.test(m) ? t('The photo is damaged and cannot be read.')
  : /^processing failed/.test(m) ? t('This photo could not be processed. The original is still there.') : m;
async function api(path, body) {
  let r;
  try { r = await fetch('/api/' + path, body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }); }
  catch { if ($('dead').hidden) tell($('dead').textContent); $('dead').hidden = false; throw Error(t('The app does not answer.')); }
  $('dead').hidden = true;
  const j = await r.json().catch(() => ({ error: t('The app does not answer.') }));
  if (!r.ok) throw Object.assign(Error(say(j.error)), { gone: r.status === 404 });
  return j;
}
const act = f => async e => { try { await f(e); } catch (x) { toast(x.message); } };

// What those hear who listen to the screen: one sentence for whatever happens. Nothing else on the
// page speaks up by itself.
// What `about` the same thing has not been said yet when more comes gives way to that.
let saying = [];
const tell = (m, about) => {
  if (!m || saying.some(s => s.m.includes(m))) return;
  if (!saying.length) { $('say').textContent = ''; setTimeout(() => { $('say').textContent = saying.map(s => s.m).join(' '); saying = []; }, 150); }
  saying = saying.filter(s => !(about && s.about === about) && !m.includes(s.m)); // nor is it said twice, alone and with more
  saying.push({ m, about });
};
// Whatever changes a book, or takes a change back, waits for what was asked before, and then sees
// what came of that.
let queue = Promise.resolve();
// What has come to its end, or has to wait, keeps the focus, or the next key would do something else.
// `why` is what one gets to read for a click at it.
const dull = (b, off, why = '') => { b.setAttribute('aria-disabled', !!off); b.dataset.why = why; };
addEventListener('click', e => { const b = e.target.closest?.('[aria-disabled=true]'); if (!b) return; e.preventDefault(); e.stopImmediatePropagation(); b.dataset.why ? toast(b.dataset.why) : tell(t('That was the last step.')); }, true);
const inTurn = f => { const p = queue.then(f); queue = p.catch(() => {}); return p; };
// What is meant by a click is settled at once: `f` notes what is selected and open, and returns what
// to do with it when its turn comes. By then the pages may be others.
const doing = f => act(e => { const run = f(e); return run && inTurn(run); });
let gone, forth = false, offered = null; // offered: how what the message in view tells of is taken back
const hush = () => { $('toast').hidden = true; offered = null; };
const within = m => m.replaceAll('「', '『').replaceAll('」', '』').replaceAll('“', '‘').replaceAll('”', '’'); // quotes within quotes
// Pages, by their numbers as long as those are few: a text and what belongs in it
const words = xs => {
  const alone = new Set(xs.map(x => x.s)).size < 2, runs = []; if (alone && xs.some(x => x.no)) xs = xs.filter(x => x.no);
  for (const n of xs.map(x => x.no).filter(Boolean).sort((a, b) => a - b)) runs.at(-1)?.[1] === n - 1 ? runs.at(-1)[1] = n : runs.push([n, n]);
  const n = runs.map(([a, b]) => a === b ? String(a) : `${a}–${b}`).join(', ');
  return !xs.some(x => x.p || x.no) ? ['this capture'] : !runs.length || runs.length > 3 || xs.some(x => !x.no) ? ['{n} {n|page|pages}', { n: xs.length }] : [/\D/.test(n) ? 'pages {n}' : 'page {n}', { n }];
};
// Pages that are out of the book by now have no numbers, but there are so many.
const gonePages = at => [...new Set(at.map(a => away.get(a.split('/')[0])).filter(Boolean))].reduce((n, s) => n + (s.pages.length || 1), 0);
const these = xs => t(...words(xs)), called = id => these(list.filter(x => x.s === shot(id)));
// The app knows what was done to a book, and how to take it back. A step has a number, the pages
// it is `at`, and what it is called: a text and what belongs in it. Pages that this does not name
// are named as they are by now. A photo that came has no such text.
const about = at => list.filter(x => at.some(a => { const [id, side] = a.split('/'); return shot(id) === x.s && (!side || side === lies(x)); }));
const whatIs = (at, xs = about(at), n = gonePages(at)) => !xs.length && n ? count(n) : these(xs);
// Where pages are now that were moved: those that are left out have no number to tell of.
const MOVED = 'Moved. Now {what}.';
const moved = (at, back, xs = about(at), n = xs.filter(x => x.no), w = words(n.length ? n : xs)) => w[1]?.n > 0 ? t(back ? 'Moved back: {what}.' : 'Moved: {what}.', { what: count(xs.length) }) : t(back ? 'Moved back. Now {what}.' : 'Moved. Now {what}.', { what: t(...w) });
const speak = s => {
  if (s.say) { const [m, v = {}] = s.say; return m === MOVED ? moved(s.at) : t(m, { ...v, what: v.what ? t(...v.what) : whatIs(s.at) }); }
  const n = s.at.length, one = shot(s.at[0]) || away.get(s.at[0]);
  return n > 1 || one?.name ? t('Imported {n} {n|photo|photos}.', { n }) : t(s.what === 'took' ? 'Retaken: {what}.' : 'Captured: {what}.', { what: whatIs(s.at) });
};
// Shows which pages came back, or changed once more, wherever one is in the book by then.
const showAll = ids => {
  ids = [...new Set(ids.map(id => shot(id.split('/')[0])?.page).filter(Boolean))]; if (!ids.length) return;
  if ($('viewer').open) { if (!ids.includes(cur)) { cur = ids[0]; view(); } return; }
  if (keyed && document.activeElement.matches('.shot')) { focusKey = ids[0]; grid(); focusTile(); }
  if (shut() || narrow.matches) return;
  // All of them, if they fit; else the first, unless some are there
  const a = cards.get(ids[0]), z = cards.get(ids.at(-1)), fit = z.getBoundingClientRect().bottom - a.getBoundingClientRect().top <= scroller.clientHeight;
  if (!ids.some(visible)) a.scrollIntoView({ block: 'center' });
  if (fit && !ids.every(visible)) for (const c of [z, a]) c.scrollIntoView({ block: 'nearest' });
  follow &&= low();
  for (const id of ids) if (visible(id)) point(cards.get(id));
};
// Takes a step back, or does it once more.
const go = async (way, s) => {
  const back = way === 'undo', book = s.book || bookId, m = speak(s); hush(); byHand();
  try { s = { ...await api(`books/${book}/${way}`, back ? { step: s.n } : {}), book }; } catch (e) { if (e.gone) return toast(t(back ? 'There is nothing to undo.' : 'There is nothing to redo.')); throw e; }
  await refresh(); showAll(s.at);
  if (back) toast(s.say?.[0] === MOVED ? moved(s.at, true) : t('Undone: “{what}”', { what: within(m.replace(/[。.]$/, '')) }), () => inTurn(() => go('redo', s)), t('Redo'), undefined, true);
  else offer(speak(s), s);
};
// A photo on its way is what was done last, so it is waited for.
const landed = async () => { for (let i = 1; S.scanner.taking && i < 300; i++) { await new Promise(f => setTimeout(f, 50)); if (i % 20 === 0) await refresh(); } };
const takeBack = doing(() => { const o = $('toast').hidden ? null : offered; return async () => {
  if (o) { hush(); return o.run(); }
  await landed(); await refresh(); const s = S.steps?.undo[0]; if (s) await go('undo', s); else toast(t('There is nothing to undo.'));
}; });
const takeForth = doing(() => async () => { const s = S.steps?.redo[0]; if (s) await go('redo', s); else toast(t('There is nothing to redo.')); });
// Both have their buttons, which say what they are about.
$('undoBtn').onclick = takeBack; $('redoBtn').onclick = takeForth;
function ways() {
  $('undoBox').hidden = !S.book;
  for (const [b, s, name, none] of [[$('undoBtn'), offered?.step || S.steps?.undo[0], 'Undo', 'There is nothing to undo.'], [$('redoBtn'), S.steps?.redo[0], 'Redo', 'There is nothing to redo.']]) {
    dull(b, !s, t(none)); b.title = s ? t(name) + t(': ') + speak(s).replace(/[。.]$/, '') : t(name);
  }
}
for (const b of [$('undoBtn'), $('redoBtn')]) b.onpointerenter = b.onfocus = ways;
// Behind an open dialog everything is inert, so the message has to move in there, and out again.
const seat = () => { const home = all('dialog[open]').at(-1) || ($('stage').hidden ? document.body : $('stage')); if ($('toast').parentNode === home) return; if (!saying.length) $('say').textContent = ''; home.append($('say'), $('toast')); };
const modal = d => { d.showModal(); seat(); };
addEventListener('close', seat, true);
// In the viewer it lies above the words about the pages, however many lines they take.
const aside = () => { if ($('viewer').open) $('viewer').style.setProperty('--caps', Math.max(10, innerHeight - $('vCaps').getBoundingClientRect().top + 10) + 'px'); };
function toast(m, run, name, about, redo) { // redo: the button does a step again that was taken back
  const box = $('toast'); seat(); offered = null; forth = !!redo;
  $('toastMsg').textContent = m; $('undo').hidden = !run; aside(); $('undo').textContent = name || t('Undo');
  $('undo').onclick = run && act(async () => { box.hidden = true; await run(); });
  // Beside an open panel, not over it
  const p = document.querySelector('.pop:not([hidden])')?.getBoundingClientRect(); box.dataset.side = !p ? '' : p.left + p.right > innerWidth ? 'left' : 'right';
  box.hidden = false; if (about !== false) tell(m, about); fade(run ? 12000 : 6000);
}
// What is wrong with a photo stays in the message for as long as it takes to read, also when the
// scanner goes on meanwhile. Its button is for the page that still lies there.
let alarms = [];
function report(m, id, run, name) {
  const old = alive().filter(a => a.id !== id); if (id) old.push({ m, id, run, name, till: performance.now() + 12000 }); else if (!old.length) return toast(m);
  const can = old.findLast(a => a.run && (stage.hidden || a.id === newest)) || {};
  toast([...id ? [] : [m], ...old.map(a => a.m)].join('\n'), can.run, can.name, false); alarms = old; tell(m); fade(12000);
}
const alive = () => $('toast').hidden ? [] : alarms.filter(a => a.till > performance.now() && complaint(a.id));
// It stays while somebody is about to press its button.
const fade = ms => { clearTimeout(gone); gone = setTimeout(() => { if ($('undo').matches(':hover,:focus')) fade(2000); else hush(); }, ms); };
// `how`: the step that this tells of, or what else takes it back
const offer = (m, how, name) => { const step = how.n && how, run = step ? () => go('undo', step) : how; toast(m, () => inTurn(run), name); offered = { step, run }; };
// Has the app change a book, and says so.
const change = async (what, body, say, at, quiet, book = bookId) => {
  byHand(); const { step } = await api(`books/${book}/${what}`, { ...body, say, at }); await refresh(); if (!step) return;
  const s = { n: step, book, say, at }; quiet ? tell(speak(s)) : offer(speak(s), s);
};

// The app numbers its photos, so that none is missed or taken for something else.
let heardOf = '', heardNew = []; // the number of the last one, and those not shown yet
function hear() {
  if (heardOf === '' || S.scanner.taken < heardOf) heardOf = S.scanner.taken;
  for (const p of S.taken) if (p.n > heardOf) {
    heardOf = p.n; heardNew.push(p);
    if (p.lost) toast(t('What this photo was meant for is gone. It is now at the end of “{book}”.', { book: S.books.find(b => b.id === p.book)?.title || '' }));
  }
}
let sent = 0, got = 0; // an answer that comes late must not bring back what is over
async function refresh() {
  const id = bookId, no = ++sent, r = await api(`state?book=${encodeURIComponent(id)}&since=${heardOf}`);
  if (id !== bookId) return refresh(); // another book was opened meanwhile
  if (no < got) return;
  got = no;
  const old = S; S = r; index(S.book); hear();
  if (S.broken.length && !told) { told = true; toast(t('{n} {n|book|books} cannot be read. See “Books” for details.', { n: S.broken.length })); }
  if (bookId && !S.book) { bookId = ''; keep('book', ''); }
  // The first photo without a book starts one.
  if (!bookId && S.scanner.status === 'on' && S.books.some(b => b.id === S.scanner.book)) { bookId = S.scanner.book; keep('book', bookId); return refresh(); }
  render(old);
}
let pend = false, again = false;
async function poke() {
  if (pend) { again = true; return; }
  pend = true;
  try { await refresh(); } catch { }
  pend = false;
  if (again) { again = false; poke(); }
}

// The pages of the book, in order. A page left out of the export has no number.
let most = 0; // so many photos were waiting to be worked on
let list = [], total = 0, toCheck = [], lost = 0; // lost: photos that failed
// What looks wrong with a page, the worst first. A page that is `fine` has nothing that nobody has looked at.
const flawsOf = x => !x.p || x.p.fine ? [] : [x.s.error && 'error', ...['torn', 'tiny', 'cut', 'blurred', 'covered', 'glare'].filter(f => x.p[f])].filter(Boolean);
const place = x => `${x.s.id}/${lies(x)}`; // a page by where it lies in the photo, which stays the same
const flawed = x => x.s.status === 'error' || !!x.p && !x.p.hidden && (!!x.gap || flawsOf(x).length > 0);
// All that is shown to be wrong with a page now, as the app notes it when somebody finds that fine
const shown = x => [...flawsOf(x).map(f => `${place(x)} ${f}`), ...(x.gap?.steps || [])];
function pagesOf(b) {
  const out = [], gaps = new Map((S.gaps || []).map(g => [g.page, g])); let n = 0;
  for (const s of b?.shots || []) {
    const ps = s.status === 'error' ? [] : s.pages;
    ps.forEach((p, i) => out.push({ s, p, i, key: `${s.id}/${i}`, no: p.hidden ? 0 : ++n, gap: gaps.get(`${s.id}/${i}`) }));
    if (!ps.length) out.push({ s, p: null, i: 0, key: s.id + '/0', no: 0 });
  }
  return out;
}
// While a photo is in work, and also if that fails, the pages made before are shown.
const url = (x, z) => x.s.made < 0 ? '' : `/page/${S.book.id}/${x.s.id}/${x.s.made}/${x.i}/${z}`;
const span = ns => { ns = ns.filter(Boolean); if (!ns.length) return ''; const a = Math.min(...ns), b = Math.max(...ns); return a === b ? String(a) : `${a}–${b}`; };
const nos = id => span(list.filter(x => x.s === shot(id)).map(x => x.no));
// The same with the numbers that one sees in the book, where these are others
const inBook = id => { const n = span(list.filter(x => x.s === shot(id) && (x.no || !nos(id))).map(x => S.printed?.[x.key])); return called(id) + (n && n !== nos(id) ? t(' (printed {n})', { n }) : ''); };
const rtl = s => s.pages.length === 2 && s.pages[0].side === 'R';
// Where a page lies in its photo, whichever way up that is shown
const lies = x => !x.p ? undefined : x.p.side === 'S' ? 'S' : (x.p.side === 'R') !== (x.s.way >= 180) ? 'R' : 'L';
const file = s => s.name ? s.name + t(': ') : ''; // where it comes from a file, that is the one to import again
// What is wrong is said in the same words everywhere.
const FLAW = { error: () => t('could not be processed again'), torn: () => t('part of the photo is missing'), tiny: () => t('photo too small to be read well'), cut: () => t('text cut off at the edge'), blurred: () => t('blurred, please retake'), covered: () => t('fingers may hide something'), glare: () => t('glare; move the book a little and retake') };
const twin = x => list.find(y => y.no && y.key !== x.key && S.printed?.[y.key] === x.gap.to); // the page with the same printed number
// The pages that are missing at a gap, if they lie together somewhere else in the book. Of two pages
// of a photo, one number tells the other.
const astray = ({ gap: { from, to } }) => {
  if (to <= from + 1 || to > from + 40) return;
  const n = list.map((x, i) => S.printed?.[x.key] ?? [1, -1].map(d => list[i + d]?.s === x.s && S.printed?.[list[i + d].key] - d).find(n => n > 0));
  const at = n.indexOf(from + 1), run = list.slice(at, at + to - from - 1);
  return at >= 0 && run.length === to - from - 1 && run.every((x, i) => x.no && n[at + i] === from + 1 + i) ? span(run.map(x => x.no)) : undefined;
};
// How many pages were taken out right before this one
const outHere = x => { let n = 0; const was = outside().map(r => r.shot); for (let i = whole.indexOf(x.s) - 1; i >= 0 && !here.has(whole[i].id); i--) if (was.includes(whole[i])) n += whole[i].pages.length || 1; return n; };
const leap = (x, { from, to } = x.gap, n = span([from + 1, to - 1])) => to > from + 40 ? t('printed numbers jump from {from} to {to}', { from, to }) : astray(x) ? t('book page {n} is not here but on page {at}', { n, at: astray(x) }) : to > from ? t(/–/.test(n) ? 'pages {n} of the book may be missing' : 'page {n} of the book may be missing', { n }) + (outHere(x) ? t(' ({what} removed here)', { what: count(outHere(x)) }) : '')
  : twin(x) ? t('same printed number as page {n}', { n: twin(x).no }) : to < from ? t('printed numbers go back from {from} to {to}', { from, to }) : t('printed number {to} appears twice', { to });
const large = m => m.charAt(0).toUpperCase() + m.slice(1);
const wrongs = x => [...flawsOf(x).map(f => FLAW[f]()), x.gap && leap(x)].filter(Boolean);
const flaw = x => wrongs(x).join(t(', '));
// Where there is room for it, with the reason
const trouble = x => x.s.status === 'error' ? file(x.s) + say(x.s.error) : wrongs(x).map(large).join('\n') + (x.s.error ? t(': ') + say(x.s.error) : '');
const flaws = xs => { const m = new Map(); for (const x of xs) m.set(flaw(x), [...m.get(flaw(x)) || [], x.no]); return [...m].map(([f, n]) => t(n.length > 1 ? 'Pages {n}' : 'Page {n}', { n: span(n) }) + t(': ') + f).join(' · '); };
const count = n => t('{n} {n|page|pages}', { n });
const checks = () => t('{n} {n|page|pages} to check', { n: toCheck.length - lost }), fails = () => t('{n} {n|photo|photos} failed', { n: lost });

function render(old) {
  const b = S.book, c = S.scanner, on = c.status === 'on', was = old?.scanner.status === 'on';
  const other = old?.book?.id !== b?.id, ids = [...new Set(list.map(x => x.s.page))];
  list = pagesOf(b); total = list.filter(x => x.no).length; toCheck = list.filter(flawed); lost = toCheck.filter(x => !x.p).length;
  const busy = (b?.shots || []).filter(s => s.status === 'queued').length, wrong = [lost && fails(), toCheck.length > lost && checks()].filter(Boolean);
  if (busy) most = other ? 0 : Math.max(most, busy); else { if (most > 4) { tell([t('All pages are done.'), ...wrong].join(' ')); if (lost) sound(false); } most = 0; }
  // Where the photo is gone that the keys had reached, the one next to it is.
  if (nth(focusKey) < 0) { const i = ids.indexOf(focusKey); focusKey = [...ids.slice(i + 1), ...ids.slice(0, Math.max(0, i)).reverse()].find(k => nth(k) >= 0) || b?.shots[0]?.page || ''; }
  if (old && c.status !== old.scanner.status) tell(on ? t('The scanner is connected.') : c.status === 'connecting' ? t('Connecting…') : c.error ? say(c.error) : t('The scanner is not connected.'));
  if (old && c.light !== old.scanner.light) tell(`${t('Brightness')} ${c.light}`, 'light');
  for (const k of sel) if (!shot(k)) sel.delete(k);
  base = base.filter(shot);
  // A message offers only what can still be taken back.
  if (offered?.step?.book === bookId && !S.steps?.undo.some(s => s.n === offered.step.n) || forth && !$('toast').hidden && !S.steps?.redo.length) hush();

  if (document.activeElement !== $('title') || other) $('title').value = b ? b.title : '';
  $('title').disabled = !b;
  $('count').textContent = !b || !list.length ? '' : count(total); $('busy').textContent = busy ? '· ' + t('{n} {n|photo|photos} in progress', { n: busy }) : '';
  $('export').disabled = !S.exporting && !total; dull($('export'), !S.exporting && busy > 0, t('Some pages are still in progress.')); $('export').textContent = t(S.exporting ? 'Exporting…' : 'Export'); $('export').title = busy ? t('Some pages are still in progress.') : '';
  $('export').classList.toggle('primary', !stageOn() && total > 0); ways();
  $('project').hidden = !on; $('connect').hidden = stageOn() || !list.length; // where nothing is yet, it is in the middle
  if (!on && !stage.hidden) { leave(); toast(say(c.error || 'scanner is not connected')); }
  scanPane(on, was);
  if (on && b && c.book === b.id && !c.taking && c.retake && !shot(c.retake)) act(() => meant())(); // that page was taken out
  if (b) {
    const o = b.options;
    for (const s of all('#opts .seg')) press(s, o[s.dataset.key]);
    for (const i of all('[data-opt]')) i.checked = o[i.dataset.opt];
    $('rotNow').textContent = o.rotate + '°'; $('optsSum').textContent = [t(COLOR[o.color]), o.pages !== 'auto' && t(PAGES[o.pages]), o.rotate && o.rotate + '°'].filter(Boolean).join(' · ');
  }
  const out = outside(); $('goneRow').hidden = !out.length; $('goneN').textContent = t('Removed: {what}', { what: count(out.reduce((n, r) => n + (r.shot.pages.length || 1), 0)) });
  if ($('gone').open) goneList();
  $('tools').hidden = !b; $('pick').hidden = $('sizeBox').hidden = !list.length;
  // Warnings come and go while photos are worked on: neither the buttons nor the pages may move.
  const seen = other ? [] : inView(); $('warn').hidden = !toCheck.length; const none = refused.get(bookId) || []; $('refused').hidden = !none.length; $('refusedMsg').textContent = t('{n} {n|file was|files were} not imported', { n: none.length });
  $('warnMsg').textContent = wrong.join(' · ');
  fill(); grid(); hold(seen); stick(); picked(); steps(on);
  if (other) { warned = []; lasting(); $('exName').dataset.own = ''; news.clear(); newest = latest.get(b?.id) || ''; recent = []; known = new Set([...here.values(), ...away.values()].map(s => s.page)); missed.clear(); strayed = false; follow = on; }
  arrivals(old, on); if (!other) skipped();
  // What was undone, taken again or is fine is not wrong any more, and what was moved is another page.
  if (!$('shot').hidden && over1.below !== below(over1.kind).join('\n')) over1.m ? overlay(over1.m, over1.kind, over1.end && over1.end - performance.now()) : lasting();
  if (on && !was && !narrow.matches) toEnd();
  if (joining && c.status !== 'connecting') { joining = false; (on ? $('shoot') : $('viewGo')).focus({ focusVisible: true }); }
  lastPane(); if (other) goBack(on);
  if ($('viewer').open) view();
  if (old?.exporting || S.exporting) progress(old || S);
  // What the disk refuses stays in view until it is mended.
  const no = S.trouble ? say(S.trouble) + (S.trouble === 'the book was changed by another program' ? '' : t(' ') + t('As long as this lasts, the latest changes are only in memory, so please do not quit.')) : '';
  if ($('full').textContent !== no) { $('full').textContent = no; $('full').hidden = !no; if (no) { tell(no); sound(false); } }
  if ($('mover').open) moverName();
  $('exDir').textContent = short(S.exports.dir); $('exDir').title = S.exports.dir; $('exChoose').hidden = !S.exports.choose;
  if ($('exporter').open && !$('exportForm').hidden) { exportWhat(); exportNote(); nameIt(); }
}
const COLOR = { color: 'Color', gray: 'Gray', bw: 'B/W', photo: 'Original colors' }, PAGES = { auto: 'Auto', double: 'Two pages', single: 'One page' };
function press(seg, v) { for (const b of seg.children) b.setAttribute('aria-pressed', b.dataset.v === v); }

// What has come in since the last look. The scanner says so aloud, because one looks at the book.
let known = new Set(), news = new Map(), missed = new Set(), follow = true; // known: pages that were there before, also those taken out by now
let newest = '', strayed = false, fromEnd = false; // the capture taken last; whether the end of the book is to be seen again when captures go on there, and when what was begun is cancelled
const latest = new Map(); // the same for the other books
// Captures whose page numbers may still turn out to jump: some do only with the pages after them.
// Once the numbers have been read, nothing is said until the next capture.
let recent = [], readOn = false, looked = true;
const byHand = () => { recent = []; looked = true; }; // what comes of a change that somebody makes is in the list
function arrivals(old, on) {
  let more = false; const put = [];
  for (const p of heardNew) latest.set(p.book, p.shot); // also of a book that was left before its photo came
  const mine = heardNew.filter(p => p.book === bookId && shot(p.shot)); heardNew = [];
  for (const p of mine) {
    const { page } = shot(p.shot); newest = page; turnOf.set(page, p.n); news.set(page, p); recent = [...recent, page].slice(-4); readOn = looked = false;
    if (p.was || p.before) put.push(page); else if (strayed) { follow = true; strayed = false; }
    flash();
  }
  for (const s of S.book?.shots || []) {
    if (!known.has(s.page)) { known.add(s.page); if (!put.includes(s.page)) { more = true; if (!follow || narrow.matches || held()) missed.add(s.page); } }
    if (news.has(s.page) && s.status !== 'queued') { announce(s, news.get(s.page)); news.delete(s.page); }
  }
  if (put.length && !narrow.matches) cards.get(put.at(-1))?.scrollIntoView({ block: 'nearest' });
  if (more && !narrow.matches && !held() && (follow || low())) toEnd(); else pill();
  if (S.scanner.error && S.scanner.error !== old?.scanner.error || S.scanner.dropped > (old?.scanner.dropped || 0)) sound(false);
}
// In a narrow window the live picture may be scrolled away, with all that stands over it.
const unseen = () => { const r = $('view').getBoundingClientRect(); return r.bottom < 90 || r.top > innerHeight - 90; };
// Which page it is shows only when all before it are done.
const certain = s => { const all = S.book.shots; return !all.slice(0, all.indexOf(s)).some(o => o.status === 'queued'); };
const complaint = id => {
  const s = shot(id), bad = s ? list.filter(x => x.s === s && flawed(x)) : [];
  return !bad.length ? '' : s.status === 'error' ? trouble(bad[0]) : certain(s) ? flaws(bad) : [...new Set(bad.map(flaw))].join(' · ');
};
function announce(s, p) {
  const id = s.page, wrong = complaint(id), sure = certain(s), what = sure ? called(id) : t('this capture');
  if (wrong) { warn(id); sound(false); } else overlay('✓ ' + (sure ? nos(id) || t('Left out') : ''), '', 1500);
  if (wrong && !stage.hidden) report(`⚠ ${wrong}`, id, () => { freeze(false); toast(t('Hold still…')); return api('scanner/shoot', { book: bookId, replace: id }); }, t('Retake')); // the page is still lying there
  else if (wrong && unseen()) report(`⚠ ${wrong}`, id, () => shot(id) && retake(id), t('Retake'));
  else if (!stage.hidden) report(t('Captured: {what}.', { what }));
  else if (p.before) { tell(wrong); toast(t('Inserted: {what}. The next photo goes to the end of the book.', { what }), () => { const next = S.book.shots[nth(id) + 1]; if (next) insert(next.page); }, t('Insert another')); }
  else tell(wrong || t(p.was ? 'Retaken: {what}.' : 'Captured: {what}.', { what }));
}
// A page may have been skipped, which shows only when its number has been read. Say so while the
// book still lies open near that place. What comes of moving or removing pages later is in the list.
function skipped() {
  if (looked || S.scanner.status !== 'on') return;
  const x = list.find(x => x.gap && recent.includes(x.s.page) && !x.p.hidden); if (S.reading) readOn = true;
  if (!x) { if (readOn && !S.reading && shot(recent.at(-1))?.status !== 'queued') looked = true; return; }
  recent = recent.filter(id => id !== x.s.page);
  const id = x.s.page, m = t('Page {n}', { n: x.no }) + t(': ') + leap(x);
  warn(id); sound(false); if (!stage.hidden || unseen()) { const a = alive().find(a => a.id === id); report(a ? `${a.m}\n⚠ ${m}` : `⚠ ${m}`, id, a?.run, a?.name); } else tell(m);
}
// Over the live picture stands what comes next, or what came of the last photo. What is wrong with
// one stays there for as long as it takes to read, below what is said of a newer one: neither hides
// the other. Of many only the newest is told, and how many more there are: the book has to be seen.
let fading, over1 = { m: '', kind: '', below: '' }, warned = []; // what stands there; the photos with something wrong, the newest first
const turnOf = new Map(); // the number under which the scanner took a photo
const stillWarned = () => warned.filter(w => w.till > performance.now() && complaint(w.id));
const below = kind => {
  const l = ['', 'bad', 'hold'].includes(kind) ? stillWarned().map(w => '⚠ ' + complaint(w.id)) : [];
  return l.length < 3 ? l : [l[0], t('{n} pages to check in all', { n: toCheck.length })];
};
function warn(id) { warned = [...stillWarned().filter(w => w.id !== id), { id, till: performance.now() + 5000 }].sort((a, b) => (turnOf.get(b.id) || 0) - (turnOf.get(a.id) || 0)); lasting(); }
const lasting = () => { const l = stillWarned(); if (l.length) overlay('', 'bad', Math.max(...l.map(w => w.till)) - performance.now()); else { clearTimeout(fading); $('shot').hidden = true; standing(); } };
function overlay(m, kind, ms) {
  if (['lull', 'ready'].includes(kind)) tell(m);
  const e = $('shot'), bad = below(kind); over1 = { m, kind, end: ms && performance.now() + ms, below: bad.join('\n') };
  // A number stays with the word before it, and with where it leads to.
  const lines = [m, ...bad].filter(Boolean).map((l, i) => el('span', i || !m ? 'woe' : '', l.replace(/(\p{L}) (?=\d)/gu, '$1\u00a0').replaceAll(' → ', '\u00a0→\u00a0')));
  e.replaceChildren(...lines.flatMap((l, i) => i ? ['\n', l] : [l])); e.className = kind || (bad.length ? 'bad' : ''); e.hidden = false;
  clearTimeout(fading); fading = ms && setTimeout(lasting, ms);
}
// What holds as long as the keys are somewhere else than on the shutter. What a photo has to say
// comes first, and this again after it.
// Space presses the button that the keys have reached. Its sign stays only where it does what it says.
const hint = () => { const a = document.activeElement; document.documentElement.classList.toggle('pressing', keyed && a.matches('button,input,select,summary') && a !== $('shoot') && a !== $('sFreeze')); };
addEventListener('focusin', () => hint()); addEventListener('focusout', () => setTimeout(hint));
const elsewhere = () => S?.scanner.status !== 'on' ? '' : document.activeElement === $('title') ? 'You are typing the title. Press Enter to go back to capturing.' : keyed && !$('scan').hidden && $('grid').contains(document.activeElement) ? 'Space selects pages now. Press Esc to go back to capturing.' : '';
function standing() {
  const e = $('shot'), m = elsewhere(); $('scan').classList.toggle('away', !!m);
  if (m && (e.hidden || ['typing', 'ready', 'lull'].includes(e.className))) overlay(t(m), 'typing', 0); else if (!m && e.className === 'typing') e.hidden = true;
}
function flash() { const v = $('view'); v.classList.add('flash'); setTimeout(() => v.classList.remove('flash'), 250); sound(true); }
let audio;
addEventListener('pointerdown', () => audio?.resume(), true);
function sound(good) {
  if (kept.sound === 'off') return;
  try {
    audio ??= new AudioContext(); audio.resume();
    for (const [f, at, len] of good ? [[1250, 0, .05]] : [[330, 0, .16], [247, .2, .22]]) {
      const o = audio.createOscillator(), g = audio.createGain(), T = audio.currentTime + at;
      o.frequency.value = f; o.connect(g).connect(audio.destination);
      g.gain.setValueAtTime(.18, T); g.gain.exponentialRampToValueAtTime(.001, T + len); o.start(T); o.stop(T + len);
    }
  } catch { } // no loudspeaker, no sound
}
// In a narrow window everything scrolls together. The live picture is on top there, so nothing
// scrolls by itself.
const scroller = $('scroll'), narrow = matchMedia('(max-width:860px)');
function toEnd() { missed.clear(); follow = true; pill(); stick(true); if (narrow.matches) $('grid').lastElementChild?.scrollIntoView({ block: 'end' }); }
const low = () => scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - 120;
const visible = id => { const r = cards.get(id)?.getBoundingClientRect(), m = r && (r.top + r.bottom) / 2; return !!r && m > Math.max(0, scroller.getBoundingClientRect().top) && m < innerHeight; };
function pill() { for (const id of missed) if (visible(id) || !shot(id)) missed.delete(id); const n = list.filter(x => missed.has(x.s.page)).length; $('pill').hidden = !n || sel.size > 0; $('pill').textContent = '↓ ' + t('{n} new {n|page|pages}', { n }); }
$('pill').onclick = () => { const id = S.book.shots.find(s => missed.has(s.page))?.page; if (keyed && id) focusKey = id; if (missed.has(S.book.shots.at(-1).page)) toEnd(); else { cards.get(id)?.scrollIntoView({ block: 'center' }); pill(); } if (keyed) focusTile(); };
// Only somebody scrolling up ends the following: not pages coming in below, nor the browser moving
// up because the pages were lower for a moment.
let top0 = 0, tall0 = 0, end0 = true;
// What is in view stays where it is, whatever changes above it.
const inView = any => { if (follow && end0 && !any || narrow.matches) return []; const y = scroller.getBoundingClientRect().top; return [...$('grid').children].map(b => [b, b.getBoundingClientRect()]).filter(([, r]) => r.bottom > y && r.top < innerHeight).map(([b, r]) => [b, r.top, r.top >= y]); };
// The first that is seen from its top on stays where it is; what is cut off above it may grow.
const fixed = seen => { const l = seen.filter(([b]) => b.isConnected); return l.find(([, , whole]) => whole) || l[0]; };
const hold = seen => { const b = fixed(seen), d = b ? b[0].getBoundingClientRect().top - b[1] : 0; if (Math.abs(d) > .5) scroller.scrollTop += d; }; // setting it at all would end a scroll that is under way
// Nothing moves under somebody who is selecting.
const held = () => picking || sel.size > 0 || !!band;
// Near the end is not at the end: there only more pages move it, or else what one is about to click
// would run away.
const noteScroll = () => { [top0, tall0] = [scroller.scrollTop, scroller.scrollHeight]; end0 = tall0 - scroller.clientHeight - top0 < 2; };
function stick(now) { if ((now || follow && (end0 || scroller.scrollHeight > tall0)) && !narrow.matches && !held()) scroller.scrollTop = scroller.scrollHeight; noteScroll(); }
scroller.onscroll = () => { const y = scroller.scrollTop, tall = scroller.scrollHeight, moved = y !== top0 && tall === tall0; if (!resizing() && overfull()) { if (low()) follow ||= y > top0; else if (y < top0 - 1 && tall === tall0) follow = false; } noteScroll(); if (moved) noteSpot(); if (follow && missed.size && !held()) missed.clear(); if (!$('pill').hidden) pill(); };
// When the window changes its size the same pages stay in view, also while that goes on. What the
// browser scrolls then is nothing that somebody did.
let spot0 = [], spotTop = 0, spotting = 0, sizedAt = -1e9;
// Where all pages fit there is no telling which one is looked at, so it stays as it was.
const overfull = () => scroller.scrollHeight > scroller.clientHeight + 1, resizing = () => performance.now() - sizedAt < 250, noteSpot = () => { if (!resizing() && overfull()) spotting ||= requestAnimationFrame(() => { spotting = 0; spot0 = inView(); spotTop = scroller.getBoundingClientRect().top; }); };
let size0 = '';
new ResizeObserver(() => { const size = [innerWidth, innerHeight].join(), other = size0 && size !== size0; size0 = size; if (other) sizedAt = performance.now(); fill(); stick(); const b = other && !follow && fixed(spot0); if (b && !band) scroller.scrollTop += b[0].getBoundingClientRect().top - scroller.getBoundingClientRect().top - (b[1] - spotTop); noteScroll(); if (!other) noteSpot(); }).observe(scroller);
new ResizeObserver(() => { stick(); noteSpot(); }).observe($('grid'));

// Pages, in pairs as they lie in the book
let picking = false; // whether a click selects, and does not open
let band = null, framed = false; // the frame that is drawn around pages with the mouse, and whether the click that ends it is still to come
// What is selected is a photo, with all of its pages: only so can it be moved, removed or taken
// again. What concerns one page alone is done at that page.
const sel = new Set(); let anchor = '', focusKey = '', base = []; // base: what was selected when the range began
const cards = new Map();
function fill() { // whole rows, close to the size asked for
  const W = $('grid').clientWidth + 24, n = Math.max(1, Math.round(W / (2 * (kept.size || 130) + 24)));
  const s = Math.min(1.25 * (kept.size || 130), (W / n - 24) / 2 - .1);
  if (s !== wide) { wide = s; document.documentElement.style.setProperty('--s', s + 'px'); if (S) grid(); }
}
// Unpacked pictures are large: hundreds of them come at half the size where that is sharp enough.
let wide = 0;
const small = x => x.p.w / 8 > .9 * wide * devicePixelRatio;
function grid() {
  const g = $('grid'), shots = S.book?.shots || [], back = !!S.book?.options.swapLR;
  g.style.flexDirection = back ? 'row-reverse' : '';
  const by = new Map(shots.map(s => [s.page, []]));
  for (const x of list) by.get(x.s.page).push(x);
  shots.forEach((s, n) => {
    let box = cards.get(s.page);
    if (!box) { box = el('div', 'shot'); box.dataset.id = s.page; box.draggable = true; box.setAttribute('role', 'option'); box.append(el('div', 'both'), el('span', 'tick')); box.lastChild.append(icon('check')); cards.set(s.page, box); }
    const mine = by.get(s.page);
    const both = box.firstChild; both.classList.toggle('rtl', rtl(s));
    while (both.children.length > mine.length) both.lastChild.remove();
    const said = mine.map((x, i) => tile(both.children[i] || both.appendChild(blank()), x)), on = sel.has(s.page);
    box.setAttribute('aria-selected', on); box.tabIndex = s.page === focusKey ? 0 : -1; if (box.dataset.said !== said.join()) { box.dataset.said = said.join(); box.setAttribute('aria-label', said.join('; ')); }
    if (g.children[n] !== box) g.insertBefore(box, g.children[n] || null);
  });
  for (const [id, box] of cards) if (!by.has(id)) { box.remove(); cards.delete(id); }
}
function blank() {
  const e = el('div', 'pg'), im = el('div', 'im'), out = el('button', 'icon leave'); out.tabIndex = -1; out.append(icon('out'));
  im.append(el('span', 'txt'), out); e.append(im, el('span', 'cap')); return e;
}
function tile(e, x) {
  const [im, cap] = e.children, st = x.s.status, src = x.p ? url(x, small(x) ? 'tile' : 'thumb') : '', bad = flawed(x);
  e.dataset.key = x.key;
  if (e.dataset.src !== src) {
    e.dataset.src = src; im.querySelector('img')?.remove();
    if (src) { const p = el('img'); p.draggable = false; p.loading = 'lazy'; p.alt = ''; p.onerror = () => p.remove(); p.src = src; im.prepend(p); }
  }
  im.style.aspectRatio = x.p ? `${x.p.w} / ${x.p.h}` : '1.4';
  im.querySelector('.txt').textContent = src ? '' : t(st === 'error' ? 'Failed' : 'In progress…');
  const notes = [x.p?.hidden && t('Left out'), st === 'queued' && src && t('In progress…'), ...bad ? st === 'error' ? [t('Click to see why')] : wrongs(x).map(large) : []].filter(Boolean);
  const words = [x.no, ...notes].filter(Boolean).map(String);
  const own = special(x);
  if (cap.dataset.now !== words + own) {
    cap.dataset.now = words + own;
    // What follows the number goes below it where both do not fit, and then without the dot.
    cap.replaceChildren(...[bad && icon('warn'), x.p?.hidden && icon('out'), own && icon('own')].filter(Boolean), ...words.map(w => el('span', '', w)));
  }
  const out = im.querySelector('.leave'); out.hidden = !x.p; out.title = t(x.p?.hidden ? 'Include in export' : 'Leave out of export');
  e.className = 'pg' + (bad ? ' bad' : '') + (x.p?.hidden ? ' out' : '') + (st === 'queued' ? ' busy' : '') + (x.p ? '' : ' wide');
  const before = x.no ? 0 : list.slice(0, list.indexOf(x)).findLast(y => y.no)?.no; // it has no number of its own
  return [x.no && t('Page {n}', { n: x.no }), !src && t(st === 'error' ? 'Failed' : 'In progress…'), ...notes, before && t('after {what}', { what: t('page {n}', { n: before }) }), own && t('own settings')].filter(Boolean).join(', ');
}
const first = id => list.findIndex(x => x.s.page === id);
// Panels over the page. In some of them one sees what an undo does.
const shut = () => !!document.querySelector('dialog[open]:not(#viewer)'), blind = () => !!document.querySelector('dialog[open]:not(#viewer,#books,#gone)') && !atHand(); // what a message offers there can be had
const picks = () => list.filter(x => sel.has(x.s.page));
// Whether a page looks otherwise than the book says
const special = x => { const o = x.s.override, b = S.book.options; return !!o && Object.keys(b).some(k => o[k] !== b[k]); };
function choose(id, how) {
  if (how === 'range' && nth(anchor) >= 0) { const [a, b] = [nth(anchor), nth(id)].sort((p, q) => p - q); sel.clear(); base.forEach(k => sel.add(k)); S.book.shots.slice(a, b + 1).forEach(s => sel.add(s.page)); }
  else { sel.has(id) ? sel.delete(id) : sel.add(id); anchor = id; base = [...sel]; }
  picking ||= !sel.size; // whoever takes back the last one goes on selecting
  focusKey = id; grid(); picked();
  // The bar that has come may cover it. A second click still finds it where the first did.
  if (sel.has(id)) setTimeout(() => { const c = cards.get(id), r = c?.getBoundingClientRect(), s = scroller.getBoundingClientRect(); if (sel.has(id) && focusKey === id && !narrow.matches && r.top > s.top && r.bottom > s.bottom) scroller.scrollBy({ top: Math.min(r.bottom - s.bottom + 8, r.top - s.top), behavior: calmly.matches ? 'auto' : 'smooth' }); }, 450);
}
function clear() { sel.clear(); anchor = ''; picking = false; follow &&= low(); grid(); picked(); }
function chooseAll() { for (const s of S.book.shots) sel.add(s.page); base = [...sel]; grid(); picked(); tell($('pickedN').textContent); }
const wantedPages = () => picks().filter(x => x.p && !x.p.hidden); // for the export
const shotsPicked = () => S.book.shots.map(s => s.page).filter(id => sel.has(id));
function picked() {
  const p = picks(), n = p.length;
  if (!list.length) picking = false;
  const open = picking || n > 0;
  const inside = open && !narrow.matches, turned = open !== document.body.classList.contains('picking') || inside !== ($('last').parentNode === scroller), seen = turned ? inView(true) : [];
  document.body.classList.toggle('picking', open); $('picked').hidden = !open; $('pick').setAttribute('aria-pressed', open);
  if (turned) { // The picture of the last capture makes room by scrolling with the pages, which all stay where they are.
    if (inside) scroller.prepend($('last')); else $('tools').after($('last')); hold(seen);
  }
  pill(); if (!open) return;
  const out = p.filter(x => x.p?.hidden).length, can = p.filter(x => x.p).length;
  $('pickedN').textContent = !n ? t('Click or frame pages') : (sel.size === 1 && !out && nos(p[0].s.page) ? t('Selected: {what}', { what: called(p[0].s.page) }) : t('{n} selected', { n })) + (out && out < can ? t(', {n} of them left out of the export', { n: out }) : '');
  $('pMove').disabled = $('pDel').disabled = !n;
  $('pFine').hidden = !p.some(x => x.p && flawed(x)); $('pHide').hidden = can > 0 && out === can; $('pShow').hidden = !$('pHide').hidden; $('pHide').disabled = $('pLook').disabled = !can; if (!$('viewer').open) looksOf(p);
  $('pExport').disabled = !wantedPages().length || p.some(x => x.s.status === 'queued');
  barred();
}
$('grid').onclick = e => {
  const p = e.target.closest('.shot'); if (!p) return; if (framed) return void (framed = false);
  const x = e.target.closest('.leave') && list.find(x => x.key === e.target.closest('.pg').dataset.key); if (x?.p) return doing(() => askHide([x], !x.p.hidden))();
  const id = p.dataset.id; focusKey = id;
  if (mac && e.ctrlKey) return; // that is the other button
  if (e.shiftKey) choose(id, 'range'); else if (e.metaKey || e.ctrlKey || held() || e.target.closest('.tick')) choose(id); else open(id);
};
// While one selects, a double click opens: what its first half selected, the second one has taken back.
$('grid').ondblclick = e => { const p = e.target.closest('.shot'); if (p && !$('viewer').open && !e.target.closest('.tick,.leave') && !e.shiftKey && !e.metaKey && !e.ctrlKey) open(p.dataset.id); };
// From an empty place a frame is drawn around pages, as in every other program, and a click there
// ends the selection. While somebody selects, it also begins on a page that is not selected yet;
// those that are selected can be dragged. Shift adds to what is selected, and the command key turns it over.
scroller.onpointerdown = e => {
  framed = false;
  if (e.button || mac && e.ctrlKey || e.pointerType === 'touch' || band || e.target.closest('button,.leave,.tick,#last') || e.target.closest('.shot') && !(picking && !sel.has(e.target.closest('.shot').dataset.id)) || e.clientX > scroller.getBoundingClientRect().left + scroller.clientWidth) return;
  const g = $('grid').getBoundingClientRect(); band = { id: e.pointerId, x: e.clientX - g.left, y: e.clientY - g.top, to: [e.clientX, e.clientY], had: [...sel], was: picking, adds: e.shiftKey, turns: e.metaKey || e.ctrlKey, box: null, hits: '', on: !!e.target.closest('.shot') };
  if (!band.on) scroller.setPointerCapture(e.pointerId); if (document.activeElement.matches('input')) document.activeElement.blur(); // what is written there is done, as with a click anywhere else
};
scroller.onmousedown = e => { if (band && !band.on) e.preventDefault(); }; // no text is marked
scroller.onpointermove = e => { if (band?.id === e.pointerId) { band.to = [e.clientX, e.clientY]; stretch(); } };
scroller.onpointerup = e => { if (band?.id === e.pointerId) letGo(); };
scroller.onpointercancel = () => band && letGo(true);
function stretch() {
  const b = band, g = $('grid').getBoundingClientRect(), [x, y] = [b.to[0] - g.left, b.to[1] - g.top];
  if (!b.box) { if (Math.hypot(x - b.x, y - b.y) < 5) return; b.box = $('grid').parentNode.appendChild(el('div')); b.box.id = 'band'; if (b.on) scroller.setPointerCapture(b.id); pull(); }
  const [l, r] = [Math.min(b.x, x), Math.max(b.x, x)], [u, d] = [Math.min(b.y, y), Math.max(b.y, y)], home = b.box.offsetParent.getBoundingClientRect(), into = b.box.offsetParent;
  Object.assign(b.box.style, { left: l + g.left - home.left + into.scrollLeft + 'px', top: u + g.top - home.top + into.scrollTop + 'px', width: r - l + 'px', height: d - u + 'px' });
  const hits = [...$('grid').children].filter(p => { const q = p.getBoundingClientRect(); return q.left - g.left < r && q.right - g.left > l && q.top - g.top < d && q.bottom - g.top > u; }).map(p => p.dataset.id);
  if (hits.join() === b.hits) return; b.hits = hits.join();
  const now = new Set(b.adds || b.turns ? b.had : []); for (const k of hits) b.turns && b.had.includes(k) ? now.delete(k) : now.add(k);
  sel.clear(); for (const s of S.book.shots) if (now.has(s.page)) sel.add(s.page);
  if (hits.length) { focusKey = hits.at(-1); anchor = hits[0]; } base = [...sel]; grid(); picked();
}
// Near the edge the pages move along.
function pull() {
  if (!band?.box) return;
  const r = narrow.matches ? { top: 0, bottom: innerHeight } : scroller.getBoundingClientRect(), y = band.to[1], d = y < r.top + 30 ? y - r.top - 30 : y > r.bottom - 30 ? y - r.bottom + 30 : 0;
  if (d) { (narrow.matches ? document.scrollingElement : scroller).scrollTop += Math.max(-24, Math.min(24, d / 3)); stretch(); }
  requestAnimationFrame(pull);
}
function letGo(undo) {
  const b = band; band = null; b.box?.remove();
  if (undo) { sel.clear(); for (const k of b.had) if (nth(k) >= 0) sel.add(k); base = [...sel]; picking = b.was; grid(); picked(); }
  else if (b.box) { framed = b.on; tell($('pickedN').textContent, 'picked'); }
  else if (b.on) return; // a click on that page
  else if (sel.size || picking) { // a click that just missed a photo is meant for it
    const [x, y] = b.to, near = [...$('grid').children].find(p => { const q = p.getBoundingClientRect(); return x > q.left - 8 && x < q.right + 8 && y > q.top - 8 && y < q.bottom + 8; });
    if (near) choose(near.dataset.id, b.adds && 'range'); else if (!b.adds && !b.turns) clear();
  }
}
$('grid').onkeydown = e => {
  const k = focusKey, i = nth(k), all = S.book?.shots, here = document.activeElement?.closest?.('.shot'); if (!here || i < 0) return;
  const go = d => { const to = all[Math.max(0, Math.min(all.length - 1, i + d))].page; if (e.shiftKey) { if (!anchor) { anchor = k; base = [...sel]; } choose(to, 'range'); } focusKey = to; grid(); focusTile(); };
  const row = d => { // the nearest photo in the row above or below
    const r = here.getBoundingClientRect(), all = [...$('grid').children].map(p => [p, p.getBoundingClientRect()]).filter(([, q]) => d > 0 ? q.top > r.top + 9 : q.top < r.top - 9);
    if (!all.length) return 0;
    const y = d > 0 ? Math.min(...all.map(a => a[1].top)) : Math.max(...all.map(a => a[1].top));
    const best = all.filter(a => Math.abs(a[1].top - y) < 9).sort((a, b) => Math.abs(a[1].left - r.left) - Math.abs(b[1].left - r.left))[0];
    return nth(best[0].dataset.id) - i;
  };
  const back = S.book.options.swapLR ? -1 : 1;
  const f = { ArrowLeft: () => go(-back), ArrowRight: () => go(back), ArrowUp: () => go(row(-1)), ArrowDown: () => go(row(1)), Home: () => go(-all.length), End: () => go(all.length), Enter: () => open(k), PageUp: () => go(-screenful()), PageDown: () => go(screenful()), ' ': () => { choose(k); focusTile(); tell($('pickedN').textContent, 'picked'); } }[e.key];
  if (!f || (e.key === ' ' && !keyed)) return;
  e.preventDefault(); e.stopPropagation(); f();
};
const screenful = () => { const b = scroller.getBoundingClientRect(); return Math.max(1, [...$('grid').children].filter(p => { const r = p.getBoundingClientRect(); return r.bottom > b.top && r.top < b.bottom - r.height / 2; }).length); };
function focusTile() { byKeys(true); const p = cards.get(focusKey); p?.focus({ focusVisible: true, preventScroll: true }); p?.scrollIntoView({ block: 'nearest' }); }
$('size').value = kept.size || 130;
let sized;
const resize = v => { const seen = inView(); $('size').value = kept.size = Math.max(60, Math.min(400, v)); fill(); hold(seen); clearTimeout(sized); sized = setTimeout(() => keep('size', String(Math.round(kept.size))), 400); };
$('size').oninput = e => resize(+e.target.value);
pinch(scroller, k => resize((kept.size || 130) * k));
// The wheel moves the pages also over what stands above and below them.
$('pages').addEventListener('wheel', e => { if (!narrow.matches && !e.ctrlKey && !e.metaKey && !scroller.contains(e.target)) scroller.scrollTop += e.deltaY * (e.deltaMode ? 30 : 1); }, { passive: true });

// The window can be divided otherwise, by dragging the edges between its parts or with the arrow keys.
// A double click brings back what was there at first.
function divide(e, name, unit, over, at, [least, most]) {
  const root = document.documentElement.style, put = v => { const seen = inView(); if (v === '') root.removeProperty('--' + name); else root.setProperty('--' + name, v + unit); kept[name] = String(v); e.setAttribute('aria-valuenow', v === '' ? Math.round(at()) : v); document.body.classList.toggle('flat', !!kept.tall && +kept.tall < 9); fill(); hold(seen); stick(); };
  const to = v => put(Math.round(Math.max(least, Math.min(most, v)))), store = () => keep(name, kept[name]); let off = null;
  e.setAttribute('aria-valuemin', least); e.setAttribute('aria-valuemax', most); if (kept[name]) to(+kept[name]);
  e.onpointerdown = p => { if (p.button) return; p.preventDefault(); const r = e.getBoundingClientRect(); off = [p.clientX - r.left - r.width / 2, p.clientY - r.top - r.height / 2]; e.setPointerCapture(p.pointerId); };
  e.onpointermove = p => { if (off) to(over(p.clientX - off[0], p.clientY - off[1])); };
  e.onpointerup = e.onpointercancel = () => { if (off) store(); off = null; };
  e.ondblclick = () => { put(''); store(); };
  e.onkeydown = k => { const d = { ArrowLeft: -1, ArrowUp: -1, ArrowRight: 1, ArrowDown: 1 }[k.key]; if (!d) return; k.preventDefault(); k.stopPropagation(); to(at() + 3 * d); store(); };
}

// What can be done to several pages at once
// Pages that go take their numbers along: soon others have these, so it is only told how many went.
const howMany = xs => ['{n} {n|page|pages}', { n: xs.length }];
const askHide = (xs, hidden) => {
  const ys = xs.filter(x => x.p.hidden !== hidden), pages = ys.map(place), what = howMany(ys);
  return () => change('mark', { pages, hidden }, hidden ? ['Left out of the export: {what}.', { what }] : ['Back in the export: {what}.'], pages);
};
const askRemove = ids => { const what = howMany(list.filter(x => ids.includes(x.s.page))); return () => change('remove', { shots: ids }, ['Removed: {what}.', { what }], ids); };
// Where to is worked out from the order there is then: `where` finds it among the others.
const askOrder = (ids, where) => {
  const b = bookId;
  return async () => {
    if (b !== bookId) return;
    const old = S.book.shots.map(s => s.page), moved = old.filter(i => ids.includes(i)), rest = old.filter(i => !moved.includes(i)), i = where(rest), next = [...rest.slice(0, i), ...moved, ...rest.slice(i)];
    if (!moved.length || i < 0) return;
    if (next.join() === old.join()) return toast(t('Already there: {what}.', { what: these(about(moved)) }));
    await change('order', { shots: next }, [MOVED], moved);
    arrive(moved[0]); moved.filter(visible).forEach(id => point(cards.get(id)));
  };
};
// Goes to a photo that has come to another place, or back, with the keys if these are in use.
const arrive = id => { if (nth(id) < 0) return; focusKey = id; grid(); if (keyed) focusTile(); else if (!narrow.matches) cards.get(id).scrollIntoView({ block: 'nearest' }); follow &&= low(); };
const nextTo = (to, side) => rest => { const i = rest.indexOf(to); return i < 0 ? i : i + (side > 0); };
const calmly = matchMedia('(prefers-reduced-motion:reduce)');
const barred = () => document.documentElement.style.setProperty('--bar', $('picked').offsetHeight + 'px'); // messages stay above it
new ResizeObserver(barred).observe($('picked'));
$('pNone').onclick = clear;
$('pick').onclick = () => { if (picking || sel.size) return clear(); picking = true; picked(); };
$('pExport').onclick = () => exportPanel(true);
for (const [id, hidden] of [['pHide', true], ['pShow', false]]) $(id).onclick = doing(() => { const xs = picks().filter(x => x.p && x.p.hidden !== hidden); clear(); return xs.length && askHide(xs, hidden); });
const askFine = xs => { const fine = xs.flatMap(shown), what = words(xs), at = xs.map(place); return () => change('mark', { fine }, ['No longer marked: {what}.', { what }], at); };
$('pFine').onclick = doing(() => { const xs = picks().filter(x => x.p && flawed(x)); clear(); return xs.length && askFine(xs); });
$('pDel').onclick = doing(() => { const ids = shotsPicked(); clear(); return ids.length && askRemove(ids); });
let movers = []; // the photos that the panel is about
const going = () => S.book.shots.map(s => s.page).filter(id => movers.includes(id)), unselect = ids => { if (ids.some(id => sel.has(id))) clear(); };
$('pMove').onclick = () => moverFor(shotsPicked());
// They may have other numbers by now.
const moverName = () => { const ids = going(); if (!ids.length) return $('mover').close(); $('moveAfter').max = total; $('moverName').textContent = t('Move {what}', { what: these(about(ids)) }); };
const moverFor = ids => { movers = ids; moverName(); $('moveAfter').value = ''; moveNote(); modal($('mover')); $('moveAfter').focus(); };
// What is said below the field. A photo with two pages stays whole: what follows its first page
// follows the second one, too.
const moveNote = wrong => {
  const v = $('moveAfter').value, x = +v > 0 && list.find(x => x.no === +v), last = x ? Math.max(...list.filter(y => y.s === x.s).map(y => y.no)) : 0, m = wrong || (last > +v ? t('Pages {n} are on one photo, so this goes after page {last}.', { n: nos(x.s.page), last }) : '');
  $('moveNote').textContent = m; $('moveNote').hidden = !m; $('moveNote').classList.toggle('flag', !!wrong); $('moveAfter').setAttribute('aria-invalid', !!wrong); $('moveGo').disabled = v === '';
};
$('moveAfter').oninput = () => moveNote();
$('moveHere').onsubmit = doing(e => { // the photo of the page named, and all others behind it
  e.preventDefault(); if ($('moveAfter').value === '') return;
  const n = +$('moveAfter').value, ids = going(), to = n > 0 ? list.find(x => x.no === n)?.s.page : undefined;
  const wrong = n && !to ? t('There is no page {n}.', { n }) : ids.includes(to) ? t('Page {n} is one of those to be moved.', { n }) : '';
  if (wrong) { moveNote(wrong); tell(wrong); $('moveAfter').select(); return; }
  $('mover').close(); unselect(ids); return askOrder(ids, to ? nextTo(to, 1) : () => 0);
});
$('moveFirst').onclick = doing(() => { $('mover').close(); const ids = going(); unselect(ids); return askOrder(ids, () => 0); });
// Fills a list anew. The focus stays at the same place in it.
const renew = (box, rows, what) => {
  const k = keyed ? [...box.children].findIndex(l => l.contains(document.activeElement)) : -1; box.replaceChildren(...rows);
  if (k >= 0) box.children[Math.min(k, box.children.length - 1)]?.querySelector(what)?.focus({ focusVisible: true });
};
// What was taken out of the book, the latest first. What an undo took out is not told of as long as a
// redo brings it back.
const outside = () => { const soon = new Set((S.steps?.redo || []).flatMap(s => s.at.map(a => away.get(a.split('/')[0])))); return (S.book?.removed || []).filter(r => !r.undone || !soon.has(away.get(r.shot.id))).reverse(); };
function goneList() {
  const out = outside(); if (!out.length) return $('gone').close();
  // Where it was, by what is there now
  const near = r => { const next = beyond(r.shot.id, 'before'), last = beyond(r.shot.id, 'after'); return next && nos(next.id) ? t('before {what}', { what: called(next.id) }) : last && nos(last.id) ? t('after {what}', { what: called(last.id) }) : ''; };
  const now = out.map(r => r.shot.id + near(r)).join(); if ($('goneList').dataset.now === now) return; $('goneList').dataset.now = now;
  $('goneAll').hidden = out.length < 2;
  renew($('goneList'), out.map((r, k) => {
    const s = r.shot, d = el('div'), i = el('img'), b = el('button', '', t('Put back')); i.loading = 'lazy'; i.src = i.dataset.small = `/removed/${bookId}/${s.id}`; i.alt = '';
    const p = el('button', 'look'); p.append(i); p.setAttribute('aria-label', t('Larger') + t(': ') + [count(s.pages.length || 1), near(r)].filter(Boolean).join(t(', '))); p.setAttribute('aria-expanded', false);
    p.onclick = () => { const big = d.classList.toggle('big'); i.src = i.dataset.small + (big ? '/full' : ''); p.setAttribute('aria-expanded', big); d.scrollIntoView({ block: 'nearest' }); };
    b.setAttribute('aria-label', [`${t('Put back')} ${k + 1}/${out.length}`, count(s.pages.length || 1), near(r)].filter(Boolean).join(t(', ')));
    b.onclick = doing(() => () => { if (!shot(s.id)) { returned = s.page; return change('restore', { shots: [s.id] }, ['Put back: {what}.'], [s.page]); } });
    d.append(p, el('span', 'small', [count(s.pages.length || 1), near(r)].filter(Boolean).join(' · ')), b); return d;
  }), 'button:not(.look)');
}
$('goneAll').onclick = doing(() => { const out = outside().map(r => r.shot.page); return () => { returned = out[0]; return change('restore', { shots: out }, ['Put back: {what}.'], out); }; });
let returned = ''; // the page put back last is where one goes on
$('gone').addEventListener('close', () => { const id = returned; returned = ''; if (id) requestAnimationFrame(() => arrive(id)); });
$('goneBtn').onclick = () => { returned = ''; $('opts').hidden = true; $('optsBtn').setAttribute('aria-expanded', false); $('goneList').dataset.now = ''; modal($('gone')); goneList(); };

// Dragging moves the photo, or everything selected; only files from outside are imported.
let carried = null, spot = null;
const nearest = e => e.target.closest?.('.shot') || e.target.closest?.('#scroll') && [...$('grid').querySelectorAll('.shot')].map(b => { const r = b.getBoundingClientRect(); return [4 * Math.max(r.top - e.clientY, e.clientY - r.bottom, 0) + Math.max(r.left - e.clientX, e.clientX - r.right, 0), b]; }).sort((a, b) => a[0] - b[0])[0]?.[1];
const drop = (box, side) => { for (const b of all('.shot.before,.shot.after')) b.classList.remove('before', 'after'); spot = box && !carried?.includes(box.dataset.id) ? [box.dataset.id, side] : null; if (spot) box.classList.add((side > 0) !== !!S.book.options.swapLR ? 'after' : 'before'); };
$('grid').ondragstart = e => { if (band) return e.preventDefault(); const p = e.target.closest?.('.shot'); if (!p) return; carried = sel.has(p.dataset.id) ? shotsPicked() : [p.dataset.id]; e.dataTransfer.setData('text/plain', ''); e.dataTransfer.effectAllowed = 'move'; };
// Nothing else in here can be dragged: a picture let go over the pages would come in as a file.
addEventListener('dragstart', e => { if (!carried) e.preventDefault(); });
$('grid').ondragend = () => { drop(null); carried = null; };
addEventListener('dragover', e => {
  e.preventDefault();
  const files = !carried && e.dataTransfer.types.includes('Files');
  if (carried || files) {
    const b = carried || $('grid').contains(e.target) ? nearest(e) : null, r = b?.getBoundingClientRect(), end = $('grid').lastElementChild, below = b && e.clientY > end.getBoundingClientRect().bottom; // below them all is the end of the book
    if (below) drop(end, 1); else drop(b, r && (e.clientX > r.left + r.width / 2) !== !!S.book.options.swapLR ? 1 : -1);
  }
  if (files) document.body.classList.toggle('drop', !spot); // where the bar stands, or at the end
  // The browser scrolls near the edge of the pages. Beyond it, where a hand goes on to, nothing would move.
  const s = scroller.getBoundingClientRect(), way = (carried || files) && !narrow.matches && e.clientX > s.left ? (e.clientY > s.bottom ? 1 : e.clientY < s.top ? -1 : 0) : 0; if (way) scroller.scrollTop += way * 24;
});
addEventListener('dragleave', e => { if (!e.relatedTarget) { document.body.classList.remove('drop'); if (!carried) drop(null); } });
addEventListener('drop', doing(e => {
  e.preventDefault(); document.body.classList.remove('drop');
  const files = e.dataTransfer.files; if (!carried) { const to = spot && S.book.shots[nth(spot[0]) + (spot[1] > 0)]?.page || ''; drop(null); if (files.length) act(() => importFiles(files, to))(); return; }
  if (!spot) return;
  const ids = carried; if (sel.has(ids[0])) clear(); // as after moving them in any other way
  return askOrder(ids, nextTo(...spot));
}));

// Viewer: the pages of one photo side by side
let cur = '', curAt = 0, photo = false, Z = 1, scale = 1;
const wrap = $('vWrap'), sheet = $('vMove');
const mine = () => list.filter(x => x.s.page === cur), unread = new Set(); // unread: photos that cannot even be shown
// Whoever looks at pages may move the book: automatic capture waits until the viewer is closed.
let heard = '', opener = null, onward = false; // onward: from here the way led to the shutter
const pause = on => inLine('pause', { on });
function open(id) {
  const first = !$('viewer').open; if (first) { opener = document.activeElement; onward = false; }
  cur = shot(id).page; photo = rounds = false; Z = 1; heard = '';
  if (first) { $('vCaps').replaceChildren(); modal($('viewer')); act(() => pause(true))(); }
  view(); wrap.focus({ focusVisible: keyed }); if (first) tell($('vHold').title);
}
function view() {
  let xs = mine();
  if (!xs.length) { // removed: go on with what is there now
    const all = S.book?.shots || []; cur = all[Math.min(curAt, all.length - 1)]?.page; xs = mine();
    if (!xs.length) return $('viewer').close();
  }
  const s = xs[0].s, ix = curAt = S.book.shots.indexOf(s), last = S.book.shots.length - 1, seen = rtl(s) ? [...xs].reverse() : xs, bare = !xs[0].p || s.made < 0, both = photo || bare;
  const n = nos(cur), swap = S.book.options.swapLR;
  $('vPos').textContent = !n ? (s.status === 'done' ? t('Left out') : t('Photo {n} of {all}', { n: ix + 1, all: last + 1 })) : t(/–/.test(n) ? 'Pages {n} of {all}' : 'Page {n} of {all}', { n, all: total });
  if (heard !== cur) { heard = cur; tell([$('vPos').textContent, ...xs.filter(flawed).map(x => (x.no ? t('Page {n}', { n: x.no }) + t(': ') : '') + trouble(x))].join(t(', ')), 'place'); }
  const waits = S.scanner.auto && S.scanner.status === 'on'; $('vHold').textContent = waits ? t('Automatic capture is paused') : ''; $('vHold').title = waits ? t('Automatic capture goes on when this is closed.') : '';
  // The arrows point the way the book runs, as the keys do.
  dull($('vPrev'), ix === (swap ? last : 0)); dull($('vNext'), ix === (swap ? 0 : last));
  for (const [b, m] of [[$('vPrev'), swap ? 'Next pages' : 'Previous pages'], [$('vNext'), swap ? 'Previous pages' : 'Next pages']]) b.title = t(m);
  const figs = [...both ? [{ src: `/raw/${S.book.id}/${s.id}`, raw: true }] : [], ...bare ? [] : seen.map(x => ({ src: url(x, 'full'), x }))];
  const key = figs.map(f => f.src).join(), torn = s.status === 'error' && /^jpeg/.test(s.error);
  const where = Z > 1 && sheet.dataset.key !== key && [(wrap.scrollLeft + wrap.clientWidth / 2) / wrap.scrollWidth, (wrap.scrollTop + wrap.clientHeight / 2) / wrap.scrollHeight];
  if (sheet.dataset.key !== key) {
    sheet.dataset.key = key;
    sheet.replaceChildren(...figs.map(f => {
      const g = el('figure', f.raw ? 'photo' : ''), i = el('img'); i.src = f.src; i.draggable = false; i.alt = f.raw ? t('Original photo') : t('Page {n}', { n: f.x.no || '–' });
      if (f.x) { g.of = f.x.key; g.map = url(f.x, 'map'); g.dataset.w = f.x.p.w; g.dataset.h = f.x.p.h; g.title = f.x.p.laser ? t('Flattened by laser measurement') : ''; } else {
        const why = () => { unread.add(s.id); g.dataset.w = 4; g.dataset.h = 3; g.replaceChildren(el('p', '', say(s.error) + '\n' + t('Remove it and import the photo again, or retake the page.'))); };
        i.onload = () => { g.dataset.w = i.naturalWidth; g.dataset.h = i.naturalHeight; size(); };
        i.onerror = () => { if (s.status === 'error') { why(); if (cur === s.page) view(); } };
        if (torn) { why(); return g; } // a browser may show nothing at all, and say nothing either
      }
      g.append(i); return g;
    }));
    for (const d of [1, -1]) for (const x of list.filter(x => x.s === S.book.shots[ix + d] && x.p && x.s.made >= 0)) new Image().src = url(x, 'full');
  }
  figs.forEach((f, k) => sheet.children[k].classList.toggle('out', !!f.x?.p.hidden));
  if (both) for (const x of bare ? [] : seen) if (!maps.has(url(x, 'map'))) { const u = url(x, 'map'); maps.set(u, null); fetch(u).then(r => r.ok ? r.json() : null).then(m => { maps.set(u, m); if ($('viewer').open) size(); }).catch(() => maps.delete(u)); }
  sheet.classList.toggle('busy', s.status === 'queued'); $('vCaps').classList.toggle('two', !bare && xs.length > 1); $('vCaps').classList.toggle('photo', both); size();
  if (where) { wrap.scrollLeft = where[0] * wrap.scrollWidth - wrap.clientWidth / 2; wrap.scrollTop = where[1] * wrap.scrollHeight - wrap.clientHeight / 2; } // the same part of the next page
  $('vState').textContent = s.status === 'queued' ? t('In progress…') : '';
  // A photo that cannot even be shown: nothing about its look can be changed.
  const lost = unread.has(s.id); captions(bare ? [] : seen, s.status !== 'error' ? '' : lost ? s.name || '' : file(s) + say(s.error)); aside();
  $('vLook').disabled = lost; looksOf(xs);
  $('vCompare').setAttribute('aria-pressed', photo); $('vCompare').disabled = bare;
  const others = toCheck.filter(x => x.s !== s).length; $('vFlag').hidden = !others; $('vFlagN').textContent = `(${others})`;
  for (const b of [$('vRe'), $('vIns')]) b.title = S.scanner.status === 'on' ? '' : t('The scanner is connected first.');
  $('vDel').textContent = t(xs.length > 1 ? 'Remove both pages' : 'Remove');
  const skips = xs.some(x => flawed(x) && x.gap?.to > x.gap?.from && !astray(x)); $('vIns').hidden = !skips;
  $('vRe').classList.toggle('primary', !skips && xs.some(x => flawed(x) && (!x.p || flawsOf(x).some(f => f !== 'tiny' && f !== 'error'))));
}
// What the panel for colors and rotation shows of these pages
function looksOf(xs) {
  const has = new Set(xs.filter(x => x.p).map(x => (x.s.override || S.book.options).color)); press($('lColor'), has.size === 1 ? [...has][0] : ''); $('lOwn').disabled = !xs.some(x => x.s.override);
}
// What is said about each page. It stays the same element while pages are worked on, or a click
// could miss its button.
function captions(xs, wrong) {
  const row = $('vCaps'), n = wrong ? 1 : xs.length;
  while (row.children.length > n) row.lastChild.remove();
  while (row.children.length < n) {
    const d = el('div'), k = row.children.length, fine = el('button', 'fine'); fine.append(el('span', '', t('Page is fine')), el('kbd', '', 'F'));
    fine.onclick = doing(() => { const xs = mine(); return isFine((rtl(xs[0].s) ? xs.reverse() : xs)[k]); }); d.append(el('span', 'flag'), fine); row.append(d);
  }
  [...row.children].forEach((d, k) => {
    const [m, fine] = d.children, x = xs[k], bad = !!wrong || !!x && flawed(x), name = !x ? '' : x.no ? t('Page {n}', { n: x.no }) : t('Left out');
    m.textContent = wrong || (bad ? (xs.length > 1 || !x.no ? name + t(': ') : '') + trouble(x) : x.no ? '' : name); m.classList.toggle('flag', bad); fine.hidden = !x || !bad; if (!x) return;
    fine.lastChild.style.visibility = x.key === mine().find(flawed)?.key ? '' : 'hidden'; // it keeps its room
    fine.setAttribute('aria-label', t('Page is fine') + t(', ') + (x.no || xs.length < 2 ? name : t(k ? 'Right page' : 'Left page')));
  });
}
const isFine = x => { const id = x.s.page, run = askFine([x]); return async () => {
  await run();
  if (cur === id && !mine().some(flawed)) nextFlag();
  if (!toCheck.length) { $('toastMsg').textContent += t(' ') + t('Nothing is left to check.'); tell($('toastMsg').textContent); }
  if (keyed) ([...$('vCaps').querySelectorAll('.fine')].find(usable) || wrap).focus({ focusVisible: true });
}; };
// Beside the photo, both are enlarged around the same place. Each page brings a grid of places with
// it that says where they are in the photo.
const maps = new Map(), eye = { k: 0, u: .5, v: .5 }; let fits = 1; // eye: the page and the place on it in the middle
const pair = () => { const [raw, ...pages] = sheet.children; return photo && raw?.classList.contains('photo') && +raw.dataset.w && pages.length && pages.every(g => maps.get(g.map)) ? { raw, pages } : null; };
function placed(m, u, v) {
  const n = 5, i = Math.max(0, Math.min(n - 2, Math.floor(u * (n - 1)))), j = Math.max(0, Math.min(n - 2, Math.floor(v * (n - 1)))), a = u * (n - 1) - i, b = v * (n - 1) - j;
  return [0, 1].map(d => { const g = (x, y) => m[2 * ((j + y) * n + i + x) + d]; return (g(0, 0) * (1 - a) + g(1, 0) * a) * (1 - b) + (g(0, 1) * (1 - a) + g(1, 1) * a) * b; });
}
function look(raw, pages) {
  eye.k = Math.min(eye.k, pages.length - 1);
  const W = (wrap.clientWidth - 4) / 2, H = wrap.clientHeight, g = pages[eye.k], m = maps.get(g.map), w = g.dataset.w * fits * Z, h = g.dataset.h * fits * Z, rw = +raw.dataset.w, rh = +raw.dataset.h;
  const [a, b, c] = [placed(m, 0, .5), placed(m, 1, .5), placed(m, eye.u, eye.v)], q = w / Math.hypot((b[0] - a[0]) * rw, (b[1] - a[1]) * rh);
  const put = (f, w, h, x, y) => Object.assign(f.firstChild.style, { width: w + 'px', height: h + 'px', left: W / 2 - x * w + 'px', top: H / 2 - y * h + 'px' });
  pages.forEach(p => p.hidden = p !== g); put(g, w, h, eye.u, eye.v); put(raw, rw * q, rh * q, c[0], c[1]);
  return { w, h };
}
const aim = (k, u, v, n) => { // over the edge of a page lies the other one
  if (u < 0 && k > 0) { k--; u++; } else if (u > 1 && k < n - 1) { k++; u--; }
  Object.assign(eye, { k, u: Math.max(0, Math.min(1, u)), v: Math.max(0, Math.min(1, v)) });
};
function under(x, y, { raw, pages }) { // the place on a page that shows at a point of the window
  const at = f => { const r = f.firstChild.getBoundingClientRect(); return [(x - r.left) / r.width, (y - r.top) / r.height]; };
  if (x > raw.getBoundingClientRect().right) { const n = pages.findIndex(g => !g.hidden && x <= g.getBoundingClientRect().right), k = n < 0 ? pages.length - 1 : n, [u, v] = at(pages[k]); return { k, u, v }; }
  const [fx, fy] = at(raw); let best = { d: 9 };
  pages.forEach((g, k) => { for (let i = 0; i < 1681; i++) { const u = i % 41 / 40, v = (i / 41 | 0) / 40, [a, b] = placed(maps.get(g.map), u, v), d = Math.hypot(a - fx, b - fy); if (d < best.d) best = { d, k, u, v }; } });
  return best;
}
let zoomed = 1; // what was said last
function size() { // fit everything into the window, then enlarge
  const two = pair(); wrap.classList.toggle('linked', !!two && Z > 1);
  if (!two || Z <= 1) for (const f of sheet.children) { f.hidden = false; f.firstChild.removeAttribute('style'); }
  const g = [...sheet.children], W = wrap.clientWidth - 24, H = wrap.clientHeight - 24, box = f => [+f.dataset.w || 4, +f.dataset.h || 3];
  const raw = g.filter(f => f.classList.contains('photo')), pages = g.filter(f => !raw.includes(f)), room = raw.length && pages.length ? (W - 14) / 2 : W;
  for (const part of [raw, pages]) {
    if (!part.length) continue;
    fits = Math.min((room - 3 * (part.length - 1)) / part.reduce((n, f) => n + box(f)[0], 0), H / Math.max(...part.map(f => box(f)[1])));
    const k = fits * Z, on = two && Z > 1;
    for (const f of part) { f.style.width = on ? '' : box(f)[0] * k + 'px'; f.style.height = on ? '' : box(f)[1] * k + 'px'; }
    scale = k * devicePixelRatio;
  }
  if (two && Z > 1) look(two.raw, two.pages);
  wrap.classList.toggle('zoomed', Z > 1); const now = Math.round(scale * 100) + '%'; if (Z !== zoomed) { zoomed = Z; tell(now, 'zoom'); }
}
function enlarge(z, x, y) { // around a point that stays where it is
  if (unread.has(mine()[0]?.s.id)) return;
  const two = pair(), r = wrap.getBoundingClientRect(), s = sheet.getBoundingClientRect();
  if (two) {
    const p = x === undefined ? { ...Z > 1 ? eye : { k: 0, u: .5, v: .5 } } : under(x, y, two); Z = Math.max(1, Math.min(8, z)); Object.assign(eye, p); size();
    if (Z > 1 && x !== undefined) { const { w, h } = look(two.raw, two.pages); aim(p.k, p.u - (x - r.left - r.width * (x < r.left + r.width / 2 ? .25 : .75)) / w, p.v - (y - r.top - r.height / 2) / h, two.pages.length); look(two.raw, two.pages); }
    return;
  }
  x ??= r.left + r.width / 2; y ??= r.top + r.height / 2;
  const fx = (x - s.left) / s.width, fy = (y - s.top) / s.height;
  Z = Math.max(1, Math.min(8, z)); size();
  const q = sheet.getBoundingClientRect(); wrap.scrollLeft += q.left + fx * q.width - x; wrap.scrollTop += q.top + fy * q.height - y;
}
new ResizeObserver(() => $('viewer').open && size()).observe(wrap);
const step = d => { const n = S.book.shots[nth(cur) + d]; if (n) { cur = n.page; view(); } else tell(t('That was the last step.')); };
const goTo = i => { const s = S.book.shots.at(i); if (s && s.page !== cur) { cur = s.page; view(); } };
const flagged = () => { const i = first(cur); return [...list.slice(i + 1), ...list.slice(0, i)].find(x => x.s.page !== cur && flawed(x))?.s.page; };
const nextFlag = () => { const id = flagged(); if (id) { round = cur = id; rounds = true; view(); } };
// Whoever stopped checking, to take a page again for one, goes on there and not from the start.
let round = '', rounds = false; // where, and whether that goes on now
const check = xs => { const id = (xs.find(x => first(x.s.page) >= first(round)) || xs[0])?.s.page; if (id) { open(id); round = id; rounds = true; } };
const compare = () => { // enlarged, it goes on where one looks
  if ($('vCompare').disabled) return;
  const r = wrap.getBoundingClientRect(), x = r.left + r.width / 2, y = r.top + r.height / 2, pages = [...sheet.children].filter(g => !g.classList.contains('photo'));
  if (Z > 1 && !photo && pages.length) { const k = Math.max(0, pages.findLastIndex(g => g.getBoundingClientRect().left <= x)), q = pages[k].getBoundingClientRect(); aim(k, (x - q.left) / q.width, (y - q.top) / q.height, 1); }
  photo = !photo; view(); tell(t(photo ? 'The photo is shown beside the pages.' : 'The photo is hidden again.'), 'photo');
  if (Z > 1 && !photo && sheet.children[eye.k]) { const q = sheet.children[eye.k].getBoundingClientRect(); wrap.scrollLeft += q.left + eye.u * q.width - x; wrap.scrollTop += q.top + eye.v * q.height - y; }
};
// What it looks like. One that lies upside down has its pages the other way round as well.
const paint = c => o => { o.color = c; };
const quarter = o => { const r = S.book.options.rotate, by = (o.turn + o.rotate - r + 450) % 360, over = by === 180; o.rotate = over ? (r + 180) % 360 : r; o.turn = over ? 0 : by; };
// Changes how photos look, starting from what they look like when it is their turn.
const restyle = (what, make) => {
  const b = bookId, ids = $('viewer').open ? [cur] : shotsPicked(), name = words(about(ids));
  return () => {
    const own = [];
    for (const s of b === bookId ? ids.map(shot).filter(Boolean) : []) {
      const was = JSON.stringify(s.override || S.book.options), o = JSON.parse(was); make?.(o);
      if (make ? JSON.stringify(o) !== was : s.override) own.push({ shot: s.id, ...(make && { options: o }) });
    }
    return own.length && change('options', { own }, [what, { what: name }], ids, true);
  };
};
$('lColor').onclick = doing(e => { const c = e.target.dataset.v; return c && restyle('Colors changed: {what}.', paint(c)); });
$('lRot').onclick = doing(() => restyle('Rotated: {what}.', quarter)); $('lOwn').onclick = doing(() => restyle('Settings of the book used: {what}.'));
$('warn').onclick = () => check(toCheck);
// What stands over the live picture is a way to the page it is about, too.
const openFlaw = id => shot(id) && open(id);
$('shot').onclick = e => { const k = [...$('shot').querySelectorAll('.woe')].indexOf(e.target.closest('.woe')), w = stillWarned(); if (k >= 0 && w.length) k && w.length > 2 ? check(toCheck) : openFlaw(w[Math.min(k, w.length - 1)].id); };
$('vPrev').onclick = () => step(S.book.options.swapLR ? 1 : -1); $('vNext').onclick = () => step(S.book.options.swapLR ? -1 : 1); $('vClose').onclick = () => $('viewer').close(); $('vFlag').onclick = nextFlag; $('vCompare').onclick = compare;
$('vMore').onclick = e => photoMenu(e, cur);
$('viewer').onclose = () => {
  act(() => pause(false))(); $('looks').shut();
  const x = mine()[0]; sheet.replaceChildren(); sheet.dataset.key = '';
  if (x) { focusKey = x.s.page; grid(); }
  // That the viewer is closed may be heard of later than what was done after it. Whoever has gone
  // on by then stays where they are.
  if (onward || ![opener, document.body].includes(document.activeElement)) return;
  if (x && keyed && opener === $('lastPages') && x.s === newestShot() && usable(opener)) opener.focus({ focusVisible: true });
  else if (x) {
    // One goes on where one looked last. Only a look at the last capture leaves the pages as they are.
    const p = cards.get(cur); p?.focus({ focusVisible: keyed, preventScroll: true }); if (opener === $('lastPages') && x.s === newestShot()) return;
    p?.scrollIntoView({ block: 'nearest' }); if (p && !visible(cur)) p.scrollIntoView({ block: 'center' }); follow &&= low(); point(p);
  }
};
// Shows for a moment which one it is.
const point = p => { p?.classList.remove('here'); void p?.offsetWidth; p?.classList.add('here'); };
$('grid').addEventListener('animationend', e => e.target.classList.remove('here'));
let pan = null;
const shove = (from, dx, dy) => { const two = pair(), { w, h } = look(two.raw, two.pages); aim(from.k, from.u - dx / w, from.v - dy / h, two.pages.length); look(two.raw, two.pages); };
const nudge = (x, y) => { const dx = x * wrap.clientWidth / 8, dy = y * wrap.clientHeight / 8; if (wrap.classList.contains('linked')) shove({ ...eye }, -dx, -dy); else { wrap.scrollLeft += dx; wrap.scrollTop += dy; } };
wrap.onpointerdown = e => { if (e.button || mac && e.ctrlKey) return; pan = { beside: e.target === wrap, x: e.clientX, y: e.clientY, l: wrap.scrollLeft, t: wrap.scrollTop, eye: { ...eye }, far: false }; wrap.setPointerCapture(e.pointerId); };
wrap.onpointermove = e => { if (!pan) return; const dx = e.clientX - pan.x, dy = e.clientY - pan.y; if (Math.hypot(dx, dy) > 4) pan.far = true; if (pan.far && Z > 1) { wrap.classList.add('drag'); if (wrap.classList.contains('linked')) return shove(pan.eye, dx, dy); wrap.scrollLeft = pan.l - dx; wrap.scrollTop = pan.t - dy; } };
// A click enlarges, and the second half of a double click does not take that back. Beside the pages it leads out.
let grew = -1e9;
wrap.onpointerup = e => { const p = pan; pan = null; wrap.classList.remove('drag'); if (!p || p.far || e.timeStamp - grew < 400) return; if (p.beside && Z === 1) return $('viewer').close(); grew = e.timeStamp; enlarge(Z > 1 ? 1 : 2.5, e.clientX, e.clientY); };
wrap.onpointercancel = () => { pan = null; wrap.classList.remove('drag'); };
// Two fingers, or the wheel with the command key, make something larger, around the point where they are.
// WebKit tells of fingers in its own way.
function pinch(e, by) {
  let k = 1;
  e.addEventListener('wheel', w => { if (!w.ctrlKey && !w.metaKey) return; w.preventDefault(); by(Math.exp(-Math.max(-40, Math.min(40, w.deltaY * (w.deltaMode ? 30 : 1))) / 100), w.clientX, w.clientY); }, { passive: false });
  e.addEventListener('gesturestart', g => { g.preventDefault(); k = 1; }); e.addEventListener('gesturechange', g => { g.preventDefault(); by(g.scale / k, g.clientX, g.clientY); k = g.scale; });
}
pinch(wrap, (k, x, y) => enlarge(Z * k, x, y));
// Enlarged, one reads page by page: after the left one comes the right one, unless that was in view
// as well, and then the next photo. The next page begins at its top, or at its end on the way back.
const shownPages = () => { const s = mine()[0]?.s; return s && rtl(s) ? mine().reverse() : mine(); };
function readOnward(d) {
  const mid = wrap.getBoundingClientRect().left + wrap.clientWidth / 2, boxes = () => [...sheet.children].filter(g => !g.classList.contains('photo')), linked = wrap.classList.contains('linked');
  const seen = shownPages(), g = boxes(), k = linked ? eye.k : Math.max(0, g.findLastIndex(g => g.getBoundingClientRect().left <= mid)), r = g[k]?.getBoundingClientRect(), u = linked ? eye.u : r ? Math.max(0, Math.min(1, (mid - r.left) / r.width)) : .5;
  let x = mine()[mine().findIndex(x => x.key === seen[k]?.key) + d];
  const to = seen.findIndex(y => y.key === x?.key), q = g[to]?.getBoundingClientRect(), half = wrap.clientWidth / 2;
  if (!q || !linked && Math.min(q.right, mid + half) - Math.max(q.left, mid - half) > .9 * q.width) { const was = cur; step(d); if (cur === was) return; x = mine().at(d > 0 ? 0 : -1); }
  Object.assign(eye, { k: Math.max(0, shownPages().findIndex(y => y.key === x.key)), u, v: d > 0 ? 0 : 1 }); size();
  const p = boxes()[eye.k]?.getBoundingClientRect(); if (p && !wrap.classList.contains('linked')) { wrap.scrollLeft += p.left + u * p.width - mid; wrap.scrollTop = d > 0 ? 0 : wrap.scrollHeight; }
}
// The wheel turns the pages where nothing is left to scroll: one notch, one photo. A touchpad sends many
// small steps and goes on after the fingers have left, slower and slower. All of that is one push,
// unless it goes on as fast as before, or gets faster again after it was slower.
const roll = { turned: false, t: -1e9, at: -1e9, gap: 0, close: 0, d: 0, sum: 0, v: 0, top: 0, low: 0, done: true }; let notch;
// Notes a step of the wheel at time `t`, and returns whether it begins another push.
function push(r, t, d) {
  const gap = Math.max(4, t - r.t), since = t - r.at, size = Math.abs(d), far = Math.exp(-gap / 80); r.v = r.v * far + size / gap * (1 - far); r.top = Math.max(r.top, r.v); if (r.v < .6 * r.top) r.low = Math.min(r.low, r.v);
  const anew = gap > 200 || d * r.d < 0; r.close = anew ? 0 : r.close + (gap < 30); // a mouse does not send several so close together
  const notches = gap > 70 && r.gap > 50 && r.close < 3 && size >= .9 * Math.abs(r.d) && since > 90, on = since > (r.close < 3 ? 320 : 500) && r.v > .8 * r.top, again = since > 150 && r.v > 1.6 * r.low + .1;
  const yes = anew || r.done && (notches || on || again); if (yes) Object.assign(r, { sum: 0, done: false }); Object.assign(r, { t, d, gap }); r.sum += d; return yes;
}
const pushed = r => Object.assign(r, { done: true, at: r.t, top: r.v, low: 1e9 });
const scrolls = (e, d) => { for (; e; e = e.parentElement) { if (/auto|scroll/.test(getComputedStyle(e).overflowY) && (d > 0 ? e.scrollTop + e.clientHeight < e.scrollHeight - 1 : e.scrollTop > 0)) return true; if (e === $('viewer')) return false; } };
$('viewer').addEventListener('wheel', e => {
  if (e.ctrlKey || e.metaKey || pan || e.target.closest('.pop')) return;
  const flat = Math.abs(e.deltaX) > Math.abs(e.deltaY), d = (flat ? e.deltaX * (S.book.options.swapLR ? -1 : 1) : e.deltaY) * (e.deltaMode ? 30 : 1); if (!d) return;
  const first = push(roll, e.timeStamp, d), big = Z > 1 && wrap.contains(e.target); clearTimeout(notch);
  if (first) roll.turned = false; else if (roll.turned) return e.preventDefault(); // the rest of it does not move the next page
  // Enlarged, it moves the page, and only another push at its end leads to the next one, which begins at its top.
  if (big && wrap.classList.contains('linked')) { e.preventDefault(); if (flat || (d > 0 ? eye.v < 1 : eye.v > 0)) { shove({ ...eye }, -e.deltaX, -e.deltaY); return pushed(roll); } }
  else if (flat ? big : scrolls(e.target, d)) return pushed(roll);
  e.preventDefault(); if (roll.done) return;
  const go = () => { pushed(roll); roll.turned = true; Z > 1 ? readOnward(Math.sign(d)) : step(Math.sign(d)); };
  if (Math.abs(roll.sum) >= 30) go(); else if (first && Math.abs(d) >= 3) notch = setTimeout(go, 60); // a slow notch of a mouse is a small step, but the only one
}, { passive: false });
// Who goes from one to the next that is marked goes on so.
$('vDel').onclick = doing(() => { const ids = S.book.shots.map(s => s.page), i = ids.indexOf(cur), run = askRemove([cur]); if (ids.length < 2) return run; const on = rounds && round === cur && flagged(), next = heard = cur = on || ids[i + 1] || ids[i - 1]; if (on) round = on; view();
  return async () => { await run(); if ($('viewer').open && heard === next) { heard = ''; view(); } }; }); // where one is then is said when the numbers are right
// Who wants a photo wants the scanner, too.
const online = async () => {
  if (S.scanner.status === 'on') return true;
  await connect(); await refresh();
  for (let i = 1; S.scanner.status === 'connecting' && i < 1200; i++) { await new Promise(f => setTimeout(f, 100)); if (i % 10 === 0) await refresh(); }
  return S.scanner.status === 'on';
};
// Where the next thing to do is to press Space, that has to take the photo.
const toShutter = shown => {
  if (shown) { onward = true; if (narrow.matches) $('view').scrollIntoView({ block: 'start' }); } // what the next photo is for is said there
  if (keyed && S.scanner.status === 'on' && !$('shoot').disabled) { onward = true; $('shoot').focus({ focusVisible: true }); }
};
// What the next photo is for: it takes the place of a page, or goes before one. The scanner waits
// with automatic capture until that is done and the book lies open at its end again.
const meant = (replace = '', before = '') => inLine('target', { book: bookId, replace, before });
const aimed = async (...how) => { const b = bookId; if (!await online()) return; await landed(); if (b !== bookId) return; if (!S.scanner.retake && !S.scanner.before) fromEnd = follow; strayed ||= follow; follow = false; await meant(...how); toShutter(true); };
const retake = act(id => aimed(id)), insert = act(id => aimed('', id));
$('vRe').onclick = () => { $('viewer').close(); retake(cur); };
$('vIns').onclick = () => { $('viewer').close(); insert(cur); };
const over = act(async () => {
  if (S.scanner.taking) { await landed(); await refresh(); } // that photo was still for it
  if (S.scanner.retake || S.scanner.before) { tell(t('Cancelled.')); await meant(); }
  if (!fromEnd) return; // one had gone elsewhere before
  if (!narrow.matches) toEnd(); strayed = fromEnd = false;
});
// While a photo is on its way, it is the one that is meant.
$('lastRe').onclick = act(async () => { if (S.scanner.taking) { await landed(); await refresh(); } if (newestShot()) await retake(newestShot().page); });

// Scanner
let waiting = '', lulled;
let left = true, asked = false, begun = false, greeted = false, frames = false, seq = 0; // left: disconnected on purpose
const stageOn = () => S.scanner.status !== 'off' || !left && !!S.scanner.error;
function scanPane(on, was) {
  const c = S.scanner, b = S.book, show = stageOn();
  if (c.status !== 'off') left = false;
  document.body.classList.toggle('scan', show); $('scan').hidden = !show;
  if (!show) { frames = false; return; }
  if (on && !was) { asked = !!b?.shots.length; begun = greeted = false; }
  if (on && !live) stream();
  if (!on) { frames = false; $('preview').hidden = true; $('shot').hidden = true; }
  $('viewMsg').hidden = frames;
  $('viewText').textContent = on ? t('Waiting for a picture…') : c.status === 'connecting' ? t('Connecting…') : say(c.error);
  $('viewMore').textContent = c.status === 'connecting' && mac ? t('macOS asks for your password, because only an administrator may read the scanner directly.') : '';
  $('viewGo').hidden = c.status !== 'off'; $('viewGo').textContent = t('Connect again');
  // The bar below the picture: what the next photo is for, or what went wrong.
  const ours = on && b && c.book === b.id, armed = ours && shot(c.retake), wrong = on && !armed && c.error, ahead = ours && (shot(c.before) || beyond(c.before, 'before')), waits = armed || ahead;
  $('armed').hidden = !wrong && !waits && !(ours && c.held); $('armed').classList.toggle('wrong', !!wrong); $('disarm').hidden = !!wrong;
  const word = t(waits ? 'Cancel' : 'Switch on'); if ($('disarm').dataset.now !== word) { $('disarm').dataset.now = word; $('disarm').replaceChildren(word, ...waits ? [el('kbd', '', 'Esc')] : []); }
  const m = $('armed').hidden ? '' : wrong ? say(c.error) + (c.unsaved ? t(' ') + t('{n} {n|photo waits|photos wait} in memory until this is fixed.', { n: c.unsaved }) : '') + (c.dropped ? t(' ') + t('{n} {n|photo|photos} found no room and must be taken again.', { n: c.dropped }) : '')
    : armed ? t('Retaking {what}. Open the book there and press Space.', { what: inBook(armed.page) })
    : ahead ? t('The next photo goes before {what}. Open the book at the missing place and press Space.', { what: inBook(ahead.page) })
    : t('Go back to where you stopped, then switch automatic capture on.');
  if ($('armedMsg').textContent !== m) { $('armedMsg').textContent = m; if (stage.hidden) tell(m); }
  const pics = wrong || !waits ? [] : list.filter(x => x.s === waits).map(x => x.p && url(x, 'thumb') || `/raw/${b.id}/${x.s.id}`);
  if ($('armedPics').dataset.now !== pics.join()) { $('armedPics').dataset.now = pics.join(); $('armedPics').replaceChildren(...(waits && rtl(waits) ? [...pics].reverse() : pics).map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  $('auto').checked = c.auto; $('auto').disabled = !on || !!waits; $('view').classList.toggle('auto', on && c.auto);
  $('shoot').disabled = !on; $('shoot').title = on ? '' : t('The scanner is not connected.'); $('sShoot').disabled = !on;
  $('shootName').textContent = t(armed ? 'Retake' : c.auto ? 'Capture now' : 'Capture');
  if (c.taking) { begun = true; overlay(t('Hold still…'), 'hold', 15000); } else if ($('shot').className === 'hold' && begun) lasting();
  // Where nothing happens although pages are to be taken by themselves, say what to do.
  const lull = on && c.auto && stage.hidden && !c.taking ? `${b?.id} ${newest}` : '';
  if (lull !== waiting) { waiting = lull; clearTimeout(lulled); if ($('shot').className === 'lull') $('shot').hidden = true; if (lull) lulled = setTimeout(() => { if (waiting && !elsewhere()) overlay(t('Waiting for the page to be turned. If this one is still missing, press Space.'), 'lull', 0); }, 9000); }
  if (frames && !begun && !greeted) { greeted = true; if (!elsewhere()) overlay(t(c.auto ? 'Ready. Turn a page.' : 'Ready. Press Space.'), 'ready', 6000); }
  if (begun) asked = false;
  // Where new pages go is said only where that may not be what one thinks. Another window may have the scanner work for another book.
  const other = on && c.book && c.book !== b?.id && S.books.find(x => x.id === c.book), ask = !other && asked && total > 0;
  $('target').hidden = !$('armed').hidden || !other && !ask; $('freshBook').hidden = !ask;
  $('targetMsg').textContent = other ? t('New pages go to “{book}”.', { book: other.title }) : ask ? t('New pages are added to “{book}”, which has {n} already.', { book: b.title, n: count(total) }) : '';
  $('light').textContent = c.light > 0 ? '+' + c.light : String(c.light).replace('-', '−');
  $('dim').disabled = $('lit').disabled = !on; dull($('dim'), c.light <= -5); dull($('lit'), c.light >= 5);
  $('unplug').hidden = !on; $('viewShut').hidden = c.status !== 'off';
}
// The capture taken last, which is not the last one of the book after a retake. Its place stays
// the same while it is worked on, so that nothing below jumps.
const newestShot = () => S.book && (shot(newest) || S.book.shots.at(-1));
function lastPane() {
  const s = newestShot(), box = $('lastPages'); $('last').hidden = !s || $('scan').hidden; if (!s) return;
  const xs = list.filter(x => x.s === s), fail = s.status === 'error', busy = !fail && s.made < 0;
  $('lastName').textContent = t('Last capture') + t(': ') + (busy ? t('In progress…') : fail ? t('Failed') : called(s.id));
  $('lastRe').disabled = S.scanner.status !== 'on' || !!shot(S.scanner.retake);
  box.classList.toggle('busy', busy || s.status === 'queued');
  box.onclick = () => open(s.page);
  if (box.dataset.book !== bookId) { box.dataset.book = bookId; box.dataset.key = ''; box.replaceChildren(); }
  if (busy) return;
  const seen = rtl(s) ? [...xs].reverse() : xs, src = fail ? [`/raw/${bookId}/${s.id}`] : seen.map(x => url(x, 'full'));
  if (box.dataset.key !== src.join()) { box.dataset.key = src.join(); box.replaceChildren(...src.map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  [...box.children].forEach((i, k) => { i.classList.toggle('bad', fail || flawed(seen[k])); i.dataset.of = seen[k]?.key || ''; });
}
async function stream() {
  live = true;
  while (S.scanner.status === 'on') {
    try {
      const r = await fetch('/preview?seq=' + seq);
      if (r.status !== 200) { await new Promise(f => setTimeout(f, 200)); continue; }
      seq = +r.headers.get('X-Seq');
      if (frozen) continue; // the projected picture is frozen
      const u = URL.createObjectURL(await r.blob()), im = stage.hidden ? $('preview') : $('sImg');
      await new Promise(f => { im.onload = im.onerror = f; im.src = u; });
      URL.revokeObjectURL(u); if (S.scanner.status !== 'on') break; // it went while the picture was on its way
      im.hidden = false; if (im === $('sImg')) fit();
      if (!frames && S.scanner.status === 'on') { frames = true; scanPane(true, true); }
      if (document.hidden) await new Promise(f => setTimeout(f, 500));
    } catch { await new Promise(f => setTimeout(f, 1000)); }
  }
  live = false;
}
// Requests go out one after another, so that the last word counts.
let turnstile = Promise.resolve();
const inLine = (what, body) => { const p = turnstile.then(() => api('scanner/' + what, body)); turnstile = p.catch(() => {}); return p; };
// What the photo is for has been said before: the page to be taken again, or the place it goes to.
const shoot = act(async () => { hush(); S.scanner.taking = true; try { await inLine('shoot', { book: bookId }); } finally { poke(); } });
// Reached by the keys, the shutter has the focus once there is one.
let joining = false;
const connect = act(async () => { left = false; await inLine('open', { book: bookId }); await api('scanner/connect', {}); });
const join = act(async () => { const by = keyed; await connect(); await refresh(); if (!by) return; joining = S.scanner.status === 'connecting'; if (joining) $('scan').focus({ focusVisible: false }); else toShutter(); });
$('shoot').onclick = shoot; $('connect').onclick = $('viewGo').onclick = join;
$('unplug').onclick = act(async () => { left = true; $('prefs').shut(); await api('scanner/disconnect', {}); }); $('viewShut').onclick = act(async () => { left = true; await refresh(); });
const automatic = on => inLine('auto', { book: bookId, on });
$('auto').onchange = act(e => automatic(e.target.checked));
$('disarm').onclick = act(() => S.scanner.retake || S.scanner.before ? over() : automatic(true));
const light = d => act(() => api('scanner/light', { light: S.scanner.light + d }));
$('dim').onclick = light(-1); $('lit').onclick = light(1);

// Projector: the live picture fills the screen; it can be turned, enlarged, frozen and drawn on.
let frozen = false, pen = '', idle, shape = '';
const V = { a: +kept.turn || 0, z: 1, x: 0, y: 0 }, stage = $('stage');
const word = m => t(', ') + t(m); // `t` is a transform below
function fit() {
  const im = $('sImg'), n = im.naturalWidth, m = im.naturalHeight, W = stage.clientWidth, H = stage.clientHeight;
  if (!n) return;
  const odd = V.a % 180 !== 0, k = Math.min(W / (odd ? m : n), H / (odd ? n : m)), w = n * k, h = m * k;
  // Keep some of the picture in view.
  const lx = Math.max(0, ((odd ? h : w) * V.z - W) / 2), ly = Math.max(0, ((odd ? w : h) * V.z - H) / 2);
  V.x = Math.max(-lx, Math.min(lx, V.x)); V.y = Math.max(-ly, Math.min(ly, V.y));
  const t = `${w},${h},${V.a},${V.z},${V.x},${V.y}`;
  if (t === shape) return;
  shape = t; V.w = w;
  const s = $('sMove').style; s.width = w + 'px'; s.height = h + 'px';
  s.transform = `translate(${V.x}px,${V.y}px) rotate(${V.a}deg) scale(${V.z}) translate(-50%,-50%)`;
  $('sInk').setAttribute('viewBox', `${-1} ${-m / n} 2 ${2 * m / n}`);
  const now = Math.round(V.z * 100) + '%'; $('sZoom').textContent = now; $('sZoom').setAttribute('aria-label', now + word('Fit to window')); if (V.z !== V.said) { V.said = V.z; tell(now, 'zoom'); }
}
const mid = e => { const r = stage.getBoundingClientRect(); return [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2]; };
function zoom(k, x = 0, y = 0) { // around a point that stays where it is
  const z = Math.max(1, Math.min(8, V.z * k)); k = z / V.z;
  V.x = x - (x - V.x) * k; V.y = y - (y - V.y) * k; V.z = z; fit();
}
const slide = (x, y) => { V.x += x * stage.clientWidth / 8; V.y += y * stage.clientHeight / 8; fit(); };
function turn() { V.a = (V.a + 90) % 360; keep('turn', String(V.a)); [V.x, V.y] = [-V.y, V.x]; fit(); tell(t('Rotate') + t(': ') + V.a + '°', 'turn'); }
function freeze(on) { frozen = on; $('sFreeze').setAttribute('aria-pressed', on); $('sHold').hidden = !on; }
function draw(c) {
  pen = c; stage.classList.toggle('pen', !!c); $('sPen').setAttribute('aria-pressed', !!c); $('sInks').hidden = !c; drawn();
  for (const b of $('sInks').querySelectorAll('[data-ink]')) b.setAttribute('aria-pressed', b.dataset.ink === c);
}
// What is drawn stays when the pen is put away, and so do the ways to be rid of it.
const drawn = () => { $('sUndo').hidden = $('sClear').hidden = !pen && !$('sInk').children.length; };
function wake() { stage.classList.remove('idle'); clearTimeout(idle); idle = setTimeout(() => { if (!keyed || !stage.contains(document.activeElement)) stage.classList.add('idle'); }, 3000); }
const behind = on => { for (const e of document.querySelectorAll('header,main')) e.inert = on; };
$('project').onclick = act(async () => {
  V.z = 1; V.x = V.y = 0; shape = '';
  $('sImg').src = ''; stage.hidden = false; hush(); /* it is for those who look on */ seat(); behind(true); wake(); $('sFreeze').focus({ focusVisible: keyed });
  await pause(true); // moving things under the camera must not fill the book
});
function leave() {
  if (document.fullscreenElement) document.exitFullscreen();
  stage.hidden = true; behind(false); freeze(false); $('sInk').replaceChildren(); draw(''); hush(); seat(); $('project').focus();
  act(() => pause(false))();
}
const full = () => { if (document.fullscreenElement) document.exitFullscreen(); else stage.requestFullscreen?.().catch(() => toast(t('This window has no full-screen mode of its own. Please use the green button at its top left.'))); };
$('sRot').onclick = turn; $('sIn').onclick = () => zoom(1.25); $('sOut').onclick = () => zoom(.8); $('sZoom').onclick = () => { V.z = 1; fit(); };
$('sFreeze').onclick = () => freeze(!frozen); $('sPen').onclick = () => draw(pen ? '' : '#e5281f'); $('sFull').onclick = full; $('sClose').onclick = leave;
// Whoever comes to the front has the scanner.
addEventListener('focus', () => { if (S && bookId && S.scanner.status === 'on' && S.scanner.book !== bookId) act(() => inLine('open', { book: bookId }))(); });
// What is on the screen is what is kept, so a frozen picture goes on first.
$('sShoot').onclick = act(async () => { freeze(false); toast(t('Hold still…')); await api('scanner/shoot', { book: bookId }); });
$('sUndo').onclick = () => { $('sInk').lastChild?.remove(); drawn(); }; $('sClear').onclick = () => { $('sInk').replaceChildren(); drawn(); };
for (const b of $('sInks').querySelectorAll('[data-ink]')) { b.style.setProperty('--c', b.dataset.ink); b.onclick = () => draw(b.dataset.ink); }
stage.onwheel = e => { e.preventDefault(); wake(); zoom(Math.exp(-e.deltaY / (e.ctrlKey ? 100 : 400)), ...mid(e)); };
const inkAt = e => { // from the screen back into the unturned picture
  const [x, y] = mid(e), t = -V.a * Math.PI / 180, u = (x - V.x) / V.z, v = (y - V.y) / V.z, k = 2 / V.w;
  return `${((u * Math.cos(t) - v * Math.sin(t)) * k).toFixed(4)} ${((u * Math.sin(t) + v * Math.cos(t)) * k).toFixed(4)}`;
};
let line = null, grab = null;
stage.onpointerdown = e => {
  if (e.button || $('sBar').contains(e.target) || $('toast').contains(e.target)) return;
  stage.setPointerCapture(e.pointerId);
  if (!pen) { grab = [e.clientX - V.x, e.clientY - V.y]; return; }
  line = document.createElementNS('http://www.w3.org/2000/svg', 'path');
  line.setAttribute('stroke', pen); line.setAttribute('d', `M${inkAt(e)}l0 0`); $('sInk').append(line);
};
stage.onpointermove = e => {
  wake();
  if (line) line.setAttribute('d', line.getAttribute('d') + 'L' + inkAt(e));
  else if (grab) { V.x = e.clientX - grab[0]; V.y = e.clientY - grab[1]; fit(); }
};
stage.onpointerup = stage.onpointercancel = () => { line = grab = null; };
new ResizeObserver(() => fit()).observe(stage); new ResizeObserver(() => stage.style.setProperty('--sbar', $('sBar').offsetHeight + 'px')).observe($('sBar'));

// What can be done with something, where the pointer is: the other button of the mouse shows it, or the key for that.
let shutMenu = () => {};
function menu(e, rows) {
  e.preventDefault(); shutMenu(); const m = $('menu'), was = document.activeElement, r = e.target.getBoundingClientRect(), [x, y] = e.clientX || e.clientY ? [e.clientX, e.clientY] : [r.left + 20, r.top + 20], keys = keyed;
  shutMenu = back => { if (m.hidden) return; m.hidden = true; removeEventListener('pointerdown', out, true); removeEventListener('wheel', out, true); if (back !== false) was?.focus({ focusVisible: keys, preventScroll: true }); };
  // A click beside it closes it, and does nothing else.
  const out = e => {
    if (m.contains(e.target)) return; shutMenu(); if (e.type !== 'pointerdown' || e.button || mac && e.ctrlKey) return;
    e.preventDefault(); e.stopImmediatePropagation(); const no = c => { c.preventDefault(); c.stopImmediatePropagation(); }; addEventListener('click', no, true);
    addEventListener('pointerup', () => setTimeout(() => removeEventListener('click', no, true)), { capture: true, once: true });
  };
  m.replaceChildren(...rows.filter(Boolean).map(([name, run, off]) => { const b = el('button', '', name); b.setAttribute('role', 'menuitem'); b.disabled = !!off; b.onclick = e => { shutMenu(); run(e); }; b.onpointerenter = () => b.focus({ focusVisible: false }); return b; }));
  (all('dialog[open]').at(-1) || document.body).append(m); m.hidden = false; m.style.maxHeight = innerHeight - 20 + 'px';
  m.style.left = Math.max(10, Math.min(x, innerWidth - m.offsetWidth - 10)) + 'px'; m.style.top = Math.max(10, y + m.offsetHeight > innerHeight - 10 ? Math.min(y, innerHeight - 10) - m.offsetHeight : y) + 'px';
  m.tabIndex = -1; (keyed ? m.querySelector('button:enabled') : m).focus({ focusVisible: keyed }); addEventListener('pointerdown', out, true); addEventListener('wheel', out, true);
}
$('menu').onkeydown = e => {
  const l = [...$('menu').querySelectorAll('button:enabled')], i = l.indexOf(document.activeElement), to = { ArrowDown: i + 1, ArrowUp: i < 0 ? -1 : i - 1, Home: 0, End: -1 }[e.key];
  e.preventDefault(); e.stopPropagation(); // whatever it is, it is not for the page
  if (to !== undefined) { byKeys(true); l.at(to % l.length).focus({ focusVisible: true }); } else if (e.key === 'Escape' || e.key === 'Tab') shutMenu(); else if ((e.key === 'Enter' || e.key === ' ') && !e.repeat) l[i]?.click();
};
addEventListener('blur', () => shutMenu()); addEventListener('resize', () => shutMenu());
// What can be done with a photo, or with all that is selected if it is one of these. `x`: the page the pointer is at
function photoMenu(e, id, x) {
  const many = sel.has(id) && sel.size > 1, ids = many ? shotsPicked() : [id], ps = list.filter(y => ids.includes(y.s.page) && y.p), bad = ps.filter(flawed), inside = $('viewer').open, some = x?.p ? [x] : ps;
  // The photo may be taken again while one chooses: then it is the new one that is meant.
  const now = ys => list.filter(y => y.p && ys.some(x => x.s.page === y.s.page && lies(x) === lies(y))), hide = (ys, hidden) => doing(() => askHide(now(ys), hidden));
  const out = f => () => { if (inside) $('viewer').close(); f(id); }, off = some.filter(y => !y.p.hidden), left = some.filter(y => y.p.hidden), flags = x?.p ? bad.filter(y => y === x) : bad; // of the page that was clicked, never of the one beside it
  menu(e, many ? [
    [t('Export'), () => exportPanel(true), $('pExport').disabled], !$('pHide').hidden && [t('Leave out'), () => $('pHide').click(), $('pHide').disabled], !$('pShow').hidden && [t('Include'), () => $('pShow').click()],
    bad.length && [t('Pages are fine'), () => $('pFine').click()], [t('Move…'), () => moverFor(ids)], [t('Remove'), () => $('pDel').click()],
  ] : [
    !inside && [t('Open'), () => open(id)], !inside && [t(sel.has(id) ? 'Clear selection' : 'Select'), () => choose(id)],
    e.currentTarget !== $('vMore') && [t('Retake'), out(retake)], [t('Insert pages before'), out(insert)],
    ...off.map(y => [off.length > 1 ? t('Leave page {n} out of the export', { n: y.no }) : t('Leave out of export'), hide([y], true)]), left.length && [t('Include in export'), hide(left, false)],
    flags.length && [t(flags.length > 1 ? 'Pages are fine' : 'Page is fine'), doing(() => flags.some(y => shot(id) !== y.s) ? toast(t('This was captured again meanwhile.')) : inside && flags.length === 1 ? isFine(flags[0]) : askFine(flags))],
    [t('Move…'), () => moverFor([id])], e.currentTarget !== $('vMore') && [t(ps.length > 1 ? 'Remove both pages' : 'Remove'), () => inside ? $('vDel').click() : doing(() => { unselect([id]); return askRemove([id]); })()],
  ]);
}
const byKey = key => list.find(x => x.key === key);
$('grid').oncontextmenu = e => { const p = e.target.closest('.shot'); if (!p) return; const x = byKey(e.target.closest('.pg')?.dataset.key); focusKey = p.dataset.id; grid(); photoMenu(e, p.dataset.id, x); };
$('viewer').oncontextmenu = e => { if (wrap.contains(e.target)) photoMenu(e, cur, byKey(document.elementsFromPoint(e.clientX, e.clientY).find(f => f.of)?.of)); };
$('lastPages').oncontextmenu = e => { const s = newestShot(); if (s) photoMenu(e, s.page, byKey(e.target.dataset?.of)); };
scroller.oncontextmenu = e => { if (!e.defaultPrevented && S.book) menu(e, [[t('Select all'), chooseAll, !list.length], [t('Import photos'), () => $('file').click()], S.book.removed?.length && [t('Put back…'), () => $('goneBtn').click()]]); };
// Elsewhere the browser would offer things that are none of the app's, like loading the page again.
addEventListener('contextmenu', e => { if (!e.target.matches?.('input') && getSelection().isCollapsed) e.preventDefault(); });

// Small panels under their button, or under one of several
function panel(box, ...buttons) {
  let btn = buttons[0]; box.tabIndex = -1;
  const shut = box.shut = back => { if (box.hidden) return; box.hidden = true; btn.setAttribute('aria-expanded', false); removeEventListener('pointerdown', out, true); removeEventListener('keydown', esc, true); if (back || keyed && box.contains(document.activeElement)) btn.focus({ focusVisible: keyed }); };
  const esc = e => { if (e.key === 'Escape') { e.stopPropagation(); e.preventDefault(); shut(true); } }; // also where a button in it had the focus and has been switched off since
  const out = e => { if (!box.contains(e.target) && !btn.contains(e.target)) shut(); };
  const place = () => {
    const r = btn.getBoundingClientRect(), room = Math.max(innerHeight - r.bottom, r.top) - 16; box.style.maxHeight = room > 240 ? room + 'px' : ''; // never over its own button
    const h = box.offsetHeight, y = r.bottom + 6 + h > innerHeight - 10 && r.top > h + 16 ? r.top - 6 - h : r.bottom + 6; box.style.top = Math.max(10, Math.min(y, innerHeight - h - 10)) + 'px'; box.style.left = Math.max(10, Math.min(r.left, innerWidth - box.offsetWidth - 10)) + 'px';
    // While one scans, there is room beside the pages: one sees what a change does to them.
    const side = $('pages').getBoundingClientRect().left - box.offsetWidth - 10; if (box === $('opts') && !$('scan').hidden && !narrow.matches && side >= 10) Object.assign(box.style, { left: side + 'px', top: Math.max(10, Math.min(r.top, innerHeight - h - 10)) + 'px' }); };
  addEventListener('resize', () => box.hidden || place()); const ro = new ResizeObserver(() => box.hidden || place()); ro.observe(box);
  for (const b of buttons) { ro.observe(b.parentNode); b.onclick = () => {
    if (!box.hidden) return shut();
    btn = b; (b.closest('dialog') || document.body).append(box); box.hidden = false; btn.setAttribute('aria-expanded', true); hush(); place();
    addEventListener('pointerdown', out, true); addEventListener('keydown', esc, true); keyed ? box.querySelector('button:enabled,input,select').focus({ focusVisible: true }) : box.focus({ focusVisible: false });
  }; }
  box.onkeydown = e => { // Tab leads out of it at either end
    const all = [...box.querySelectorAll('button:not(:disabled),input,select,summary')].filter(e => e.getClientRects().length);
    if (e.key === 'Tab' && e.target === (e.shiftKey ? all[0] : all.at(-1))) { e.stopPropagation(); e.preventDefault(); shut(true); }
  };
  box.addEventListener('focusout', e => { const to = e.relatedTarget; if (to && !box.contains(to) && to !== btn) shut(); });
}
divide($('split'), 'left', '%', x => 100 * x / innerWidth, () => 100 * $('split').getBoundingClientRect().left / innerWidth, [24, 74]);
divide($('fold'), 'tall', 'vh', (x, y) => 100 * (y - $('last').getBoundingClientRect().top - 60) / innerHeight, () => 100 * ($('last').offsetHeight - 60) / innerHeight, [0, 65]);
panel($('opts'), $('optsBtn')); panel($('prefs'), $('gear')); panel($('looks'), $('pLook'), $('vLook'));
const setOpt = ch => {
  const b = bookId;
  return () => { if (b !== bookId) return; const o = { ...S.book.options }; ch(o); if (JSON.stringify(o) !== JSON.stringify(S.book.options)) return change('options', { options: o }, ['Book settings changed.'], [], true); };
};
for (const s of all('#opts .seg')) s.onclick = doing(e => e.target.dataset.v && setOpt(o => o[s.dataset.key] = e.target.dataset.v));
for (const i of all('[data-opt]')) i.onchange = () => { const on = i.checked; doing(() => setOpt(o => o[i.dataset.opt] = on))(); };
$('rot').setAttribute('aria-label', t('Camera direction') + t(': ') + t('Rotate 90°'));
$('rot').onclick = doing(() => setOpt(o => o.rotate = (o.rotate + 90) % 360));
$('sound').checked = kept.sound !== 'off'; $('sound').onchange = e => { keep('sound', e.target.checked ? 'on' : 'off'); sound(true); };
for (const [k, name] of Object.entries(LANGS)) { const o = el('option', '', name); o.value = k; $('lang').append(o); }
$('lang').value = lang; $('lang').onchange = async e => { await keep('lang', e.target.value); sessionStorage.setItem('lang', 'new'); location.reload(); };
if (sessionStorage.getItem('lang')) { sessionStorage.removeItem('lang'); $('gear').focus({ focusVisible: true }); tell(`${t('Language')}${t(': ')}${LANGS[lang]}`); } // whoever chose it goes on from there
const arrows = '← → ↑ ↓', shift1 = mac ? '⇧' : 'Shift+', ctrl = mac ? '⌘' : 'Ctrl+', enlarging = ['+ − 0', t('Larger, smaller, fit')];
for (const [name, keys] of [
  [t('Capture'), [[t('Space'), t('Take a photo')], ['R', t('Retake the selected pages, or the last ones')], ['Esc', t('Cancel, or go back to capturing')], [`${ctrl}Z  ${shift1}${ctrl}Z`, t('Undo, redo')]]],
  [t('Pages'), [[arrows, t('Go to another page')], ['Home  End', t('First page, last page')], ['Enter', t('Open the page')], [t('Space'), t('Select')], [`${shift1}${arrows}`, t('Extend the selection')], [`${ctrl}A`, t('Select all')], [`${ctrl}${t('Wheel')}`, t('Thumbnail size')], ['Delete', t('Remove what is selected')]]],
  [t('Page viewer'), [[arrows, t('Previous or next pages')], [t('Wheel'), t('Previous or next pages')], ['Home  End', t('First page, last page')], enlarging, [`${ctrl}${t('Wheel')}`, t('Larger, smaller')], [arrows, t('Move the enlarged picture')], ['N  F', t('Next to check, page is fine')], ['C  R', t('Compare, retake')], ['Delete', t('Remove these pages')]]],
  [t('Books'), [[`${mac ? `${ctrl}N  ` : ''}${ctrl}O  ${ctrl}E`, t(mac ? 'New book, import photos, export' : 'Import photos, export')]]],
  [t('Projector'), [[t('Space'), t('Freeze')], ['R  P  F', t('Rotate, pen, full screen')], enlarging, [arrows, t('Move the picture')], ['Esc', t('End projection')]]],
]) $('keyList').append(el('h3', '', name), ...keys.map(([k, what]) => { const l = el('div', 'row'); l.append(el('kbd', '', k), el('span', '', what)); return l; }));

// Books
// Space writes into the title now. Whoever looks at the book has to hear that no photo is taken.
let fresh = false; // a title nobody has given yet is replaced as a whole
$('title').onclick = () => { if (fresh) $('title').select(); fresh = false; };
$('title').onfocus = () => { fresh = /^\d{4}-\d\d-\d\d \d\d:\d\d$/.test($('title').value); if (fresh && keyed) $('title').select(); standing(); };
$('title').onblur = () => standing();
// The same for a page that the keys have reached.
for (const on of ['focusin', 'focusout']) $('grid').addEventListener(on, () => queueMicrotask(standing)); // the focus has not arrived yet
const rename = (book, title) => inTurn(async () => {
  const old = S.books.find(b => b.id === book)?.title; if (old === undefined || title === old) return;
  await change('title', { title }, ['Renamed to “{book}”.', { book: title }], [], book === bookId, book); if ($('books').open) bookList();
});
$('title').onchange = act(async e => { const v = e.target.value.trim(); if (v) await rename(bookId, v); else e.target.value = S.book.title; });
$('title').onkeydown = e => { if (e.key === 'Escape') e.target.value = S.book.title; else if (e.key !== 'Enter' || e.isComposing) return; e.preventDefault(); /* else the key presses what gets the focus now */ e.target.blur(); if (S.scanner.status === 'on') $('shoot').focus({ focusVisible: keyed }); else if (list.length) focusTile(); };
// Where one was in a book, unless that was its end: there one goes on
// Where one was in each book when it was left, unless that was the end, where new pages come
const goBack = on => {
  fill(); // the bar that scrolls has come or gone with the other pages, and takes some of the width
  const p = leftAt.get(bookId), c = p && !narrow.matches && cards.get(p.id);
  if (c) { scroller.scrollTop += c.getBoundingClientRect().top - scroller.getBoundingClientRect().top - p.y; follow = false; noteScroll(); noteSpot(); pill(); }
  else if (on && !narrow.matches) toEnd(); else { scroller.scrollTop = 0; pill(); }
};
const leftAt = new Map(), leaving = () => { const b = fixed(inView(true)); if (!bookId) return; if (follow && end0 || !b) leftAt.delete(bookId); else leftAt.set(bookId, { id: b[0].dataset.id, y: b[1] - scroller.getBoundingClientRect().top }); };
async function openBook(id) { if (id !== bookId) leaving(); hush(); bookId = id; clear(); keep('book', id); $('books').close(); await inLine('open', { book: id }); await refresh(); if (S.book) tell(S.book.title + t(', ') + count(total), 'book'); }
// Undone, it goes, unless there are pages in it.
const newBook = async title => {
  const from = bookId, b = await api('books', { title }); await openBook(b.id);
  offer(title.trim() ? t('New book: “{book}”.', { book: b.title }) : t('New book started. Click its title at the top to name it.'), async () => { await landed(); await api(`books/${b.id}/trash`, { empty: true }); await openBook(from); });
  toShutter();
};
$('freshBook').onclick = doing(() => async () => { await newBook(''); asked = false; });
function bookRow(b, run) {
  const l = el('li'), k = el('button', 'open'), i = el('img', 'cover'), d = el('div'); i.alt = '';
  k.title = b.title; if (b.cover) i.src = `/page/${b.cover}/tile`; else i.style.visibility = 'hidden';
  d.append(el('b', '', b.title), el('span', 'dim small', `${count(b.pages)} · ${new Date(b.created).toLocaleDateString(lang, { dateStyle: 'medium' })}`));
  k.append(i, d); if (b.id === bookId) { k.append(icon('check')); k.setAttribute('aria-current', true); }
  k.onclick = doing(run); l.append(k); return l;
}
const putBack = async (b, open) => { await api(`books/${b.id}/untrash`, {}); await (open ? openBook(b.id) : refresh()); if ($('books').open) bookList(); toast(t('Put back: {what}.', { what: t('“{book}”', { book: b.title }) })); };
function bookList() {
  renew($('bookList'), [...S.books.map(b => {
    const l = bookRow(b, () => () => openBook(b.id)), m = el('button', 'icon'); m.append(icon('more')); m.setAttribute('aria-label', t('More for “{book}”', { book: b.title })); m.setAttribute('aria-expanded', false);
    const folder = act(() => api(`books/${b.id}/folder`, {})), trash = doing(() => async () => {
      const was = b.id === bookId; await api(`books/${b.id}/trash`, {}); await refresh(); if ($('books').open) bookList(); const then = bookId;
      offer(t('“{book}” will go to the Trash when you quit Flatspread.', { book: b.title }), () => putBack(b, was && bookId === then), t('Put back')); // it leads not away from one opened since
    });
    l.oncontextmenu = e => { if (!e.target.closest('.acts')) menu(e, [[t('Open'), doing(() => () => openBook(b.id))], [t('Rename'), () => { if (!l.querySelector('.acts')) m.onclick(); l.querySelector('input').select(); }], [t('Show folder'), folder], [t('Move to Trash'), trash]]); };
    m.onclick = () => {
      const had = l.querySelector('.acts'); all('.acts').forEach(a => a.remove()); all('#bookList [aria-expanded]').forEach(x => x.setAttribute('aria-expanded', false)); if (had) return;
      const f = el('form', 'acts'), i = el('input'), ok = el('button', '', t('Rename')), show = el('button', '', t('Show folder')), bin = el('button', '', t('Move to Trash'));
      i.value = b.title; i.setAttribute('aria-label', t('Title of the book')); show.type = bin.type = 'button'; m.setAttribute('aria-expanded', true);
      // As the title at the top, it is kept wherever one goes on. Until then the list stays as it is, or a click would miss.
      let sent = false; const name = act(async () => { const v = i.value.trim(); if (v && v !== b.title && !sent) { sent = true; try { await rename(b.id, v); } finally { sent = false; } } });
      f.onsubmit = act(async e => { e.preventDefault(); if (!i.value.trim()) { i.value = b.title; return i.select(); } i.value.trim() === b.title ? bookList() : await name(); });
      i.onblur = () => { if (!i.value.trim()) i.value = b.title; else setTimeout(name, 200); }; i.onkeydown = e => { if (e.key === 'Escape' && i.value !== b.title) { e.preventDefault(); e.stopPropagation(); i.value = b.title; i.select(); } };
      show.onclick = folder; bin.onclick = trash;
      f.append(i, ok, show, bin); l.append(f); i.select();
    };
    l.append(m); return l;
  }), ...S.binned.map(b => {
    const l = el('li', 'note'), k = el('button', '', t('Put back')); l.append(el('span', 'grow', t('“{book}” will go to the Trash when you quit Flatspread.', { book: b.title })), k); k.setAttribute('aria-label', t('Put back') + t(', ') + b.title);
    k.onclick = doing(() => () => putBack(b, !bookId)); return l;
  }), ...S.broken.map(id => {
    const l = el('li', 'note'), b = el('button', '', t('Rebuild')); l.append(el('span', 'grow', t('The data file of “{book}” cannot be read. The photos are still there, and the book can be made again from them.', { book: id })), b);
    b.onclick = act(async () => { await api(`books/${id}/rescue`, {}); await refresh(); bookList(); }); return l;
  })], '.icon,button:not(.open)');
  $('booksName').textContent = t(S.books.length ? 'Books' : 'New book');
}
$('booksBtn').onclick = () => { $('newTitle').value = ''; bookList(); modal($('books')); $('newTitle').focus(); };
let founding = false; // a second Enter would start another book, without a title
$('newBook').onsubmit = doing(e => { e.preventDefault(); if (founding) return; founding = true; const v = $('newTitle').value; $('newTitle').value = ''; return async () => { try { await newBook(v); } finally { founding = false; } }; });
for (const d of ['books', 'gone', 'files', 'mover', 'exporter']) { let out = false; const off = e => { const r = $(d).getBoundingClientRect(); return e.target === $(d) && (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom); }; $(d).onpointerdown = e => { out = off(e); }; $(d).onclick = e => { if (out && off(e)) $(d).close(); out = false; }; $(d).querySelector('.shut').onclick = () => $(d).close(); }
function steps(on) {
  const e = $('empty'), none = !list.length; e.hidden = !none; if (!none) { e.dataset.now = ''; return; }
  const link = S.scanner.status, now = [bookId, link, S.books.length].join(); if (e.dataset.now === now) return;
  e.dataset.now = now;
  const li = (m, b) => { const l = el('li'); l.append(el('span', '', m)); if (b) l.append(b); return l; };
  const go = el('button', 'primary', t(link === 'connecting' ? 'Connecting…' : 'Connect scanner')); go.disabled = link === 'connecting'; go.onclick = join;
  const ol = el('ol'); ol.append(...on ? [] : [li(t('Switch the scanner on and plug in its USB cable.')), li(t('Connect it to this app.'), go)], li(t('Open the book flat under the scanner and press Space.')));
  const files = el('p', 'row'), get = el('button', '', t('Import photos')); get.onclick = () => $('file').click(); files.append(get, el('span', 'dim', t('You can also drop photos here.')));
  e.replaceChildren(el('h2', '', t(bookId ? 'This book has no pages yet' : S.books.length ? 'No book open' : 'Scan your first book')), ol, files);
}

// Export. It runs in the app; the dialog and the button only show how far it is.
let job = false, mineOut = '', doubtful = [], saidAt = 0; // when it was last said how far it is
// What is wrong with the pages that would go into the file
const whichPages = () => $('exportForm').elements.which.value, exported = () => whichPages() === 'picked' ? wantedPages() : list.filter(x => x.no);
function exportNote() {
  doubtful = toCheck.filter(x => whichPages() === 'all' || sel.has(x.s.page)); const lost = doubtful.filter(x => !x.p).length, n = doubtful.length - lost;
  const out = whichPages() === 'all' ? list.filter(x => x.p?.hidden).length : 0;
  $('exNote').hidden = !doubtful.length && !S.reading && !out; $('exCheck').hidden = !doubtful.length;
  $('exWarn').textContent = [lost && t('{n} {n|photo|photos} failed. {n|Its|Their} pages will be missing.', { n: lost }), n && t('{n} {n|page|pages} still to check.', { n }), out && t('{n} {n|page is|pages are} left out of the export.', { n: out }), S.reading && t('Page numbers are still being checked, {n} {n|page|pages} to go.', { n: S.reading })].filter(Boolean).join('\n');
}
$('exWhich').onchange = () => { exportNote(); nameIt(); };
// The name that the file gets if nobody gives it another one, as the app would call it
function plainName() {
  const f = new FormData($('exportForm')), part = [];
  if (f.get('which') !== 'all') for (const { no } of exported()) part.at(-1)?.[1] === no - 1 ? part.at(-1)[1] = no : part.push([no, no]);
  const p = part.map(([a, b]) => a === b ? a : `${a}-${b}`).join(',');
  return S.book.title + (!p ? '' : p.length <= 24 ? ' p' + p : ` ${exported().length}p`) + (f.get('file') === 'small' ? t(' (small)') : '');
}
const nameIt = () => { const e = $('exName'); if (!e.dataset.own && e !== document.activeElement && e.value !== plainName()) e.value = plainName(); };
$('exName').oninput = () => { $('exName').dataset.own = $('exName').value.trim() ? '1' : ''; }; $('exName').onblur = nameIt;
let entered = false; $('exName').onfocus = () => { entered = true; }; $('exName').onclick = () => { if (entered && !$('exName').dataset.own) $('exName').select(); entered = false; }; // whoever types now wants another name
for (const i of all('[name=file]')) i.onchange = nameIt;
const short = p => p.replace(/^\/(Users|home)\/[^/]+/, '~');
$('exChoose').onclick = act(async () => { $('exChoose').disabled = true; $('exAsk').hidden = false; tell($('exAsk').textContent); try { await api('exports/choose', {}); await refresh(); $('exWrong').hidden = true; } finally { $('exChoose').disabled = false; $('exAsk').hidden = true; } });
// What there is to choose from goes along with the book, which may change while one chooses.
function exportWhat() {
  const n = wantedPages().length, less = xs => { const n = xs.filter(x => x.p?.hidden).length; return n ? t(' ({n} more left out of the export)', { n }) : ''; }, [whole, few] = $('exWhich').querySelectorAll('input');
  $('exAll').textContent = t('Whole book, {what}', { what: count(total) }) + less(list); $('exPicked').textContent = t('Only the selected {what}', { what: count(n) }) + less(picks());
  $('exWhich').hidden = !n; whole.disabled = !total; if (!n && few.checked) whole.checked = true;
}
function exportPanel(some) {
  const n = wantedPages().length, busy = job || !!S.exporting;
  $('exBusy').hidden = !busy; if (busy) $('exportForm').hidden = $('exDone').hidden = true;
  else {
    $('exportForm').hidden = false; $('exDone').hidden = true;
    exportWhat(); const [whole, few] = $('exWhich').querySelectorAll('input'); (n && some !== false ? few : whole).checked = true;
    if ($('exName').dataset.of !== !few.checked + bookId) { $('exName').dataset.own = ''; $('exName').dataset.of = !few.checked + bookId; } // a name is for one file, not for the next one
    nameIt(); $('exWrong').hidden = true; exportNote();
  }
  naming(); if (!$('exporter').open) modal($('exporter'));
  if (busy) progress(S); else $('exGo').focus({ focusVisible: keyed });
}
// Whose pages these are, if another book is open by now
const naming = () => { const b = S.exporting && S.exporting.book !== bookId && S.books.find(b => b.id === S.exporting.book); $('exportName').textContent = t('Export') + (b ? t(': ') + t('“{book}”', { book: b.title }) : ''); };
function progress(old) {
  const p = S.exporting, reading = p && p.read < p.of;
  if (!p) {
    if (!job && !$('exBusy').hidden) $('exporter').open ? exportPanel() : $('exBusy').hidden = true;
    // One that began before the window was opened anew has nobody else to say so.
    if (!job && S.exported && S.exported.n > (old.exported?.n || 0) && S.exported.name !== mineOut) toast(t('Exported: {file}', { file: S.exported.name }), () => api('exported/show', {}), $('exShow').textContent);
    return;
  }
  naming(); $('exWhat').textContent = t(reading ? 'Reading text, {i} of {n}' : 'Writing pages, {i} of {n}', { i: reading ? p.read : p.written, n: p.of });
  $('exBar').max = p.of; $('exBar').value = reading ? p.read : p.written;
  if ($('exporter').open && Date.now() - saidAt > 10000) { saidAt = Date.now(); tell($('exWhat').textContent, 'export'); }
}
$('export').onclick = () => exportPanel();
$('exCheck').onclick = () => { $('exporter').close(); check(doubtful); };
$('exStop').onclick = act(() => api('exporting/stop', {}));
$('exportForm').onsubmit = async e => {
  e.preventDefault();
  const f = new FormData(e.target), some = f.get('which') !== 'all', id = bookId;
  const body = { small: f.get('file') === 'small', pictures: f.get('file') === 'pictures', name: $('exName').dataset.own ? f.get('name').trim() : '', ...(some && { pages: exported().map(x => x.key) }) };
  hush(); job = true; $('exportForm').hidden = true; $('exBusy').hidden = false; $('exWhat').textContent = t('Preparing {what}…', { what: count(some ? body.pages.length : total) }); $('exBar').removeAttribute('value');
  $('exWhat').focus({ focusVisible: keyed }); tell($('exWhat').textContent); saidAt = Date.now(); // not on Cancel, which a second Enter would press
  try {
    const r = await api(`books/${id}/export`, body), name = mineOut = r.path.split(/[\\/]/).pop();
    $('exFile').textContent = body.pictures ? t('Folder “{name}”', { name }) : name;
    $('exPlace').textContent = short(r.path.slice(0, -name.length - 1));
    $('exFacts').textContent = [count(r.pages), r.bytes < 1e6 ? Math.ceil(r.bytes / 1e3) + ' KB' : (r.bytes / 1e6).toFixed(r.bytes < 1e8 ? 1 : 0) + ' MB', r.read === r.pages && t('text can be searched and copied')].filter(Boolean).join(' · ');
    const bad = [r.failed && t('{n} {n|photo|photos} failed and {n|is|are} not included.', { n: r.failed }), !body.pictures && r.read < r.pages && t('{n} {n|page has|pages have} no searchable text.', { n: r.pages - r.read })].filter(Boolean);
    $('exBad').hidden = !bad.length; $('exBad').textContent = bad.join(t(' '));
    $('exName').dataset.own = ''; $('exBusy').hidden = true; $('exDone').hidden = false; $('exportName').textContent = t('Exported'); $('exOpen').focus({ focusVisible: keyed });
    if ($('exporter').open) tell([t('Exported: {file}', { file: name }), $('exPlace').textContent, $('exFacts').textContent, $('exBad').textContent].filter(Boolean).join(t(', '))); else toast(t('Exported: {file}', { file: name }), () => api('exported/show', {}), $('exShow').textContent);
  } catch (x) {
    const ended = x.message === t(ERR['the export was stopped']);
    $('exBusy').hidden = true; $('exportForm').hidden = false; $('exWrong').hidden = ended; $('exWrong').textContent = x.message; ended || !$('exporter').open ? toast(x.message) : tell(x.message);
  }
  job = false;
};
$('exShow').textContent = t(mac ? 'Show in Finder' : 'Show in folder');
$('exShow').onclick = act(() => api('exported/show', {})); $('exOpen').onclick = act(() => api('exported/open', {}));
$('exporter').onclose = () => { if (!job) { $('exportForm').hidden = false; $('exDone').hidden = true; } };

// Photos from files. The app reads JPEG; whatever else the browser can show is turned into it.
const isPhoto = f => f.type.startsWith('image/') && !/svg|gif/.test(f.type);
// What a file is does not follow from its name. A JPEG with four inks is for the browser to turn into colors.
async function plain(f) {
  const d = new DataView(await f.slice(0, 1 << 20).arrayBuffer()), n = d.byteLength; if (n < 4 || d.getUint16(0) !== 0xffd8) return false;
  for (let i = 2; i + 9 < n && d.getUint8(i) === 0xff;) { const m = d.getUint8(i + 1); if (m === 0xff) { i++; continue; } if (m >= 0xc0 && m < 0xd0 && ![0xc4, 0xc8, 0xcc].includes(m)) return d.getUint8(i + 9) < 4; i += 2 + d.getUint16(i + 2); }
  return true;
}
async function toJpeg(f) {
  if (await plain(f)) return f;
  const b = await createImageBitmap(f), c = Object.assign(document.createElement('canvas'), { width: b.width, height: b.height }), g = c.getContext('2d');
  g.fillStyle = '#fff'; g.fillRect(0, 0, b.width, b.height); g.drawImage(b, 0, 0); b.close();
  const j = await new Promise(f => c.toBlob(f, 'image/jpeg', .95)); if (!j) throw Error('jpeg'); return j;
}
// The files that did not come in, by book, with what is the matter with each, until somebody has seen to them
const refused = new Map(), showFiles = () => { modal($('files')); $('fileList').replaceChildren(...(refused.get(bookId) || []).map(([name, why]) => { const l = el('li'); l.append(el('b', '', name), el('span', 'dim', why)); return l; })); $('files').querySelector('.primary').focus({ focusVisible: keyed }); };
$('refused').onclick = showFiles;
$('filesDone').onclick = () => { refused.delete(bookId); $('refused').hidden = true; $('files').close(); };
// Whoever brings more while others are on their way gets them behind, as one step with them.
let importing = 0, bringing = Promise.resolve(), lot = null;
async function importFiles(all, before = '') { // `before`: a photo, where somebody has shown the place, or else said where the next one goes
  if (S.scanner.book === bookId) before ||= S.scanner.before;
  const fs = [...all].filter(isPhoto).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })), other = [...all].filter(f => !isPhoto(f)).map(f => [f.name, t('Not a photo')]);
  if (!fs.length) return toast(t('Only photos can be imported.'));
  importing++;
  try {
    if (!bookId) await inTurn(() => bookId || newBook(''));
    const id = bookId; if (lot?.book !== id) lot = { book: id, at: [], n: 0, left: 0 }; const mine = lot; mine.left += fs.length;
    bringing = bringing.then(() => bring(mine, before, fs, other)); await bringing;
  } finally { if (!--importing) lot = null; }
}
async function bring(lot, before, fs, wrong) {
  const id = lot.book, known = lot.at.length; let told = -1e9;
  for (const f of fs) {
    if (lot.left > 1 || known) toast(t('Importing photos, {n} to go', { n: lot.left }), null, '', Date.now() - told > 10000 && (told = Date.now(), 'import'));
    try {
      const body = await toJpeg(f).catch(() => { throw Error('unreadable'); }), r = await fetch(`/api/books/${id}/import?${new URLSearchParams({ name: f.name, before, with: lot.n })}`, { method: 'POST', body }), j = await r.json(); if (!r.ok) throw Error(j.error);
      if (j.step !== lot.n) lot.at = []; lot.n = j.step; lot.at.push(j.id);
    } catch (e) { wrong.push([f.name, say(e.message)]); }
    lot.left--;
  }
  // One that is brought in again, and comes in this time, is no longer missing.
  refused.set(id, [...(refused.get(id) || []).filter(([n]) => !fs.some(f => f.name === n)), ...wrong]);
  await refresh().catch(() => {}); if (lot.left) return;
  if (before && lot.at.length && bookId === id) arrive(shot(lot.at[0])?.page);
  // Those that did not come in are listed above the pages.
  const s = { n: lot.n, book: id, at: lot.at }, m = (bookId === id ? '' : t('“{book}”', { book: S.books.find(b => b.id === id)?.title || '' }) + t(': ')) + (lot.at.length ? t('Imported {n} {n|photo|photos}.', { n: lot.at.length }) : t('No photo was imported.'));
  if (lot.at.length) offer(m, s); else toast(m);
}
addEventListener('beforeunload', e => { if (importing) e.preventDefault(); }); // the rest would not come
$('importBtn').onclick = () => { $('prefs').shut(); $('file').click(); };
$('file').onchange = act(async e => { const fs = [...e.target.files]; e.target.value = ''; await importFiles(fs); });

// What the first half of a double click does changes what is there. The second half must not do
// something to what comes in its place, nor the same to the next one, except where one presses
// repeatedly.
const often = '#vPrev,#vNext,#lRot,#rot,#dim,#lit,#undoBtn,#redoBtn,#sRot,#sIn,#sOut,#sUndo,.seg button,.icon[aria-expanded]';
let press1 = { t: -1e9 }, second = false;
const button = e => e.target.closest?.('button,label,input,summary,.shot,#warn,#shot') || null;
addEventListener('pointerdown', e => {
  if (e.button) { press1 = { t: -1e9 }; second = false; return; }
  const b = button(e), p = press1; second = e.timeStamp - p.t < 400 && Math.hypot(e.clientX - p.x, e.clientY - p.y) < 8 && (b !== p.b || !!b?.matches(`button:not(${often})`));
  if (second) e.stopImmediatePropagation(); else press1 = { t: e.timeStamp, x: e.clientX, y: e.clientY, b };
}, true);
let halved = false; // whether the second half of it did nothing, so that both are no double click either
addEventListener('click', e => { halved = second; if (second && e.detail) { e.preventDefault(); e.stopImmediatePropagation(); } second = false; }, true);
addEventListener('dblclick', e => { if (halved) e.stopImmediatePropagation(); }, true);
addEventListener('keydown', () => { press1 = { t: -1e9 }; }, true); // with a key in between it is none
// The same with a key that is held down, or pressed twice. The Enter that ends the writing of a word is none.
let pressed = { t: -1e9 };
addEventListener('keydown', e => {
  if (e.isComposing || e.keyCode === 229) return;
  // Space takes a photo wherever the focus is not on something else, and Delete takes away the next page.
  const takes = e.key === ' ' && stage.hidden && !$('scan').hidden && !document.querySelector('dialog[open]') && !(keyed && e.target.matches?.('button,input,.shot')), writes = e.target.matches?.('input:not([type]),input[type=text]');
  const p = pressed, once = !writes && (takes || ['Delete', 'Backspace'].includes(e.key)) || e.target.matches?.(`button:not(${often})`) && (e.key === 'Enter' || e.key === ' ' && keyed) || e.key === 'Enter' && e.target.matches?.('input');
  if (once && e.repeat || e.key === p.key && (e.repeat || e.timeStamp - p.t < 400)) { // wherever the focus has gone meanwhile
    e.preventDefault(); e.stopImmediatePropagation(); } else pressed = { key: once ? e.key : '', t: e.timeStamp };
}, true);

function byKeys(on) { if (keyed !== on) { keyed = on; document.documentElement.classList.toggle('mouse', !on); standing(); hint(); } }
// A name in the title is said once; in both places it would be said twice.
for (const b of all('.icon[aria-label],#size')) { b.title = b.getAttribute('aria-label'); b.removeAttribute('aria-label'); if (b.tagName === 'BUTTON') { const s = el('span', 'face'); s.setAttribute('aria-hidden', true); s.append(...b.childNodes); b.append(s); } }
addEventListener('pointerdown', () => { joining = false; byKeys(false); }, true);
addEventListener('keydown', e => { struck = e.timeStamp; if (e.key === 'Tab') { joining = false; byKeys(true); } }, true);
addEventListener('keyup', e => { struck = e.timeStamp; }, true);
addEventListener('click', e => { if (e.isTrusted && !e.detail && e.timeStamp - struck > 100) byKeys(true); }, true);
// When a control goes away or is switched off while it has the focus, that would fall back to the
// top of the page. The control beside it takes it.
const HEIR = { disarm: 'shoot', freshBook: 'shoot', goneBtn: 'optsBtn', sClear: 'sPen', sUndo: 'sPen' };
const usable = e => e.isConnected && !e.disabled && !e.hidden && e.getClientRects().length > 0 && !e.closest('[inert]');
let last = null, beside = [], due = false;
// Tab may lead out of the page, to the window around it. That is where one wanted to go.
let tabbed = -1e9; addEventListener('keydown', e => { tabbed = e.key === 'Tab' ? e.timeStamp : -1e9; }, true);
addEventListener('focusout', e => { if (!e.relatedTarget && e.timeStamp - tabbed < 200 && usable(e.target)) last = null; });
addEventListener('focusin', e => {
  last = e.target; const near = box => { const l = [...box.querySelectorAll('button,input,select,[tabindex="0"]')].filter(x => x === last || x.id !== 'undo'), // one does not want to undo by the next key
     i = l.indexOf(last); return l.map((x, k) => [Math.abs(k - i) * 2 + (k > i), x]).sort((a, b) => a[0] - b[0]).map(x => x[1]); };
  // Of the buttons below a page, the next one would do something else with it.
  beside = last.matches('.shot') ? [] : last.closest('#vCaps') ? [wrap] : [...near(last.parentElement), ...near(last.closest('dialog,.pop,#stage,section,header') || document.body)];
});
function mend() {
  due = false; const now = document.activeElement; if (!keyed || !last || now && now !== document.body && usable(now)) return;
  const box = all('dialog[open]').at(-1), page = !box && (last.matches('.shot') || $('picked').hidden && ($('picked').contains(last) || $('looks').contains(last))), to = [last, !page && $(HEIR[last.id]), ...page ? [] : beside, last.closest('#scan') && $('connect')].find(e => e && e !== document.body && usable(e) && (!box || box.contains(e)));
  if (to) to.focus({ focusVisible: true, preventScroll: true }); else if (box) box.querySelector('button:not(:disabled)')?.focus({ focusVisible: true }); else if (list.length && stage.hidden) focusTile(); else (stage.hidden ? $('booksBtn') : $('sClose')).focus({ focusVisible: true });
}
new MutationObserver(() => { if (!due) { due = true; requestAnimationFrame(mend); } }).observe(document.body, { subtree: true, childList: true, attributes: true, attributeFilter: ['hidden', 'disabled', 'open'] });
// The menu of the program, which has the keys where the page does not take them. Returns whether
// this was for the page.
const COMMANDS = { n: 'new', o: 'import', e: 'export', ',': 'settings', '+': 'larger', '=': 'larger', '-': 'smaller', 0: 'fit' };
const WAYS = { new: () => $('booksBtn').click(), import: () => $('file').click(), export: () => usable($('export')) && $('export').click(), settings: () => $('prefs').hidden && $('gear').click() };
function fromMenu(what) {
  const forth = what === 'redo';
  if (/^(fit|larger|smaller)$/.test(what)) {
    if (!stage.hidden) $({ fit: 'sZoom', larger: 'sIn', smaller: 'sOut' }[what]).click(); else if ($('viewer').open) enlarge({ fit: 1, larger: Z * 1.5, smaller: Z / 1.5 }[what]); else return false;
    return true;
  }
  if (forth || what === 'undo') {
    if (document.activeElement.matches('input:not([type]),input[type=text],input[type=number]')) document.execCommand(what);
    else if (!stage.hidden) { if (!forth) $('sUndo').click(); }
    else if (!blind()) (forth ? takeForth : takeBack)();
  } else if (stage.hidden && !shut()) { if ($('viewer').open) $('viewer').close(); WAYS[what](); }
  return true;
}
addEventListener('keydown', e => {
  const what = (mac ? e.metaKey && !e.ctrlKey : e.ctrlKey) && !e.altKey && COMMANDS[e.key.toLowerCase()];
  if (what && (!e.shiftKey || what === 'larger') && fromMenu(what)) return e.preventDefault();
  if (!stage.hidden) {
    if ((e.metaKey || e.ctrlKey) && e.key === 'z') { e.preventDefault(); $('sUndo').click(); }
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = { r: turn, f: full, p: () => { $('sPen').click(); tell(t(pen ? 'Pen on' : 'Pen off')); }, ' ': () => freeze(!frozen), '+': () => zoom(1.25), '=': () => zoom(1.25), '-': () => zoom(.8), 0: () => $('sZoom').click(), arrowleft: () => slide(1, 0), arrowright: () => slide(-1, 0), arrowup: () => slide(0, 1), arrowdown: () => slide(0, -1), Escape: () => document.fullscreenElement || leave() }[e.key.toLowerCase().replace('escape', 'Escape')];
    wake();
    if (k && (!e.repeat || /^Arrow/.test(e.key)) && !(e.key === ' ' && keyed && document.activeElement.matches('#sBar *'))) { e.preventDefault(); k(); }
    return;
  }
  if (e.target.matches('input:not([type]),input[type=text],select,textarea')) return;
  const z = e.key.toLowerCase(), forth = z === 'z' && e.shiftKey || z === 'y' && e.ctrlKey && !mac;
  if ((e.metaKey || e.ctrlKey) && !e.altKey && (z === 'z' || forth) && !blind()) { e.preventDefault(); if (!e.repeat) (forth ? takeForth : takeBack)(); return; }
  // Space works the control that the keyboard has reached; else it is the shutter.
  const held = keyed && e.target.matches('button,input');
  if ($('viewer').open) {
    const back = S.book.options.swapLR ? -1 : 1;
    const k = e.metaKey || e.ctrlKey || e.altKey || e.key === ' ' && held ? null : { arrowleft: () => Z > 1 ? nudge(-1, 0) : step(-back), arrowright: () => Z > 1 ? nudge(1, 0) : step(back), arrowup: () => Z > 1 ? nudge(0, -1) : step(-1), arrowdown: () => Z > 1 ? nudge(0, 1) : step(1), pageup: () => step(-1), pagedown: () => step(1), home: () => goTo(0), end: () => goTo(-1), ' ': () => step(e.shiftKey ? -1 : 1), n: nextFlag, f: () => e.repeat || doing(() => { const x = mine().find(flawed); return x && isFine(x); })(), c: compare, r: () => $('vRe').click(), '+': () => enlarge(Z * 1.5), '=': () => enlarge(Z * 1.5), '-': () => enlarge(Z / 1.5), 0: () => enlarge(1), delete: () => e.repeat || $('vDel').click(), backspace: () => e.repeat || $('vDel').click() }[e.key.toLowerCase()];
    if (k) { e.preventDefault(); k(); }
    return;
  }
  if (document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === 'a' && list.length) { e.preventDefault(); chooseAll(); }
  // The arrow keys reach the pages from wherever they mean nothing else.
  if (/^Arrow|^(Home|End)$/.test(e.key) && list.length && !e.metaKey && !e.ctrlKey && !e.altKey && !e.shiftKey && (e.target === document.body || e.target.matches('button:not([role])')) && !e.target.closest('.pop,#menu')) { e.preventDefault(); const all = S.book.shots; focusKey = (e.key === 'Home' ? all[0] : e.key === 'End' ? all.at(-1) : visible(focusKey) ? shot(focusKey) : all.find(s => visible(s.page)) || all[0]).page; grid(); return focusTile(); }
  // First back to where Space takes the photo, as it says there, then away from what the photo is for
  if (e.key === 'Escape') { const told = !$('shot').hidden && $('shot').className === 'typing'; if (band) letGo(true); else if (!elsewhere() && S.scanner.status === 'on' && (S.scanner.retake || S.scanner.before)) over(); /* its button says Esc */ else if (sel.size || picking) { if (sel.size) tell(t('Nothing is selected any more.')); clear(); if (document.activeElement === $('pick')) document.activeElement.blur(); /* Enter would begin again */ if (told) toShutter(); } else toShutter(); }
  if ((e.key === 'Delete' || e.key === 'Backspace') && sel.size && !e.repeat) $('pDel').click();
  if (e.code === 'Space' && !held) { e.preventDefault(); if (!$('scan').hidden && !e.repeat) $('shoot').disabled ? sound(false) : shoot(); }
  // With a page reached by the keys, that is the one meant.
  if (z === 'r' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.repeat && !S.scanner.retake) { const p = keyed && e.target.closest?.('.shot'), id = p ? p.dataset.id : [...sel][0]; if (picking ? sel.size !== 1 : sel.size > 1) toast(t('Select only the one to retake.')); else if (id) retake(id); else if (!$('last').hidden && !$('lastRe').disabled) $('lastRe').click(); }
});
const es = new EventSource('/api/events'); es.onmessage = poke; es.onerror = () => setTimeout(poke, 1500);
refresh().then(() => { act(() => pause(false))(); if (!bookId) return S.books.length && openBook(S.books[0].id); if (S.scanner.book !== bookId) return inLine('open', { book: bookId }); }).catch(e => toast(e.message));
