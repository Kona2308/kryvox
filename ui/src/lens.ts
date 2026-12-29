// Glasoptik: Lichtbrechung am Rand über eine Verschiebungskarte je Flächengröße.
// Karten entstehen nur bei neuer Größe oder Einstellung; im Ruhezustand läuft hier nichts.
import { D } from "./design";

const NS = "http://www.w3.org/2000/svg";
const TARGETS = "#omni,.grp,#tabwrap,#side,#controls,#bookbar,#layer>.float,.dialog,.search,.tile";
export const isGlass = () => D.material === "liquid" || D.material === "clear" || D.material === "tinted";
const defs = document.createElementNS(NS, "svg");
defs.setAttribute("aria-hidden", "true");
defs.style.cssText = "position:absolute;width:0;height:0";

const corners = new Map<string, HTMLCanvasElement>();
/** Rand einer gewölbten Scheibe: Rot und Grün speichern, wohin das Licht abgelenkt wird. */
function corner(r: number, edge: number): HTMLCanvasElement {
  const k = `${r}|${edge}`, hit = corners.get(k);
  if (hit) return hit;
  const m = Math.ceil(Math.max(r, edge)) + 1, n = m * 2, c = document.createElement("canvas");
  c.width = c.height = n;
  const x = c.getContext("2d")!, img = x.createImageData(n, n);
  for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) {
    const px = i + 0.5 - m, py = j + 0.5 - m, qx = Math.abs(px) - (m - r), qy = Math.abs(py) - (m - r);
    const ox = Math.max(qx, 0), oy = Math.max(qy, 0), len = Math.hypot(ox, oy);
    const depth = r - len - Math.min(Math.max(qx, qy), 0);
    let nx = 0, ny = 0;
    if (len > 0) { nx = ox / len; ny = oy / len; } else if (qx > qy) nx = 1; else ny = 1;
    // Näherung an eine runde Kante: außen starke Ablenkung, zur Mitte hin keine.
    const s = Math.max(0, 1 - Math.max(0, depth) / edge) ** 2, o = (j * n + i) * 4;
    img.data[o] = 128 - 127 * nx * Math.sign(px) * s;
    img.data[o + 1] = 128 - 127 * ny * Math.sign(py) * s;
    img.data[o + 2] = 128;
    img.data[o + 3] = 255;
  }
  x.putImageData(img, 0, 0);
  if (corners.size > 24) corners.clear();
  corners.set(k, c);
  return c;
}
function map(w: number, h: number, r: number, edge: number): string {
  const s = corner(r, edge), m = s.width / 2, c = document.createElement("canvas"), x = c.getContext("2d")!;
  c.width = w;
  c.height = h;
  x.fillStyle = "rgb(128,128,128)";
  x.fillRect(0, 0, w, h);
  const cx = Math.min(m, w / 2), cy = Math.min(m, h / 2);
  for (const [sx, dx, dw, sw] of [[0, 0, cx, cx], [m - 1, cx, w - 2 * cx, 1], [2 * m - cx, w - cx, cx, cx]] as const) {
    for (const [sy, dy, dh, sh] of [[0, 0, cy, cy], [m - 1, cy, h - 2 * cy, 1], [2 * m - cy, h - cy, cy, cy]] as const) if (dw > 0 && dh > 0) x.drawImage(s, sx, sy, sw, sh, dx, dy, dw, dh);
  }
  return c.toDataURL();
}
const el = (tag: string, a: Record<string, string | number>) => { const e = document.createElementNS(NS, tag); for (const [k, v] of Object.entries(a)) e.setAttribute(k, String(v)); return e; };
let count = 0;
const filters = new Map<string, { id: string; node: Element }>();
function filter(w: number, h: number, r: number): string {
  const g = D.glass, color = D.material === "clear", key = [w, h, r, g.blur, g.refract, color].join("|"), hit = filters.get(key);
  if (hit) return hit.id;
  const id = `lens${++count}`, edge = Math.max(6, Math.min(26, Math.min(w, h) * 0.42)), scale = (g.refract / 100) * edge * 2.6;
  const f = el("filter", { id, x: 0, y: 0, width: w, height: h, filterUnits: "userSpaceOnUse", primitiveUnits: "userSpaceOnUse", "color-interpolation-filters": "sRGB" });
  f.append(el("feImage", { href: map(w, h, r, edge), x: 0, y: 0, width: w, height: h, preserveAspectRatio: "none", result: "m" }));
  f.append(el("feGaussianBlur", { in: "SourceGraphic", stdDeviation: g.blur / 2, result: "b" }));
  const move = (s: number, result: string) => f.append(el("feDisplacementMap", { in: "b", in2: "m", scale: s.toFixed(1), xChannelSelector: "R", yChannelSelector: "G", result }));
  if (color) {
    // Farbsaum: Rot, Grün und Blau werden minimal verschieden stark gebrochen.
    const only = ["1 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 1 0", "0 0 0 0 0 0 1 0 0 0 0 0 0 0 0 0 0 0 1 0", "0 0 0 0 0 0 0 0 0 0 0 0 1 0 0 0 0 0 1 0"];
    [1.12, 1, 0.88].forEach((k, i) => { move(scale * k, `d${i}`); f.append(el("feColorMatrix", { in: `d${i}`, type: "matrix", values: only[i]!, result: `c${i}` })); });
    f.append(el("feBlend", { in: "c0", in2: "c1", mode: "screen", result: "e" }), el("feBlend", { in: "e", in2: "c2", mode: "screen" }));
  } else move(scale, "d");
  defs.append(f);
  filters.set(key, { id, node: f });
  return id;
}

