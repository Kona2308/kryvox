// Rahmen des Browsers: Tabs, Werkzeugleiste, Adressleiste, Seitenleiste, Panels, Suche.
import { S, act, active, add, bytes, favicon, h, hostOf, ib, icon, isInternal, on, patch, send, tip, type Ext, type SideItem, type Tab } from "./core";
import { D, change, logo, play, TOOLS } from "./design";
import { closeFloats, confirm, dragging, float, form, isPrivate, layer, menu, modal, sortable, sync, toast, watch } from "./overlay";
import { controlPanel } from "./control";
import { glide } from "./motion";

const app = document.getElementById("app")!;
const titlebar = h("header", { id: "titlebar" }), toolbar = h("div", { id: "toolbar" }), bookbar = h("nav", { id: "bookbar", "aria-label": "Lesezeichenleiste" });
const side = h("nav", { id: "side", "aria-label": "Seitenleiste" }), panel = h("section", { id: "panel", "aria-label": "Web-Panel" });
const tabs = h("div", { id: "tabs", role: "tablist", "aria-label": "Tabs" });
const tabwrap = h("div", { id: "tabwrap" }, tabs, ib("plus", tip("Neuer Tab", "newTab"), () => act("newTab"), { id: "newtab" }));
export const content = h("main", { id: "content" });
const page = h("div", { id: "page" });
content.append(page);
export { page };

export const PAGES: Record<string, [string, string]> = {
  start: ["Startseite", "home"], settings: ["Einstellungen", "settings"], design: ["Design", "design"], bookmarks: ["Lesezeichen", "bookmarks"],
  history: ["Verlauf", "history"], downloads: ["Downloads", "download"], extensions: ["Erweiterungen", "puzzle"], apps: ["Desktop-Apps", "apps"], about: ["Über Kryvox", "info"],
};
export const pageOf = (u: string) => (isInternal(u) ? u.slice(9) : "");
export const titleOf = (t: Tab) => (isInternal(t.url) ? (PAGES[pageOf(t.url)]?.[0] ?? "Kryvox") : t.title || hostOf(t.url) || "Neuer Tab");
export const ACTION_NAMES: Record<string, string> = {
  newTab: "Neuer Tab", closeTab: "Tab schließen", reopenTab: "Geschlossenen Tab öffnen", duplicateTab: "Tab duplizieren", muteTab: "Tab stummschalten",
  nextTab: "Nächster Tab", prevTab: "Vorheriger Tab", tab1: "Tab 1", tab2: "Tab 2", tab3: "Tab 3", tab4: "Tab 4", tab5: "Tab 5", tab6: "Tab 6", tab7: "Tab 7", tab8: "Tab 8",
  lastTab: "Letzter Tab", focusAddress: "Adressleiste", back: "Zurück", forward: "Vor", reload: "Neu laden", hardReload: "Neu laden ohne Cache", home: "Startseite",
  find: "Auf Seite suchen", zoomIn: "Vergrößern", zoomOut: "Verkleinern", zoomReset: "Zoom zurücksetzen", fullscreen: "Vollbild", print: "Drucken",
  bookmarkPage: "Lesezeichen setzen", bookmarks: "Lesezeichen", history: "Verlauf", downloads: "Downloads", extensions: "Erweiterungen", settings: "Einstellungen",
  design: "Design", controlPanel: "Control-Panel", toggleSidebar: "Seitenleiste ein/aus", clearData: "Browserdaten löschen", privateWindow: "Privates Fenster", devtools: "Entwicklertools",
};

