// Sonido: nivelador de volumen + ecualizador de 10 bandas con Web Audio.
// Se guarda en localStorage (global y por canal). La cadena es <video> -> gain -> EQ -> limitador -> salida.

export const BANDS = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
export const EQ_RANGE = 12;
export const MAX_CUT = 24;
export const GATE = -50;

export const PRESETS = {
  flat: { label: 'Plano', gains: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0] },
  voice: { label: 'Voz clara', gains: [-6, -4, -2, 0, 1, 3, 4, 3, 1, 0] },
  bass: { label: 'Graves', gains: [6, 5, 3, 1, 0, 0, 0, 0, 0, 0] },
  treble: { label: 'Agudos', gains: [0, 0, 0, 0, 0, 0, 1, 3, 5, 6] },
  smile: { label: 'En V', gains: [5, 4, 2, 0, -2, -2, 0, 2, 4, 5] },
  night: { label: 'Noche (sin graves)', gains: [-9, -7, -4, -1, 0, 1, 1, 0, 0, 0] },
};

const KEY = 'krs-sound';
const defaultLevel = () => ({ on: false, target: -20, boost: 12 });
const defaultEq = () => ({ on: false, gains: PRESETS.flat.gains.slice() });
const clamp = (n, lo, hi) => Math.min(hi, Math.max(lo, n));
const num = (v, fallback) => (typeof v === 'number' && Number.isFinite(v) ? v : fallback);

function cleanLevel(raw) {
  const r = raw && typeof raw === 'object' ? raw : {};
  return { on: r.on === true, target: clamp(num(r.target, -20), -40, -6), boost: clamp(num(r.boost, 12), 0, 24) };
}
function cleanEq(raw) {
  const r = raw && typeof raw === 'object' ? raw : {};
  return { on: r.on === true, gains: BANDS.map((_, i) => clamp(num(Array.isArray(r.gains) ? r.gains[i] : 0, 0), -EQ_RANGE, EQ_RANGE)) };
}
function sanitize(raw) {
  const r = raw && typeof raw === 'object' ? raw : {};
  const out = { global: { level: cleanLevel(r.global && r.global.level), eq: cleanEq(r.global && r.global.eq) }, channels: {} };
  for (const [id, own] of Object.entries(r.channels || {}).slice(0, 500)) {
    if (!own || typeof own !== 'object') continue;
    const entry = {};
    if (own.level) entry.level = cleanLevel(own.level);
    if (own.eq) entry.eq = cleanEq(own.eq);
    if (entry.level || entry.eq) out.channels[id] = entry;
  }
  return out;
}

let prefs = sanitize((() => { try { return JSON.parse(localStorage.getItem(KEY) || 'null'); } catch { return null; } })());
const save = () => { try { localStorage.setItem(KEY, JSON.stringify(prefs)); } catch { /* nada */ } };

function effective(id) {
  const own = (id && prefs.channels[id]) || {};
  return {
    level: own.level || prefs.global.level,
    eq: own.eq || prefs.global.eq,
    ownLevel: !!own.level,
    ownEq: !!own.eq,
  };
}

export function audioFx(id) {
  const e = effective(id);
  return { level: e.level, eq: e.eq };
}

export function presetOf(gains) {
  const found = Object.entries(PRESETS).find(([, p]) => p.gains.every((g, i) => g === gains[i]));
  return found ? found[0] : '';
}
export const formatDb = (db) => {
  if (!Number.isFinite(db)) return '—';
  const text = (Math.round(db * 10) / 10).toFixed(1).replace('.', ',').replace(/,0$/, '');
  return (db > 0.04 ? '+' : db < -0.04 ? '−' : '') + text.replace('-', '') + ' dB';
};
const dbToGain = (db) => 10 ** (db / 20);
const loudness = (ms) => (ms > 0 ? -0.691 + 10 * Math.log10(ms) : -Infinity);
const smoothPower = (prev, sample, dt, tau) => (prev === null ? sample : prev + (sample - prev) * (1 - Math.exp(-dt / tau)));
const desiredGainDb = (measured, { target, boost }) => (!Number.isFinite(measured) || measured < GATE ? null : clamp(target - measured, -MAX_CUT, boost));
const stepGain = (cur, desired, dt, warm) => {
  if (desired === null) return cur;
  const tau = desired < cur ? 0.4 : warm ? 0.8 : 4;
  return cur + (desired - cur) * (1 - Math.exp(-dt / tau));
};

