'use strict';
const $ = id => document.getElementById(id), all = q => [...document.querySelectorAll(q)];
const el = (t, c, x) => { const e = document.createElement(t); if (c) e.className = c; if (x != null) e.textContent = x; return e; };
const icon = n => { const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), u = document.createElementNS('http://www.w3.org/2000/svg', 'use'); u.setAttribute('href', '#i-' + n); s.append(u); return s; };
// What the app remembers comes with the page and goes back to the app.
const kept = document.documentElement.dataset;
const keep = (k, v) => { kept[k] = v; return api('settings', { [k]: v }).catch(() => {}); };
const mac = /Mac/.test(navigator.platform);
let bookId = kept.book || '', S = null, live = false, told = false;

// Talking to the app
const ERR = {
  'scanner is not connected': 'The scanner is not connected.',
  'scanner disconnected': 'The scanner was disconnected. Please check the USB cable.',
  'scanner not found or held by another program': 'No scanner found, or the maker’s software is using it. Please check power and USB cable, and quit that software.',
  'pages are still being processed': 'Some pages are still in progress. Please try again once they are done.',
  'no pages to export': 'There are no pages to export.',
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
};
const say = m => ERR[m] ? t(ERR[m])
  : /^no page found/.test(m) ? t('No page found. Please keep the whole page in view, on a surface of another color.')
  : /os error 28|No space left/.test(m) ? t('The disk is full. Please make some room.')
  : /os error (1|13|30)\b/.test(m) ? t('The folder with the books cannot be written to.')
  : /^jpeg/.test(m) ? t('The photo is damaged and cannot be read.')
  : /^processing failed/.test(m) ? t('This photo could not be processed. The original is still there.') : m;
async function api(path, body) {
  let r;
  try { r = await fetch('/api/' + path, body === undefined ? {} : { method: 'POST', body: JSON.stringify(body) }); }
  catch { $('dead').hidden = false; throw Error(t('The app does not answer.')); }
  $('dead').hidden = true;
  const j = await r.json().catch(() => ({ error: t('The app does not answer.') }));
  if (!r.ok) throw Error(say(j.error));
  return j;
}
const act = f => async e => { try { await f(e); } catch (x) { toast(x.message); } };

// A message, with something to do about it. What can be undone stays so after the message is gone,
// but only while its book is open: nobody expects a change elsewhere.
let gone; const undone = [];
const undoable = (what, run, book = bookId) => { const u = { what, run, book }; undone.push(u); if (undone.length > 200) undone.shift(); return u; };
const undo = async u => {
  undone.splice(undone.indexOf(u), 1); $('toast').hidden = true;
  const what = typeof u.what === 'string' ? u.what : u.what();
  if (!await u.run()) toast(t('Undone: “{what}”', { what }));
};
const takeBack = act(async () => { const u = undone.filter(u => !u.book || u.book === bookId).at(-1); if (u) await undo(u); else toast(t('There is nothing to undo.')); });
function toast(m, run, name) {
  // Inside the viewer the page behind is inert, so the message has to move in there.
  const box = $('toast'), home = $('viewer').open ? $('viewer') : !$('stage').hidden ? $('stage') : document.body;
  if (box.parentNode !== home) home.append(box);
  $('toastMsg').textContent = m; $('undo').hidden = !run; $('undo').textContent = name || t('Undo');
  $('undo').onclick = run && act(async () => { box.hidden = true; await run(); });
  box.hidden = false; clearTimeout(gone); gone = setTimeout(() => box.hidden = true, run ? 12000 : 6000);
}
// Says what was done and how to take it back.
const did = (what, run, book) => { const u = undoable(what, run, book); toast(what, () => undone.includes(u) && undo(u)); };