// ---- Tabs ----
const els = new Map<number, HTMLElement>();
function tabEl(t: Tab): HTMLElement {
  const e = h("div", { class: "tab", role: "tab", tabindex: "0" });
  e.dataset.id = String(t.id);
  e.addEventListener("pointerdown", (x) => { if (x.button === 0 && !(x.target as Element).closest("[data-nodrag]")) { closeFloats(); if (S.active !== t.id) send("activate", { id: t.id }); } });
  e.addEventListener("keydown", (x) => { if (x.key === "Enter" || x.key === " ") { x.preventDefault(); send("activate", { id: t.id }); } if (x.key === "Delete") send("closeTab", { id: t.id }); });
  e.addEventListener("auxclick", (x) => { if (x.button === 1) { x.preventDefault(); send("closeTab", { id: t.id }); } });
  e.addEventListener("mousedown", (x) => { if (x.button === 1) x.preventDefault(); });
  e.addEventListener("contextmenu", (x) => { x.preventDefault(); tabMenu(t.id, x); });
  return e;
}
function tabMenu(id: number, e: MouseEvent): void {
  const t = S.tabs.find((x) => x.id === id);
  if (!t) return;
  menu({ x: e.clientX, y: e.clientY }, [
    { label: "Neu laden", icon: "reload", run: () => send("reloadTab", { id }), off: isInternal(t.url) },
    { label: "Duplizieren", icon: "copy", run: () => send("duplicateTab", { id }) },
    { label: t.pinned ? "Lösen" : "Anheften", icon: "pin", run: () => send("pinTab", { id, on: !t.pinned }) },
    { label: t.muted ? "Ton einschalten" : "Stummschalten", icon: t.muted ? "sound" : "mute", run: () => send("muteTab", { id, on: !t.muted }), off: isInternal(t.url) },
    { label: "Schlafen legen", icon: "moon", run: () => send("sleepTab", { id }), off: id === S.active || !t.loaded || t.sleeping || isInternal(t.url) },
    null,
    { label: "Tab schließen", icon: "close", run: () => send("closeTab", { id }) },
    { label: "Andere schließen", run: () => send("closeOthers", { id }), off: S.tabs.length < 2 },
    { label: D.tabPos === "side" ? "Tabs darunter schließen" : "Tabs rechts schließen", run: () => send("closeRight", { id }), off: S.tabs[S.tabs.length - 1]?.id === id },
    { label: "Geschlossenen Tab öffnen", icon: "undo", run: () => act("reopenTab"), off: !S.closed },
  ]);
}
export function renderTabs(): void {
  if (dragging) return;
  const seen = new Set<number>();
  S.tabs.forEach((t, i) => {
    seen.add(t.id);
    let e = els.get(t.id);
    if (!e) { e = tabEl(t); els.set(t.id, e); }
    const title = titleOf(t), key = JSON.stringify([title, t.pinned, t.muted, t.audio, t.loading, t.sleeping, t.loaded, t.dead, t.url.slice(0, 9), S.icons[t.id]?.length, S.icons[t.id]?.slice(-24)]);
    if (e.dataset.key !== key) {
      e.dataset.key = key;
      e.className = `tab${t.pinned ? " pinned" : ""}${t.sleeping || !t.loaded ? " idle" : ""}`;
      e.title = `${title}${t.sleeping ? "\nSchläft" : !t.loaded ? "\nNoch nicht geladen" : ""}`;
      const ic = t.loading && t.loaded ? h("span", { class: "spin", "aria-label": "Lädt" }) : isInternal(t.url) ? icon(PAGES[pageOf(t.url)]?.[1] ?? "home", 16) : t.dead ? icon("warn", 16) : favicon(S.icons[t.id], title);
      e.replaceChildren(ic, h("span", { class: "t" }, title));
      if (t.sleeping) e.append(icon("moon", 13));
      if (t.audio || t.muted) e.append(h("button", { type: "button", class: "mini", "data-nodrag": true, "aria-label": t.muted ? "Ton einschalten" : "Stummschalten", title: t.muted ? "Ton einschalten" : "Stummschalten", onclick: () => send("muteTab", { id: t.id, on: !t.muted }) }, icon(t.muted ? "mute" : "sound", 14)));
      if (!t.pinned) e.append(h("button", { type: "button", class: "mini x", "data-nodrag": true, tabindex: "-1", "aria-label": "Tab schließen", title: tip("Tab schließen", "closeTab"), onclick: () => send("closeTab", { id: t.id }) }, icon("close", 14)));
    }
    e.setAttribute("aria-selected", String(t.id === S.active));
    if (tabs.children[i] !== e) tabs.insertBefore(e, tabs.children[i] ?? null);
  });
  for (const [id, e] of els) if (!seen.has(id)) { e.remove(); els.delete(id); }
  const cur = els.get(S.active);
  cur?.scrollIntoView({ block: "nearest", inline: "nearest" });
  if (cur && tabs.dataset.cur !== String(S.active)) glide(tabs, cur);
  tabs.dataset.cur = String(S.active);
}
sortable(tabs, ".tab", (e, index) => { send("moveTab", { id: Number(e.dataset.id), index }); });
tabs.addEventListener("wheel", (e) => { if (D.tabPos === "top" && !e.shiftKey) tabs.scrollLeft += e.deltaY; }, { passive: true });
tabwrap.addEventListener("dblclick", (e) => { if (e.target === tabwrap) act("newTab"); });