const sizes = new ResizeObserver(() => later());
const watched = new Set<HTMLElement>();
let timer = 0, live = false;
const later = () => { clearTimeout(timer); timer = window.setTimeout(refresh, 60); };
function refresh(): void {
  if (!live) return;
  for (const e of watched) if (!e.isConnected) { sizes.unobserve(e); watched.delete(e); }
  const used = new Set<string>();
  for (const e of document.querySelectorAll<HTMLElement>(TARGETS)) {
    if (!watched.has(e)) { watched.add(e); sizes.observe(e); }
    const w = e.offsetWidth, h = e.offsetHeight;
    if (w < 8 || h < 8) continue;
    const r = Math.round(Math.min(parseFloat(getComputedStyle(e).borderTopLeftRadius) || 0, w / 2, h / 2)), id = filter(w, h, r), v = `url(#${id})`;
    used.add(id);
    if (e.style.getPropertyValue("--lens") !== v) e.style.setProperty("--lens", v);
  }
  if (filters.size > used.size + 12) for (const [k, f] of filters) if (!used.has(f.id)) { f.node.remove(); filters.delete(k); }
}
const added = new MutationObserver(later);
/** Schaltet die Linsen passend zur Gestaltung ein oder ganz ab. */
export function lenses(): void {
  const on = isGlass() && D.glass.refract > 0;
  if (!defs.isConnected) document.body.append(defs);
  if (on && !live) added.observe(document.body, { childList: true, subtree: true });
  if (!on && live) {
    added.disconnect();
    sizes.disconnect();
    for (const e of watched) e.style.removeProperty("--lens");
    watched.clear();
    filters.clear();
    defs.replaceChildren();
  }
  live = on;
  if (on) refresh();
}
export const lensNow = () => refresh();

// Der Glanz folgt dem Zeiger, solange er sich über einer Glasfläche bewegt.
let queued = false;
addEventListener("pointermove", (e) => {
  if (queued || D.material === "solid" || D.glass.shine === 0) return;
  const t = (e.target as Element).closest?.<HTMLElement>(TARGETS);
  if (!t) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    const r = t.getBoundingClientRect();
    t.style.setProperty("--mx", `${Math.round(e.clientX - r.left)}px`);
    t.style.setProperty("--my", `${Math.round(e.clientY - r.top)}px`);
  });
}, { passive: true });
