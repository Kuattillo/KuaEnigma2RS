// Estudio de aspecto: atmósferas, tipografía, halo y transparencia. Todo en localStorage.
export const THEMES = [
  { id: 'auto', label: 'Automática', hint: 'Claro u oscuro según el sistema', swatch: ['#e4e6df', '#0d5662', '#151817'] },
  { id: 'aurora', label: 'Aurora', hint: 'Turquesa sobre azul profundo', swatch: ['#071019', '#2fe3c4', '#e7f4f3'] },
  { id: 'cinema', label: 'Cine', hint: 'Ámbar de sala oscura', swatch: ['#17120e', '#e2a45f', '#f3e9dc'] },
  { id: 'silk', label: 'Seda', hint: 'Claro cálido y suave', swatch: ['#f8f4ec', '#b06a3c', '#2a2620'] },
  { id: 'obsidian', label: 'Obsidiana', hint: 'Negro azulado', swatch: ['#0a0d10', '#5ea8ff', '#dfe7ee'] },
  { id: 'black', label: 'Negro', hint: 'OLED, sin distracciones', swatch: ['#000000', '#3fd0c9', '#ececec'] },
  { id: 'graphite', label: 'Grafito', hint: 'Gris de estudio', swatch: ['#14161a', '#9db4c0', '#e6e8ec'] },
  { id: 'midnight', label: 'Medianoche', hint: 'Azul marino profundo', swatch: ['#0a1024', '#7c9cff', '#e4ecff'] },
  { id: 'emerald', label: 'Esmeralda', hint: 'Verde de deco', swatch: ['#0b1512', '#48d597', '#e2f5ec'] },
  { id: 'violet', label: 'Violeta', hint: 'Púrpura de neón', swatch: ['#120e1c', '#b48cff', '#efe9ff'] },
  { id: 'daylight', label: 'Luz de día', hint: 'Claro neutro', swatch: ['#f6f7f8', '#0f7c86', '#1d2329'] },
];

export const FONTS = [
  { id: 'system', label: 'Sistema', stack: '"Bahnschrift", "DIN Alternate", "Roboto Condensed", "Segoe UI", system-ui, sans-serif' },
  { id: 'jakarta', label: 'Plus Jakarta Sans', stack: '"Plus Jakarta Sans", "Segoe UI", system-ui, sans-serif' },
  { id: 'grotesk', label: 'Space Grotesk', stack: '"Space Grotesk", "Trebuchet MS", system-ui, sans-serif' },
  { id: 'inter', label: 'Inter', stack: 'Inter, "Segoe UI", system-ui, sans-serif' },
  { id: 'plex', label: 'IBM Plex Sans', stack: '"IBM Plex Sans", "Segoe UI", system-ui, sans-serif' },
  { id: 'mono', label: 'Monoespaciada', stack: '"JetBrains Mono", "Cascadia Code", Consolas, monospace' },
];

const KEY = { atm: 'krs-atm', font: 'krs-font', fx: 'krs-fx', glass: 'krs-glass' };
const read = (key, fallback) => {
  try { const raw = localStorage.getItem(key); return raw === null ? fallback : JSON.parse(raw); } catch { return fallback; }
};
const write = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* modo privado */ } };

export function currentTheme() {
  const atm = read(KEY.atm, 'auto');
  const font = read(KEY.font, 'system');
  const fx = read(KEY.fx, { glow: true, ambient: true });
  const glass = Number(read(KEY.glass, 100));
  return {
    atmosphere: THEMES.some((t) => t.id === atm) ? atm : 'auto',
    font: FONTS.some((f) => f.id === font) ? font : 'system',
    glow: fx.glow !== false,
    ambient: fx.ambient !== false,
    glass: Number.isFinite(glass) ? Math.min(100, Math.max(25, glass)) : 100,
  };
}

export function applyTheme(theme) {
  const t = theme || currentTheme();
  const html = document.documentElement;
  if (t.atmosphere === 'auto') html.removeAttribute('data-atmosphere');
  else html.setAttribute('data-atmosphere', t.atmosphere);
  html.setAttribute('data-font', t.font);
  html.style.setProperty('--glass', t.glass + '%');
  html.classList.toggle('no-cursor', !t.glow);
  html.classList.toggle('no-ambient', !t.ambient);
}

export function setTheme(partial) {
  const next = { ...currentTheme(), ...partial };
  write(KEY.atm, next.atmosphere);
  write(KEY.font, next.font);
  write(KEY.fx, { glow: next.glow, ambient: next.ambient });
  write(KEY.glass, next.glass);
  applyTheme(next);
  return next;
}

export function initTheme() {
  applyTheme();
  let pending = false;
  let x = 0;
  let y = 0;
  document.addEventListener('mousemove', (event) => {
    x = event.clientX;
    y = event.clientY;
    if (pending) return;
    pending = true;
    requestAnimationFrame(() => {
      pending = false;
      document.documentElement.style.setProperty('--ambient-x', x + 'px');
      document.documentElement.style.setProperty('--ambient-y', y + 'px');
    });
  }, { passive: true });
}