let sent = 0, got = 0; // an answer that comes late must not bring back what is over
async function refresh() {
  const id = bookId, no = ++sent, r = await api('state?book=' + encodeURIComponent(id));
  if (id !== bookId) return refresh(); // another book was opened meanwhile
  if (no < got) return;
  got = no;
  const old = S; S = r;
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
let list = [], total = 0, toCheck = [], lost = 0; // lost: photos that failed
const flawed = x => x.s.status === 'error' || !!x.p && !x.p.hidden && !x.p.fine && !!(x.p.blurred || x.p.covered || x.p.glare || x.s.error || x.gap);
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
const nos = id => span(list.filter(x => x.s.id === id).map(x => x.no));
const called = id => { const n = nos(id); return !n ? t('this capture') : /–/.test(n) ? t('pages {n}', { n }) : t('page {n}', { n }); };
const rtl = s => s.pages.length === 2 && s.pages[0].side === 'R';
const trouble = x => x.s.status === 'error' ? say(x.s.error)
  : x.s.error ? t('This page could not be made again, so the earlier version is shown.') + t(' ') + say(x.s.error)
  : x.p?.blurred ? t('Blurred because the paper was still moving. Please retake.')
  : x.p?.covered ? t('Fingers may cover text. A retake is advised; what they hide is then taken from the other photo.')
  : x.p?.glare ? t('A lamp is mirrored in glossy paper and hides some print. Move the book a few centimeters and retake; both photos are then put together.')
  : !x.gap ? '' : x.gap.to > x.gap.from ? t('The printed page numbers jump from {from} to {to}. Pages may be missing before this one.', x.gap)
  : t('The printed page numbers go back from {from} to {to}. Pages may be in the book twice.', x.gap);
const flaw = xs => xs.some(x => x.s.error) ? t('could not be made again') : xs.some(x => x.p.blurred) ? t('blurred, please retake') : xs.some(x => x.p.covered) ? t('fingers over text') : xs.some(x => x.p.glare) ? t('glare on glossy paper') : t('page numbers do not go on');
const count = n => t('{n} {n|page|pages}', { n });

function render(old) {
  const b = S.book, c = S.scanner, on = c.status === 'on', was = old?.scanner.status === 'on';
  const other = old?.book?.id !== b?.id;
  list = pagesOf(b); total = list.filter(x => x.no).length; toCheck = list.filter(flawed); lost = toCheck.filter(x => !x.p).length;
  const busy = (b?.shots || []).filter(s => s.status === 'queued').length;
  for (const k of [...sel]) if (!list.some(x => x.key === k)) sel.delete(k);

  if (document.activeElement !== $('title') || other) $('title').value = b ? b.title : '';
  $('title').disabled = !b;
  $('count').textContent = !b || !list.length ? '' : count(total) + (busy ? ' · ' + t('{n} {n|photo|photos} in progress', { n: busy }) : '');
  $('export').disabled = !S.exporting && (!total || busy > 0); $('export').textContent = t(S.exporting ? 'Exporting…' : 'Export'); $('export').title = busy ? t('Some pages are still in progress.') : '';
  $('export').classList.toggle('primary', !stageOn() && total > 0);
  $('project').hidden = !on; $('connect').hidden = stageOn();
  if (!on && !stage.hidden) { leave(); toast(say(c.error || 'scanner is not connected')); }
  scanPane(on, was);
  if (b) {
    const o = b.options, fixes = ['flatten', 'fingers', 'edges', 'specks'].filter(k => o[k]).length;
    for (const s of all('#opts .seg')) press(s, o[s.dataset.key]);
    for (const i of all('[data-opt]')) i.checked = o[i.dataset.opt];
    $('optsNow').textContent = `${t('Book settings')}${t(': ')}${t(COLOR[o.color])} · ${t(PAGES[o.pages])} · ${t('{n} {n|correction|corrections}', { n: fixes })}`;
  }
  $('tools').hidden = !list.length;
  // It comes and goes while photos are worked on: neither the buttons nor the pages may move.
  const top = scroller.offsetTop; $('warn').hidden = !toCheck.length;
  $('warnMsg').textContent = [lost && t('{n} {n|photo|photos} failed', { n: lost }), toCheck.length > lost && t('{n} {n|page|pages} to check', { n: toCheck.length - lost })].filter(Boolean).join(' · ');
  if (!follow && !narrow.matches) scroller.scrollTop += scroller.offsetTop - top;
  fill(); grid(); stick(); picked(); steps(on);
  if (other) { news.clear(); newest = instead = ''; known = new Set((b?.shots || []).map(s => s.id)); missed.clear(); follow = on; if (on && !narrow.matches) toEnd(); else { scroller.scrollTop = 0; pill(); } }
  else arrivals(old, on);
  if (on && !was && !narrow.matches) toEnd();
  lastPane();
  if ($('viewer').open) view();
  if (old?.exporting || S.exporting) progress();
}
const COLOR = { color: 'Color', gray: 'Gray', bw: 'B/W', photo: 'Natural' }, PAGES = { auto: 'Auto', double: 'Two pages', single: 'One page' };
function press(seg, v) { for (const b of seg.children) b.setAttribute('aria-pressed', b.dataset.v === v); }

// What has come in since the last look. The scanner says so aloud, because one looks at the book.
let known = new Set(), news = new Map(), missed = new Set(), follow = true, importing = false;
let newest = '', instead = ''; // the capture taken last, and the one it replaced
const quiet = new Set(); // captures that come back by an undo
function arrivals(old, on) {
  let more = false, put = '';
  let taken = ''; const were = new Set((old?.book?.shots || []).map(s => s.id));
  for (const s of S.book?.shots || []) {
    if (!known.has(s.id)) {
      known.add(s.id);
      const was = s.under?.find(id => were.has(id)) || ''; // the one it takes the place of
      if (!was && inserting()) put = s.id;
      else if (!was) { more = true; if (!follow || narrow.matches) missed.add(s.id); }
      if (on && !importing && !quiet.delete(s.id)) {
        news.set(s.id, taken = was); newest = s.id; instead = was; flash();
        if (!was) { regain = ''; undoable(() => t('Captured: {what}.', { what: called(s.id) }), () => putBack(s.id)); }
      }
    }
    if (news.has(s.id) && s.status !== 'queued') { announce(s, news.get(s.id)); news.delete(s.id); }
  }
  if (put) cards.get(put)?.scrollIntoView({ block: 'nearest' });
  if (more && follow && !narrow.matches) toEnd(); else pill();
  if (taken) { const s = S.book.shots; if (s.at(-1).id === newest) { if (hadBefore) act(() => target(true))(); } else if (hadBefore) regain = newest; hadBefore = false; scanPane(on, on); }
  if (S.scanner.error && S.scanner.error !== old?.scanner.error) sound(false);
}
function announce(s, before) {
  const mine = list.filter(x => x.s.id === s.id), bad = mine.filter(flawed);
  if (bad.length) { overlay(s.status === 'error' ? trouble(bad[0]) : `⚠ ${t('Page {n}', { n: span(bad.map(x => x.no)) })}${t(': ')}${flaw(bad)}`, 'bad', 4000); sound(false); }
  else overlay('✓ ' + (nos(s.id) || t('Left out')), '', 1500);
  const b = bookId;
  if (before) did(t('Retaken: {what}.', { what: called(s.id) }), () => { quietly(before); return api(`books/${b}/restore`, { shots: [before] }).then(() => {}); });
}
// Undoing a capture takes the photo away, which can be undone in turn.
const putBack = async id => { await askRemove([id], t('Put back')); return true; };
const quietly = (...ids) => ids.forEach(i => { quiet.add(i); known.delete(i); });
let fading;
function overlay(m, kind, ms) { const e = $('shot'); e.textContent = m; e.className = kind; e.hidden = false; clearTimeout(fading); fading = ms && setTimeout(() => e.hidden = true, ms); }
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
function toEnd() { missed.clear(); follow = true; pill(); stick(); if (narrow.matches) $('grid').lastElementChild?.scrollIntoView({ block: 'end' }); }
function pill() { const n = list.filter(x => missed.has(x.s.id)).length; $('pill').hidden = !n || sel.size > 0; $('pill').textContent = '↓ ' + t('{n} new {n|page|pages}', { n }); }
$('pill').onclick = toEnd;
// Only somebody scrolling up ends the following: not pages coming in below, nor the browser moving
// up because the pages were lower for a moment.
let top0 = 0, tall0 = 0;
function stick() { if (follow && !narrow.matches) scroller.scrollTop = scroller.scrollHeight; top0 = scroller.scrollTop; tall0 = scroller.scrollHeight; }
scroller.onscroll = () => { const y = scroller.scrollTop, tall = scroller.scrollHeight; if (y + scroller.clientHeight > tall - 120) follow = true; else if (y < top0 - 1 && tall === tall0) follow = false; [top0, tall0] = [y, tall]; if (follow && missed.size) { missed.clear(); pill(); } };
new ResizeObserver(() => { fill(); stick(); }).observe(scroller);
new ResizeObserver(stick).observe($('grid'));

// Pages, in pairs as they lie in the book
let picking = false; // whether a click selects, and does not open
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
  const by = new Map(shots.map(s => [s.id, []]));
  for (const x of list) by.get(x.s.id).push(x);
  if (!list.some(x => x.key === focusKey)) focusKey = list[0]?.key || '';
  shots.forEach((s, n) => {
    let box = cards.get(s.id);
    if (!box) { box = el('div', 'shot'); box.dataset.id = s.id; box.draggable = true; cards.set(s.id, box); }
    const mine = by.get(s.id);
    box.classList.toggle('rtl', rtl(s));
    while (box.children.length > mine.length) box.lastChild.remove();
    mine.forEach((x, i) => tile(box.children[i] || box.appendChild(blank()), x));
    if (g.children[n] !== box) g.insertBefore(box, g.children[n] || null);
  });
  for (const [id, box] of cards) if (!by.has(id)) { box.remove(); cards.delete(id); }
}
function blank() {
  const e = el('div', 'pg'), im = el('div', 'im'), tick = el('span', 'tick'); e.setAttribute('role', 'option');
  tick.append(icon('check')); im.append(el('span', 'txt'), tick); e.append(im, el('span', 'cap')); return e;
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
  const notes = [x.p?.hidden && t('Left out'), st === 'queued' && src && t('In progress…'), bad && (st === 'error' || x.s.error ? t('Click to see why') : x.p.blurred ? t('Blurred, please retake') : x.p.covered || x.p.glare ? t('Retake advised') : t('Printed: {from} → {to}', x.gap))].filter(Boolean);
  const words = [x.no, ...notes].filter(Boolean).join(' · ');
  if (cap.dataset.now !== words + !!x.s.override) {
    cap.dataset.now = words + !!x.s.override;
    cap.replaceChildren(...[bad && icon('warn'), x.p?.hidden && icon('out'), x.s.override && icon('own')].filter(Boolean), words);
  }
  e.className = 'pg' + (bad ? ' bad' : '') + (x.p?.hidden ? ' out' : '') + (st === 'queued' ? ' busy' : '') + (x.p ? '' : ' wide');
  e.setAttribute('aria-selected', sel.has(x.key)); e.tabIndex = x.key === focusKey ? 0 : -1;
  e.setAttribute('aria-label', [x.no && t('Page {n}', { n: x.no }), !src && t(st === 'error' ? 'Failed' : 'In progress…'), ...notes, x.s.override && t('own settings')].filter(Boolean).join(', '));
}
const at = key => list.findIndex(x => x.key === key);
const picks = () => list.filter(x => sel.has(x.key));
function choose(key, how) {
  if (how === 'range' && at(anchor) >= 0) { const [a, b] = [at(anchor), at(key)].sort((p, q) => p - q); sel.clear(); base.forEach(k => sel.add(k)); list.slice(a, b + 1).forEach(x => sel.add(x.key)); }
  else { sel.has(key) ? sel.delete(key) : sel.add(key); anchor = key; base = [...sel]; }
  focusKey = key; grid(); picked(); tileOf(key)?.scrollIntoView({ block: 'nearest' }); // the bar below may have covered it
}
const tileOf = key => $('grid').querySelector(`[data-key="${key}"]`);
function clear() { sel.clear(); anchor = ''; picking = false; grid(); picked(); }
function chooseAll() { for (const x of list) sel.add(x.key); grid(); picked(); }
// Removing and moving go by whole photos.
const wantedPages = () => picks().filter(x => x.p && !x.p.hidden); // for the export
const half = () => picks().some(x => list.some(y => y.s === x.s && !sel.has(y.key)));
const shotsPicked = () => S.book.shots.map(s => s.id).filter(id => list.some(x => x.s.id === id && sel.has(x.key)));
function picked() {
  const p = picks(), n = p.length, one = half();
  if (!list.length) picking = false;
  const open = picking || n > 0;
  document.body.classList.toggle('picking', open); $('picked').hidden = !open; $('pick').setAttribute('aria-pressed', open); pill();
  if (!open) return;
  $('pickedN').textContent = n ? t('{n} selected', { n }) : t('Click the pages you want');
  $('pAll').disabled = n === list.length; $('pMove').disabled = $('pDel').disabled = !n;
  $('pHide').textContent = t(n && p.every(x => !x.p || x.p.hidden) ? 'Include' : 'Exclude'); $('pHide').disabled = !p.some(x => x.p);
  $('pExport').disabled = !wantedPages().length || p.some(x => x.s.status === 'queued');
  $('pNote').hidden = !one; $('pNote').textContent = t('Moving and removing take the facing pages along.');
}
$('grid').onclick = e => {
  const p = e.target.closest('.pg'); if (!p) return;
  const k = p.dataset.key; focusKey = k;
  if (e.shiftKey) choose(k, 'range'); else if (e.metaKey || e.ctrlKey || picking || sel.size || e.target.closest('.tick')) choose(k); else open(k);
};
$('grid').onkeydown = e => {
  const k = focusKey, i = at(k), here = document.activeElement?.closest?.('.pg'); if (!here || i < 0) return;
  const go = d => { const x = list[Math.max(0, Math.min(list.length - 1, i + d))]; if (e.shiftKey) { if (!anchor) { anchor = k; base = [...sel]; } choose(x.key, 'range'); } focusKey = x.key; grid(); focusTile(); };
  const row = d => { // the nearest page in the row above or below
    const r = here.getBoundingClientRect(), all = [...$('grid').querySelectorAll('.pg')].map(p => [p, p.getBoundingClientRect()]).filter(([, q]) => d > 0 ? q.top > r.top + 9 : q.top < r.top - 9);
    if (!all.length) return 0;
    const y = d > 0 ? Math.min(...all.map(a => a[1].top)) : Math.max(...all.map(a => a[1].top));
    const best = all.filter(a => Math.abs(a[1].top - y) < 9).sort((a, b) => Math.abs(a[1].left - r.left) - Math.abs(b[1].left - r.left))[0];
    return at(best[0].dataset.key) - i;
  };
  const back = S.book.options.swapLR ? -1 : 1;
  const f = { ArrowLeft: () => go(-back), ArrowRight: () => go(back), ArrowUp: () => go(row(-1)), ArrowDown: () => go(row(1)), Home: () => go(-list.length), End: () => go(list.length), Enter: () => open(k), ' ': () => choose(k) }[e.key];
  if (!f || (e.key === ' ' && !keyed)) return;
  e.preventDefault(); e.stopPropagation(); f();
};
function focusTile() { const p = tileOf(focusKey); p?.focus({ focusVisible: true, preventScroll: true }); p?.scrollIntoView({ block: 'nearest' }); }
$('size').value = kept.size || 130;
$('size').oninput = e => { kept.size = e.target.value; fill(); };
$('size').onchange = e => keep('size', e.target.value);

