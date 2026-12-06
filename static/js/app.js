// KuaEnigma2 RS — controlador de la página.
import { currentTheme, initTheme, setTheme, THEMES, FONTS } from './theme.js';
import { audioFx, audioSupported, chainFor, initSound, openSound, PRESETS, formatDb } from './sound.js';

const $ = (id) => document.getElementById(id);
const TILES = 4;
const store = {
  get(key, fallback) { try { const raw = localStorage.getItem('krs-' + key); return raw === null ? fallback : JSON.parse(raw); } catch { return fallback; } },
  set(key, value) { try { localStorage.setItem('krs-' + key, JSON.stringify(value)); } catch { /* modo privado */ } },
};

const state = {
  channels: [], byId: new Map(), view: [], kind: 'tv', cat: '', favs: new Set(store.get('favs', [])),
  mode: 'single', layout: store.get('layout', 'mosaic'), focus: 0, tiles: [],
  epg: { now: {} }, meta: {}, recs: null, recError: '', recLoading: false,
  audio: store.get('audio', {}), rot: { on: false, secs: store.get('rotSecs', 20), hold: false },
  number: 0, modeName: '',
};

/* ------------------------------------------------------------ utilidades */
async function api(path, opts) {
  const response = await fetch(path, { cache: 'no-store', ...opts });
  let data = null;
  try { data = await response.json(); } catch { /* sin cuerpo */ }
  return { ok: response.ok, status: response.status, data };
}
async function post(path, body) {
  return api(path, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body || {}) });
}
function el(tag, cls, text) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (text !== undefined) node.textContent = text;
  return node;
}
function svgIcon(id) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('width', '16'); svg.setAttribute('height', '16'); svg.setAttribute('aria-hidden', 'true');
  const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
  use.setAttribute('href', id);
  svg.append(use);
  return svg;
}
let toastTimer = 0;
function toast(text) {
  const node = $('toast');
  node.textContent = text;
  node.classList.add('show');
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => node.classList.remove('show'), 3000);
}
const hhmm = (ts) => new Date(ts * 1000).toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' });
const dayLabel = (ts) => new Date(ts * 1000).toLocaleDateString('es-ES', { weekday: 'long', day: 'numeric', month: 'long' });
const nowTs = () => Math.floor(Date.now() / 1000);
const initials = (name) => name.replace(/[^\p{L}\p{N}]/gu, '').slice(0, 3).toUpperCase();
const clockOf = (sec) => {
  const s = Math.max(0, Math.floor(sec || 0));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const r = s % 60;
  return (h ? h + ':' + String(m).padStart(2, '0') : String(m)) + ':' + String(r).padStart(2, '0');
};
const prettyBytes = (n) => {
  let v = Number(n) || 0;
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (v >= 1024 && i < units.length - 1) { v /= 1024; i++; }
  return v ? v.toFixed(v < 10 && i > 0 ? 1 : 0) + ' ' + units[i] : '';
};

function fillLogo(node, channel) {
  node.replaceChildren();
  const img = new Image();
  img.alt = '';
  img.loading = 'lazy';
  img.src = channel.logo || ('/picon?ref=' + encodeURIComponent(channel.ref || channel.id));
  img.addEventListener('error', () => {
    node.replaceChildren(el('span', 'ini', initials(channel.name)));
  }, { once: true });
  node.append(img);
  node.dataset.for = channel.id;
}

function epgOf(channel) {
  if (!channel || !channel.epg) return [];
  return state.epg.now[channel.epg] || [];
}

function currentProgramme(channel) {
  const list = epgOf(channel) || [];
  const t = nowTs();
  return list.find((p) => p.start <= t && p.end > t) || null;
}

function epgLine(channel) {
  const p = currentProgramme(channel);
  return p ? p.title : '';
}

/* ------------------------------------------------------------ casilla */
class Tile {
  constructor(i) {
    this.i = i;
    this.c = null;
    this.player = null;
    this.token = 0;
    this.chain = null;
    this.info = '';
    const root = (this.root = el('div', 'tile'));
    root.tabIndex = 0;
    root.setAttribute('role', 'group');
    root.setAttribute('aria-label', 'Casilla ' + (i + 1));
    const video = (this.video = el('video'));
    video.playsInline = true;
    video.preload = 'none';
    const cover = (this.cover = el('div', 'tile-cover'));
    this.coverLogo = el('div', 'biglogo');
    this.coverName = el('div', 'cover-name');
    cover.append(this.coverLogo, this.coverName);
    this.notice = el('div', 'notice');
    this.notice.hidden = true;
    this.noticeText = el('p');
    this.noticeActions = el('div', 'actions');
    this.notice.append(this.noticeText, this.noticeActions);
    this.start = 0;
    this.audio = undefined;
    video.addEventListener('timeupdate', () => { if (this.i === state.focus) updateRecFooter(); });
    video.addEventListener('play', () => { if (this.i === state.focus) updateRecFooter(); });
    video.addEventListener('pause', () => { if (this.i === state.focus) updateRecFooter(); });
    root.append(video, cover, this.notice);
    root.addEventListener('click', (event) => {
      if (state.mode === 'multi' && !event.target.closest('button')) setFocus(i);
    });
    root.addEventListener('dblclick', () => { if (this.c) toggleFull(); });
    video.addEventListener('dblclick', toggleFull);
    video.addEventListener('volumechange', () => {
      if (state.mode === 'single' && this.i === state.focus) {
        store.set('vol', { v: video.volume, m: video.muted });
      }
    });
  }

  draw() {
    const c = this.c;
    if (c && this.coverLogo.dataset.for !== c.id) {
      fillLogo(this.coverLogo, c);
      this.coverName.textContent = c.name;
    }
    this.root.classList.toggle('main', this.i === state.focus);
    this.root.classList.toggle('empty', !c);
  }

  showNotice(text, actions) {
    this.noticeText.textContent = text;
    this.noticeActions.replaceChildren(...(actions || []).map((a) => {
      const b = el('button', 'btn' + (a.primary ? ' primary' : ''), a.label);
      b.type = 'button';
      b.addEventListener('click', a.fn);
      return b;
    }));
    this.notice.hidden = false;
  }

  teardown() {
    if (this.player) {
      try { this.player.pause(); this.player.unload(); this.player.detachMediaElement(); this.player.destroy(); } catch { /* ya estaba */ }
      this.player = null;
    }
    this.video.removeAttribute('src');
    this.video.load();
    this.cover.hidden = false;
  }

  seekBy(delta) {
    if (!this.c || this.c.kind !== 'rec') return;
    const total = this.c.duration || 0;
    const target = Math.max(0, (this.start || 0) + this.video.currentTime + delta);
    if (total && target >= total - 2) { this.video.pause(); return; }
    this.play(this.c, this.audio, 0, Math.floor(target));
  }

  stop() {
    this.token++;
    this.teardown();
    this.notice.hidden = true;
    this.info = '';
  }

  clear() {
    this.stop();
    this.c = null;
    this.draw();
    this.cover.hidden = true;
    this.showNotice('Casilla vacía. Elige un canal de la lista.');
  }

  syncAudio() {
    const { v, m } = store.get('vol', { v: 1, m: false });
    this.video.volume = typeof v === 'number' ? v : 1;
    this.video.muted = this.i !== state.focus || !!m;
    this.syncFx();
  }

  syncFx() {
    if (!audioSupported()) return;
    const fx = audioFx(this.c ? this.c.id : undefined);
    if (!this.chain && fx && (fx.level.on || fx.eq.on)) this.chain = chainFor(this.video);
    if (this.chain && fx) this.chain.configure(fx);
    if (!fx || (!fx.level.on && !fx.eq.on)) return;
  }

  play(channel, audio, retry = 0, start = 0) {
    const token = ++this.token;
    const previous = this.c;
    if (previous && previous.ref && previous.kind !== 'rec' && (!channel || previous.ref !== channel.ref)) {
      // Al cambiar de canal se cierra el ffmpeg anterior en el servidor, no solo el reproductor.
      post('/api/stop?ref=' + encodeURIComponent(previous.ref)).catch(() => {});
    }
    this.teardown();
    this.notice.hidden = true;
    this.c = channel;
    this.audio = audio;
    this.start = start || 0;
    this.draw();
    this.syncAudio();
    if (!channel) return;
    state.modeName = '';
    const params = [];
    if (channel.kind === 'rec') {
      if (this.start) params.push('start=' + this.start);
    } else {
      if (state.mode === 'multi') params.push('q=low');
      if (audio !== undefined && audio !== null) params.push('a=' + audio);
    }
    const base = channel.kind === 'rec' ? channel.sources[0].u : channel.sources[0].u;
    const url = new URL(base + (params.length ? (base.includes('?') ? '&' : '?') + params.join('&') : ''), location.href).href;
    const live = channel.kind !== 'rec';
    this.info = 'Conectando…';
    const player = mpegts.createPlayer(
      { type: 'mse', isLive: live, url, cors: false },
      {
        enableWorker: true, lazyLoad: false, stashInitialSize: 256,
        liveBufferLatencyChasing: live, liveBufferLatencyMaxLatency: 4, liveBufferLatencyMinRemain: 1,
        autoCleanupSourceBuffer: true, seekType: 'range',
      },
    );
    this.player = player;
    let started = false;
    const ok = () => {
      if (token !== this.token || started) return;
      started = true;
      this.cover.hidden = true;
      this.info = live ? 'En directo' : 'Grabación';
      readMode(channel.ref || '');
      updateDeck();
    };
    player.on(mpegts.Events.ERROR, () => {
      if (token !== this.token) return;
      if (!started && retry < 2) {
        this.info = 'Reintentando…';
        updateDeck();
        setTimeout(() => { if (token === this.token) this.play(channel, audio, retry + 1); }, 1200 * (retry + 1));
        return;
      }
      this.info = 'Sin señal';
      this.cover.hidden = false;
      this.showNotice('No se pudo ver «' + channel.name + '».', [{ label: 'Reintentar', primary: true, fn: () => this.play(channel, audio) }]);
    });
    player.on(mpegts.Events.MEDIA_INFO, ok);
    player.on(mpegts.Events.LOADING_COMPLETE, () => { if (live) this.info = 'Señal perdida'; updateDeck(); });
    player.attachMediaElement(this.video);
    player.load();
    player.play().catch((error) => {
      if (token !== this.token || (error && error.name === 'AbortError')) return;
      this.showNotice('El navegador pide una pulsación para reproducir.', [{ label: 'Reproducir', primary: true, fn: () => { this.notice.hidden = true; player.play(); } }]);
    });
    this.video.addEventListener('loadeddata', ok, { once: true });
    this.video.addEventListener('error', () => {
      if (token !== this.token) return;
      this.info = 'Sin señal';
      this.showNotice('El navegador no puede con «' + channel.name + '».', [{ label: 'Reintentar', primary: true, fn: () => this.play(channel, audio) }]);
    }, { once: true });
  }
}

