// Verbindung zu Rust, gemeinsamer Zustand und kleine DOM-Helfer.
import type { Design } from "./design";

export interface Tab {
  id: number; url: string; title: string; pinned: boolean; muted: boolean; audio: boolean; loading: boolean;
  back: boolean; fwd: boolean; zoom: number; sleeping: boolean; loaded: boolean; dead: string | null;
}
export interface Tile { title: string; url: string; icon?: string | null }
export interface SideItem { id: string; kind: "panel" | "action"; name: string; url: string; icon?: string | null; hidden: boolean }
export interface Settings {
  startup: "session" | "start"; searchEngine: string; customSearch: string; onlineSuggest: boolean;
  savePasswords: boolean; autofill: boolean; suspend: boolean; suspendMinutes: number;
  ramTargetOn: boolean; ramTargetMb: number; ramUnload: boolean; downloadDir: string; askDownload: boolean;
  bookmarkBar: boolean; shortcuts: Record<string, string>; tiles: Tile[]; sidebar: SideItem[]; panelWidth: number;
  bootColor: string; design: Partial<Design> | null;
}
export interface Ext {
  id: string; name: string; version: string; description: string; enabled: boolean; icon: string | null;
  popup: string | null; options: string | null; permissions: string[]; warnings: string[]; unsupported: string | null; fromStore: boolean;
}
export interface WebApp { id: string; name: string; url: string; icon: string | null }
export interface Bookmark { id: number; url: string; title: string; folder: string; icon: string | null }
export interface Theme { id: string; name: string; design: unknown }
export interface Live { id: number; url: string; path: string; state: string; total: number; got: number; speed: number }
export interface Stored { id: number; url: string; path: string; size: number; state: string; ts: number; exists: boolean }

interface Boot {
  settings: Settings; themes: Theme[]; exts: Ext[]; private: boolean; version: string; runtime: string;
  dataDir: string; defaults: Record<string, string>;
}
declare global {
  interface Window { __BOOT__: Boot; chrome: { webview: { postMessage(m: unknown): void; addEventListener(t: "message", f: (e: MessageEvent) => void): void } } }
}

export const boot = window.__BOOT__;
export const S = {
  tabs: [] as Tab[], active: 0, closed: 0, maximized: false, fullscreen: false, panel: null as string | null,
  icons: {} as Record<string, string>, bookmarks: [] as Bookmark[], apps: [] as WebApp[], live: [] as Live[], stored: [] as Stored[],
  settings: boot.settings, themes: boot.themes, exts: boot.exts,
};
export const active = (): Tab | undefined => S.tabs.find((t) => t.id === S.active);
export const isInternal = (u: string) => u.startsWith("kryvox://");

export function send(cmd: string, data: Record<string, unknown> = {}): void {
  window.chrome.webview.postMessage({ cmd, ...data });
}
export const act = (name: string) => send("action", { name });
export function patch(p: Partial<Settings>): void {
  Object.assign(S.settings, p);
  send("settings", { patch: p });
}

type Handler = (d: any) => void;
const handlers = new Map<string, Handler[]>();
export function on(ev: string, f: Handler): void {
  handlers.set(ev, [...(handlers.get(ev) ?? []), f]);
}
export function emit(ev: string, d: unknown = null): void {
  for (const f of handlers.get(ev) ?? []) f(d);
}
window.chrome.webview.addEventListener("message", (e) => emit(e.data.ev, e.data));

type Child = Node | string | null | undefined | false | Child[];
type Props = Record<string, unknown>;
export function h<K extends keyof HTMLElementTagNameMap>(tag: K, props?: Props | null, ...kids: Child[]): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props ?? {})) {
    if (v === null || v === undefined || v === false) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v as EventListener);
    else if (k === "class") e.className = String(v);
    else if (k === "style") e.style.cssText = String(v);
    else if (k === "value" || k === "checked" || k === "disabled") (e as any)[k] = v;
    else e.setAttribute(k, v === true ? "" : String(v));
  }
  add(e, kids);
  return e;
}
export function add(e: Element, kids: Child[]): void {
  for (const c of kids) {
    if (Array.isArray(c)) add(e, c);
    else if (c !== null && c !== undefined && c !== false) e.append(c);
  }
}