// What can be done to several pages at once; each has its way back.
const mark = (keys, what, book = bookId) => api(`books/${book}/mark`, { pages: keys, ...what });
const askHide = async xs => {
  const b = bookId, hidden = !xs.every(x => x.p.hidden), keys = xs.filter(x => x.p.hidden !== hidden).map(x => x.key);
  await mark(keys, { hidden });
  did(t(hidden ? '{n} {n|page|pages} left out of the export.' : '{n} {n|page|pages} back in the export.', { n: keys.length }), () => mark(keys, { hidden: !hidden }, b).then(() => {}));
};
const askRemove = async (ids, name) => {
  const b = bookId, n = list.filter(x => ids.includes(x.s.id) && x.p).length, what = ids.length === 1 ? called(ids[0]) : count(n);
  await api(`books/${b}/remove`, { shots: ids });
  const back = async () => { quietly(...ids); await api(`books/${b}/restore`, { shots: ids }); if ($('viewer').open && b === bookId) { cur = ids[0]; await refresh(); } };
  if (name) toast(t('Removed: {what}.', { what }), back, name); else did(t('Removed: {what}.', { what }), back);
};
const askOrder = async (ids, m) => { const b = bookId, old = S.book.shots.map(s => s.id); await api(`books/${b}/order`, { shots: ids }); did(m, () => api(`books/${b}/order`, { shots: old }).then(() => {})); };
new ResizeObserver(() => document.documentElement.style.setProperty('--bar', $('picked').offsetHeight + 'px')).observe($('picked')); // messages stay above it
$('pNone').onclick = clear; $('pAll').onclick = chooseAll;
$('pick').onclick = () => { if (picking || sel.size) return clear(); picking = true; picked(); };
$('pExport').onclick = () => exportPanel(true);
$('pHide').onclick = act(async () => { await askHide(picks().filter(x => x.p)); clear(); });
$('pDel').onclick = act(async () => { const ids = shotsPicked(); clear(); await askRemove(ids); });
$('pMove').onclick = () => {
  $('moveList').replaceChildren(...S.books.filter(b => b.id !== bookId).map(b => bookRow(b, () => transfer(b.id, b.title))));
  $('moveTitle').value = $('moveAfter').value = ''; $('moveAfter').max = total; $('mover').showModal(); $('moveAfter').focus();
};
$('moveHere').onsubmit = act(async e => { // the photo of the page named, and all others behind it
  e.preventDefault(); if ($('moveAfter').value === '') return;
  const n = +$('moveAfter').value, ids = shotsPicked(), to = list.find(x => x.no === n)?.s.id, rest = S.book.shots.map(s => s.id).filter(i => !ids.includes(i));
  if (n && !to) return toast(t('There is no page {n}.', { n }));
  if (ids.includes(to)) return toast(t('Page {n} is one of those to be moved.', { n }));
  const i = rest.indexOf(to) + 1; $('mover').close(); clear();
  await askOrder([...rest.slice(0, i), ...ids, ...rest.slice(i)], t('Order changed.'));
});
$('moveNew').onsubmit = act(e => { e.preventDefault(); return transfer('', $('moveTitle').value.trim()); });
const transfer = async (to, title) => {
  const from = bookId, ids = shotsPicked(), n = list.filter(x => ids.includes(x.s.id) && x.p).length;
  const r = await api(`books/${from}/transfer`, { shots: ids, to, title });
  $('mover').close(); clear(); await refresh();
  did(t('Moved {what} to “{book}”.', { what: count(n), book: S.books.find(b => b.id === r.id)?.title || title }), async () => { quietly(...ids); await api(`books/${r.id}/transfer`, { shots: ids, to: from, at: r.at }); });
};