async function readMode(reference) {
  if (!reference) return;
  for (let attempt = 0; attempt < 4; attempt++) {
    try {
      const r = await api('/api/tracks?ref=' + encodeURIComponent(reference));
      const mode = r.data && r.data.mode;
      if (mode) { setModeBadge(mode); return; }
    } catch { /* aún no */ }
    await new Promise((resolve) => setTimeout(resolve, 700));
  }
}

const MODE_LABELS = { direct: 'DIRECTO · SIN TRANSCODE', remux: 'REMUX · COPIA DE VÍDEO', transcode: 'TRANSCODE' };
function setModeBadge(mode) {
  state.modeName = mode || '';
  updateDeck();
}

/* ------------------------------------------------------------ lista */
function categories() {
  const counts = new Map();
  for (const c of state.channels) {
    if (!c.category) continue;
    counts.set(c.category, (counts.get(c.category) || 0) + 1);
  }
  return [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0], 'es'));
}

function renderCats() {
  const select = $('cat');
  const list = categories();
  select.replaceChildren(new Option('Todas las secciones · ' + state.channels.length, ''));
  for (const [name, count] of list) select.append(new Option(name + ' · ' + count, name));
  select.value = state.cat;
}

function filtered() {
  const query = $('q').value.trim().toLowerCase();
  return state.channels.filter((c) => {
    if (state.cat && c.category !== state.cat) return false;
    if (!query) return true;
    const p = currentProgramme(c);
    return c.name.toLowerCase().includes(query) || (p && p.title.toLowerCase().includes(query));
  });
}

function numberOf(channel) {
  const i = state.view.findIndex((x) => x.id === channel.id);
  return i < 0 ? 0 : i + 1;
}

function makeRow(channel, index) {
  const row = el('button', 'row');
  row.type = 'button';
  row.dataset.id = channel.id;
  const num = el('span', 'num', String(index + 1));
  const logo = el('span', 'logo');
  fillLogo(logo, channel);
  const txt = el('span', 'txt');
  txt.append(el('span', 'name', channel.name));
  if (state.cat === '') txt.append(el('span', 'sub', channel.category));
  const p = currentProgramme(channel);
  const line = el('span', 'nowline');
  if (p) { line.append(el('i', '', 'AHORA')); line.append(document.createTextNode(p.title)); }
  txt.append(line);
  const fav = el('button', 'fav' + (state.favs.has(channel.id) ? ' on' : ''), state.favs.has(channel.id) ? '★' : '☆');
  fav.type = 'button';
  fav.setAttribute('aria-label', 'Favorito: ' + channel.name);
  fav.addEventListener('click', (event) => { event.stopPropagation(); toggleFav(channel); });
  row.append(num, logo, txt, fav);
  row.addEventListener('click', () => play(channel));
  row.addEventListener('contextmenu', (event) => { event.preventDefault(); openContext(channel, event.clientX, event.clientY); });
  return row;
}

let timerRows = [];

async function loadTimers() {
  const list = $('list');
  list.replaceChildren(el('div', 'empty', 'Leyendo las grabaciones programadas…'));
  try {
    const r = await api('/api/timers');
    timerRows = (r.ok && r.data && r.data.timers) || [];
  } catch {
    timerRows = [];
  }
  renderTimers();
}

function renderTimers() {
  const list = $('list');
  list.replaceChildren();
  if (!timerRows.length) {
    list.append(el('div', 'empty', 'No hay grabaciones programadas en el deco.'));
    return;
  }
  timerRows.sort((a, b) => a.begin - b.begin);
  for (const timer of timerRows) {
    const channel = state.byId.get(timer.reference);
    const row = el('div', 'row');
    const txt = el('span', 'txt');
    txt.append(el('span', 'name', timer.name || channel?.name || 'Grabación'));
    const when = dayLabel(timer.begin) + ' · ' + hhmm(timer.begin) + '–' + hhmm(timer.end);
    txt.append(el('span', 'sub', (channel ? channel.name + ' · ' : '') + when));
    row.append(el('span', 'num', '⏺'), txt);
    const del = el('button', 'fav on', '✕');
    del.type = 'button';
    del.title = 'Quitar la grabación programada';
    del.addEventListener('click', async (event) => {
      event.stopPropagation();
      const r = await post('/api/timers/delete', { ref: timer.reference, begin: timer.begin, end: timer.end });
      if (r.ok) { toast('Grabación desprogramada.'); loadTimers(); }
      else toast((r.data && r.data.error) || 'No se pudo desprogramar.');
    });
    row.append(del);
    list.append(row);
  }
}

function renderList() {
  if (state.kind === 'timers') { renderTimers(); return; }
  if (state.kind === 'rec') { renderRecordings(); return; }
  state.view = filtered();
  const list = $('list');
  list.replaceChildren();
  if (!state.view.length) {
    list.append(el('div', 'empty', state.channels.length
      ? 'Ningún canal con estos filtros.'
      : 'Todavía no hay canales. Revisa el deco en Ajustes y pulsa «Actualizar».'));
  } else {
    state.view.forEach((channel, index) => list.append(makeRow(channel, index)));
  }
  markCurrent();
  updateDeck();
}

function markCurrent() {
  document.querySelectorAll('.row[aria-current]').forEach((n) => n.removeAttribute('aria-current'));
  const c = activeChannel();
  if (!c) return;
  const row = $('list').querySelector('.row[data-id="' + CSS.escape(c.id) + '"]');
  if (row) { row.setAttribute('aria-current', 'true'); row.scrollIntoView({ block: 'nearest' }); }
}

function toggleFav(channel) {
  if (!channel) return;
  if (state.favs.has(channel.id)) state.favs.delete(channel.id);
  else state.favs.add(channel.id);
  store.set('favs', [...state.favs]);
  if (state.kind === 'tv') renderList();
  updateDeck();
}

/* ------------------------------------------------------------ grabaciones */
async function loadRecordings(dir) {
  state.recLoading = true;
  state.recError = '';
  if (!state.recs) state.recs = { dir: dir || '', dirs: [], movies: [] };
  else state.recs.dir = dir || '';
  renderRecordings();
  try {
    const r = await api('/api/recordings?dir=' + encodeURIComponent(dir || ''));
    if (!r.ok || !r.data) throw new Error((r.data && r.data.error) || 'el deco no respondió');
    state.recs = r.data;
  } catch (error) {
    state.recError = 'No se pudieron leer las grabaciones: ' + ((error && error.message) || error) + '.';
    state.recs = { dir: dir || '', dirs: [], movies: [] };
  } finally {
    state.recLoading = false;
    renderRecordings();
  }
}

function movieChannel(movie) {
  const parts = (movie.length || '').split(':').map((n) => Number(n) || 0);
  const duration = parts.length ? parts.reduce((acc, value) => acc * 60 + value, 0) : 0;
  return {
    id: 'rec:' + movie.file, name: movie.title || movie.file.split('/').pop(), kind: 'rec',
    category: 'Grabaciones', group: movie.service || 'Deco', ref: '', epg: '',
    duration, file: movie.file,
    sources: [{ u: '/rec?file=' + encodeURIComponent(movie.file) }],
  };
}