// ---- Adressleiste ----
const input = h("input", { id: "address", type: "text", spellcheck: "false", autocomplete: "off", "aria-label": "Adresse oder Suche", placeholder: "Suchen oder Adresse eingeben", role: "combobox", "aria-expanded": "false", "aria-controls": "sug" });
const lock = h("span", { id: "lock" });
const store = h("button", { type: "button", id: "store", class: "btn main", hidden: true, onclick: () => { const id = storeId(); if (id) { store.disabled = true; send("extStore", { id }); } } });
const omni = h("div", { id: "omni" }, lock, input, store);
export const storeId = (): string | null => active()?.url.match(/^https:\/\/(?:chromewebstore\.google\.com|chrome\.google\.com\/webstore)\/detail\/(?:[^/]+\/)?([a-p]{32})(?:[/?#]|$)/)?.[1] ?? null;
interface Sug { url: string; title: string; kind: string }
let sug: Sug[] = [], sel = -1, seq = 0, typed = "", sugEl: HTMLElement | null = null, web: string[] = [], local: Sug[] = [];
function closeSug(): void { sugEl?.remove(); sugEl = null; sel = -1; input.setAttribute("aria-expanded", "false"); input.removeAttribute("aria-activedescendant"); }
function drawSug(): void {
  const q = typed.trim();
  if (!q || document.activeElement !== input) return closeSug();
  const low = q.toLowerCase();
  const open = S.tabs.filter((t) => t.id !== S.active && !isInternal(t.url) && (t.title.toLowerCase().includes(low) || t.url.toLowerCase().includes(low))).slice(0, 2).map((t) => ({ url: String(t.id), title: t.title || t.url, kind: "tab" }));
  sug = [{ url: q, title: q, kind: "search" }, ...open, ...local, ...web.filter((w) => w.toLowerCase() !== low).slice(0, 5).map((w) => ({ url: w, title: w, kind: "web" }))].slice(0, 10);
  if (!sugEl) { sugEl = h("div", { id: "sug", class: "float", role: "listbox" }); layer.append(sugEl); }
  const r = omni.getBoundingClientRect();
  sugEl.style.cssText = `left:${r.left}px;top:${r.bottom + 5}px;width:${r.width}px`;
  const ic: Record<string, string> = { search: "find", tab: "copy", bookmark: "bookmarks", history: "history", web: "find" };
  sugEl.replaceChildren(...sug.map((s, i) => h("div", { id: `s${i}`, role: "option", "aria-selected": String(i === sel), onpointerdown: (e: Event) => { e.preventDefault(); goSug(s); } }, icon(ic[s.kind]!, 16),
    h("span", { class: "t" }, s.title || s.url), h("span", { class: "u" }, s.kind === "tab" ? "Zu Tab wechseln" : s.kind === "search" ? "Öffnen oder suchen" : s.kind === "web" ? "Suchen" : s.url.replace(/^https?:\/\/(www\.)?/, "")))));
  input.setAttribute("aria-expanded", "true");
}
function goSug(s: Sug, newTab = false): void {
  closeSug();
  if (s.kind === "tab") send("activate", { id: Number(s.url) });
  else send("navigate", { input: s.url, newTab });
  input.blur();
  send("focusPage");
}
input.addEventListener("input", () => { typed = input.value; sel = -1; web = []; if (!typed.trim()) { local = []; return closeSug(); } send("suggest", { q: typed.trim(), seq: ++seq }); drawSug(); });
on("suggest", (d) => { if (d.seq !== seq) return; if (d.items) local = d.items; if (Array.isArray(d.web)) web = d.web.filter((x: unknown) => typeof x === "string"); drawSug(); });
input.addEventListener("keydown", (e) => {
  if ((e.key === "ArrowDown" || e.key === "ArrowUp") && sugEl) {
    e.preventDefault();
    sel = (sel + (e.key === "ArrowDown" ? 1 : -1) + sug.length + (sel < 0 && e.key === "ArrowUp" ? 1 : 0)) % sug.length;
    const s = sug[sel]!;
    input.value = s.kind === "tab" ? s.title : s.url;
    drawSug();
    input.setAttribute("aria-activedescendant", `s${sel}`);
  } else if (e.key === "Enter") {
    e.preventDefault();
    if (sel >= 0) goSug(sug[sel]!, e.altKey); else if (input.value.trim()) goSug({ url: input.value, title: "", kind: "search" }, e.altKey);
  } else if (e.key === "Escape") { closeSug(); input.value = shown(); input.select(); }
});
input.addEventListener("focus", () => { input.value = shown(); setTimeout(() => input.select(), 0); });
input.addEventListener("blur", () => { closeSug(); typed = ""; drawAddress(); });
const shown = () => { const u = active()?.url ?? ""; return u === "kryvox://start" ? "" : u; };
function drawAddress(): void {
  const t = active();
  if (!t) return;
  const secure = /^(https|kryvox|chrome-extension):/.test(t.url);
  lock.replaceChildren(icon(isInternal(t.url) ? "find" : secure ? "lock" : "warn", 15));
  lock.title = isInternal(t.url) ? "" : secure ? "Verschlüsselte Verbindung" : "Verbindung nicht verschlüsselt";
  lock.className = secure ? "" : "bad";
  if (document.activeElement !== input) input.value = shown();
  const id = storeId(), have = id && S.exts.some((x) => x.id === id);
  store.hidden = !id;
  if (id) { store.textContent = have ? "Installiert" : "Zu Kryvox hinzufügen"; if (have) store.disabled = true; else if (store.dataset.id !== id) store.disabled = false; store.dataset.id = id; }
}
export const storeReady = () => { store.disabled = false; drawAddress(); };

// ---- Werkzeugleiste ----
function star(): HTMLElement {
  const t = active(), has = t && S.bookmarks.find((b) => b.url === t.url);
  return ib("star", tip(has ? "Lesezeichen bearbeiten" : "Lesezeichen setzen", "bookmarkPage"), () => void bookmark(), { class: has ? "ib on" : "ib", disabled: !t || isInternal(t.url) });
}
export async function bookmark(): Promise<void> {
  const t = active();
  if (!t || isInternal(t.url)) return;
  const b = S.bookmarks.find((x) => x.url === t.url);
  if (!b) { send("addBookmark", { url: t.url, title: titleOf(t), folder: "" }); toast("Lesezeichen gesetzt."); return; }
  const r = await modal<Record<string, string>>("Lesezeichen", (done) => {
    const a = h("input", { type: "text", value: b.title }), f = h("input", { type: "text", value: b.folder, list: "folders" });
    return [h("label", { class: "field" }, h("span", null, "Name"), a), h("label", { class: "field" }, h("span", null, "Ordner (leer: ohne Ordner)"), f), folderList(),
      h("div", { class: "row end" }, h("button", { type: "button", class: "btn danger", onclick: () => done({ del: "1" }) }, "Entfernen"), h("button", { type: "button", class: "btn main", onclick: () => done({ title: a.value.trim(), folder: f.value.trim() }) }, "Speichern"))];
  });
  if (r?.del) send("deleteBookmark", { id: b.id });
  else if (r) send("editBookmark", { id: b.id, url: b.url, title: r.title || b.title, folder: r.folder ?? "" });
}
export const folderList = () => h("datalist", { id: "folders" }, [...new Set(S.bookmarks.map((b) => b.folder).filter(Boolean))].map((f) => h("option", { value: f })));

function extButton(x: Ext): HTMLElement {
  const b = h("button", { type: "button", class: "ib ext", title: x.name, "aria-label": x.name, onclick: () => openExt(x, b), oncontextmenu: (e: MouseEvent) => { e.preventDefault(); extMenu(x, e, b); } },
    x.icon ? h("img", { src: x.icon, width: 18, height: 18, alt: "", draggable: "false" }) : icon("puzzle"));
  return b;
}
function openExt(x: Ext, b: HTMLElement): void {
  const r = b.getBoundingClientRect(), k = devicePixelRatio;
  send("extPopup", { id: x.id, x: Math.round(Math.max(r.right, 200) * k), y: Math.round((r.bottom + 6) * k) });
}
function extMenu(x: Ext, e: MouseEvent, b: HTMLElement): void {
  menu({ x: e.clientX, y: e.clientY }, [
    { label: x.name, off: true },
    { label: "Pop-up öffnen", icon: "external", run: () => openExt(x, b), off: !x.popup },
    { label: "Optionen", icon: "settings", run: () => send("extOptions", { id: x.id }), off: !x.options },
    { label: "Erweiterungen verwalten", icon: "puzzle", run: () => act("extensions") },
    null,
    { label: "Ausschalten", run: () => send("extEnable", { id: x.id, on: false }) },
    { label: "Entfernen", icon: "trash", danger: true, run: () => void removeExt(x) },
  ]);
}
export async function removeExt(x: Ext): Promise<void> {
  if (await confirm(`„${x.name}“ entfernen?`, "Die Erweiterung und ihre gespeicherten Daten werden gelöscht.", "Entfernen", true)) send("extRemove", { id: x.id });
}
function tool(id: string): HTMLElement | null {
  const t = active(), inner = !t || isInternal(t.url), name = TOOLS[id] ?? id;
  switch (id) {
    case "back": case "forward": return ib(id, tip(name, id), () => act(id), { disabled: !(id === "back" ? t?.back : t?.fwd) });
    case "reload": return t?.loading && t.loaded ? ib("stop", "Laden abbrechen", () => send("stop")) : ib("reload", tip(name, "reload"), () => act("reload"), { disabled: inner });
    case "home": return ib("home", tip(name, "home"), () => act("home"));
    case "address": return omni;
    case "bookmark": return star();
    case "share": return ib("share", name, (e) => shareMenu(e.currentTarget as Element), { disabled: inner });
    case "extensions": {
      if (isPrivate()) return null;
      const on = S.exts.filter((x) => x.enabled);
      return h("div", { class: "exts" }, on.slice(0, 6).map(extButton), ib("puzzle", tip("Erweiterungen", "extensions"), (e) => {
        if (on.length <= 6) return act("extensions");
        menu(e.currentTarget as Element, [...on.slice(6).map((x) => ({ label: x.name, run: () => openExt(x, document.querySelector(".exts")!) })), null, { label: "Erweiterungen verwalten", icon: "puzzle", run: () => act("extensions") }]);
      }));
    }
    case "downloads": {
      const run = S.live.filter((d) => d.state === "läuft"), total = run.reduce((a, d) => a + d.total, 0), got = run.reduce((a, d) => a + d.got, 0);
      const b = ib("download", tip(name, "downloads"), () => downloadsPop(b), { id: "dl" });
      if (run.length) { b.classList.add("on"); b.append(h("i", { class: "prog", style: `width:${total > 0 ? Math.round((got / total) * 100) : 100}%` })); }
      return b;
    }
    case "control": return ib("gauge", tip(name, "controlPanel"), (e) => controlPanel(e.currentTarget as Element), { id: "ctl" });
    case "find": return ib("find", tip(name, "find"), () => findBar(), { disabled: inner });
    case "zoom": { const z = Math.round((t?.zoom ?? 1) * 100); return h("div", { class: "zoom" }, ib("min", tip("Verkleinern", "zoomOut"), () => act("zoomOut"), { disabled: inner }), h("button", { type: "button", class: "ztext", title: "Zoom zurücksetzen", disabled: inner, onclick: () => act("zoomReset") }, `${z} %`), ib("plus", tip("Vergrößern", "zoomIn"), () => act("zoomIn"), { disabled: inner })); }
    case "mute": return ib(t?.muted ? "mute" : "sound", tip(t?.muted ? "Ton einschalten" : name, "muteTab"), () => act("muteTab"), { disabled: inner });
    case "fullscreen": return ib("full", tip(name, "fullscreen"), () => act("fullscreen"));
    case "private": return ib("private", tip(name, "privateWindow"), () => act("privateWindow"));
    case "design": return ib("design", tip(name, "design"), () => act("design"));
    case "menu": return ib("menu", "Menü", (e) => mainMenu(e.currentTarget as Element));
    default: return null;
  }
}
function shareMenu(at: Element): void {
  const t = active();
  if (!t || isInternal(t.url)) return;
  const at0 = (u: string) => u.split(/[?#]/)[0], app = S.apps.find((x) => at0(x.url) === at0(t.url));
  menu(at, [
    { label: "Link kopieren", icon: "copy", run: () => void navigator.clipboard.writeText(t.url).then(() => toast("Link kopiert."), () => toast("Der Link konnte nicht kopiert werden.")) },
    { label: "Mit Windows teilen", icon: "share", run: () => send("share") },
    null,
    app ? { label: "Als App öffnen", icon: "external", run: () => send("appOpen", { id: app.id }) } : { label: "Als Desktop-App speichern", icon: "apps", off: isPrivate() || !/^https?:/.test(t.url), run: () => send("appInfo") },
    { label: "Als Panel in die Seitenleiste", icon: "plus", run: () => void addPanel() },
  ]);
}
on("appInfo", async (d) => {
  const r = await modal<{ name: string; url: string; desktop: boolean; start: boolean }>("Als Desktop-App speichern", (done) => {
    const n = h("input", { type: "text", value: d.name, maxlength: 60 }), u = h("input", { type: "text", value: d.url, spellcheck: "false" });
    const c = [["Verknüpfung auf dem Desktop"], ["Eintrag im Startmenü"]].map(([l]) => ({ l: l!, e: h("input", { type: "checkbox", checked: true }) }));
    const ok = () => {
      if (!n.value.trim()) { n.focus(); return; }
      if (!/^https?:\/\//i.test(u.value.trim()) || !URL.canParse(u.value.trim())) { toast("Die Adresse muss mit https:// beginnen."); u.focus(); return; }
      done({ name: n.value.trim(), url: new URL(u.value.trim()).href, desktop: c[0]!.e.checked, start: c[1]!.e.checked });
    };
    return [h("form", { onsubmit: (e: Event) => { e.preventDefault(); ok(); } },
      h("div", { class: "exthead" }, h("img", { src: d.icon, width: 56, height: 56, alt: "" }), h("p", { class: "muted" }, "Öffnet sich in einem eigenen Fenster ohne Adressleiste. Deine Anmeldung bleibt erhalten.")),
      h("label", { class: "field" }, h("span", null, "Name"), n), h("label", { class: "field" }, h("span", null, "Startadresse"), u), h("div", { class: "checks" }, c.map((x) => h("label", null, x.e, x.l))),
      h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => done(null) }, "Abbrechen"), h("button", { type: "submit", class: "btn main" }, "App speichern")))];
  });
  if (r) send("appSave", r);
});
function mainMenu(at: Element): void {
  const k = (a: string) => tip("", a).replace(/^ \((.*)\)$/, "$1"), it = (a: string, ic?: string) => ({ label: ACTION_NAMES[a]!, icon: ic, hint: k(a), run: () => act(a) });
  const web = !isInternal(active()?.url ?? "kryvox://");
  menu(at, [it("newTab", "plus"), it("privateWindow", "private"), { ...it("reopenTab", "undo"), off: !S.closed }, null,
    it("bookmarks", "bookmarks"), it("history", "history"), it("downloads", "download"), it("extensions", "puzzle"), { label: "Desktop-Apps", icon: "apps", run: () => act("apps") }, null,
    { ...it("find", "find"), off: !web, run: () => findBar() }, { ...it("zoomIn", "plus"), off: !web }, { ...it("zoomOut", "min"), off: !web }, { ...it("print", "print"), off: !web }, it("fullscreen", "full"), { ...it("devtools", "code"), off: !web }, null,
    it("clearData", "trash"), it("design", "design"), it("settings", "settings"), { label: "Über Kryvox", icon: "info", run: () => act("about") }]);
}
/** Benachbarte Knöpfe teilen sich eine Glasfläche; die Adressleiste ist ihre eigene. */
function grouped(items: HTMLElement[]): HTMLElement[] {
  const out: HTMLElement[] = [];
  let g: HTMLElement | null = null;
  for (const e of items) {
    if (e === omni) { g = null; out.push(e); continue; }
    if (!g) out.push((g = h("div", { class: "grp" })));
    g.append(e);
  }
  return out;
}
let toolKey = "";
export function renderToolbar(force = false): void {
  const t = active(), run = S.live.map((d) => [d.state, d.total > 0 ? Math.round((d.got / d.total) * 100) : 0]);
  const key = JSON.stringify([D.toolbar, D.tabPos, D.material === "solid", t && [t.back, t.fwd, t.loading, t.loaded, t.zoom, t.muted, isInternal(t.url), S.bookmarks.some((b) => b.url === t.url)], run, S.exts.map((x) => [x.id, x.enabled, x.icon?.length]), S.settings.shortcuts, S.maximized]);
  if (force || key !== toolKey) {
    toolKey = key;
    // Fokus erhalten: Das Adressfeld bleibt dasselbe Element.
    const f = document.activeElement === input, a = input.selectionStart, b = input.selectionEnd, open = document.activeElement?.closest("#toolbar button")?.getAttribute("aria-label");
    const items = D.toolbar.filter((x) => x.on).map((x) => tool(x.id)).filter((x): x is HTMLElement => !!x);
    toolbar.replaceChildren();
    if (D.tabPos === "side") toolbar.append(brand());
    add(toolbar, D.material === "solid" ? items : grouped(items));
    if (D.tabPos === "side") toolbar.append(controls());
    if (f) { input.focus(); input.setSelectionRange(a, b); }
    else if (open) toolbar.querySelector<HTMLElement>(`[aria-label="${CSS.escape(open)}"]`)?.focus();
  }
  drawAddress();
}
function downloadsPop(at: Element): void {
  const box = h("div", { class: "pop dl" });
  const draw = () => {
    box.replaceChildren(h("h3", null, "Downloads"),
      ...S.live.map((d) => h("div", { class: "dlrow" }, icon("download", 16), h("div", { class: "grow" }, h("div", { class: "t" }, d.path.split("\\").pop() ?? ""), h("div", { class: "u" }, `${bytes(d.got)}${d.total > 0 ? ` von ${bytes(d.total)}` : ""} · ${d.state}${d.state === "läuft" && d.speed > 0 ? ` · ${bytes(d.speed)}/s` : ""}`), h("i", { class: "bar", style: `--v:${d.total > 0 ? (d.got / d.total) * 100 : 0}%` })),
        d.state === "läuft" ? ib("pause", "Pausieren", () => send("downloadOp", { id: d.id, op: "pause" })) : ib("play", "Fortsetzen", () => send("downloadOp", { id: d.id, op: "resume" })), ib("close", "Abbrechen", () => send("downloadOp", { id: d.id, op: "cancel" })))),
      ...S.stored.slice(0, 5).map((d) => h("div", { class: "dlrow" }, icon(d.state === "fertig" ? "check" : "warn", 16), h("button", { type: "button", class: "grow link", disabled: !d.exists || d.state !== "fertig", onclick: () => send("storedDownloadOp", { id: d.id, op: "open" }) }, h("div", { class: "t" }, d.path.split("\\").pop() ?? ""), h("div", { class: "u" }, `${bytes(d.size)} · ${d.exists || d.state !== "fertig" ? d.state : "gelöscht"}`)),
        ib("folder", "Im Ordner zeigen", () => send("storedDownloadOp", { id: d.id, op: "show" }), { disabled: !d.exists }))),
      !S.live.length && !S.stored.length ? h("p", { class: "muted" }, "Hier erscheinen deine Downloads.") : "",
      h("button", { type: "button", class: "btn wide", onclick: () => { f?.close(); act("downloads"); } }, "Alle Downloads anzeigen"));
  };
  draw();
  drawDl = draw;
  const f = float(box, at, { onclose: () => { drawDl = null; } });
}
let drawDl: (() => void) | null = null;
on("downloads", (d) => { S.live = d.live; S.stored = d.stored; renderToolbar(); drawDl?.(); });
on("downloadStarted", () => { const b = document.getElementById("dl"); if (b && !drawDl) downloadsPop(b); });

// ---- Fensterrahmen ----
const brand = () => h("button", { type: "button", id: "brand", title: "Über Kryvox", "aria-label": "Über Kryvox", onclick: () => act("about") }, logo(20), isPrivate() ? h("span", { class: "priv" }, "Privat") : null);
const controls = () => h("div", { id: "controls" }, h("button", { type: "button", "aria-label": "Minimieren", title: "Minimieren", onclick: () => send("window", { op: "min" }) }, icon("min", 16)),
  h("button", { type: "button", "aria-label": S.maximized ? "Verkleinern" : "Maximieren", title: S.maximized ? "Verkleinern" : "Maximieren", onclick: () => send("window", { op: "max" }) }, icon(S.maximized ? "restore" : "max", 16)),
  h("button", { type: "button", class: "x", "aria-label": "Schließen", title: "Schließen", onclick: () => send("window", { op: "close" }) }, icon("close", 16)));

function renderBookbar(): void {
  bookbar.hidden = !S.settings.bookmarkBar;
  if (bookbar.hidden) return;
  const go = (url: string) => (e: MouseEvent) => (e.ctrlKey || e.button === 1 ? send("newTab", { url, background: true }) : send("navigate", { input: url }));
  const folders = [...new Set(S.bookmarks.map((b) => b.folder).filter(Boolean))];
  bookbar.replaceChildren(...S.bookmarks.filter((b) => !b.folder).slice(0, 40).map((b) => h("button", { type: "button", title: b.url, onclick: go(b.url), onauxclick: go(b.url) }, favicon(b.icon, b.title || b.url), h("span", { class: "t" }, b.title || hostOf(b.url)))),
    ...folders.map((f) => h("button", { type: "button", onclick: (e: MouseEvent) => menu(e.currentTarget as Element, S.bookmarks.filter((b) => b.folder === f).slice(0, 30).map((b) => ({ label: b.title || hostOf(b.url), run: () => send("navigate", { input: b.url }) }))) }, icon("folder", 16), h("span", { class: "t" }, f))));
  if (!S.bookmarks.length) bookbar.append(h("span", { class: "muted" }, "Setze Lesezeichen mit dem Stern in der Werkzeugleiste."));
}

// ---- Seitenleiste und Panels ----
const SIDE_ICONS: Record<string, string> = { control: "gauge", discord: "chat", whatsapp: "phone", twitch: "video", spotify: "music", bookmarks: "bookmarks", history: "history", downloads: "download", extensions: "puzzle", design: "design", settings: "settings" };
let sideKey = "";
export function renderSide(): void {
  if (dragging) return;
  const key = JSON.stringify([S.settings.sidebar, S.panel, D.sidebar, active()?.url]);
  if (key === sideKey) return;
  sideKey = key;
  const cur = pageOf(active()?.url ?? "");
  side.replaceChildren(...S.settings.sidebar.filter((s) => !s.hidden).map((s) => {
    const on = s.kind === "panel" ? S.panel === s.id : cur === s.id;
    const b = h("button", { type: "button", class: `ib side${on ? " on" : ""}`, title: s.name, "aria-label": s.name, "data-id": s.id, "aria-pressed": String(on), onclick: (e: MouseEvent) => (s.kind === "panel" ? send("panel", { id: s.id }) : s.id === "control" ? controlPanel(e.currentTarget as Element, true) : act(s.id)), oncontextmenu: (e: MouseEvent) => { e.preventDefault(); sideMenu(s, e); } },
      SIDE_ICONS[s.id] ? icon(SIDE_ICONS[s.id]!, 20) : favicon(s.icon, s.name, 20));
    return b;
  }), h("button", { type: "button", class: "ib side addp", title: "Webseite als Panel hinzufügen", "aria-label": "Webseite als Panel hinzufügen", onclick: () => void addPanel() }, icon("plus", 18)));
  glide(side, side.querySelector(".on"));
  renderPanel();
}
function sideMenu(s: SideItem, e: MouseEvent): void {
  const upd = (f: (l: SideItem[]) => SideItem[]) => { patch({ sidebar: f(structuredClone(S.settings.sidebar)) }); renderSide(); };
  menu({ x: e.clientX, y: e.clientY }, [
    ...(s.kind === "panel" ? [{ label: "In neuem Tab öffnen", icon: "external", run: () => send("newTab", { url: s.url, background: false }) }] : []),
    { label: "Ausblenden", run: () => upd((l) => l.map((x) => (x.id === s.id ? { ...x, hidden: true } : x))) },
    ...(s.kind === "panel" ? [{ label: "Panel entfernen", icon: "trash", danger: true, run: () => upd((l) => l.filter((x) => x.id !== s.id)) }] : []),
    null, { label: "Seitenleiste anpassen", icon: "design", run: () => act("design") },
  ]);
}
export async function addPanel(): Promise<void> {
  const t = active(), web = t && !isInternal(t.url);
  const r = await form("Webseite als Panel", [{ key: "name", label: "Name", value: web ? titleOf(t).slice(0, 40) : "" }, { key: "url", label: "Adresse", value: web ? t.url : "", hint: "https://…" }], "Hinzufügen");
  if (!r) return;
  const url = /^https?:\/\//i.test(r.url!) ? r.url! : `https://${r.url}`;
  if (!URL.canParse(url) || !hostOf(url).includes(".")) return toast("Das ist keine gültige Webadresse, zum Beispiel https://example.org.");
  const ic = web && t.url === url ? S.icons[t.id] ?? null : null;
  patch({ sidebar: [...S.settings.sidebar, { id: `p${Date.now()}`, kind: "panel", name: r.name || hostOf(url), url, icon: ic, hidden: false }] });
  renderSide();
}
sortable(side, "[data-id]", () => {
  const ids = [...side.querySelectorAll<HTMLElement>("[data-id]")].map((e) => e.dataset.id!), l = S.settings.sidebar;
  patch({ sidebar: [...ids.map((i) => l.find((x) => x.id === i)!), ...l.filter((x) => x.hidden)] });
  sideKey = "";
  renderSide();
});
function renderPanel(): void {
  const s = S.settings.sidebar.find((x) => x.id === S.panel);
  panel.hidden = !s;
  if (!s) { panel.replaceChildren(); panel.dataset.id = ""; return sync(); }
  panel.style.width = `${S.settings.panelWidth}px`;
  if (panel.dataset.id === s.id) return;
  panel.dataset.id = s.id;
  const grip = h("div", { class: "grip", title: "Breite ändern", role: "separator", "aria-orientation": "vertical" });
  grip.addEventListener("pointerdown", (e) => {
    grip.setPointerCapture(e.pointerId);
    const x0 = e.clientX, w0 = panel.offsetWidth, dir = D.sidebar === "right" ? -1 : 1;
    const mv = (m: PointerEvent) => { panel.style.width = `${Math.min(900, innerWidth * 0.7, Math.max(280, w0 + (m.clientX - x0) * dir))}px`; sync(); };
    grip.addEventListener("pointermove", mv);
    grip.addEventListener("pointerup", () => { grip.removeEventListener("pointermove", mv); patch({ panelWidth: panel.offsetWidth }); }, { once: true });
  });
  const slot = h("div", { id: "panel-slot" });
  watch(slot);
  panel.replaceChildren(h("div", { class: "phead" }, h("span", { class: "t" }, s.name), ib("reload", "Panel neu laden", () => send("panelReload")), ib("external", "In neuem Tab öffnen", () => send("newTab", { url: s.url, background: false })), ib("close", "Panel schließen", () => send("panel", { id: null }))), slot, grip);
  sync();
}
on("panel", (d) => { S.panel = d.id; renderSide(); renderPanel(); });

// ---- Suche auf der Seite ----
let findEl: HTMLElement | null = null, findOut: HTMLElement | null = null;
export function findBar(): void {
  if (isInternal(active()?.url ?? "kryvox://")) return;
  if (findEl) { findEl.querySelector("input")!.select(); findEl.querySelector("input")!.focus(); return; }
  let cs = false;
  const q = h("input", { type: "text", "aria-label": "Suchbegriff", placeholder: "Auf Seite suchen", spellcheck: "false" });
  let timer = 0;
  const go = () => { clearTimeout(timer); timer = window.setTimeout(() => send("find", { term: q.value, case: cs }), 120); };
  q.addEventListener("input", go);
  q.addEventListener("keydown", (e) => { if (e.key === "Enter") { e.preventDefault(); send("findStep", { back: e.shiftKey }); } if (e.key === "Escape") { e.preventDefault(); send("findStop"); } });
  const c = h("button", { type: "button", class: "btn small", "aria-pressed": "false", title: "Groß- und Kleinschreibung beachten", onclick: () => { cs = !cs; c.setAttribute("aria-pressed", String(cs)); go(); } }, "Aa");
  findOut = h("span", { class: "muted num", role: "status" });
  findEl = h("div", { class: "find float" }, q, findOut, c, ib("up", "Vorheriger Treffer", () => send("findStep", { back: true })), ib("down", "Nächster Treffer", () => send("findStep", { back: false })), ib("close", "Suche schließen", () => send("findStop")));
  layer.append(findEl);
  const r = content.getBoundingClientRect();
  findEl.style.top = `${r.top + 8}px`;
  findEl.style.right = `${innerWidth - r.right + 24}px`;
  q.focus();
}
on("find", (d) => { if (findOut) findOut.textContent = d.count > 0 ? `${d.index} / ${d.count}` : findEl?.querySelector("input")!.value ? "Kein Treffer" : ""; });
on("findClosed", () => { findEl?.remove(); findEl = null; });

// ---- Berechtigungen ----
on("permission", (d) => {
  const answer = (allow: boolean) => { el.remove(); send("permission", { id: d.id, allow }); };
  const verb: Record<string, string> = { Kamera: "deine Kamera verwenden", Mikrofon: "dein Mikrofon verwenden", Standort: "deinen Standort abfragen", Benachrichtigungen: "dir Benachrichtigungen senden" };
  const el = h("div", { class: "perm float", role: "alertdialog", "aria-label": "Berechtigung" }, h("strong", null, d.origin), h("p", null, verb[d.name] ? `möchte ${verb[d.name]}.` : `möchte Zugriff auf: ${d.name}.`),
    h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => answer(false) }, "Blockieren"), h("button", { type: "button", class: "btn main", onclick: () => answer(true) }, "Erlauben")));
  const r = content.getBoundingClientRect(), n = document.querySelectorAll(".perm").length;
  el.style.left = `${r.left + 12 + n * 14}px`;
  el.style.top = `${r.top + 12 + n * 14}px`;
  layer.append(el);
  play("notify");
});