// Dragging moves the photo, or everything selected; only files from outside are imported.
let held = null, spot = null;
const drop = (box, side) => { for (const b of all('.shot.before,.shot.after')) b.classList.remove('before', 'after'); spot = box && held && !held.includes(box.dataset.id) ? [box.dataset.id, side] : null; if (spot) box.classList.add((side > 0) !== !!S.book.options.swapLR ? 'after' : 'before'); };
$('grid').ondragstart = e => { const p = e.target.closest?.('.shot'); if (!p) return; held = [...p.querySelectorAll('.pg')].some(q => sel.has(q.dataset.key)) ? shotsPicked() : [p.dataset.id]; e.dataTransfer.setData('text/plain', ''); e.dataTransfer.effectAllowed = 'move'; };
$('grid').ondragend = () => { drop(null); held = null; };
addEventListener('dragover', e => {
  e.preventDefault();
  if (held) { const b = e.target.closest?.('.shot'), r = b?.getBoundingClientRect(); drop(b, r && (e.clientX > r.left + r.width / 2) !== !!S.book.options.swapLR ? 1 : -1); }
  else if (e.dataTransfer.types.includes('Files')) document.body.classList.add('drop');
});
addEventListener('dragleave', e => { if (!e.relatedTarget) document.body.classList.remove('drop'); });
addEventListener('drop', act(async e => {
  e.preventDefault(); document.body.classList.remove('drop');
  if (!held) { if (e.dataTransfer.files.length) await importFiles(e.dataTransfer.files); return; }
  if (!spot) return;
  const [to, side] = spot, rest = S.book.shots.map(s => s.id).filter(i => !held.includes(i)), i = rest.indexOf(to) + (side > 0), moved = [...rest.slice(0, i), ...held, ...rest.slice(i)];
  await askOrder(moved, t('Order changed.'));
}));

// Viewer: the pages of one photo side by side
let cur = '', curAt = 0, photo = false, Z = 1, scale = 1;
const wrap = $('vWrap'), sheet = $('vMove');
const mine = () => list.filter(x => x.s.id === cur);
function open(key) { cur = key.split('/')[0]; photo = false; Z = 1; if (!$('viewer').open) { $('vCaps').replaceChildren(); $('viewer').showModal(); } view(); wrap.focus({ focusVisible: false }); }
function view() {
  let xs = mine();
  if (!xs.length) { // taken again, or removed: go on with what is there now
    const all = S.book?.shots || []; cur = (all.find(s => s.under?.includes(cur)) || all[Math.min(curAt, all.length - 1)])?.id; xs = mine();
    if (!xs.length) return $('viewer').close();
  }
  const s = xs[0].s, ix = curAt = S.book.shots.indexOf(s), last = S.book.shots.length - 1, o = s.override || S.book.options, seen = rtl(s) ? [...xs].reverse() : xs, bare = !xs[0].p || s.made < 0, both = photo || bare;
  const n = nos(s.id), swap = S.book.options.swapLR;
  $('vPos').textContent = !n ? (s.status === 'done' ? t('Left out') : t('Photo {n} of {all}', { n: ix + 1, all: last + 1 })) : t(/–/.test(n) ? 'Pages {n} of {all}' : 'Page {n} of {all}', { n, all: total });
  // The arrows point the way the book runs, as the keys do.
  $('vPrev').disabled = ix === (swap ? last : 0); $('vNext').disabled = ix === (swap ? 0 : last);
  $('vPrev').setAttribute('aria-label', t(swap ? 'Next pages' : 'Previous pages')); $('vNext').setAttribute('aria-label', t(swap ? 'Previous pages' : 'Next pages'));
  const figs = [...both ? [{ src: `/raw/${S.book.id}/${s.id}`, raw: true }] : [], ...bare ? [] : seen.map(x => ({ src: url(x, 'full'), x }))];
  const key = figs.map(f => f.src).join();
  if (sheet.dataset.key !== key) {
    sheet.dataset.key = key;
    sheet.replaceChildren(...figs.map(f => {
      const g = el('figure', f.raw ? 'photo' : ''), i = el('img'); i.src = f.src; i.draggable = false; i.alt = f.raw ? t('Photo') : t('Page {n}', { n: f.x.no || '–' });
      if (f.x) { g.dataset.w = f.x.p.w; g.dataset.h = f.x.p.h; g.title = f.x.p.laser ? t('Flattened by laser measurement') : ''; } else i.onload = () => { g.dataset.w = i.naturalWidth; g.dataset.h = i.naturalHeight; size(); };
      g.append(i); return g;
    }));
    for (const d of [1, -1]) for (const x of list.filter(x => x.s.id === S.book.shots[ix + d]?.id && x.p && x.s.made >= 0)) new Image().src = url(x, 'full');
  }
  sheet.classList.toggle('busy', s.status === 'queued'); size();
  $('vState').textContent = s.status === 'queued' ? t('In progress…') : '';
  captions(bare ? [] : seen, s.status === 'error' ? say(s.error) : '');
  $('vCompare').setAttribute('aria-pressed', photo); $('vCompare').disabled = bare;
  $('vFlag').hidden = !toCheck.some(x => x.s.id !== cur);
  $('vScope').textContent = t(xs.length > 1 ? 'Both pages' : 'This photo') + t(': ').trim();
  $('vOwn').hidden = !s.override; $('vUp').disabled = ix === 0; $('vDown').disabled = ix === last;
  for (const b of [$('vRe'), $('vIns')]) { b.disabled = S.scanner.status !== 'on'; b.title = b.disabled ? t('The scanner is not connected.') : ''; }
  press($('vColor'), o.color);
}
// What is said about each page, and its buttons. They stay the same elements while pages are worked
// on, or a click could land between two of them.
function captions(xs, wrong) {
  const row = $('vCaps'), n = wrong ? 1 : xs.length;
  while (row.children.length > n) row.lastChild.remove();
  while (row.children.length < n) {
    const d = el('div'), k = row.children.length, x = () => { const xs = mine(); return (rtl(xs[0].s) ? xs.reverse() : xs)[k]; };
    d.append(el('strong'), el('span', 'flag'), el('button', '', t('Page is fine')), el('button'));
    d.children[2].onclick = act(() => isFine(x())); d.children[3].onclick = act(() => askHide([x()]));
    row.append(d);
  }
  [...row.children].forEach((d, k) => {
    const [name, flag, fine, out] = d.children, x = xs[k];
    name.textContent = !x ? '' : x.no ? t('Page {n}', { n: x.no }) : t('Left out');
    flag.textContent = wrong || trouble(x); flag.hidden = !wrong && !flawed(x); fine.hidden = !x || !flawed(x); out.hidden = !x;
    if (x) out.textContent = t(x.p.hidden ? 'Include in export' : 'Leave out of export');
  });
}
async function isFine(x) {
  const b = bookId; await mark([x.key], { fine: true });
  did(t('No longer marked.'), async () => { cur = x.s.id; await mark([x.key], { fine: false }, b); });
  await refresh(); if (cur === x.s.id && !mine().some(flawed)) nextFlag();
}
function size() { // fit everything into the window, then enlarge
  const g = [...sheet.children], W = wrap.clientWidth - 24, H = wrap.clientHeight - 24, box = f => [+f.dataset.w || 4, +f.dataset.h || 3];
  const raw = g.filter(f => f.classList.contains('photo')), pages = g.filter(f => !raw.includes(f)), room = raw.length && pages.length ? (W - 14) / 2 : W;
  for (const part of [raw, pages]) {
    if (!part.length) continue;
    const k = Math.min((room - 3 * (part.length - 1)) / part.reduce((n, f) => n + box(f)[0], 0), H / Math.max(...part.map(f => box(f)[1]))) * Z;
    for (const f of part) { f.style.width = box(f)[0] * k + 'px'; f.style.height = box(f)[1] * k + 'px'; }
    scale = k * devicePixelRatio;
  }
  wrap.classList.toggle('zoomed', Z > 1); $('vFit').textContent = Z > 1 ? Math.round(scale * 100) + '%' : t('Fit');
}
function enlarge(z, x, y) { // around a point that stays where it is
  const r = wrap.getBoundingClientRect(), s = sheet.getBoundingClientRect(); x ??= r.left + r.width / 2; y ??= r.top + r.height / 2;
  const fx = (x - s.left) / s.width, fy = (y - s.top) / s.height;
  Z = Math.max(1, Math.min(8, z)); size();
  const q = sheet.getBoundingClientRect(); wrap.scrollLeft += q.left + fx * q.width - x; wrap.scrollTop += q.top + fy * q.height - y;
}
new ResizeObserver(() => $('viewer').open && size()).observe(wrap);
const step = d => { const n = S.book.shots[S.book.shots.findIndex(s => s.id === cur) + d]; if (n) { cur = n.id; view(); } };
const nextFlag = () => { const i = at(cur + '/0'), x = [...list.slice(i + 1), ...list.slice(0, i)].find(x => x.s.id !== cur && flawed(x)); if (x) { cur = x.s.id; view(); } };
const compare = () => { if (!$('vCompare').disabled) { photo = !photo; view(); } };
const override = ch => { const s = mine()[0].s, o = { ...(s.override || S.book.options) }; ch(o); return api(`books/${bookId}/options`, { shot: s.id, options: o }); };
$('warnGo').onclick = () => toCheck[0] && open(toCheck[0].key);
$('vPrev').onclick = () => step(S.book.options.swapLR ? 1 : -1); $('vNext').onclick = () => step(S.book.options.swapLR ? -1 : 1); $('vClose').onclick = () => $('viewer').close(); $('vFlag').onclick = nextFlag; $('vCompare').onclick = compare;
$('vIn').onclick = () => enlarge(Z * 1.5); $('vOut').onclick = () => enlarge(Z / 1.5); $('vFit').onclick = () => enlarge(1);
$('viewer').onclose = () => {
  document.body.append($('toast')); // keep an undo offer in sight
  keyed = false;
  const x = mine()[0]; sheet.replaceChildren(); sheet.dataset.key = '';
  if (x) { focusKey = x.key; grid(); const p = tileOf(x.key); p?.focus({ focusVisible: false, preventScroll: true }); if (S.scanner.status !== 'on' || !follow) p?.scrollIntoView({ block: 'nearest' }); }
};
let pan = null;
wrap.onpointerdown = e => { if (e.button) return; pan = { x: e.clientX, y: e.clientY, l: wrap.scrollLeft, t: wrap.scrollTop, far: false }; wrap.setPointerCapture(e.pointerId); };
wrap.onpointermove = e => { if (!pan) return; const dx = e.clientX - pan.x, dy = e.clientY - pan.y; if (Math.hypot(dx, dy) > 4) pan.far = true; if (pan.far && Z > 1) { wrap.classList.add('drag'); wrap.scrollLeft = pan.l - dx; wrap.scrollTop = pan.t - dy; } };
wrap.onpointerup = e => { const p = pan; pan = null; wrap.classList.remove('drag'); if (p && !p.far) enlarge(Z > 1 ? 1 : 2.5, e.clientX, e.clientY); };
wrap.onpointercancel = () => { pan = null; wrap.classList.remove('drag'); };
wrap.addEventListener('wheel', e => { if (!e.ctrlKey && !e.metaKey) return; e.preventDefault(); enlarge(Z * Math.exp(-e.deltaY / 100), e.clientX, e.clientY); }, { passive: false });
$('vRot').onclick = act(async () => { const b = bookId, s = mine()[0].s, old = s.override || null; await override(o => o.turn = (o.turn + 90) % 360); did(t('Turned: {what}.', { what: called(s.id) }), () => api(`books/${b}/options`, { shot: s.id, ...(old && { options: old }) }).then(() => {})); });
$('vColor').onclick = act(e => e.target.dataset.v && override(o => o.color = e.target.dataset.v));
$('vOwn').onclick = act(() => api(`books/${bookId}/options`, { shot: cur }));
const shift = d => act(async () => { const ids = S.book.shots.map(s => s.id), i = ids.indexOf(cur); [ids[i], ids[i + d]] = [ids[i + d], ids[i]]; await askOrder(ids, t(d < 0 ? 'Moved earlier.' : 'Moved later.')); });
$('vUp').onclick = shift(-1); $('vDown').onclick = shift(1);
$('vDel').onclick = act(async () => { const ids = S.book.shots.map(s => s.id), i = ids.indexOf(cur), id = cur; cur = ids[i + 1] || ids[i - 1] || ''; await askRemove([id]); });
let hadBefore = false, regain = ''; // automatic capture waits while a page is taken again, and until the book is back where it was
const retake = act(async id => { hadBefore ||= wanted; regain = ''; await target(false, id); });
$('vRe').onclick = () => { const id = cur; $('viewer').close(); retake(id); };
// Pages that were forgotten: from now on photos go in before this one, one after another.
let before = '';
const inserting = () => S.scanner.status === 'on' && S.scanner.book === bookId && S.scanner.before;
const insert = act(async id => { before = id; follow = false; await target(wanted); });
const inserted = act(async () => { before = ''; await target(wanted); if (!narrow.matches) toEnd(); });
$('vIns').onclick = () => { const id = cur; $('viewer').close(); insert(id); };
$('lastRe').onclick = () => newestShot() && retake(newestShot().id);