function renderRecordings() {
  const list = $('list');
  list.replaceChildren();
  const head = el('div', 'dirhead');
  const back = el('button', 'mini', '← Carpetas');
  back.type = 'button';
  back.addEventListener('click', () => loadRecordings(''));
  head.append(back, el('strong', '', state.recs && state.recs.dir ? state.recs.dir : 'Grabaciones del deco'));
  list.append(head);
  if (state.recLoading || !state.recs) { list.append(el('div', 'empty', 'Leyendo el disco del deco…')); return; }
  if (state.recError) {
    list.append(el('div', 'empty', state.recError));
    const retry = el('button', 'btn', 'Reintentar');
    retry.addEventListener('click', () => loadRecordings(state.recs.dir));
    list.append(retry);
    return;
  }
  const nodes = [];
  for (const dir of state.recs.dirs) {
    const row = el('button', 'row');
    row.type = 'button';
    row.append(el('span', 'num', '📁'));
    const txt = el('span', 'txt');
    txt.append(el('span', 'name', dir.split('/').filter(Boolean).pop() || dir));
    row.append(txt);
    row.addEventListener('click', () => loadRecordings(dir));
    nodes.push(row);
  }
  for (const movie of state.recs.movies) {
    const row = el('button', 'row');
    row.type = 'button';
    row.append(el('span', 'num', '▶'));
    const txt = el('span', 'txt');
    txt.append(el('span', 'name', movie.title || movie.file.split('/').pop()));
    const sub = [movie.time ? new Date(Number(movie.time) * 1000).toLocaleString('es-ES', { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' }) : '', movie.length, prettyBytes(movie.size)].filter(Boolean).join(' · ');
    txt.append(el('span', 'sub', sub));
    row.append(txt);
    row.addEventListener('click', () => play(movieChannel(movie)));
    nodes.push(row);
  }
  if (!nodes.length) nodes.push(el('div', 'empty', 'No hay grabaciones en esta carpeta.'));
  list.append(...nodes);
  updateDeck();
}

/* ------------------------------------------------------------ reproducción */
function activeChannel() {
  return state.tiles[state.focus] ? state.tiles[state.focus].c : null;
}

function play(channel) {
  if (!channel) return;
  const tile = state.tiles[state.focus];
  tile.play(channel, channel.ref ? state.audio[channel.ref] : undefined);
  if (channel.kind !== 'rec') { store.set('last', channel.id); state.number = numberOf(channel); osd(String(state.number), channel.name); }
  if (window.matchMedia('(max-width: 860px)').matches && $('app').classList.contains('collapsed')) setPanel(true);
  else osd('▶', channel.name);
  saveMulti();
  markCurrent();
  updateDeck();
}

function playWithAudio(channel, index) {
  if (!channel || !channel.ref) return;
  if (index === null || index === undefined) delete state.audio[channel.ref];
  else state.audio[channel.ref] = index;
  store.set('audio', state.audio);
  state.tiles[state.focus].play(channel, state.audio[channel.ref]);
  updateDeck();
}

function step(delta) {
  if (!state.view.length) return;
  const c = activeChannel();
  const i = state.view.findIndex((x) => c && x.id === c.id);
  const n = i < 0 ? (delta > 0 ? 0 : state.view.length - 1) : (i + delta + state.view.length) % state.view.length;
  play(state.view[n]);
}

let statusHold = 0;
function footerMsg(text, ms = 2200) {
  $('statusText').textContent = text;
  statusHold = Date.now() + ms;
  setTimeout(() => { if (Date.now() >= statusHold) updateDeck(); }, ms + 20);
}
function osd(num, name) {
  footerMsg(String(num || '') + (name ? ' · ' + name : ''), 2000);
}

function updateRecFooter() {
  const tile = state.tiles[state.focus];
  const c = tile ? tile.c : null;
  const rec = !!(c && c.kind === 'rec');
  $('recCtl').hidden = !rec;
  if (!rec) return;
  const total = c.duration || 0;
  const cur = (tile.start || 0) + (tile.video.currentTime || 0);
  $('rcTime').textContent = clockOf(cur) + (total ? ' / ' + clockOf(total) : '');
  $('rcPlay').replaceChildren(svgIcon(tile.video.paused ? '#i-play' : '#i-pause'));
}

function updateDeck() {
  const tile = state.tiles[state.focus];
  const c = activeChannel();
  state.tiles.forEach((t) => t.draw());

  const logo = $('nowLogo');
  if (c) { if (logo.dataset.for !== c.id) fillLogo(logo, c); }
  else { logo.replaceChildren(); delete logo.dataset.for; }
  $('nowNum').textContent = c ? (c.kind === 'rec' ? '▶' : (numberOf(c) ? String(numberOf(c)) : '--')) : '--';
  $('nowName').textContent = c ? c.name : (state.mode === 'multi' ? 'Casilla vacía' : 'Sin canal');

  const p = c ? currentProgramme(c) : null;
  if (c && c.kind === 'rec') {
    $('nowEpg').textContent = 'Grabación · ' + (c.group || 'deco');
    $('nowProgWrap').hidden = true;
    $('nowTimes').textContent = c.duration ? clockOf(c.duration) : '';
  } else if (p) {
    $('nowEpg').textContent = p.title + ' · ' + hhmm(p.start) + '–' + hhmm(p.end);
    const total = Math.max(1, p.end - p.start);
    $('nowProg').style.width = Math.min(100, Math.max(0, (nowTs() - p.start) / total * 100)) + '%';
    $('nowProgWrap').hidden = false;
    $('nowTimes').textContent = 'quedan ' + Math.max(1, Math.round((p.end - nowTs()) / 60)) + ' min';
  } else {
    $('nowEpg').textContent = c ? (tile.info || 'En directo') : 'Elige un canal de la lista.';
    $('nowProgWrap').hidden = true;
    $('nowTimes').textContent = '';
  }

  const mode = $('nowMode');
  if (c && c.kind === 'rec') {
    mode.hidden = false;
    mode.textContent = 'GRABACIÓN';
    mode.className = 'badge mode';
  } else if (c && state.modeName) {
    mode.hidden = false;
    mode.textContent = MODE_LABELS[state.modeName] || state.modeName.toUpperCase();
    mode.className = 'badge mode ' + state.modeName;
  } else {
    mode.hidden = true;
  }

  updateRecFooter();
  $('btnRec').disabled = !(c && c.ref && p && p.end - nowTs() > 60);
  $('btnShot').disabled = !c;
  if (Date.now() >= statusHold) {
    $('statusText').textContent = c
      ? (c.kind === 'rec' ? 'Reproduciendo grabación' : (tile.info || 'En directo'))
      : (state.mode === 'multi' ? 'Casilla vacía' : 'Elige un canal de la lista.');
  }
  document.title = c ? c.name + ' · KuaEnigma2 RS' : 'KuaEnigma2 RS';
  const on = !!(c && state.favs.has(c.id));
  $('btnFav').setAttribute('aria-pressed', on ? 'true' : 'false');
  $('favUse').setAttribute('href', on ? '#i-star-on' : '#i-star');
  $('btnFav').disabled = !c || c.kind === 'rec';
  $('btnStop').disabled = !(c && c.ref);
  $('btnPip').disabled = !c;
}

/* ------------------------------------------------------------ multivisión */
const saveMulti = () => store.set('multi', state.tiles.map((t) => (t.c ? t.c.id : null)));

function applyLayout() {
  $('tiles').className = 'tiles ' + (state.mode === 'multi' ? state.layout : 'single');
  state.tiles.forEach((t) => t.root.classList.toggle('main', t.i === state.focus));
  $('multiCtl').hidden = state.mode !== 'multi';
  $('btnMulti').setAttribute('aria-pressed', state.mode === 'multi' ? 'true' : 'false');
  $('lyMosaic').setAttribute('aria-pressed', state.layout === 'mosaic' ? 'true' : 'false');
  $('lyFocus').setAttribute('aria-pressed', state.layout === 'focus' ? 'true' : 'false');
  $('btnRot').setAttribute('aria-pressed', state.rot.on ? 'true' : 'false');
}

function setFocus(i) {
  if (i === state.focus || !state.tiles[i]) return;
  state.focus = i;
  applyLayout();
  state.tiles.forEach((t) => t.syncAudio());
  updateDeck();
  markCurrent();
  scheduleRotation();
}

function fillTiles() {
  const saved = store.get('multi', []);
  const used = new Set(state.tiles.map((t) => (t.c ? t.c.id : null)).filter(Boolean));
  const candidates = [...state.view, ...state.channels].filter((c) => !used.has(c.id));
  state.tiles.forEach((t) => {
    if (t.c) return;
    const id = saved[t.i];
    const known = id && state.byId.get(id);
    t.c = known || candidates.shift() || null;
  });
}

function setMode(mode) {
  if (state.mode === mode) return;
  state.mode = mode;
  applyLayout();
  if (mode === 'multi') {
    fillTiles();
    state.tiles.forEach((t, i) => {
      if (!t.c) { t.clear(); return; }
      // arranque escalonado: cuatro aperturas a la vez saturan el deco
      setTimeout(() => { if (state.mode === 'multi' && t.c) t.play(t.c, state.audio[t.c.ref]); }, i * 1300);
    });
  } else {
    state.tiles.forEach((t, i) => { if (i !== state.focus) t.stop(); });
    const c = activeChannel();
    if (c) state.tiles[state.focus].play(c, state.audio[c.ref]);
  }
  state.tiles.forEach((t) => t.syncAudio());
  saveMulti();
  updateDeck();
  markCurrent();
  scheduleRotation();
}

let rotTimer = 0;
function scheduleRotation() {
  clearTimeout(rotTimer);
  if (state.mode !== 'multi' || !state.rot.on || state.rot.hold || document.hidden) return;
  rotTimer = setTimeout(() => {
    const next = (state.focus + 1) % state.tiles.length;
    if (state.tiles[next].c) setFocus(next);
    else scheduleRotation();
  }, state.rot.secs * 1000);
}

/* ------------------------------------------------------------ guía */
let guideFor = '';
let guideTimers = [];
let guideSeq = 0;

function guideStatus(text, bad) {
  const node = $('guideStatus');
  node.textContent = text || '';
  node.classList.toggle('bad', !!bad);
  clearTimeout(guideStatus.timer);
  if (text) guideStatus.timer = setTimeout(() => { node.textContent = ''; }, 5000);
}

const isScheduled = (ref, begin) => guideTimers.some((t) => t.ref === ref && Math.abs(t.begin - begin) <= 90);

function recControl(ref, item) {
  const [begin, end, title, desc] = item;
  const on = { value: isScheduled(ref, begin), busy: false };
  const icon = el('button', 'g-rec');
  icon.type = 'button';
  icon.append(svgIcon('#i-rec'));
  const text = el('button', 'btn g-rec-text');
  text.type = 'button';
  const paint = () => {
    icon.classList.toggle('on', on.value);
    icon.setAttribute('aria-pressed', on.value ? 'true' : 'false');
    icon.title = on.value ? 'Quitar la grabación programada' : 'Programar grabación en el deco';
    text.classList.toggle('on', on.value);
    text.textContent = on.value ? 'Quitar grabación programada' : 'Programar grabación';
  };
  paint();
  const toggle = async (event) => {
    event.preventDefault();
    event.stopPropagation();
    if (on.busy) return;
    on.busy = true;
    icon.disabled = true; text.disabled = true;
    try {
      const r = on.value
        ? await post('/api/timers/delete', { ref, begin, end })
        : await post('/api/timers', { ref, begin, end, name: title, description: desc || '' });
      if (!r.ok || !(r.data && r.data.ok)) {
        guideStatus((r.data && r.data.error) || 'No se pudo cambiar la programación.', true);
        return;
      }
      on.value = !on.value;
      if (on.value) guideTimers.push({ ref, begin, end, name: title });
      else guideTimers = guideTimers.filter((t) => !(t.ref === ref && Math.abs(t.begin - begin) <= 90));
      paint();
      guideStatus((on.value ? 'Grabación programada · «' : 'Grabación desprogramada · «') + title + '»');
    } catch {
      guideStatus('El servidor no responde.', true);
    } finally {
      on.busy = false; icon.disabled = false; text.disabled = false;
    }
  };
  icon.addEventListener('click', toggle);
  text.addEventListener('click', toggle);
  return { icon, text };
}

async function loadGuide() {
  const c = activeChannel();
  $('guideTitle').textContent = c ? 'Programación · ' + c.name : 'Programación';
  const body = $('guideBody');
  body.replaceChildren();
  guideTimers = [];
  guideStatus('');
  if (!c) { body.append(el('p', 'guide-empty', 'Elige un canal.')); return; }
  if (!c.epg) { body.append(el('p', 'guide-empty', 'Este canal no tiene guía de programación.')); return; }
  const seq = ++guideSeq;
  guideFor = c.epg;
  body.append(el('p', 'guide-empty', 'Cargando…'));
  let r = null;
  try { r = await api('/api/epg?id=' + encodeURIComponent(c.epg)); } catch { /* sin servidor */ }
  if (seq !== guideSeq) return;
  const items = (r && r.ok && r.data && r.data.programmes) || [];
  if (!items.length) { body.replaceChildren(el('p', 'guide-empty', 'Sin programación disponible ahora mismo.')); return; }
  if (c.ref) {
    try {
      const t = await api('/api/timers?ref=' + encodeURIComponent(c.ref));
      if (seq !== guideSeq) return;
      guideTimers = ((t.ok && t.data && t.data.timers) || []).map((x) => ({ ...x, ref: x.reference || x.ref }));
    } catch { guideTimers = []; }
  }
  const t = nowTs();
  let day = '';
  const nodes = [];
  for (const item of items) {
    const { start, end, title, desc, cat } = item;
    const label = dayLabel(start);
    if (label !== day) { day = label; nodes.push(el('h4', 'guide-day', label)); }
    const live = start <= t;
    const details = el('details', 'guide-item' + (live ? ' live' : ''));
    details.open = live;
    const summary = el('summary');
    summary.append(el('span', 'g-time', hhmm(start)), el('span', 'g-title', title));
    if (live) summary.append(el('span', 'g-live', 'Ahora'));
    const control = c.ref && start > t ? recControl(c.ref, [start, end, title, desc || '']) : null;
    if (control) summary.append(control.icon);
    const detail = el('div', 'g-detail');
    detail.append(el('p', '', desc || 'Sin descripción.'));
    detail.append(el('p', 'g-meta', hhmm(start) + '–' + hhmm(end) + (cat ? ' · ' + cat : '')));
    if (!control && c.ref && start <= t) detail.append(el('p', 'g-meta', 'Ya ha empezado: no se puede programar la grabación.'));
    details.append(summary, detail);
    nodes.push(details);
  }
  body.replaceChildren(...nodes);
}

function toggleGuide() {
  if (EM.open) emClose();
  const guide = $('guide');
  guide.hidden = !guide.hidden;
  $('btnGuide').setAttribute('aria-pressed', guide.hidden ? 'false' : 'true');
  if (!guide.hidden) loadGuide();
}

async function captureShot() {
  const tile = state.tiles[state.focus];
  const video = tile.video;
  if (!tile.c || video.readyState < 2 || !video.videoWidth) {
    toast('No hay imagen que capturar.');
    return;
  }
  try {
    const canvas = document.createElement('canvas');
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    canvas.getContext('2d').drawImage(video, 0, 0);
    const name = (tile.c.name || 'canal').normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^A-Za-z0-9]+/g, '_').replace(/^_+|_+$/g, '') || 'canal';
    const stamp = new Date().toISOString().slice(0, 19).replace(/[:T]/g, '-');
    canvas.toBlob((blob) => {
      if (!blob) { toast('No se pudo crear la imagen.'); return; }
      const link = document.createElement('a');
      link.href = URL.createObjectURL(blob);
      link.download = name + '-' + stamp + '.png';
      document.body.append(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(link.href), 8000);
      toast('Foto guardada.');
    }, 'image/png');
  } catch {
    toast('El navegador no permite capturar este vídeo.');
  }
}

async function recordNow() {
  const c = activeChannel();
  if (!c || !c.ref) return;
  const p = currentProgramme(c);
  if (!p || p.end - nowTs() < 60) { toast('No hay un programa en emisión que se pueda grabar.'); return; }
  const begin = nowTs();
  const r = await post('/api/timers', { ref: c.ref, begin, end: p.end, name: p.title, description: p.desc || '' });
  if (!r.ok || !(r.data && r.data.ok)) { toast((r.data && r.data.error) || 'No se pudo programar la grabación.'); return; }
  toast('Grabando «' + p.title + '» hasta las ' + hhmm(p.end) + '.');
  if (state.kind === 'timers') loadTimers();
}


/* ------------------------------------------------------------ EPG múltiple */
const EM = { open: false, offset: 0, zoom: 60, data: null, timers: [], selected: null, query: '', cat: '', from: 0, to: 0 };
const EM_PX = { 30: 2.4, 60: 1.6, 120: 1.1 };
const EM_CH = 168;

function emStatus(text, bad) {
  const node = $('epgMultiStatus');
  node.textContent = text || '';
  node.classList.toggle('bad', !!bad);
  clearTimeout(emStatus.timer);
  if (text) emStatus.timer = setTimeout(() => { node.textContent = ''; }, 5000);
}

function emEmpty(text) {
  $('emChList').replaceChildren();
  $('emHours').replaceChildren();
  $('emTracks').replaceChildren(el('p', 'em-empty', text));
  $('emTimeline').style.width = '100%';
}

function emDayStart(offset) {
  const d = new Date();
  d.setHours(0, 0, 0, 0);
  d.setDate(d.getDate() + offset);
  return d;
}

async function emLoad(offset = EM.offset) {
  EM.offset = offset;
  EM.selected = null;
  hideEmPop();
  emStatus('Cargando guía…');
  const start = emDayStart(offset);
  const from = Math.floor(start.getTime() / 1000);
  const to = from + 86400;
  EM.from = from;
  EM.to = to;
  try {
    const r = await api('/api/epg/grid?from=' + from + '&to=' + to);
    if (!r.ok || !r.data) throw new Error((r.data && r.data.error) || 'el servidor no respondió');
    EM.data = r.data;
    emRenderDays();
    emRender();
  } catch (error) {
    EM.data = null;
    emEmpty('No se pudo cargar la guía: ' + ((error && error.message) || error) + '.');
    emStatus('Error al cargar la guía', true);
  }
}

function emRenderDays() {
  const box = $('epgMultiDays');
  box.replaceChildren();
  for (let i = 0; i < 7; i++) {
    const d = emDayStart(i);
    const label = i === 0 ? 'Hoy' : d.toLocaleDateString('es-ES', { weekday: 'short' });
    const b = el('button', 'em-day' + (i === EM.offset ? ' on' : ''));
    b.type = 'button';
    b.append(document.createTextNode(label.charAt(0).toUpperCase() + label.slice(1)));
    b.append(el('small', '', d.toLocaleDateString('es-ES', { day: 'numeric', month: 'short' })));
    b.addEventListener('click', () => emLoad(i));
    box.append(b);
  }
}

function emIsScheduled(channel, prog) {
  return EM.timers.find((t) => t.ref === channel.id && Math.abs(t.begin - prog.start) <= 90) || null;
}

function emRender() {
  const chList = $('emChList');
  const hoursEl = $('emHours');
  const tracksEl = $('emTracks');
  const timeline = $('emTimeline');
  const px = EM_PX[EM.zoom] || 1.6;
  const tw = Math.max(600, Math.round((EM.to - EM.from) / 60 * px));
  timeline.style.width = tw + 'px';
  chList.replaceChildren();
  hoursEl.replaceChildren();
  tracksEl.replaceChildren();
  timeline.querySelectorAll('.em-now').forEach((n) => n.remove());

  if (!EM.data || !EM.data.channels || !EM.data.channels.length) {
    emEmpty('No hay programación para este día.');
    return;
  }
  const query = EM.query.trim().toLowerCase();
  const now = nowTs();
  const rows = [];
  for (const channel of EM.data.channels) {
    if (EM.cat && channel.category !== EM.cat) continue;
    const programmes = (channel.programmes || []).filter((p) => !query || p.title.toLowerCase().includes(query) || (p.desc || '').toLowerCase().includes(query));
    if (!programmes.length) continue;
    rows.push({ channel, programmes });
  }
  if (!rows.length) {
    emEmpty(query || EM.cat ? 'Ningún programa coincide con el filtro.' : 'No hay programación para este día.');
    return;
  }

  const step = EM.zoom === 30 ? 30 : 60;
  for (let t = EM.from; t < EM.to; t += step * 60) {
    const mark = el('div', 'em-hour', hhmm(t));
    mark.style.left = Math.round((t - EM.from) / 60 * px) + 'px';
    hoursEl.append(mark);
  }

  let count = 0;
  rows.forEach(({ channel, programmes }, index) => {
    const cell = el('div', 'em-ch');
    cell.append(el('span', 'n', String(state.channels.findIndex((c) => c.id === channel.id) + 1 || index + 1)));
    const logo = el('span', 'p');
    fillLogo(logo, channel);
    cell.append(logo, el('span', 'nm', channel.name));

    const track = el('div', 'em-track');
    programmes.forEach((prog) => {
      const left = Math.max(0, (prog.start - EM.from) / 60 * px);
      const width = Math.max(14, (prog.end - prog.start) / 60 * px - 2);
      const block = el('button', 'em-block' + (prog.end <= now ? ' past' : ''));
      block.type = 'button';
      block.style.left = Math.round(left) + 'px';
      block.style.width = Math.round(width) + 'px';
      block.title = prog.title;
      if (width > 52) {
        block.append(document.createTextNode(prog.title));
        if (width > 80) block.append(el('small', '', hhmm(prog.start) + '–' + hhmm(prog.end)));
      }
      const timer = emIsScheduled(channel, prog);
      if (timer) block.append(el('span', 'rec'));
      block.addEventListener('click', (event) => {
        event.stopPropagation();
        document.querySelectorAll('.em-block.sel').forEach((n) => n.classList.remove('sel'));
        block.classList.add('sel');
        EM.selected = { channel, prog, block };
        emPopover(channel, prog, block, timer);
      });
      track.append(block);
      count += 1;
    });
    chList.append(cell);
    tracksEl.append(track);
  });

  if (EM.offset === 0 && now >= EM.from && now < EM.to) {
    const line = el('div', 'em-now');
    line.style.left = Math.round((now - EM.from) / 60 * px) + 'px';
    timeline.append(line);
  }
  $('epgMultiNow').textContent = 'Ahora · ' + new Date().toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' });
  emStatus(rows.length + ' canales · ' + count + ' programas');
  requestAnimationFrame(() => {
    const scroll = $('epgMultiScroll');
    if (EM.offset === 0 && now >= EM.from && now < EM.to) {
      scroll.scrollLeft = Math.max(0, (now - EM.from) / 60 * px - scroll.clientWidth * 0.35);
    } else {
      scroll.scrollLeft = 0;
    }
    scroll.scrollTop = 0;
  });
}

function hideEmPop() {
  const pop = $('epgMultiPop');
  pop.hidden = true;
  pop.replaceChildren();
  EM.selected = null;
  document.querySelectorAll('.em-block.sel').forEach((n) => n.classList.remove('sel'));
}

function emPopover(channel, prog, block, timer) {
  const pop = $('epgMultiPop');
  pop.replaceChildren();
  const overlay = $('epgMulti').getBoundingClientRect();
  const rect = block.getBoundingClientRect();
  const started = prog.start <= nowTs();
  pop.append(el('h4', '', prog.title),
    el('div', 'm', channel.name + ' · ' + hhmm(prog.start) + '–' + hhmm(prog.end) + (prog.cat ? ' · ' + prog.cat : '')),
    el('p', '', prog.desc || 'Sin descripción.'));
  const actions = el('div', 'actions');
  if (timer) {
    const off = el('button', 'btn danger', 'Quitar grabación');
    off.type = 'button';
    off.addEventListener('click', () => emUnschedule(timer, prog));
    actions.append(off);
  } else if (started) {
    actions.append(el('span', 'dlg-hint', 'Ya ha empezado: no se puede programar.'));
  } else {
    const rec = el('button', 'btn primary', 'Programar grabación');
    rec.type = 'button';
    rec.addEventListener('click', () => emSchedule(channel, prog));
    actions.append(rec);
  }
  const close = el('button', 'btn ghost', 'Cerrar');
  close.type = 'button';
  close.addEventListener('click', hideEmPop);
  actions.append(close);
  pop.append(actions);
  pop.hidden = false;
  const width = 310;
  let left = rect.right - overlay.left + 8;
  if (left + width > overlay.width - 8) left = Math.max(8, rect.left - overlay.left - width - 8);
  let top = rect.top - overlay.top - 12;
  top = Math.max(44, Math.min(top, overlay.height - 230));
  pop.style.left = Math.round(left) + 'px';
  pop.style.top = Math.round(top) + 'px';
}

async function emLoadTimers() {
  try {
    const r = await api('/api/timers');
    EM.timers = ((r.ok && r.data && r.data.timers) || []).map((x) => ({ ...x, ref: x.reference || x.ref }));
  } catch {
    EM.timers = [];
  }
}

async function emSchedule(channel, prog) {
  const r = await post('/api/timers', { ref: channel.id, begin: prog.start, end: prog.end, name: prog.title, description: prog.desc || '' });
  if (!r.ok || !(r.data && r.data.ok)) {
    emStatus((r.data && r.data.error) || 'No se pudo programar la grabación.', true);
    return;
  }
  await emLoadTimers();
  hideEmPop();
  emRender();
  emStatus('Grabación programada · «' + prog.title + '»');
}

async function emUnschedule(timer, prog) {
  const r = await post('/api/timers/delete', { ref: timer.reference || timer.ref, begin: timer.begin, end: timer.end });
  if (!r.ok || !(r.data && r.data.ok)) {
    emStatus((r.data && r.data.error) || 'No se pudo quitar la grabación.', true);
    return;
  }
  await emLoadTimers();
  hideEmPop();
  emRender();
  emStatus('Grabación desprogramada · «' + prog.title + '»');
}

function emOpen() {
  if (!$('guide').hidden) toggleGuide();
  EM.open = true;
  $('epgMulti').hidden = false;
  $('btnEpgMulti').setAttribute('aria-pressed', 'true');
  $('epgMultiSearch').value = EM.query;
  emPopulateCats();
  emLoadTimers().then(() => emLoad(EM.offset));
}

function emClose() {
  EM.open = false;
  $('epgMulti').hidden = true;
  $('btnEpgMulti').setAttribute('aria-pressed', 'false');
  hideEmPop();
}

function emPopulateCats() {
  const select = $('epgMultiCat');
  const cats = categories();
  select.replaceChildren(new Option('Todas las secciones', ''));
  for (const [name, count] of cats) select.append(new Option(name + ' · ' + count, name));
  select.value = EM.cat;
}

function emToggle() {
  if (EM.open) emClose(); else emOpen();
}

function emTick() {
  if (!EM.open) return;
  const label = 'Ahora · ' + new Date().toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' });
  $('epgMultiNow').textContent = label;
  const line = document.querySelector('.em-now');
  if (!line || !EM.data) return;
  const now = nowTs();
  if (now < EM.from || now >= EM.to) { line.remove(); return; }
  const px = EM_PX[EM.zoom] || 1.6;
  line.style.left = Math.round((now - EM.from) / 60 * px) + 'px';
}

/* ------------------------------------------------------------ ajustes */
let snapshot = null;
const inputs = new Map();
const CHOICE = {
  auto: 'Automático (recomendado)', yadif: 'Yadif (suave)', bwdif: 'Bwdif (más calidad)', off: 'Desactivado',
  lanczos: 'Lanczos (nítido)', bicubic: 'Bicúbica', bilinear: 'Bilineal (suave)',
  direct: 'Solo directo (sin transcode)',
  transcode: 'Transcodificar siempre',
  '16:9': '16:9 (panorámica)',
  '4:3': '4:3 (clásica)',
  zoom: 'Zoom 16:9 (recorta)',
};

function fieldNode(f) {
  const wrap = el('div', 'field');
  let input;
  if (f.type === 'bool') {
    const label = el('label', 'chk');
    input = el('input'); input.type = 'checkbox';
    const span = el('span'); span.append(el('b', '', f.label));
    label.append(input, span);
    wrap.append(label);
  } else {
    const label = el('label');
    label.append(el('span', '', f.label));
    if (f.type === 'choice') {
      input = el('select');
      for (const value of f.options || []) input.append(new Option(CHOICE[value] || value, value));
    } else if (f.type === 'int' || f.type === 'float') {
      input = el('input'); input.type = 'number'; input.step = f.type === 'float' ? '0.1' : '1';
      if (f.min !== null) input.min = String(f.min);
      if (f.max !== null) input.max = String(f.max);
    } else {
      input = el('input');
      input.type = f.type === 'secret' ? 'password' : 'text';
      input.spellcheck = false;
      if (f.name === 'e2_bouquet') input.setAttribute('list', 'bouquetList');
    }
    label.append(input);
    wrap.append(label);
  }
  input.id = 'set_' + f.name;
  if (f.locked) input.disabled = true;
  inputs.set(f.name, input);
  if (f.hint) wrap.append(el('p', 'dlg-hint', f.hint));
  if (f.type === 'secret' && f.has_value) wrap.append(el('p', 'dlg-hint', 'Hay una guardada. Déjalo vacío para no cambiarla.'));
  return wrap;
}

function decoTools() {
  const box = el('div', 'test');
  const row = el('div', 'hdr-tools');
  const probe = el('button', 'btn', 'Probar conexión');
  probe.type = 'button';
  const load = el('button', 'btn', 'Ver bouquets');
  load.type = 'button';
  const result = el('div', 'test-result');
  const datalist = el('datalist');
  datalist.id = 'bouquetList';
  box.append(row, result, datalist);
  row.append(probe, load);
  const values = () => ({
    e2_host: inputs.get('e2_host').value,
    e2_port: Number(inputs.get('e2_port').value),
    e2_stream_port: Number(inputs.get('e2_stream_port').value),
    e2_user: inputs.get('e2_user').value,
    e2_password: inputs.get('e2_password').value,
  });
  probe.addEventListener('click', async () => {
    probe.disabled = true;
    result.textContent = 'Conectando con el deco…';
    try {
      const r = await post('/api/settings/test/deco', values());
      const d = r.data || {};
      if (!d.ok) result.textContent = 'No se pudo: ' + (d.error || 'sin respuesta');
      else {
        const a = d.about || {};
        result.textContent = 'Conectado: ' + [a.model, a.image, a.image_version, a.webif].filter(Boolean).join(' · ') + ' · ' + (d.bouquets || []).length + ' bouquets.';
      }
    } catch { result.textContent = 'El servidor no responde.'; }
    finally { probe.disabled = false; }
  });
  load.addEventListener('click', async () => {
    load.disabled = true;
    try {
      const r = await api('/api/bouquets');
      const list = (r.data && r.data.bouquets) || [];
      datalist.replaceChildren(...list.map((b) => new Option(b.name + ' (' + b.channels + ')', b.name)));
      result.textContent = list.length ? list.map((b) => b.name).join(', ') : 'El deco no dio ningún bouquet.';
    } catch { result.textContent = 'El servidor no responde.'; }
    finally { load.disabled = false; }
  });
  return box;
}

function videoTools() {
  const box = el('div');
  const hidden = el('input');
  hidden.type = 'hidden';
  hidden.id = 'set_video_mode';
  hidden.value = snapshot.values.video_mode || 'auto';
  inputs.set('video_mode', hidden);
  box.append(hidden);
  const modes = [
    ['auto', 'Auto', 'Directo, luego remux y solo transcode si hace falta.', 'CPU 0–3 %'],
    ['direct', 'Solo directo', 'No arranca ffmpeg; si el canal no vale, avisa.', 'CPU 0 %'],
    ['transcode', 'Transcode', 'Recomprime siempre a H.264/AAC.', 'CPU alta'],
  ];
  const paths = el('div', 'paths');
  for (const [value, title, text, cost] of modes) {
    const card = el('button', 'path' + (snapshot.values.video_mode === value ? ' on' : ''));
    card.type = 'button';
    card.append(el('span', 'ok', '✓'), el('h4', '', title), el('p', '', text), el('span', 'cost', cost));
    card.addEventListener('click', () => {
      snapshot.values.video_mode = value;
      paths.querySelectorAll('.path').forEach((n) => n.classList.remove('on'));
      card.classList.add('on');
      inputs.get('video_mode').value = value;
    });
    paths.append(card);
  }
  box.append(el('span', 'flab', 'Camino del vídeo'), paths);
  const note = el('p', 'dlg-hint', 'Los canales de Movistar llegan en H.264 sin IDR al principio, así que el navegador no puede arrancar una copia: se transcodifica. El directo y el remux se usan cuando la señal lo permite (0 % de CPU).');
  box.append(note);
  return box;
}

function themePanel() {
  const panel = el('section');
  panel.append(el('p', 'dlg-hint', 'Se guarda en este navegador.'));
  panel.append(el('h4', '', 'Atmósfera'));
  const grid = el('div', 'theme-grid');
  panel.append(grid);
  const paint = () => {
    const now = currentTheme();
    grid.replaceChildren(...THEMES.map((theme) => {
      const b = el('button', 'theme-swatch');
      b.type = 'button';
      b.setAttribute('aria-pressed', now.atmosphere === theme.id ? 'true' : 'false');
      const dots = el('span', 'dots');
      for (const color of theme.swatch) { const dot = el('i'); dot.style.background = color; dots.append(dot); }
      b.append(dots, el('b', '', theme.label), el('small', '', theme.hint));
      b.addEventListener('click', () => { setTheme({ atmosphere: theme.id }); paint(); });
      return b;
    }));
  };
  paint();
  panel.append(el('h4', '', 'Tipografía'));
  const fontLabel = el('label');
  fontLabel.append(el('span', '', 'Tipo de letra'));
  const select = el('select');
  for (const font of FONTS) select.append(new Option(font.label, font.id));
  select.value = currentTheme().font;
  select.addEventListener('change', () => setTheme({ font: select.value }));
  fontLabel.append(select);
  panel.append(fontLabel);
  panel.append(el('h4', '', 'Efectos'));
  for (const [key, label] of [['glow', 'Halo que sigue al puntero'], ['ambient', 'Luz de fondo']]) {
    const row = el('label', 'chk');
    const box = el('input'); box.type = 'checkbox'; box.checked = currentTheme()[key];
    box.addEventListener('change', () => setTheme({ [key]: box.checked }));
    const span = el('span'); span.append(el('b', '', label));
    row.append(box, span);
    panel.append(row);
  }
  panel.append(el('h4', '', 'Transparencia'));
  const glassRow = el('label');
  glassRow.append(el('span', '', 'Transparencia de la interfaz'));
  const range = el('input'); range.type = 'range'; range.min = '25'; range.max = '100'; range.step = '1';
  const out = el('output');
  range.value = String(currentTheme().glass);
  out.textContent = range.value + ' %';
  range.addEventListener('input', () => { out.textContent = range.value + ' %'; setTheme({ glass: Number(range.value) }); });
  glassRow.append(range, out);
  panel.append(glassRow);
  const presets = el('div', 'hdr-tools');
  for (const [value, label] of [[100, 'Sólida'], [75, 'Cristal'], [50, 'Muy transparente']]) {
    const b = el('button', 'btn', label); b.type = 'button';
    b.addEventListener('click', () => { range.value = String(value); out.textContent = value + ' %'; setTheme({ glass: value }); });
    presets.append(b);
  }
  panel.append(presets);
  panel.append(el('p', 'dlg-hint', 'Se aplica a la lista, el faldón, los diálogos y el menú contextual. El vídeo y sus avisos quedan opacos.'));
  const preview = el('div', 'theme-preview');
  preview.append(el('span', 'pv-logo'));
  const txt = el('span');
  txt.append(el('strong', '', 'KuaEnigma2 RS'), el('span', '', 'Vista previa con la atmósfera elegida'));
  preview.append(txt);
  panel.append(preview);
  return panel;
}

function buildSettings() {
  const tabs = $('setTabs');
  const panels = $('setPanels');
  tabs.replaceChildren();
  panels.replaceChildren();
  const sections = snapshot.sections || {};
  const order = ['deco', 'video', 'lists', 'ai'];
  const entries = order.filter((id) => sections[id]).map((id) => [id, sections[id]])
    .concat(Object.entries(sections).filter(([id]) => !order.includes(id)));
  for (const [id, label] of entries) {
    const tab = el('button', 'tab', label);
    tab.type = 'button';
    tab.dataset.section = id;
    tab.addEventListener('click', () => showTab(id));
    tabs.append(tab);
    const panel = el('section');
    panel.dataset.section = id;
    if (id === 'video') panel.append(videoTools());
    for (const f of snapshot.fields.filter((x) => x.section === id)) {
      if (id === 'video' && f.name === 'video_mode') continue;
      panel.append(fieldNode(f));
      const value = snapshot.values[f.name];
      const input = inputs.get(f.name);
      if (f.type === 'bool') input.checked = !!value;
      else input.value = value === null || value === undefined ? '' : String(value);
    }
    if (id === 'deco') panel.append(decoTools());
    panels.append(panel);
  }
  const themeTab = el('button', 'tab', 'Estudio de aspecto');
  themeTab.type = 'button';
  themeTab.dataset.section = 'theme';
  themeTab.addEventListener('click', () => showTab('theme'));
  tabs.append(themeTab);
  const theme = themePanel();
  theme.dataset.section = 'theme';
  panels.append(theme);
  showTab('deco');
}

function showTab(id) {
  for (const b of $('setTabs').querySelectorAll('.tab')) b.classList.toggle('on', b.dataset.section === id);
  for (const p of $('setPanels').querySelectorAll('section')) p.hidden = p.dataset.section !== id;
}

function saySettings(text, bad) {
  const node = $('setMsg');
  node.textContent = text || '';
  node.className = 'dlg-msg' + (text ? (bad ? ' bad' : ' ok') : '');
}

async function openSettings() {
  inputs.clear();
  saySettings('');
  const r = await api('/api/settings');
  if (!r.ok || !r.data) { toast('No se pudieron leer los ajustes.'); return; }
  snapshot = r.data;
  buildSettings();
  if (!$('setDlg').open) $('setDlg').showModal();
}

async function saveSettings(event) {
  event.preventDefault();
  const changes = {};
  for (const f of snapshot.fields) {
    if (f.locked) continue;
    const input = inputs.get(f.name);
    if (!input) continue;
    if (f.type === 'secret') { if (input.value) changes[f.name] = input.value; continue; }
    const now = f.type === 'bool' ? input.checked : input.value;
    const before = snapshot.values[f.name];
    if (String(now) !== String(before === null || before === undefined ? '' : before)) changes[f.name] = now;
  }
  if (!Object.keys(changes).length) { saySettings('Nada que guardar.'); return; }
  saySettings('Guardando…');
  const r = await post('/api/settings', { changes });
  if (!r.ok) {
    const errors = (r.data && r.data.errors) || {};
    saySettings(Object.values(errors).join(' · ') || 'No se pudo guardar.', true);
    return;
  }
  saySettings('Guardado.');
  $('setDlg').close();
  toast('Ajustes guardados.');
  if (changes.e2_host || changes.e2_port || changes.e2_bouquet || changes.video_mode) {
    await load(true);
  }
  const c = activeChannel();
  if (c && ['video_aspect', 'video_deinterlace', 'video_scaler'].some((k) => k in changes)) {
    state.tiles[state.focus].play(c, c.ref ? state.audio[c.ref] : undefined);
  }
  updateDeck();
}

/* ------------------------------------------------------------ asistente */
async function openAsk() {
  const dlg = $('askDlg');
  $('askOut').replaceChildren();
  if (!dlg.open) dlg.showModal();
  setTimeout(() => $('askInput').focus(), 50);
}

async function submitAsk(event) {
  event.preventDefault();
  const question = $('askInput').value.trim();
  if (!question) return;
  const out = $('askOut');
  out.replaceChildren(el('p', 'say', 'Pensando…'));
  $('askGo').disabled = true;
  try {
    const r = await post('/api/ai', { q: question });
    if (!r.ok || !r.data) { out.replaceChildren(el('p', 'say', 'No se pudo: ' + ((r.data && r.data.error) || 'error'))); return; }
    const reply = r.data;
    out.replaceChildren();
    if (reply.say) out.append(el('p', 'say', reply.say));
    for (const result of reply.results || []) {
      const c = state.byId.get(result.id);
      if (!c) continue;
      const b = el('button', 'hit');
      b.type = 'button';
      b.append(el('strong', '', c.name));
      if (result.why) b.append(el('small', '', result.why));
      b.addEventListener('click', () => { $('askDlg').close(); play(c); });
      out.append(b);
    }
    for (const action of reply.actions || []) {
      if (action.do === 'play') {
        const c = state.byId.get(action.id);
        if (c) { $('askDlg').close(); play(c); }
      } else if (action.do === 'multi') {
        const channels = (action.ids || []).map((id) => state.byId.get(id)).filter(Boolean);
        $('askDlg').close();
        if (channels.length) {
          if (state.mode !== 'multi') setMode('multi');
          channels.slice(0, TILES).forEach((c, i) => {
            state.tiles[i].c = c;
            setTimeout(() => state.tiles[i].play(c), i * 1300);
          });
          setFocus(0);
        }
      } else if (action.do === 'guide') {
        $('askDlg').close();
        if ($('guide').hidden) toggleGuide();
      }
    }
  } catch {
    out.replaceChildren(el('p', 'say', 'El servidor no responde.'));
  } finally {
    $('askGo').disabled = false;
  }
}

/* ------------------------------------------------------------ menú contextual */
let menu = null;
function closeMenu() { if (menu) menu.remove(); menu = null; }

function placeMenu(node, x, y) {
  document.body.append(node);
  const rect = node.getBoundingClientRect();
  node.style.left = Math.max(8, Math.min(x, innerWidth - rect.width - 8)) + 'px';
  node.style.top = Math.max(8, Math.min(y, innerHeight - rect.height - 8)) + 'px';
}

async function openContext(channel, x, y) {
  closeMenu();
  if (!channel || !channel.ref) return;
  const box = el('div', 'ctx');
  box.setAttribute('role', 'menu');
  const head = el('div', 'ctx-head');
  head.append(el('strong', '', channel.name), el('span', '', 'Audio e imagen'));
  const audioBox = el('div');
  const imageBox = el('div');
  box.append(head, audioBox, el('div', 'ctx-sep'), imageBox);
  menu = box;
  placeMenu(box, x, y);

  const chosen = state.audio[channel.ref];
  const paintAudio = (tracks) => {
    if (menu !== box) return;
    audioBox.replaceChildren(el('p', 'ctx-title', 'Pista de audio'));
    const auto = el('button', 'ctx-item' + (chosen === undefined ? ' on' : ''));
    auto.type = 'button';
    auto.append(el('span', 'ctx-label', 'Automática (español)'), el('span', 'ctx-tag', chosen === undefined ? '✓' : ''));
    auto.addEventListener('click', () => { closeMenu(); playWithAudio(channel, null); });
    audioBox.append(auto);
    for (const track of tracks) {
      const b = el('button', 'ctx-item' + (chosen === track.index ? ' on' : ''));
      b.type = 'button';
      const label = el('span', 'ctx-label', track.label);
      label.append(el('span', 'ctx-codec', String(track.codec).toUpperCase()));
      b.append(label, el('span', 'ctx-tag', chosen === track.index ? '✓' : String(track.index + 1)));
      b.addEventListener('click', () => { closeMenu(); playWithAudio(channel, track.index); });
      audioBox.append(b);
    }
    if (!tracks.length) audioBox.append(el('p', 'ctx-hint', 'Leyendo las pistas del deco…'));
  };
  paintAudio(channel.tracks || []);

  let values = {};
  try {
    const r = await api('/api/settings');
    if (r.ok && r.data) values = r.data.values || {};
  } catch { /* se queda con lo que haya */ }
  if (menu !== box) return;
  const choice = (name, value, label, current) => {
    const b = el('button', 'ctx-item' + (String(current) === value ? ' on' : ''));
    b.type = 'button';
    b.append(el('span', 'ctx-label', label), el('span', 'ctx-tag', String(current) === value ? '✓' : ''));
    b.addEventListener('click', async () => {
      closeMenu();
      const r = await post('/api/settings', { changes: { [name]: value } });
      if (!r.ok) { toast('No se pudo cambiar la imagen.'); return; }
      values[name] = value;
      playWithAudio(channel, chosen);
      const what = name === 'video_deinterlace' ? 'Desentrelazado: ' : name === 'video_aspect' ? 'Aspecto: ' : 'Escalado: ';
      toast(what + label);
    });
    return b;
  };
  imageBox.append(el('p', 'ctx-title', 'Imagen · relación de aspecto'));
  for (const [value, label] of [['auto', 'Automática (la del deco)'], ['16:9', '16:9'], ['4:3', '4:3'], ['zoom', 'Zoom 16:9']]) {
    imageBox.append(choice('video_aspect', value, label, values.video_aspect));
  }
  imageBox.append(el('p', 'ctx-title', 'Imagen · desentrelazado'));
  for (const [value, label] of [['auto', 'Automático (como VLC)'], ['yadif', 'Yadif'], ['bwdif', 'Bwdif (más calidad)'], ['off', 'Desactivado']]) {
    imageBox.append(choice('video_deinterlace', value, label, values.video_deinterlace));
  }
  imageBox.append(el('p', 'ctx-title', 'Imagen · escalado'));
  for (const [value, label] of [['lanczos', 'Lanczos (nítido)'], ['bicubic', 'Bicúbica'], ['bilinear', 'Bilineal']]) {
    imageBox.append(choice('video_scaler', value, label, values.video_scaler));
  }

  // Si el canal aún no ha entregado el PMT, se pide al servidor que lo lea sin reproducir.
  if (!(channel.tracks || []).length) {
    try {
      const r = await api('/api/tracks?ref=' + encodeURIComponent(channel.ref) + '&probe=1');
      if (r.ok && r.data && (r.data.tracks || []).length) {
        channel.tracks = r.data.tracks;
        paintAudio(channel.tracks);
      }
    } catch { /* se intenta con el sondeo repetido */ }
  }
  if (!(channel.tracks || []).length) {
    for (let attempt = 0; attempt < 6; attempt++) {
      await new Promise((resolve) => setTimeout(resolve, 700));
      if (menu !== box) return;
      try {
        const r = await api('/api/tracks?ref=' + encodeURIComponent(channel.ref));
        if (r.ok && r.data && (r.data.tracks || []).length) {
          channel.tracks = r.data.tracks;
          paintAudio(channel.tracks);
          break;
        }
      } catch { /* sigue esperando */ }
    }
    if (menu === box && !(channel.tracks || []).length) {
      audioBox.replaceChildren(el('p', 'ctx-title', 'Pista de audio'),
        el('p', 'ctx-hint', 'El deco todavía no ha entregado las pistas. Dale al play y vuelve a abrir este menú.'));
    }
  }
  placeMenu(box, x, y);
}

/* ------------------------------------------------------------ datos */
let signature = '';
async function load(force) {
  let r;
  try { r = await api('/api/channels'); } catch { toast('El servidor no responde.'); return; }
  if (!r.ok || !r.data) { toast('El servidor devolvió un error.'); return; }
  const d = r.data;
  state.meta = d.meta || {};
  const count = (d.channels || []).length;
  $('footVer').textContent = 'v' + (d.meta.version || '0.1.0');
  const epgInfo = d.meta.epg || {};
  $('epgPill').textContent = 'EPG · ' + (epgInfo.channels || 0) + ' canales';
  refreshDecoStatus();
  $('btnAsk').hidden = !d.meta.ai;
  if (d.meta.error) toast('Última lectura del deco fallida: ' + d.meta.error);
  const sig = [d.meta.checked, count, epgInfo.channels].join('|');
  if (sig === signature && !force) return;
  signature = sig;
  state.channels = d.channels || [];
  state.byId = new Map(state.channels.map((c) => [c.id, c]));
  for (const t of state.tiles) if (t.c && t.c.kind !== 'rec') t.c = state.byId.get(t.c.id) || t.c;
  renderCats();
  renderList();
}

async function refreshDecoStatus() {
  const pill = $('decoPill');
  const name = $('decoName');
  try {
    const r = await api('/api/status');
    if (r.ok && r.data && r.data.ok) {
      const a = r.data.about || {};
      name.textContent = (a.model || 'Deco') + ' · conectado';
      pill.classList.add('good');
      pill.classList.remove('bad', 'unknown');
      pill.title = [a.model, a.image, a.image_version, a.webif, r.data.host, r.data.current && r.data.current.name]
        .filter(Boolean).join(' · ');
    } else {
      const error = (r.data && r.data.error) || 'sin respuesta';
      name.textContent = error.includes('falta la dirección') ? 'Sin deco configurado' : 'Deco sin conexión';
      pill.classList.remove('good', 'unknown');
      pill.classList.add('bad');
      pill.title = error;
    }
  } catch {
    name.textContent = 'Deco sin conexión';
    pill.classList.remove('good', 'unknown');
    pill.classList.add('bad');
    pill.title = 'el servidor local no responde';
  }
}

async function pollStats() {
  try {
    const r = await api('/api/stats');
    const d = r.data || {};
    $('statStats').textContent = 'RAM ' + (d.rss_mb || '—') + ' MB · ' + (d.streams || 0) + (d.streams === 1 ? ' stream' : ' streams');
  } catch { /* sin datos */ }
}

async function loadEpg() {
  try {
    const r = await api('/api/epg');
    if (!r.ok || !r.data) return;
    state.epg = { now: r.data.now || {} };
    if (state.kind === 'tv') {
      for (const row of $('list').querySelectorAll('.row')) {
        const c = state.byId.get(row.dataset.id);
        const line = row.querySelector('.nowline');
        if (!c || !line) continue;
        const p = currentProgramme(c);
        line.replaceChildren();
        if (p) { line.append(el('i', '', 'AHORA')); line.append(document.createTextNode(p.title)); }
      }
      updateDeck();
      if (!$('guide').hidden) loadGuide();
    }
  } catch { /* sin guía */ }
}

/* ------------------------------------------------------------ acciones */
function toggleFull() {
  const screen = $('screen');
  if (document.fullscreenElement) document.exitFullscreen();
  else if (screen.requestFullscreen) screen.requestFullscreen();
}

function togglePip() {
  const video = state.tiles[state.focus].video;
  if (!document.pictureInPictureEnabled) return;
  if (document.pictureInPictureElement) document.exitPictureInPicture();
  else video.requestPictureInPicture().catch(() => {});
}

async function stopDeco() {
  const c = activeChannel();
  if (!c || !c.ref) return;
  const r = await post('/api/stop?ref=' + encodeURIComponent(c.ref));
  if (!r.ok) { toast('No se pudo parar el stream.'); return; }
  state.tiles[state.focus].stop();
  setModeBadge('');
  updateDeck();
  osd('⏹', 'Stream detenido en el deco');
}

function applySide(side) {
  const right = side === 'right';
  document.documentElement.dataset.side = right ? 'right' : 'left';
  const button = $('btnSide');
  button.title = 'Mover la lista al lado ' + (right ? 'izquierdo' : 'derecho');
  button.setAttribute('aria-label', button.title);
}

function setPanel(open) {
  $('app').classList.toggle('collapsed', !open);
  $('btnPanel').title = open ? 'Ocultar la lista (C)' : 'Mostrar la lista (C)';
  if (window.innerWidth > 860) store.set('panel', open);
}

/* ------------------------------------------------------------ eventos */
let digits = '';
let digitTimer = 0;
function jumpDigits() {
  clearTimeout(digitTimer);
  const n = parseInt(digits, 10);
  digits = '';
  const c = state.view[n - 1];
  if (c) play(c); else osd('--', 'No existe ese canal');
}

function installTileTouch() {
  let timer = 0;
  let startX = 0;
  let startY = 0;
  let moved = false;
  const tiles = $('tiles');
  tiles.addEventListener('touchstart', (event) => {
    const tileEl = event.target.closest && event.target.closest('.tile');
    if (!tileEl) return;
    const tile = state.tiles.find((t) => t.root === tileEl);
    if (!tile || !tile.c || !tile.c.ref) return;
    startX = event.touches[0].clientX;
    startY = event.touches[0].clientY;
    moved = false;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (!moved) openContext(tile.c, startX, startY);
    }, 550);
  }, { passive: true });
  tiles.addEventListener('touchmove', (event) => {
    if (Math.abs(event.touches[0].clientX - startX) > 10 || Math.abs(event.touches[0].clientY - startY) > 10) {
      moved = true;
      clearTimeout(timer);
    }
  }, { passive: true });
  tiles.addEventListener('touchend', () => clearTimeout(timer));
  tiles.addEventListener('touchcancel', () => clearTimeout(timer));
}

