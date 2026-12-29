// Gestaltung: Modell, Prüfung, fertige Themes und Anwendung auf die Oberfläche.
import klinge from "../../assets/logo/klinge.svg";
import visier from "../../assets/logo/visier.svg";
import kern from "../../assets/logo/kern.svg";
import { S, emit, patch, send } from "./core";

export interface Palette { accent: string; bg: string; tabs: string; text: string }
export interface ToolItem { id: string; on: boolean }
export interface Design {
  mode: "dark" | "light" | "auto"; dark: Palette; light: Palette;
  bg: { file: string | null; dim: number; blur: number }; alpha: number; surfaceBlur: number;
  tabPos: "top" | "side"; tabShape: "cut" | "square" | "round"; tabHeight: number; tabGap: number; tabWidth: number;
  sidebar: "left" | "right" | "off"; toolbar: ToolItem[];
  font: string; fontSize: number; animations: boolean; glow: boolean; glowStrength: number;
  sounds: { on: boolean; volume: number; files: Record<string, string | null> };
  logo: string; logoFile: string | null; css: string;
  material: Material; wall: string; round: number; morph: "off" | "gentle" | "bouncy";
  glass: { blur: number; tint: number; refract: number; shine: number };
}
export type Material = "solid" | "liquid" | "clear" | "tinted" | "frost" | "soft" | "clay";
export const LOGOS: Record<string, { name: string; svg: string }> = {
  klinge: { name: "Klinge", svg: klinge }, visier: { name: "Visier", svg: visier }, kern: { name: "Kern", svg: kern },
};
export const TOOLS: Record<string, string> = {
  back: "Zurück", forward: "Vor", reload: "Neu laden", home: "Startseite", address: "Adressleiste", bookmark: "Lesezeichen setzen", share: "Teilen",
  extensions: "Erweiterungen", downloads: "Downloads", control: "Control-Panel", find: "Auf Seite suchen", zoom: "Zoom", mute: "Tab stummschalten",
  fullscreen: "Vollbild", private: "Privates Fenster", design: "Design", menu: "Menü",
};
// Muss vor `D` stehen: `sanitize` braucht die Liste schon beim Laden.
export const SOUNDS: Record<string, string> = { tabOpen: "Tab öffnen", tabClose: "Tab schließen", click: "Klick", download: "Download fertig", notify: "Hinweis" };
const OFF = ["find", "zoom", "mute", "fullscreen", "private", "design"];
const LIGHT: Palette = { accent: "#4d7c00", bg: "#f3f4f1", tabs: "#e2e5de", text: "#171b14" };
const DARK: Palette = { accent: "#c8ff2d", bg: "#0d1016", tabs: "#151a23", text: "#e8ecf3" };

export const defaults = (): Design => ({
  mode: "dark", dark: { ...DARK }, light: { ...LIGHT },
  bg: { file: null, dim: 35, blur: 0 }, alpha: 88, surfaceBlur: 0,
  tabPos: "top", tabShape: "cut", tabHeight: 34, tabGap: 3, tabWidth: 210,
  sidebar: "left", toolbar: Object.keys(TOOLS).map((id) => ({ id, on: !OFF.includes(id) })),
  font: "Segoe UI Variable Text", fontSize: 13, animations: true, glow: true, glowStrength: 45,
  sounds: { on: false, volume: 40, files: {} }, logo: "klinge", logoFile: null, css: "",
  material: "solid", wall: "aurora", round: 18, morph: "gentle", glass: { blur: 8, tint: 40, refract: 60, shine: 60 },
});