// ---- Zusammensetzen ----
export function build(): void {
  const main = h("div", { id: "main" });
  const s = D.sidebar !== "off", left = D.sidebar !== "right";
  const st = D.tabPos === "side" ? h("aside", { id: "sidetabs" }, tabwrap) : null;
  if (s && left) main.append(side, panel);
  if (st && left) main.append(st);
  main.append(content);
  if (st && !left) main.append(st);
  if (s && !left) main.append(panel, side);
  titlebar.replaceChildren();
  if (D.tabPos === "top") titlebar.append(brand(), tabwrap, h("div", { class: "dragspace" }), controls());
  app.replaceChildren(...(D.tabPos === "top" ? [titlebar] : []), toolbar, bookbar, main);
  sideKey = "";
  els.forEach((e) => { e.dataset.key = ""; });
  renderTabs();
  renderToolbar(true);
  renderBookbar();
  renderSide();
  panel.dataset.id = "";
  renderPanel();
  sync();
}
let was = false;
export function onState(): void {
  document.documentElement.dataset.fs = S.fullscreen ? "on" : "off";
  if (was !== S.maximized) { was = S.maximized; document.getElementById("controls")?.replaceWith(controls()); }
  renderTabs();
  renderToolbar();
  renderSide();
  sync();
}
on("bookmarks", (d) => { S.bookmarks = d.items; renderToolbar(); renderBookbar(); });
export { renderBookbar };
export const toggleSide = () => change({ sidebar: D.sidebar === "off" ? "left" : "off" });
watch(content);