function installTileContext() {
  $('tiles').addEventListener('contextmenu', (event) => {
    const tileEl = event.target.closest && event.target.closest('.tile');
    if (!tileEl) return;
    const tile = state.tiles.find((t) => t.root === tileEl);
    if (!tile || !tile.c || !tile.c.ref) return;
    event.preventDefault();
    openContext(tile.c, event.clientX, event.clientY);
  });
}

function bind() {
  $('q').addEventListener('input', () => { if (state.kind === 'tv') renderList(); });
  $('cat').addEventListener('change', () => { state.cat = $('cat').value; renderList(); });
  for (const kind of $('kinds').querySelectorAll('[data-kind]')) {
    kind.addEventListener('click', () => {
      state.kind = kind.dataset.kind;
      for (const b of $('kinds').querySelectorAll('[data-kind]')) b.classList.toggle('on', b === kind);
      $('q').placeholder = state.kind === 'rec' ? 'Buscar grabación' : 'Buscar canal o programa…';
      $('catBar').hidden = state.kind !== 'tv';
      if (state.kind === 'rec') loadRecordings(state.recs ? state.recs.dir : '');
      else if (state.kind === 'timers') loadTimers();
      else renderList();
    });
  }
  $('btnFav').addEventListener('click', () => toggleFav(activeChannel()));
  $('btnRec').addEventListener('click', recordNow);
  $('btnShot').addEventListener('click', captureShot);
  $('rcBack').addEventListener('click', () => state.tiles[state.focus].seekBy(-30));
  $('rcFwd').addEventListener('click', () => state.tiles[state.focus].seekBy(30));
  $('rcPlay').addEventListener('click', () => {
    const video = state.tiles[state.focus].video;
    if (video.paused) video.play().catch(() => {});
    else video.pause();
  });
  $('btnStop').addEventListener('click', stopDeco);
  $('btnFull').addEventListener('click', toggleFull);
  $('btnPip').addEventListener('click', togglePip);
  $('btnMulti').addEventListener('click', () => setMode(state.mode === 'multi' ? 'single' : 'multi'));
  $('lyMosaic').addEventListener('click', () => { state.layout = 'mosaic'; store.set('layout', 'mosaic'); applyLayout(); });
  $('lyFocus').addEventListener('click', () => { state.layout = 'focus'; store.set('layout', 'focus'); applyLayout(); });
  $('btnRot').addEventListener('click', () => { state.rot.on = !state.rot.on; applyLayout(); scheduleRotation(); });
  $('rotSecs').addEventListener('change', () => { state.rot.secs = Number($('rotSecs').value) || 20; store.set('rotSecs', state.rot.secs); });
  $('btnPanel').addEventListener('click', () => setPanel($('app').classList.contains('collapsed')));
  $('btnListMobile').addEventListener('click', () => {
    const showList = !$('app').classList.contains('collapsed');
    setPanel(!showList);
    if (showList) setTimeout(() => $('list').scrollIntoView({ block: 'start' }), 50);
  });
  $('btnSide').addEventListener('click', () => {
    const side = document.documentElement.dataset.side === 'right' ? 'left' : 'right';
    applySide(side);
    store.set('panelSide', side);
  });
  $('btnGuide').addEventListener('click', toggleGuide);
  $('btnEpgMulti').addEventListener('click', emToggle);
  $('epgMultiClose').addEventListener('click', emClose);
  $('epgMultiToday').addEventListener('click', () => emLoad(0));
  $('epgMultiSearch').addEventListener('input', () => { EM.query = $('epgMultiSearch').value; if (EM.open) emRender(); });
  $('epgMultiCat').addEventListener('change', () => { EM.cat = $('epgMultiCat').value; if (EM.open) emRender(); });
  for (const b of $('epgMultiZoom').querySelectorAll('[data-zoom]')) {
    b.addEventListener('click', () => {
      EM.zoom = Number(b.dataset.zoom) || 60;
      for (const other of $('epgMultiZoom').querySelectorAll('[data-zoom]')) other.classList.toggle('on', other === b);
      if (EM.open) emRender();
    });
  }
  document.addEventListener('pointerdown', (event) => {
    if (!$('epgMultiPop').hidden && !event.target.closest('.em-pop') && !event.target.closest('.em-block')) hideEmPop();
  }, true);
  $('guideClose').addEventListener('click', toggleGuide);
  $('btnSettingsTop').addEventListener('click', openSettings);
  $('btnAsk').addEventListener('click', openAsk);
  $('askClose').addEventListener('click', () => $('askDlg').close());
  $('askForm').addEventListener('submit', submitAsk);
  $('setClose').addEventListener('click', () => $('setDlg').close());
  $('setCancel').addEventListener('click', () => $('setDlg').close());
  $('setForm').addEventListener('submit', saveSettings);
  $('btnSound').addEventListener('click', openSound);
  $('btnRefresh').addEventListener('click', async () => {
    const button = $('btnRefresh');
    button.disabled = true;
    toast(state.kind === 'rec' ? 'Leyendo grabaciones…' : 'Leyendo el deco y la guía…');
    try {
      if (state.kind === 'rec') await loadRecordings(state.recs ? state.recs.dir : '');
      else {
        const r = await post('/api/refresh');
        if (r.ok && r.data) {
          toast((r.data.ok ? 'Lista actualizada: ' : 'No se pudo: ') + (r.data.count || 0) + ' canales · guía ' + ((r.data.epg && r.data.epg.channels) || 0));
          await load(true);
          await loadEpg();
        } else toast('No se pudo actualizar.');
      }
    } catch { toast('El servidor no responde.'); }
    button.disabled = false;
  });
  $('panel').addEventListener('pointerenter', () => { state.rot.hold = true; scheduleRotation(); });
  $('panel').addEventListener('pointerleave', () => { state.rot.hold = false; scheduleRotation(); });
  document.addEventListener('visibilitychange', scheduleRotation);
  document.addEventListener('pointerdown', (event) => { if (menu && !menu.contains(event.target)) closeMenu(); }, true);
  window.addEventListener('resize', closeMenu);
  document.addEventListener('keydown', onKey);
}