const theme = (id: string, name: string, dark: Palette, light: Palette, o: Partial<Design> = {}) => ({ id, name, design: { dark, light, ...o } as Partial<Design> });
export const BUILTIN = [
  theme("volt", "Volt", DARK, LIGHT, { mode: "dark", logo: "klinge" }),
  theme("glut", "Glut", { accent: "#ff5a36", bg: "#120d0d", tabs: "#1e1514", text: "#f5e9e5" }, { accent: "#c7360f", bg: "#f8f2ef", tabs: "#eaded9", text: "#241613" }, { mode: "dark", logo: "visier" }),
  theme("frost", "Frost", { accent: "#46d9ff", bg: "#0a1118", tabs: "#111d29", text: "#e3f1f8" }, { accent: "#006f94", bg: "#eef5f8", tabs: "#d9e7ed", text: "#0f2029" }, { mode: "dark", logo: "kern" }),
  theme("magenta", "Arcade", { accent: "#ff4fb8", bg: "#10101c", tabs: "#1a1a2e", text: "#efeefa" }, { accent: "#b8127a", bg: "#f6f3f8", tabs: "#e6e0ec", text: "#1f1828" }, { mode: "dark", tabShape: "round" }),
  theme("bernstein", "Bernstein", { accent: "#ffb52e", bg: "#111110", tabs: "#1c1b18", text: "#f1ede4" }, { accent: "#8f5b00", bg: "#f7f5ef", tabs: "#e8e4d8", text: "#221e14" }, { mode: "dark", tabShape: "square" }),
  theme("stahl", "Stahl", { accent: "#d5dbe5", bg: "#101214", tabs: "#191c20", text: "#e6e9ed" }, { accent: "#3a4452", bg: "#f2f3f5", tabs: "#e0e3e7", text: "#16191d" }, { mode: "dark", tabShape: "square", glow: false }),
  theme("smaragd", "Smaragd", { accent: "#2ee6a0", bg: "#091211", tabs: "#101e1c", text: "#e0f2ec" }, { accent: "#00734c", bg: "#eff6f3", tabs: "#dae8e2", text: "#0f211b" }, { mode: "dark" }),
  theme("tageslicht", "Tageslicht", { accent: "#7db2ff", bg: "#0e1218", tabs: "#161c26", text: "#e7edf6" }, { accent: "#1457c9", bg: "#f6f7f9", tabs: "#e5e8ee", text: "#141a24" }, { mode: "light", glow: false }),
];
/** Stile bestimmen Material und Form; die Farben bleiben, wie sie sind. */
export const STYLES: { id: Material; name: string; hint: string; set: Partial<Design> }[] = [
  { id: "liquid", name: "Liquid Glass", hint: "Klare Kanten, die das Bild dahinter brechen", set: { round: 19, tabShape: "round", morph: "gentle", glass: { blur: 8, tint: 40, refract: 60, shine: 60 } } },
  { id: "clear", name: "Glas klar", hint: "Fast durchsichtig, mit feinem Farbsaum", set: { round: 21, tabShape: "round", morph: "bouncy", glass: { blur: 2, tint: 18, refract: 85, shine: 80 } } },
  { id: "tinted", name: "Glas getönt", hint: "Glas in deiner Akzentfarbe", set: { round: 19, tabShape: "round", morph: "gentle", glass: { blur: 10, tint: 45, refract: 55, shine: 55 } } },
  { id: "frost", name: "Milchglas", hint: "Weich und matt, ohne Brechung", set: { round: 15, tabShape: "round", morph: "gentle", glass: { blur: 24, tint: 55, refract: 0, shine: 30 } } },
  { id: "soft", name: "Neumorph", hint: "Aus einer Fläche geprägt, mit weichem Schatten", set: { round: 17, tabShape: "round", morph: "gentle" } },
  { id: "clay", name: "Claymorph", hint: "Dick und rund wie Knetmasse", set: { round: 22, tabShape: "round", morph: "bouncy" } },
  { id: "solid", name: "Klassisch", hint: "Kantig und deckend, am sparsamsten", set: { tabShape: "cut" } },
];
export const applyStyle = (id: Material) => { const s = STYLES.find((x) => x.id === id); if (s) setDesign({ ...D, ...structuredClone(s.set), material: id } as Design); };