// Scanner
let left = true, asked = false, begun = false, greeted = false, frames = false, seq = 0; // left: disconnected on purpose
const stageOn = () => S.scanner.status !== 'off' || !left && !!S.scanner.error;
function scanPane(on, was) {
  const c = S.scanner, b = S.book, show = stageOn(), armed = c.retake;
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
  // The bar over the picture: what the next photo is for, or what went wrong.
  const wrong = on && !armed && c.error, ahead = b && c.before && c.book === b.id && b.shots.find(s => s.id === c.before || s.under?.includes(c.before));
  if (c.auto || !regain || !b?.shots.some(s => s.id === regain)) regain = '';
  if (!asking) before = ahead ? c.before : '';
  $('armed').hidden = !on || !armed && !wrong && !regain && !ahead; $('disarm').hidden = !!wrong; $('disarm').textContent = t(armed ? 'Cancel' : ahead ? 'Done' : 'Switch on');
  $('armedMsg').textContent = wrong ? say(c.error) + (c.unsaved ? t(' ') + t('{n} {n|photo waits|photos wait} in memory until there is room.', { n: c.unsaved }) : '')
    : armed ? t('Retaking {what}. Open the book at this place, then press Space.', { what: called(armed) })
    : ahead ? t('New pages go in before {what}.', { what: called(ahead.id) })
    : regain ? t('Retaken: {what}. Go back to where you stopped, then switch automatic capture on.', { what: called(regain) }) : '';
  const place = $('armed').hidden || wrong ? [] : list.filter(x => x.s.id === (armed || ahead?.id || regain)), pics = place.map(x => x.p && url(x, 'thumb') || `/raw/${b.id}/${x.s.id}`);
  if ($('armedPics').dataset.now !== pics.join()) { $('armedPics').dataset.now = pics.join(); $('armedPics').replaceChildren(...(place.length && rtl(place[0].s) ? [...pics].reverse() : pics).map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
  if (!asking && stage.hidden) wanted = c.auto;
  $('auto').checked = c.auto; $('auto').disabled = !on || !!armed; $('view').classList.toggle('auto', on && c.auto);
  $('shoot').disabled = !on; $('shoot').title = on ? '' : t('The scanner is not connected.'); $('sShoot').disabled = !on;
  $('shootName').textContent = t(armed ? 'Retake' : c.auto ? 'Capture now' : 'Capture');
  if (c.taking) { begun = true; overlay(t('Hold still…'), 'hold', 15000); } else if ($('shot').className === 'hold' && begun) $('shot').hidden = true;
  if (frames && !begun && !greeted) { greeted = true; overlay(t(c.auto ? 'Ready. Turn a page.' : 'Ready. Press Space.'), 'hold', 6000); }
  $('total').textContent = b ? count(total) : '';
  if (begun) asked = false;
  // Another window may have the scanner work for another book.
  const other = on && c.book && c.book !== b?.id && S.books.find(x => x.id === c.book);
  $('target').hidden = !b; $('target').classList.toggle('ask', asked); $('freshBook').hidden = !list.length;
  $('targetMsg').textContent = !b ? '' : other ? t('New pages go to “{book}”.', { book: other.title }) : asked ? t('New pages are added to “{book}”, which has {n} already.', { book: b.title, n: count(total) }) : t('New pages go to “{book}”.', { book: b.title });
  $('light').textContent = c.light > 0 ? '+' + c.light : String(c.light).replace('-', '−');
  $('dim').disabled = !on || c.light <= -5; $('lit').disabled = !on || c.light >= 5;
  $('unplug').textContent = t(on ? 'Disconnect' : 'Close'); $('unplug').disabled = c.status === 'connecting';
}
// The capture taken last, which is not the last one of the book after a retake. Its place stays
// the same while it is worked on, so that nothing below jumps.
const newestShot = () => S.book?.shots.find(s => s.id === newest) || S.book?.shots.at(-1);
function lastPane() {
  const s = newestShot(), box = $('lastPages'); $('last').hidden = !s || $('scan').hidden; if (!s) return;
  const xs = list.filter(x => x.s === s), fail = s.status === 'error', busy = !fail && s.made < 0, bad = xs.filter(flawed), again = s.id === newest && !!instead;
  $('lastName').textContent = t(again ? 'Retaken' : 'Last capture') + t(': ') + (busy ? t('In progress…') : fail ? t('Failed') : called(s.id));
  // Two lines at most, else it moves the buttons below; all of it is in the viewer.
  $('lastNote').title = $('lastNote').textContent = fail ? trouble(xs[0]) : bad.length ? `${t('Page {n}', { n: span(bad.map(x => x.no)) })}${t(': ')}${flaw(bad)}` : '';
  $('lastRe').disabled = S.scanner.status !== 'on' || S.scanner.retake === s.id;
  box.classList.toggle('busy', busy || s.status === 'queued'); box.classList.toggle('bad', fail || bad.length > 0);
  box.onclick = () => open(s.id);
  if (busy) return;
  const src = fail ? [`/raw/${bookId}/${s.id}`] : (rtl(s) ? [...xs].reverse() : xs).map(x => url(x, 'full'));
  if (box.dataset.key !== src.join()) { box.dataset.key = src.join(); box.replaceChildren(...src.map(u => { const i = el('img'); i.alt = ''; i.src = u; return i; })); }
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
let wanted = false, asking = 0, turnstile = Promise.resolve();
const target = (auto, retake = '') => {
  wanted = auto; asking++;
  const p = turnstile.then(() => api('scanner/target', { book: bookId, auto, replace: retake, before })).finally(() => asking--);
  turnstile = p.catch(() => {});
  return p;
};
const shoot = act(() => api('scanner/shoot', { book: bookId, replace: S.scanner.retake }));
const connect = act(async () => { left = false; await target(wanted); await api('scanner/connect', {}); });
$('shoot').onclick = shoot; $('connect').onclick = $('viewGo').onclick = connect;
$('unplug').onclick = act(async () => { left = true; if (S.scanner.status === 'on') await api('scanner/disconnect', {}); else await refresh(); });
$('auto').onchange = act(e => target(e.target.checked));
$('disarm').onclick = act(() => { if (inserting() && !S.scanner.retake) return inserted(); const on = hadBefore || !!regain; hadBefore = false; return target(on); });
const light = d => act(() => api('scanner/light', { light: S.scanner.light + d }));
$('dim').onclick = light(-1); $('lit').onclick = light(1);

// Projector: the live picture fills the screen; it can be turned, enlarged, frozen and drawn on.
let frozen = false, pen = '', hadAuto = false, idle, shape = '';
const V = { a: +kept.turn || 0, z: 1, x: 0, y: 0 }, stage = $('stage');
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
  $('sZoom').textContent = Math.round(V.z * 100) + '%';
}
const mid = e => { const r = stage.getBoundingClientRect(); return [e.clientX - r.left - r.width / 2, e.clientY - r.top - r.height / 2]; };
function zoom(k, x = 0, y = 0) { // around a point that stays where it is
  const z = Math.max(1, Math.min(8, V.z * k)); k = z / V.z;
  V.x = x - (x - V.x) * k; V.y = y - (y - V.y) * k; V.z = z; fit();
}
function turn() { V.a = (V.a + 90) % 360; keep('turn', String(V.a)); [V.x, V.y] = [-V.y, V.x]; fit(); }
function freeze(on) { frozen = on; $('sFreeze').setAttribute('aria-pressed', on); $('sHold').hidden = !on; }
function draw(c) {
  pen = c; stage.classList.toggle('pen', !!c); $('sPen').setAttribute('aria-pressed', !!c); $('sInks').hidden = !c;
  for (const b of $('sInks').querySelectorAll('[data-ink]')) b.setAttribute('aria-pressed', b.dataset.ink === c);
}
function wake() { stage.classList.remove('idle'); clearTimeout(idle); idle = setTimeout(() => { if (!keyed || !stage.contains(document.activeElement)) stage.classList.add('idle'); }, 3000); }
const behind = on => { for (const e of document.querySelectorAll('header,main')) e.inert = on; };
$('project').onclick = act(async () => {
  hadAuto = wanted; V.z = 1; V.x = V.y = 0; shape = '';
  $('sImg').src = ''; stage.hidden = false; behind(true); wake(); $('sClose').focus({ focusVisible: false });
  await target(false); // moving things under the camera must not fill the book
});
function leave() {
  if (document.fullscreenElement) document.exitFullscreen();
  stage.hidden = true; behind(false); freeze(false); draw(''); $('sInk').replaceChildren(); document.body.append($('toast')); $('project').focus();
  act(() => target(hadAuto))();
}
const full = () => { if (document.fullscreenElement) document.exitFullscreen(); else stage.requestFullscreen?.().catch(() => toast(t('This window has no full-screen mode of its own. Please use the green button at its top left.'))); };
$('sRot').onclick = turn; $('sIn').onclick = () => zoom(1.25); $('sOut').onclick = () => zoom(.8); $('sZoom').onclick = () => { V.z = 1; fit(); };
$('sFreeze').onclick = () => freeze(!frozen); $('sPen').onclick = () => draw(pen ? '' : '#e5281f'); $('sFull').onclick = full; $('sClose').onclick = leave;
// Whoever comes to the front has the scanner.
addEventListener('focus', () => { if (S && bookId && S.scanner.status === 'on' && S.scanner.book !== bookId && !asking) act(() => target(wanted))(); });
$('sShoot').onclick = act(async () => { await api('scanner/shoot', { book: bookId }); toast(t('Captured.')); });
$('sUndo').onclick = () => $('sInk').lastChild?.remove(); $('sClear').onclick = () => $('sInk').replaceChildren();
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
new ResizeObserver(() => fit()).observe(stage);

// Small panels under their button
function panel(btn, box) {
  box.tabIndex = -1;
  const shut = back => { if (box.hidden) return; box.hidden = true; btn.setAttribute('aria-expanded', false); removeEventListener('pointerdown', out, true); if (back) btn.focus(); };
  const out = e => { if (!box.contains(e.target) && !btn.contains(e.target)) shut(); };
  btn.onclick = () => {
    if (!box.hidden) return shut();
    box.hidden = false; btn.setAttribute('aria-expanded', true);
    const r = btn.getBoundingClientRect(); box.style.top = Math.max(10, Math.min(r.bottom + 6, innerHeight - box.offsetHeight - 10)) + 'px'; box.style.left = Math.max(10, Math.min(r.left, innerWidth - box.offsetWidth - 10)) + 'px';
    addEventListener('pointerdown', out, true); keyed ? box.querySelector('button,input,select').focus({ focusVisible: true }) : box.focus({ focusVisible: false });
  };
  box.onkeydown = e => { // Tab leads out of it at either end
    const all = [...box.querySelectorAll('button,input,select')];
    if (e.key === 'Escape' || e.key === 'Tab' && e.target === (e.shiftKey ? all[0] : all.at(-1))) { e.stopPropagation(); e.preventDefault(); shut(true); }
  };
  box.addEventListener('focusout', e => { const to = e.relatedTarget; if (to && !box.contains(to) && to !== btn) shut(); });
}
panel($('optsBtn'), $('opts')); panel($('gear'), $('prefs'));
function setOpt(ch) { const o = { ...S.book.options }; ch(o); return api(`books/${bookId}/options`, { options: o }); }
for (const s of all('#opts .seg')) s.onclick = act(e => e.target.dataset.v && setOpt(o => o[s.dataset.key] = e.target.dataset.v));
for (const i of all('[data-opt]')) i.onchange = act(() => setOpt(o => o[i.dataset.opt] = i.checked));
$('rot').onclick = act(() => setOpt(o => o.rotate = (o.rotate + 90) % 360));
$('sound').checked = kept.sound !== 'off'; $('sound').onchange = e => { keep('sound', e.target.checked ? 'on' : 'off'); sound(true); };
for (const [k, name] of Object.entries(LANGS)) { const o = el('option', '', name); o.value = k; $('lang').append(o); }
$('lang').value = lang; $('lang').onchange = async e => { await keep('lang', e.target.value); location.reload(); };

// Books
$('title').onchange = act(async e => { const v = e.target.value.trim(); if (v) await api(`books/${bookId}/title`, { title: v }); else e.target.value = S.book.title; });
$('title').onkeydown = e => { if (e.key === 'Enter' && !e.isComposing) e.target.blur(); if (e.key === 'Escape') { e.target.value = S.book.title; e.target.blur(); } };
async function openBook(id) { bookId = id; before = ''; clear(); keep('book', id); $('books').close(); await target(wanted); await refresh(); }
const newBook = async title => openBook((await api('books', { title })).id);
$('freshBook').onclick = act(async () => {
  const from = bookId; await newBook(''); asked = false; const id = bookId;
  did(t('New book started. Click its title at the top to name it.'), async () => {
    const empty = !(await api('state?book=' + id)).book?.shots.length;
    await openBook(from); if (empty) await api(`books/${id}/trash`, {});
  });
});
function bookRow(b, run) {
  const l = el('li'), k = el('button', 'open'), i = el('img', 'cover'), d = el('div'); i.alt = '';
  if (b.cover) i.src = `/page/${b.cover}/tile`; else i.style.visibility = 'hidden';
  d.append(el('b', '', b.title), el('span', 'dim small', `${count(b.pages)} · ${new Date(b.created).toLocaleDateString(lang, { dateStyle: 'medium' })}`));
  k.append(i, d); if (b.id === bookId) { k.append(icon('check')); k.setAttribute('aria-current', true); }
  k.onclick = act(run); l.append(k); return l;
}
function bookList() {
  $('bookList').replaceChildren(...S.books.map(b => {
    const l = bookRow(b, () => openBook(b.id)), m = el('button', 'icon'); m.append(icon('more')); m.setAttribute('aria-label', t('More for “{book}”', { book: b.title })); m.setAttribute('aria-expanded', false);
    m.onclick = () => {
      const had = l.querySelector('.acts'); all('.acts').forEach(a => a.remove()); all('#bookList [aria-expanded]').forEach(x => x.setAttribute('aria-expanded', false)); if (had) return;
      const f = el('form', 'acts'), i = el('input'), ok = el('button', '', t('Rename')), show = el('button', '', t('Show folder')), bin = el('button', '', t('Move to Trash'));
      i.value = b.title; i.setAttribute('aria-label', t('Title of the book')); show.type = bin.type = 'button'; m.setAttribute('aria-expanded', true);
      f.onsubmit = act(async e => { e.preventDefault(); await api(`books/${b.id}/title`, { title: i.value }); await refresh(); bookList(); });
      show.onclick = act(() => api(`books/${b.id}/folder`, {}));
      bin.onclick = act(async () => {
        const was = b.id === bookId; await api(`books/${b.id}/trash`, {}); await refresh(); bookList();
        did(t('“{book}” goes to the Trash when Flatspread is closed.', { book: b.title }), async () => { await api(`books/${b.id}/untrash`, {}); if (was) await openBook(b.id); else await refresh(); if ($('books').open) bookList(); }, '');
      });
      f.append(i, ok, show, bin); l.append(f); i.select();
    };
    l.append(m); return l;
  }));
  $('bookList').append(...S.broken.map(id => {
    const l = el('li', 'note'), b = el('button', '', t('Rebuild')); l.append(el('span', 'grow', t('The book.json of {book} cannot be read. The photos are still there, and the book can be made again from them.', { book: id })), b);
    b.onclick = act(async () => { await api(`books/${id}/rescue`, {}); await refresh(); bookList(); }); return l;
  }));
  $('booksName').textContent = t(S.books.length ? 'Books' : 'New book');
}
$('booksBtn').onclick = () => { bookList(); $('books').showModal(); $('newTitle').focus(); };
$('newBook').onsubmit = act(async e => { e.preventDefault(); const v = $('newTitle').value; $('newTitle').value = ''; await newBook(v); });
for (const d of ['books', 'mover', 'exporter']) { $(d).onclick = e => { if (e.target === $(d)) $(d).close(); }; $(d).querySelector('.shut').onclick = () => $(d).close(); }
function steps(on) {
  const e = $('empty'), none = !list.length; e.hidden = !none; if (!none) { e.dataset.now = ''; return; }
  const link = S.scanner.status, now = [bookId, link, S.books.length].join(); if (e.dataset.now === now) return;
  e.dataset.now = now;
  const li = (done, m, b) => { const l = el('li', done ? 'did' : ''); l.append(el('span', '', m)); if (b) l.append(b); return l; };
  const go = el('button', 'primary', t(link === 'connecting' ? 'Connecting…' : 'Connect scanner')); go.disabled = link === 'connecting'; go.onclick = connect;
  const ol = el('ol'); ol.append(li(on, t('Switch the scanner on and plug in its USB cable.')), li(on, t(on ? 'The scanner is connected.' : 'Connect it to this app.'), !on && go), li(false, t('Open the book flat under it and press Space.')));
  e.replaceChildren(el('h2', '', t(bookId ? 'This book is still empty' : S.books.length ? 'No book open' : 'Scan your first book')), ol, el('p', 'dim', t('You can also drop photos here.')));
}

// Export. It runs in the app; the dialog and the button only show how far it is.
let job = false;
function exportPanel(some) {
  const p = wantedPages(), n = p.length, busy = job || !!S.exporting;
  $('exBusy').hidden = !busy; if (busy) $('exportForm').hidden = $('exDone').hidden = true;
  else {
    $('exportForm').hidden = false; $('exDone').hidden = true;
    $('exAll').textContent = t('Whole book, {what}', { what: count(total) }); $('exPicked').textContent = n ? t('Only the selected {what}', { what: count(n) }) : t('Only selected pages (none are selected)');
    const [whole, few] = $('exWhich').querySelectorAll('input'); few.disabled = !n; whole.disabled = !total; (n && some !== false ? few : whole).checked = true;
    $('exName').placeholder = S.book.title; $('exWrong').hidden = true; $('exNote').hidden = !toCheck.length;
    $('exWarn').textContent = [lost && t('{n} {n|photo|photos} failed. The pages will be missing.', { n: lost }), toCheck.length > lost && t('{n} {n|page still has|pages still have} a warning.', { n: toCheck.length - lost })].filter(Boolean).join('\n');
  }
  if (!$('exporter').open) $('exporter').showModal();
  if (busy) progress(); else $('exGo').focus({ focusVisible: false });
}
function progress() {
  const p = S.exporting, reading = p && p.read < p.of;
  if (!p) { if (!job && !$('exBusy').hidden) $('exporter').open ? exportPanel() : $('exBusy').hidden = true; return; }
  $('exWhat').textContent = t(reading ? 'Reading text, {i} of {n}' : 'Writing pages, {i} of {n}', { i: reading ? p.read : p.written, n: p.of });
  $('exBar').max = p.of; $('exBar').value = reading ? p.read : p.written;
}
$('export').onclick = () => exportPanel();
$('exCheck').onclick = () => { $('exporter').close(); $('warnGo').click(); };
$('exStop').onclick = act(() => api('exporting/stop', {}));
$('exportForm').onsubmit = async e => {
  e.preventDefault();
  const f = new FormData(e.target), some = f.get('which') === 'picked', id = bookId, body = { small: f.get('file') === 'small', pictures: f.get('file') === 'pictures', name: f.get('name').trim(), ...(some && { pages: wantedPages().map(x => x.key) }) };
  job = true; $('exportForm').hidden = true; $('exBusy').hidden = false; $('exWhat').textContent = t('Preparing {what}…', { what: count(some ? body.pages.length : total) }); $('exBar').removeAttribute('value');
  try {
    const r = await api(`books/${id}/export`, body), name = r.path.split(/[\\/]/).pop();
    $('exFile').textContent = name;
    $('exFacts').textContent = [count(r.pages), r.bytes < 1e6 ? Math.ceil(r.bytes / 1e3) + ' KB' : (r.bytes / 1e6).toFixed(r.bytes < 1e8 ? 1 : 0) + ' MB', r.read === r.pages && t('text can be searched and copied')].filter(Boolean).join(' · ');
    const bad = [r.failed && t('{n} {n|photo|photos} failed and {n|is|are} not included.', { n: r.failed }), !body.pictures && r.read < r.pages && t('{n} {n|page has|pages have} no searchable text.', { n: r.pages - r.read })].filter(Boolean);
    $('exBad').hidden = !bad.length; $('exBad').textContent = bad.join(t(' '));
    $('exBusy').hidden = true; $('exDone').hidden = false; $('exOpen').focus({ focusVisible: false });
    if (!$('exporter').open) toast(t('Exported: {file}', { file: name }), () => api('exported/show', {}), $('exShow').textContent);
  } catch (x) {
    const ended = x.message === t(ERR['the export was stopped']);
    $('exBusy').hidden = true; $('exportForm').hidden = false; $('exWrong').hidden = ended; $('exWrong').textContent = x.message; if (ended || !$('exporter').open) toast(x.message);
  }
  job = false;
};
$('exShow').textContent = t(mac ? 'Show in Finder' : 'Show in folder');
$('exShow').onclick = act(() => api('exported/show', {})); $('exOpen').onclick = act(() => api('exported/open', {}));
$('exporter').onclose = () => { if (!job) { $('exportForm').hidden = false; $('exDone').hidden = true; } };

// Photos from files. The app reads JPEG; whatever else the browser can show is turned into it.
const isPhoto = f => f.type.startsWith('image/') && !/svg|gif/.test(f.type);
async function toJpeg(f) {
  if (f.type === 'image/jpeg') return f;
  const b = await createImageBitmap(f), c = Object.assign(document.createElement('canvas'), { width: b.width, height: b.height }), g = c.getContext('2d');
  g.fillStyle = '#fff'; g.fillRect(0, 0, b.width, b.height); g.drawImage(b, 0, 0); b.close();
  const j = await new Promise(f => c.toBlob(f, 'image/jpeg', .95)); if (!j) throw Error('jpeg'); return j;
}
async function importFiles(all) {
  const fs = [...all].filter(isPhoto).sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true })), other = all.length - fs.length;
  if (!fs.length) return toast(t('Only photos can be imported.'));
  if (!bookId) await newBook('');
  const id = bookId, wrong = []; let ok = 0; importing = true;
  for (const [i, f] of fs.entries()) {
    if (fs.length > 1) toast(t('Importing {i} of {n}', { i: i + 1, n: fs.length }));
    try { const r = await fetch(`/api/books/${id}/import`, { method: 'POST', body: await toJpeg(f).catch(() => { throw Error('jpeg'); }) }); if (!r.ok) throw Error((await r.json()).error); ok++; } catch (e) { wrong.push(`${f.name}${t(': ')}${say(e.message)}`); }
  }
  await refresh().catch(() => {}); importing = false;
  const more = wrong.length > 3 ? [...wrong.slice(0, 3), t('and {n} more', { n: wrong.length - 3 })] : wrong;
  toast([t('Imported {n} {n|photo|photos}.', { n: ok }), other && t('{n} {n|file is no photo and was|files are no photos and were} skipped.', { n: other }), ...more].filter(Boolean).join('\n'));
}
$('importBtn').onclick = () => $('file').click();
$('file').onchange = act(async e => { const fs = [...e.target.files]; e.target.value = ''; await importFiles(fs); });