function onKey(event) {
  if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'k' && !$('btnAsk').hidden) {
    event.preventDefault();
    openAsk();
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  const target = event.target;
  const typing = target.matches && target.matches('input, textarea, select');
  if (event.key === 'Escape') {
    if (menu) { closeMenu(); return; }
    if (!$('epgMultiPop').hidden) { hideEmPop(); return; }
    if (EM.open) { emClose(); return; }
    if ($('guide').hidden === false) { toggleGuide(); return; }
    if (typing) target.blur();
    digits = '';
    return;
  }
  if (typing) return;
  if (event.key === '/') { event.preventDefault(); setPanel(true); $('q').focus(); $('q').select(); return; }
  if (/^[0-9]$/.test(event.key) && state.kind === 'tv') {
    digits = (digits + event.key).slice(0, 4);
    osd(digits, '');
    clearTimeout(digitTimer);
    digitTimer = setTimeout(jumpDigits, 1300);
    return;
  }
  if (event.key === 'Enter' && digits) { event.preventDefault(); jumpDigits(); return; }
  const multi = state.mode === 'multi';
  switch (event.key) {
    case 'PageDown': event.preventDefault(); step(1); break;
    case 'PageUp': event.preventDefault(); step(-1); break;
    case 'ArrowDown': if (target.tagName !== 'VIDEO') { event.preventDefault(); step(1); } break;
    case 'ArrowUp': if (target.tagName !== 'VIDEO') { event.preventDefault(); step(-1); } break;
    case 'ArrowRight': if (multi) { event.preventDefault(); setFocus((state.focus + 1) % TILES); } break;
    case 'ArrowLeft': if (multi) { event.preventDefault(); setFocus((state.focus + TILES - 1) % TILES); } break;
    case 'f': case 'F': toggleFull(); break;
    case 'm': case 'M': {
      const vol = store.get('vol', { v: 1, m: false });
      vol.m = !vol.m;
      store.set('vol', vol);
      state.tiles.forEach((t) => t.syncAudio());
      break;
    }
    case 'p': case 'P': togglePip(); break;
    case 's': case 'S': toggleFav(activeChannel()); break;
    case 'v': case 'V': setMode(multi ? 'single' : 'multi'); break;
    case 'g': case 'G': toggleGuide(); break;
    case 'e': case 'E': emToggle(); break;
    case 'c': case 'C': setPanel($('app').classList.contains('collapsed')); break;
    case 'r': case 'R': if (multi) { state.rot.on = !state.rot.on; applyLayout(); scheduleRotation(); } break;
    default:
  }
}