/** Kulissen mischen feste Farbtöne in den Hintergrund, damit Text überall lesbar bleibt. */
export const WALLS: Record<string, { name: string; hues: string[] }> = {
  aurora: { name: "Aurora", hues: ["#19d3a2", "#2f7bff", "#8a5cff"] }, dusk: { name: "Dämmerung", hues: ["#ff7a59", "#c2478f", "#4b3fa8"] },
  ocean: { name: "Ozean", hues: ["#00b3d6", "#0a5fd0", "#0fd6a8"] }, prism: { name: "Prisma", hues: ["#ff4f81", "#ffb52e", "#22c6ff"] },
  mist: { name: "Nebel", hues: ["#8fa3bf", "#b8c4d6", "#6c7a92"] }, accent: { name: "Akzent", hues: ["", "", ""] }, none: { name: "Einfarbig", hues: [] },
};
export function wall(id = D.wall): string {
  const p = palette(), k = isLight() ? 44 : 60, h = (WALLS[id] ?? WALLS.aurora!).hues.map((x) => x || p.accent);
  if (!h.length) return p.bg;
  const m = (c: string, v: number) => `color-mix(in oklab, ${c} ${v}%, ${p.bg})`, soft = (c: string, v: number) => `color-mix(in oklab, ${c} ${v}%, transparent)`;
  // Große Bögen mit klarer Kante: An ihnen sieht man, wie das Glas das Licht bricht.
  const arc = (at: string, r: number, c: string, v: number) => `radial-gradient(circle calc(var(--u, 1vmax) * ${r}) at ${at}, ${soft(c, v * 0.15)} 0, ${soft(c, v * 0.35)} 70%, ${soft(c, v)} 99.7%, transparent 100%)`;
  return [
    arc("104% 118%", 58, h[2]!, k), arc("-8% -30%", 52, h[0]!, k), arc("78% -52%", 50, h[1]!, k),
    `radial-gradient(60% 70% at 18% 100%, ${m(h[1]!, k * 0.7)}, transparent 75%)`, `radial-gradient(50% 60% at 100% 30%, ${m(h[0]!, k * 0.45)}, transparent 75%)`, p.bg,
  ].join(",");
}
const backdrop = document.createElement("div");
backdrop.id = "wall";
function drawWall(): void {
  const on = D.material !== "solid", f = D.bg.file && !isVideo(D.bg.file) ? D.bg.file : "";
  if (!on) { backdrop.remove(); return; }
  if (!backdrop.isConnected) document.body.prepend(backdrop);
  const v = D.material === "soft" ? palette().bg : wall();
  if (backdrop.dataset.v !== v) { backdrop.dataset.v = v; backdrop.style.background = v; }
  if (backdrop.dataset.f !== f) {
    backdrop.dataset.f = f;
    backdrop.replaceChildren();
    if (f) { const i = document.createElement("img"), d = document.createElement("div"); i.src = mediaUrl(f); i.alt = ""; d.className = "dim"; backdrop.append(i, d); }
  }
}

/** Felder, die ein fertiges Theme setzt; alles andere bleibt, wie es ist. */
export const applyBuiltin = (d: Partial<Design>) => setDesign({ ...D, ...{ tabShape: "cut", glow: true, logo: "klinge" }, ...structuredClone(d), ...(D.material === "solid" ? {} : { tabShape: "round" }) } as Design);