// Whether the focus was put where it is by the keyboard or came along with the mouse
let keyed = false;
addEventListener('pointerdown', () => keyed = false, true);
addEventListener('keydown', e => { if (/^(Tab|Arrow|Home|End)/.test(e.key)) keyed = true; }, true);
addEventListener('keydown', e => {
  if (!stage.hidden) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const k = { r: turn, f: full, p: () => $('sPen').click(), ' ': () => freeze(!frozen), '+': () => zoom(1.25), '=': () => zoom(1.25), '-': () => zoom(.8), 0: () => $('sZoom').click(), Escape: () => document.fullscreenElement || leave() }[e.key.toLowerCase().replace('escape', 'Escape')];
    wake();
    if (k && !e.repeat && !(e.key === ' ' && keyed && document.activeElement.matches('#sBar *'))) { e.preventDefault(); k(); }
    return;
  }
  if (e.target.matches('input:not([type]),input[type=text],select,textarea')) return;
  if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === 'z' && !document.querySelector('dialog[open]:not(#viewer)')) { e.preventDefault(); if (!e.repeat) takeBack(); return; }
  // Space works the control that the keyboard has reached; else it is the shutter.
  const held = keyed && e.target.matches('button,input');
  if ($('viewer').open) {
    const back = S.book.options.swapLR ? -1 : 1;
    const k = e.metaKey || e.ctrlKey || e.altKey || e.key === ' ' && held ? null : { arrowleft: () => step(-back), arrowright: () => step(back), ' ': () => step(1), n: nextFlag, c: compare, r: () => $('vRe').click(), '+': () => enlarge(Z * 1.5), '=': () => enlarge(Z * 1.5), '-': () => enlarge(Z / 1.5), 0: () => enlarge(1), delete: () => e.repeat || $('vDel').click(), backspace: () => e.repeat || $('vDel').click() }[e.key.toLowerCase()];
    if (k) { e.preventDefault(); k(); }
    return;
  }
  if (document.querySelector('dialog[open]')) return;
  if ((e.metaKey || e.ctrlKey) && e.key === 'a' && list.length) { e.preventDefault(); chooseAll(); }
  if (e.key === 'Escape' && (sel.size || picking)) clear();
  if ((e.key === 'Delete' || e.key === 'Backspace') && sel.size && !e.repeat) $('pDel').click();
  if (e.code === 'Space' && !held) { e.preventDefault(); if (!$('scan').hidden && !e.repeat) $('shoot').disabled ? sound(false) : shoot(); }
  if (e.key.toLowerCase() === 'r' && !e.metaKey && !e.ctrlKey && !e.altKey && !e.repeat && !$('last').hidden && !$('lastRe').disabled) $('lastRe').click();
});
const es = new EventSource('/api/events'); es.onmessage = poke; es.onerror = () => setTimeout(poke, 1500);
refresh().then(() => { if (S.scanner.book === bookId) before = S.scanner.before; return bookId ? target(wanted) : S.books.length && openBook(S.books[0].id); }).catch(e => toast(e.message));