window.__krs = { state, epgOf, currentProgramme, renderList };

/* ------------------------------------------------------------ arranque */
function clock() {
  const now = new Date();
  $('clock').textContent = now.toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' }) + ' · ' + now.toLocaleDateString('es-ES', { weekday: 'short', day: 'numeric', month: 'short' });
}

function initResize() {
  const panel = $('panel');
  const app = $('app');
  const grip = $('gripPanel');
  const screen = $('screen');
  const stage = document.querySelector('.stage');
  const gripDeck = $('gripDeck');
  let screenH = Number(store.get('screenH', 0)) || 0;

  const limits = () => {
    const used = $('nowBar').offsetHeight + document.querySelector('.deck').offsetHeight
      + (($('multiCtl').hidden ? 0 : $('multiCtl').offsetHeight)) + document.querySelector('.status').offsetHeight + 34;
    return Math.max(160, stage.clientHeight - used);
  };
  const applyScreen = (height) => {
    if (!height) {
      screen.style.removeProperty('flex');
      screenH = 0;
      return;
    }
    screenH = Math.round(height);
    screen.style.flex = '0 0 ' + screenH + 'px';
  };
  if (screenH) applyScreen(Math.min(screenH, limits()));

  const dragDeck = (event) => {
    event.preventDefault();
    gripDeck.setPointerCapture(event.pointerId);
    gripDeck.classList.add('dragging');
    document.body.classList.add('resizing-y');
    const startY = event.clientY;
    const base = screen.getBoundingClientRect().height;
    const max = limits();
    const move = (ev) => applyScreen(Math.min(max, Math.max(160, base + ev.clientY - startY)));
    const up = () => {
      gripDeck.releasePointerCapture(event.pointerId);
      gripDeck.classList.remove('dragging');
      document.body.classList.remove('resizing-y');
      gripDeck.removeEventListener('pointermove', move);
      gripDeck.removeEventListener('pointerup', up);
      gripDeck.removeEventListener('pointercancel', up);
      store.set('screenH', screenH);
    };
    gripDeck.addEventListener('pointermove', move);
    gripDeck.addEventListener('pointerup', up);
    gripDeck.addEventListener('pointercancel', up);
  };
  gripDeck.addEventListener('pointerdown', dragDeck);
  gripDeck.addEventListener('dblclick', () => { applyScreen(0); store.set('screenH', 0); });
  gripDeck.addEventListener('keydown', (event) => {
    if (event.key !== 'ArrowUp' && event.key !== 'ArrowDown') return;
    event.preventDefault();
    const next = (screenH || screen.getBoundingClientRect().height) + (event.key === 'ArrowUp' ? -16 : 16);
    applyScreen(Math.min(limits(), Math.max(160, next)));
    store.set('screenH', screenH);
  });
  window.addEventListener('resize', () => { if (screenH) applyScreen(Math.min(screenH, limits())); });
  const saved = store.get('panelW', 0);
  if (saved) app.style.setProperty('--panel-w', saved + 'px');
  grip.addEventListener('pointerdown', (event) => {
    event.preventDefault();
    grip.setPointerCapture(event.pointerId);
    grip.classList.add('dragging');
    const start = event.clientX;
    const base = panel.getBoundingClientRect().width;
    const panelOnRight = document.documentElement.dataset.side === 'right';
    const move = (ev) => {
      const delta = (ev.clientX - start) * (panelOnRight ? -1 : 1);
      const width = Math.min(window.innerWidth * 0.45, Math.max(240, base + delta));
      app.style.setProperty('--panel-w', width + 'px');
    };
    const up = () => {
      grip.releasePointerCapture(event.pointerId);
      grip.classList.remove('dragging');
      grip.removeEventListener('pointermove', move);
      grip.removeEventListener('pointerup', up);
      store.set('panelW', Math.round(panel.getBoundingClientRect().width));
    };
    grip.addEventListener('pointermove', move);
    grip.addEventListener('pointerup', up);
  });
  grip.addEventListener('dblclick', () => { app.style.removeProperty('--panel-w'); store.set('panelW', 0); });
}