/* ---------------- cadena Web Audio ---------------- */
const AudioCtx = window.AudioContext || window.webkitAudioContext;
let ctx = null;
let timer = 0;
const chains = new Set();
const byVideo = new WeakMap();
const wakeHooks = new Set();
export const audioSupported = () => !!AudioCtx;
export const awake = () => !!ctx && ctx.state === 'running';

function context() {
  if (!ctx && AudioCtx) {
    ctx = new AudioCtx({ latencyHint: 'playback' });
    ctx.addEventListener('statechange', () => { if (ctx.state === 'running') wakeHooks.forEach((fn) => fn()); });
  }
  return ctx;
}

async function wake() {
  const c = context();
  if (!c) return false;
  if (c.state !== 'running') { try { await c.resume(); } catch { /* falta gesto */ } }
  return c.state === 'running';
}

class Chain {
  constructor(video) {
    const c = context();
    this.video = video;
    this.source = c.createMediaElementSource(video);

    const shelf = c.createBiquadFilter();
    shelf.type = 'highshelf'; shelf.frequency.value = 1681; shelf.gain.value = 4;
    const rlb = c.createBiquadFilter();
    rlb.type = 'highpass'; rlb.frequency.value = 38; rlb.Q.value = 0.5;
    this.analyser = c.createAnalyser();
    this.analyser.fftSize = 4096;
    this.analyser.smoothingTimeConstant = 0;
    this.samples = new Float32Array(4096);
    const sink = c.createGain(); sink.gain.value = 0;
    this.source.connect(shelf).connect(rlb).connect(this.analyser).connect(sink).connect(c.destination);

    this.level = c.createGain();
    this.filters = BANDS.map((freq, i) => {
      const f = c.createBiquadFilter();
      f.type = i === 0 ? 'lowshelf' : i === BANDS.length - 1 ? 'highshelf' : 'peaking';
      f.frequency.value = freq;
      f.Q.value = 1.41;
      f.gain.value = 0;
      return f;
    });
    this.limiter = c.createDynamicsCompressor();
    this.trim = c.createGain();
    this.source.connect(this.level);
    let node = this.level;
    for (const f of this.filters) node = node.connect(f);
    node.connect(this.limiter).connect(this.trim).connect(c.destination);

    this.fx = null;
    this.reset();
    this.last = performance.now();
    chains.add(this);
    if (!timer) timer = setInterval(() => { const now = performance.now(); chains.forEach((ch) => ch.measure(now)); }, 100);
  }

  reset() {
    this.power = null;
    this.gainDb = 0;
    this.measured = -Infinity;
    this.warm = 3;
    if (this.fx) this.level.gain.setTargetAtTime(1, ctx.currentTime, 0.05);
  }

  configure(fx) {
    this.fx = fx;
    const t = ctx.currentTime;
    this.filters.forEach((f, i) => f.gain.setTargetAtTime(fx.eq.on ? fx.eq.gains[i] : 0, t, 0.05));
    const guard = fx.level.on || fx.eq.on;
    this.limiter.ratio.value = guard ? 20 : 1;
    this.limiter.threshold.value = guard ? -1.5 : 0;
    this.limiter.attack.value = 0.003;
    this.limiter.release.value = 0.12;
    this.trim.gain.setTargetAtTime(guard ? dbToGain(-0.89) : 1, t, 0.05);
    if (!fx.level.on) {
      this.gainDb = 0;
      this.level.gain.setTargetAtTime(1, t, 0.05);
    }
  }