const P: Record<string, string> = {
  back: "M14 5 7 12l7 7", forward: "m10 5 7 7-7 7", reload: "M19 5v5h-5M19 10a7.500 7.500 0 1 0 .5 4", stop: "m6 6 12 12M18 6 6 18",
  close: "m7 7 10 10M17 7 7 17", home: "M4 11 12 4l8 7M6 10v10h12V10M10 20v-6h4v6", star: "m12 3 2.700 5.800 6.300.7-4.700 4.200 1.300 6.300-5.600-3.200L6.400 20l1.300-6.300L3 9.500l6.300-.7z",
  puzzle: "M4 8h4V6a2 2 0 1 1 4 0v2h5v5h1a2 2 0 1 1 0 4h-1v3H4z", download: "M12 4v11M7 11l5 5 5-5M4 20h16", gauge: "M4 18a9 9 0 1 1 16 0M12 15l4-6",
  find: "M10.500 4a6.500 6.500 0 1 0 0 13 6.500 6.500 0 0 0 0-13M15.500 15.500 20 20", full: "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5",
  private: "M3 11h18M6 11l2-6h8l2 6M4 16.500a3 3 0 1 0 6 0 3 3 0 1 0-6 0M14 16.500a3 3 0 1 0 6 0 3 3 0 1 0-6 0M10 16h4",
  sound: "M4 9v6h4l5 4V5L8 9zM16.500 9a4 4 0 0 1 0 6", mute: "M4 9v6h4l5 4V5L8 9zM16 10l5 5M21 10l-5 5",
  design: "M4 20l1-5L16 4l4 4L9 19zM13 7l4 4", settings: "M4 7h9M17 7h3M4 17h3M11 17h9M13 4v6h4V4zM7 14v6h4v-6z", menu: "M4 6h16M4 12h16M4 18h16",
  plus: "M12 5v14M5 12h14", min: "M6 12h12", max: "M6 6h12v12H6z", restore: "M8 8V5h11v11h-3M5 8h11v11H5z",
  lock: "M6 11h12v9H6zM8.500 11V8a3.500 3.500 0 0 1 7 0v3", warn: "M12 4 2.500 20h19zM12 10v5M12 17v1", globe: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M3 12h18M12 3c3 3 3 15 0 18M12 3c-3 3-3 15 0 18",
  history: "M12 7v5l4 2M4 12a8 8 0 1 0 2.500-5.800L4 8.500M4 4v4.500h4.500", trash: "M5 7h14M9 7V4h6v3M7 7l1 13h8l1-13", folder: "M3 6h7l2 3h9v10H3z",
  external: "M13 4h7v7M20 4l-9 9M9 5H4v15h15v-5", moon: "M19 14A8 8 0 1 1 10 5a6.500 6.500 0 0 0 9 9z", pin: "M9 4h6l-1 6 3 3H7l3-3zM12 13v7", copy: "M8 8h12v12H8zM16 8V4H4v12h4",
  up: "m6 14 6-6 6 6", down: "m6 10 6 6 6-6", drag: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01", keyboard: "M3 6h18v12H3zM7 10h.01M11 10h.01M15 10h.01M8 14h8",
  chat: "M4 5h16v11H11l-5 4v-4H4z", phone: "M5 20l1.300-4A8 8 0 1 1 9 18.700zM9.500 9.500c0 3 2 5 5 5", video: "M4 5h16v10l-4 4h-4l-2 2v-2H4zM10 9v4M15 9v4", music: "M9 18V6l10-2v12M9 18a2.500 2.500 0 1 1-2.500-2.500H9M19 16a2.500 2.500 0 1 1-2.500-2.500H19",
  info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18M12 11v6M12 7v1", play: "M7 5v14l12-7z", pause: "M8 5v14M16 5v14", check: "m5 12 5 5L19 7", key: "M14 4a5.500 5.500 0 1 0 0 11 5.500 5.500 0 0 0 0-11M10 13l-7 7v1h4v-3h3", code: "m8 7-5 5 5 5M16 7l5 5-5 5",
  share: "M12 15V4M8 7.500 12 3.500l4 4M7 11H5v10h14V11h-2", apps: "M4 4h6.500v6.500H4zM13.500 4H20v6.500h-6.500zM4 13.500h6.500V20H4zM16.750 13.500v6.500M13.500 16.750H20",
  bookmarks: "M6 4h12v16l-6-4-6 4z", undo: "M9 6 4 11l5 5M4 11h10a5 5 0 0 1 0 9h-3", print: "M7 9V4h10v5M7 17H4V9h16v8h-3M7 14h10v6H7z",
};
export function icon(name: string, size = 18): SVGSVGElement {
  const s = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  s.setAttribute("viewBox", "0 0 24 24");
  s.setAttribute("width", String(size));
  s.setAttribute("height", String(size));
  s.setAttribute("class", "ico");
  s.setAttribute("aria-hidden", "true");
  const p = document.createElementNS("http://www.w3.org/2000/svg", "path");
  p.setAttribute("d", P[name] ?? P.globe!);
  s.append(p);
  return s;
}

/** Quadratischer Symbolknopf mit Beschriftung für Tooltip und Vorleseprogramme. */
export function ib(name: string, label: string, onclick: (e: MouseEvent) => void, extra: Props = {}): HTMLButtonElement {
  return h("button", { type: "button", class: "ib", title: label, "aria-label": label, onclick, ...extra }, icon(name));
}
export function favicon(src: string | null | undefined, title: string, size = 16): HTMLElement {
  if (src && src.startsWith("data:image/")) return h("img", { class: "fav", src, alt: "", width: size, height: size, draggable: "false" });
  const c = (title.replace(/^https?:\/\/(www\.)?/, "").trim()[0] ?? "•").toUpperCase();
  return h("span", { class: "fav letter", style: `width:${size}px;height:${size}px;font-size:${Math.round(size * 0.62)}px`, "aria-hidden": "true" }, c);
}

const KEYS: Record<string, string> = {
  Ctrl: "Strg", Shift: "Umschalt", Plus: "+", Minus: "−", Comma: ",", Period: ".", Hash: "#", Left: "←", Right: "→", Up: "↑", Down: "↓",
  Home: "Pos1", End: "Ende", Delete: "Entf", Insert: "Einfg", PageUp: "Bild↑", PageDown: "Bild↓", Space: "Leertaste", Backspace: "Rücktaste",
};
export const keyText = (c: string) => c.split("+").map((k) => KEYS[k] ?? k).join(" + ");
export const tip = (label: string, action: string) => {
  const k = S.settings.shortcuts[action];
  return k ? `${label} (${keyText(k)})` : label;
};

const nf = new Intl.NumberFormat("de-DE", { maximumFractionDigits: 1 });
export function bytes(n: number): string {
  const u = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (n >= 1000 && i < u.length - 1) { n /= 1024; i++; }
  return `${i > 2 || n < 10 ? nf.format(n) : Math.round(n)} ${u[i]}`;
}
export const pct = (n: number) => `${n < 10 ? nf.format(n) : Math.round(n)} %`;
export const hostOf = (u: string) => { try { const x = new URL(u); return x.host || u; } catch { return u; } };
export const fileName = (p: string) => p.split(/[\\/]/).pop() ?? p;