initTheme();
applySide(store.get('panelSide', 'left') === 'right' ? 'right' : 'left');
clock();
setInterval(clock, 15000);
for (let i = 0; i < TILES; i++) state.tiles.push(new Tile(i));
$('tiles').replaceChildren(...state.tiles.map((t) => t.root));
state.tiles[0].c = null;
state.focus = 0;
state.tiles[0].draw();
bind();
installTileContext();
installTileTouch();
initResize();
initSound({
  channel: activeChannel,
  apply: () => state.tiles.forEach((t) => t.syncFx()),
  chain: () => state.tiles[state.focus].chain,
});
applyLayout();
setPanel(window.matchMedia('(max-width: 860px)').matches ? true : store.get('panel', true) !== false);
$('rotSecs').value = String(state.rot.secs);
for (const b of $('epgMultiZoom').querySelectorAll('[data-zoom]')) b.classList.toggle('on', Number(b.dataset.zoom) === EM.zoom);
$('epgMultiScroll').addEventListener('scroll', () => {
  $('emChList').style.transform = 'translateY(' + (-$('epgMultiScroll').scrollTop) + 'px)';
}, { passive: true });

(async () => {
  await load(true);
  state.tiles.forEach((t) => t.draw());
  const saved = store.get('last', null);
  const last = saved && state.byId.get(saved);
  if (last) {
    state.tiles[0].c = last;
    state.tiles[0].draw();
    state.tiles[0].showNotice('Último canal visto: «' + last.name + '».', [{ label: 'Ver ahora', primary: true, fn: () => play(last) }]);
    osd(String(numberOf(last) || ''), last.name);
  } else {
    state.tiles[0].showNotice('Elige un canal de la lista o escribe su número.');
  }
  updateDeck();
  await loadEpg();
  setInterval(() => load(false), 5 * 60 * 1000);
  pollStats();
  setInterval(pollStats, 5000);
  setInterval(refreshDecoStatus, 20000);
  setInterval(emTick, 30000);
  setInterval(loadEpg, 5 * 60 * 1000);
  setInterval(() => {
    if (state.kind === 'tv' && !$('guide').hidden) loadGuide();
  }, 60 * 1000);
})();