  measure(now) {
    const dt = Math.min(5, Math.max(0.001, (now - this.last) / 1000));
    this.last = now;
    this.analyser.getFloatTimeDomainData(this.samples);
    let sum = 0;
    for (const x of this.samples) sum += x * x;
    const power = sum / this.samples.length;
    const volume = this.video.muted ? 0 : this.video.volume;
    if (power > 0 && volume > 0.01) {
      this.power = smoothPower(this.power, power, dt, 0.5);
      this.measured = volume > 0 && this.power > 0 ? loudness(this.power / (volume * volume)) : -Infinity;
    } else if (power === 0) {
      this.power = null;
      this.measured = -Infinity;
    }
    if (!this.fx || !this.fx.level.on) return;
    const desired = desiredGainDb(this.measured, this.fx.level);
    if (desired !== null && this.warm > 0) this.warm -= dt;
    this.gainDb = stepGain(this.gainDb, desired, dt, this.warm > 0);
    this.level.gain.setTargetAtTime(dbToGain(this.gainDb), ctx.currentTime, 0.05);
  }

  readout() {
    return { loudness: this.measured, gainDb: this.fx && this.fx.level.on ? this.gainDb : 0 };
  }
}

export function chainFor(video) {
  const known = byVideo.get(video);
  if (known) return known;
  if (!awake()) return null;
  try {
    const chain = new Chain(video);
    byVideo.set(video, chain);
    return chain;
  } catch {
    return null;
  }
}

/* ---------------- ajustes y diálogo ---------------- */
let hooks = null;
let bandRows = [];
let busy = false;
let readTimer = 0;
const $ = (id) => document.getElementById(id);
const dlg = () => $('soundDlg');
const hz = (f) => (f >= 1000 ? f / 1000 + ' kHz' : f + ' Hz');
const scope = () => ($('soundChannel').checked && hooks.channel() ? 'channel' : 'global');

function shown() {
  return effective(scope() === 'channel' ? hooks.channel().id : undefined);
}

function paint(all) {
  busy = true;
  const e = shown();
  if (all) {
    $('levelOn').checked = e.level.on;
    $('levelTarget').value = String(e.level.target);
    $('levelBoost').value = String(e.level.boost);
    $('eqOn').checked = e.eq.on;
    bandRows.forEach((b, i) => { b.input.value = String(e.eq.gains[i]); });
  }
  $('levelTargetOut').textContent = e.level.target + ' (tipo LUFS)';
  $('levelBoostOut').textContent = '+' + e.level.boost + ' dB';
  bandRows.forEach((b, i) => { b.out.textContent = formatDb(e.eq.gains[i]); });
  $('eqPreset').value = presetOf(e.eq.gains) || 'custom';
  $('levelTarget').closest('.snd-sec').classList.toggle('off', !e.level.on);
  $('eqBands').closest('.snd-sec').classList.toggle('off', !e.eq.on);
  const channel = scope() === 'channel';
  $('levelUseGlobal').hidden = !(channel && e.ownLevel);
  $('eqUseGlobal').hidden = !(channel && e.ownEq);
  $('levelOwn').textContent = channel
    ? (e.ownLevel ? 'Este canal tiene su propio ajuste de volumen.' : 'Este canal usa el ajuste de todos los canales.')
    : '';
  $('eqOwn').textContent = channel
    ? (e.ownEq ? 'Este canal tiene su propio ecualizador.' : 'Este canal usa el ecualizador de todos los canales.')
    : '';
  busy = false;
}

function readout() {
  const c = hooks.channel();
  const fx = audioFx(c ? c.id : undefined);
  let text = '';
  if (!audioSupported()) text = 'Este navegador no permite procesar el audio.';
  else if (!c) text = '';
  else if (!fx.level.on && !fx.eq.on) text = 'Con todo desactivado, el sonido pasa tal cual.';
  else if (!awake()) text = 'El navegador aún no deja procesar el audio: haz clic en la página.';
  else {
    const chain = hooks.chain();
    if (!chain) text = 'Preparando el procesado…';
    else {
      const r = chain.readout();
      text = Number.isFinite(r.loudness)
        ? 'Ahora mismo «' + c.name + '» llega a ' + Math.round(r.loudness) + ' y el ajuste es ' + formatDb(r.gainDb) + '.'
        : 'No hay sonido que medir ahora mismo.';
    }
  }
  $('levelRead').textContent = text;
}