const hex = (v: unknown, f: string) => (typeof v === "string" && /^#[0-9a-f]{6}$/i.test(v) ? v.toLowerCase() : f);
const num = (v: unknown, f: number, a: number, b: number) => (typeof v === "number" && Number.isFinite(v) ? Math.min(b, Math.max(a, v)) : f);
const pick = <T extends string>(v: unknown, l: readonly T[], f: T): T => (l.includes(v as T) ? (v as T) : f);
const bool = (v: unknown, f: boolean) => (typeof v === "boolean" ? v : f);
const media = (v: unknown) => (typeof v === "string" && /^[A-Za-z0-9-]+\.[a-z0-9]{2,5}$/.test(v) ? v : null);
const pal = (v: any, f: Palette): Palette => ({ accent: hex(v?.accent, f.accent), bg: hex(v?.bg, f.bg), tabs: hex(v?.tabs, f.tabs), text: hex(v?.text, f.text) });

/** Prüft jeden Wert. Fremde Theme-Dateien können so nichts Unerwartetes einschleusen. */
export function sanitize(x: any): Design {
  const d = defaults();
  if (!x || typeof x !== "object") return d;
  const seen = new Set<string>();
  const tools: ToolItem[] = (Array.isArray(x.toolbar) ? x.toolbar : [])
    .filter((t: any) => t && typeof t.id === "string" && t.id in TOOLS && !seen.has(t.id) && seen.add(t.id))
    .map((t: any) => ({ id: t.id, on: t.id === "address" || t.id === "menu" || t.on === true }));
  // Neue Knöpfe rücken hinter ihren Nachbarn aus der Standardreihenfolge.
  d.toolbar.forEach((t, i) => { if (!seen.has(t.id)) { seen.add(t.id); tools.splice(tools.findIndex((q) => q.id === d.toolbar[i - 1]?.id) + 1, 0, t); } });
  const files: Record<string, string | null> = {};
  for (const k of Object.keys(SOUNDS)) files[k] = media(x.sounds?.files?.[k]);
  return {
    mode: pick(x.mode, ["dark", "light", "auto"], d.mode), dark: pal(x.dark, d.dark), light: pal(x.light, d.light),
    bg: { file: media(x.bg?.file), dim: num(x.bg?.dim, d.bg.dim, 0, 95), blur: num(x.bg?.blur, d.bg.blur, 0, 40) },
    alpha: num(x.alpha, d.alpha, 10, 100), surfaceBlur: num(x.surfaceBlur, d.surfaceBlur, 0, 30),
    tabPos: pick(x.tabPos, ["top", "side"], d.tabPos), tabShape: pick(x.tabShape, ["cut", "square", "round"], d.tabShape),
    tabHeight: num(x.tabHeight, d.tabHeight, 28, 48), tabGap: num(x.tabGap, d.tabGap, 0, 14), tabWidth: num(x.tabWidth, d.tabWidth, 100, 320),
    sidebar: pick(x.sidebar, ["left", "right", "off"], d.sidebar), toolbar: tools,
    font: typeof x.font === "string" && /^[\p{L}\p{N} _-]{1,60}$/u.test(x.font) ? x.font : d.font, fontSize: num(x.fontSize, d.fontSize, 11, 18),
    animations: bool(x.animations, d.animations), glow: bool(x.glow, d.glow), glowStrength: num(x.glowStrength, d.glowStrength, 5, 100),
    sounds: { on: bool(x.sounds?.on, false), volume: num(x.sounds?.volume, d.sounds.volume, 0, 100), files },
    logo: x.logo === "custom" || x.logo in LOGOS ? x.logo : d.logo, logoFile: media(x.logoFile),
    material: pick(x.material, STYLES.map((s) => s.id), "solid"), wall: typeof x.wall === "string" && x.wall in WALLS ? x.wall : d.wall,
    round: num(x.round, d.round, 6, 28), morph: pick(x.morph, ["off", "gentle", "bouncy"], d.morph),
    glass: { blur: num(x.glass?.blur, d.glass.blur, 0, 40), tint: num(x.glass?.tint, d.glass.tint, 5, 95), refract: num(x.glass?.refract, d.glass.refract, 0, 100), shine: num(x.glass?.shine, d.glass.shine, 0, 100) },
    css: typeof x.css === "string" ? x.css.slice(0, 100_000) : "",
  };
}

const lum = (c: string) => {
  const v = [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16) / 255).map((x) => (x <= 0.04045 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4));
  return 0.2126 * v[0]! + 0.7152 * v[1]! + 0.0722 * v[2]!;
};
export const contrast = (a: string, b: string) => { const x = lum(a), y = lum(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };

export let D: Design = sanitize(S.settings.design);
const sysLight = matchMedia("(prefers-color-scheme: light)");
export const isLight = () => D.mode === "light" || (D.mode === "auto" && sysLight.matches);
export const palette = () => (isLight() ? D.light : D.dark);
export const mediaUrl = (f: string) => `https://kryvox-media.internal/${f}`;
export const isVideo = (f: string) => /\.(mp4|webm)$/.test(f);

const userCss = document.createElement("style");
export function apply(): void {
  const r = document.documentElement, p = palette(), set = (k: string, v: string) => r.style.setProperty(k, v);
  set("--accent", p.accent); set("--bg", p.bg); set("--tabs", p.tabs); set("--text", p.text);
  set("--on-accent", contrast(p.accent, "#0b0d10") >= contrast(p.accent, "#ffffff") ? "#0b0d10" : "#ffffff");
  // Akzent als Schriftfarbe nur, wenn er auf dem Hintergrund lesbar ist.
  set("--accent-text", contrast(p.accent, p.bg) >= 4.5 ? p.accent : p.text);
  set("--font", `"${D.font}"`); set("--fs", `${D.fontSize}px`);
  set("--tab-h", `${D.tabHeight}px`); set("--tab-gap", `${D.tabGap}px`); set("--tab-w", `${D.tabWidth}px`);
  set("--alpha", `${D.alpha}%`); set("--sblur", `${D.surfaceBlur}px`);
  set("--dim", `${D.bg.dim}%`); set("--bgblur", `${D.bg.blur}px`);
  set("--glow", D.glow ? `0 0 ${Math.round(4 + D.glowStrength / 6)}px color-mix(in srgb, var(--accent) ${D.glowStrength}%, transparent)` : "none");
  set("--r", `${D.round}px`); set("--gblur", `${D.glass.blur}px`); set("--tint", `${D.glass.tint}%`); set("--shine", String(D.glass.shine / 100));
  r.dataset.mat = D.material; r.dataset.float = D.material === "solid" ? "off" : "on"; r.dataset.morph = D.morph; r.dataset.light = isLight() ? "on" : "off";
  drawWall();
  r.style.colorScheme = isLight() ? "light" : "dark";
  r.dataset.shape = D.tabShape; r.dataset.tabs = D.tabPos; r.dataset.side = D.sidebar; r.dataset.anim = D.animations ? "on" : "off";
  if (!userCss.isConnected) document.head.append(userCss);
  if (userCss.textContent !== D.css) userCss.textContent = D.css;
  void syncIcon();
}
sysLight.addEventListener("change", () => { apply(); emit("design"); });

let timer = 0;
export function setDesign(d: Design): void {
  D = sanitize(d);
  apply();
  emit("design");
  clearTimeout(timer);
  timer = window.setTimeout(() => patch({ design: D, bootColor: palette().tabs }), 150);
}
export const change = (p: Partial<Design>) => setDesign({ ...D, ...p });
/** Übernimmt Änderungen aus einem anderen Fenster, ohne sie zurückzuschicken. */
export function adopt(x: unknown): boolean {
  const d = sanitize(x);
  if (JSON.stringify(d) === JSON.stringify(D)) return false;
  D = d;
  apply();
  emit("design");
  return true;
}

export function logo(size: number, id = D.logo): HTMLElement {
  const e = document.createElement("span");
  e.className = "logo";
  e.style.width = e.style.height = `${size}px`;
  if (id === "custom" && D.logoFile) {
    const i = document.createElement("img");
    i.src = mediaUrl(D.logoFile);
    i.alt = "";
    e.append(i);
  } else e.innerHTML = (LOGOS[id] ?? LOGOS.klinge!).svg;
  return e;
}

/** Zeichnet das Fenstersymbol in Akzentfarbe, sobald es vom eingebetteten Symbol abweicht. */
let lastIcon = "klinge|#c8ff2d|";
async function syncIcon(): Promise<void> {
  const key = `${D.logo}|${palette().accent}|${D.logo === "custom" ? D.logoFile : ""}`;
  if (key === lastIcon) return;
  lastIcon = key;
  if (key === "klinge|#c8ff2d|") return send("setIcon", { png: null });
  const n = 128, c = document.createElement("canvas"), x = c.getContext("2d");
  c.width = c.height = n;
  if (!x) return;
  const img = new Image();
  const custom = D.logo === "custom" && D.logoFile;
  if (custom) img.crossOrigin = "anonymous";
  img.src = custom ? mediaUrl(D.logoFile!) : `data:image/svg+xml,${encodeURIComponent((LOGOS[D.logo] ?? LOGOS.klinge!).svg.replace("<svg", '<svg width="128" height="128"').replaceAll("currentColor", palette().accent))}`;
  try {
    await img.decode();
    if (custom) {
      const s = Math.min(n / img.width, n / img.height);
      x.drawImage(img, (n - img.width * s) / 2, (n - img.height * s) / 2, img.width * s, img.height * s);
    } else {
      x.fillStyle = "#10141c";
      x.fill(new Path2D("M24 2h102v78l-22 46H2V24z"));
      x.drawImage(img, 20, 20, 88, 88);
    }
    if (key === lastIcon) send("setIcon", { png: c.toDataURL("image/png").split(",")[1] });
  } catch { /* Bild nicht lesbar: das bisherige Symbol bleibt stehen. */ }
}

let ctx: AudioContext | null = null;
const TONES: Record<string, [number, number, number][]> = {
  tabOpen: [[520, 0, 0.05], [780, 0.045, 0.07]], tabClose: [[620, 0, 0.05], [390, 0.045, 0.07]], click: [[900, 0, 0.025]],
  download: [[523, 0, 0.08], [659, 0.08, 0.08], [784, 0.16, 0.14]], notify: [[700, 0, 0.09], [700, 0.13, 0.09]],
};
export function play(name: string, force = false): void {
  if (!D.sounds.on && !force) return;
  const vol = D.sounds.volume / 100, f = D.sounds.files[name];
  if (f) {
    const a = new Audio(mediaUrl(f));
    a.volume = vol;
    void a.play().catch(() => undefined);
    return;
  }
  ctx ??= new AudioContext();
  for (const [hz, at, len] of TONES[name] ?? []) {
    const o = ctx.createOscillator(), g = ctx.createGain(), t = ctx.currentTime + at;
    o.type = "triangle";
    o.frequency.value = hz;
    g.gain.setValueAtTime(vol * 0.25, t);
    g.gain.exponentialRampToValueAtTime(0.0001, t + len);
    o.connect(g).connect(ctx.destination);
    o.start(t);
    o.stop(t + len);
  }
}