function commit(part) {
  if (busy) return;
  const value = part === 'level'
    ? { on: $('levelOn').checked, target: Number($('levelTarget').value), boost: Number($('levelBoost').value) }
    : { on: $('eqOn').checked, gains: bandRows.map((b) => Number(b.input.value)) };
  const c = hooks.channel();
  const id = c ? c.id : '';
  if (scope() === 'channel' && id) {
    prefs.channels[id] = prefs.channels[id] || {};
    prefs.channels[id][part] = value;
  } else {
    prefs.global[part] = value;
  }
  save();
  hooks.apply();
  paint(false);
}

function useGlobal(part) {
  const c = hooks.channel();
  if (!c) return;
  if (prefs.channels[c.id]) {
    delete prefs.channels[c.id][part];
    if (!prefs.channels[c.id].level && !prefs.channels[c.id].eq) delete prefs.channels[c.id];
  }
  save();
  hooks.apply();
  paint(true);
}

function build() {
  const box = $('eqBands');
  bandRows = BANDS.map((freq) => {
    const row = document.createElement('label');
    row.className = 'eq-row';
    const input = document.createElement('input');
    input.type = 'range'; input.min = String(-EQ_RANGE); input.max = String(EQ_RANGE); input.step = '1';
    input.setAttribute('aria-label', hz(freq));
    const out = document.createElement('output');
    const name = document.createElement('span');
    name.textContent = hz(freq);
    row.append(name, input, out);
    input.addEventListener('input', () => commit('eq'));
    box.append(row);
    return { input, out };
  });
  $('eqPreset').replaceChildren(
    ...Object.entries(PRESETS).map(([id, p]) => new Option(p.label, id)),
    new Option('Personalizado', 'custom'),
  );
}

export function initSound(h) {
  hooks = h;
  if (!audioSupported()) { $('btnSound').hidden = true; return; }
  build();
  $('soundClose').addEventListener('click', () => dlg().close());
  $('soundOk').addEventListener('click', () => dlg().close());
  dlg().addEventListener('close', () => clearInterval(readTimer));
  for (const name of ['soundGlobal', 'soundChannel']) $(name).addEventListener('change', () => paint(true));
  for (const id of ['levelOn', 'levelTarget', 'levelBoost']) $(id).addEventListener('input', () => commit('level'));
  $('eqOn').addEventListener('input', () => commit('eq'));
  $('eqPreset').addEventListener('change', () => {
    const preset = PRESETS[$('eqPreset').value];
    if (!preset) return;
    busy = true;
    bandRows.forEach((b, i) => { b.input.value = String(preset.gains[i]); });
    $('eqOn').checked = true;
    busy = false;
    commit('eq');
  });
  $('levelUseGlobal').addEventListener('click', () => useGlobal('level'));
  $('eqUseGlobal').addEventListener('click', () => useGlobal('eq'));

  document.addEventListener('pointerdown', () => { wake(); }, { capture: true, passive: true });
  document.addEventListener('keydown', () => { wake(); }, { capture: true, passive: true });
  wakeHooks.add(() => hooks.apply());
  wake();
}

export function openSound() {
  const c = hooks.channel();
  $('soundChannel').disabled = !c;
  $('soundChannelName').textContent = c ? 'Solo «' + c.name + '»' : 'Solo este canal (elige uno)';
  const mine = c ? prefs.channels[c.id] : null;
  $('soundChannel').checked = !!mine;
  $('soundGlobal').checked = !mine;
  paint(true);
  readout();
  clearInterval(readTimer);
  readTimer = setInterval(readout, 400);
  if (!dlg().open) dlg().showModal();
}
