// Interne Seiten: Startseite, Einstellungen, Design, Lesezeichen, Verlauf, Downloads, Erweiterungen, Über.
import { S, active, act, boot, bytes, favicon, fileName, h, hostOf, ib, icon, isInternal, keyText, on, patch, send, type Bookmark, type Ext, type Tile } from "./core";
import { BUILTIN, D, LOGOS, SOUNDS, STYLES, TOOLS, WALLS, applyBuiltin, applyStyle, wall, change, contrast, defaults, isLight, isVideo, logo, mediaUrl, palette, play, sanitize, setDesign, type Design, type Palette } from "./design";
import { confirm, fill, form, isPrivate, menu, modal, sortable, toast } from "./overlay";
import { ACTION_NAMES, addPanel, folderList, page, pageOf, removeExt, renderSide, storeReady } from "./chrome";
import { isGlass } from "./lens";
import { glide } from "./motion";

type Kid = Node | string | null | false;
const card = (title: string, ...kids: Kid[]) => h("section", { class: "card" }, h("h2", null, title), kids);
const line = (label: string, ctl: Node, hint?: string) => h("label", { class: "line" }, h("span", null, label, hint ? h("small", null, hint) : null), ctl);
const row = (label: string, hint: string | null, ...ctl: Kid[]) => h("div", { class: "line" }, h("span", null, label, hint ? h("small", null, hint) : null), h("div", { class: "row" }, ctl));
const btn = (label: string, f: (e: MouseEvent) => void, cls = "") => h("button", { type: "button", class: `btn ${cls}`, onclick: f }, label);
const sw = (v: boolean, f: (v: boolean) => void) => { const e = h("input", { type: "checkbox", class: "sw", checked: v, onchange: () => f(e.checked) }); return e; };
const select = (v: string, opts: Record<string, string>, f: (v: string) => void) => { const e = h("select", { onchange: () => f(e.value) }, Object.entries(opts).map(([k, n]) => h("option", { value: k }, n))); e.value = v; return e; };
function range(label: string, v: number, a: number, b: number, unit: string, f: (v: number) => void, step = 1): HTMLElement {
  const o = h("output", { class: "num" }, `${v}${unit}`), e = h("input", { type: "range", min: a, max: b, step });
  e.value = String(v);
  fill(e);
  e.addEventListener("input", () => { o.textContent = `${e.value}${unit}`; f(Number(e.value)); });
  return h("label", { class: "line" }, h("span", null, label), h("div", { class: "row" }, e, o));
}
function seg<T extends string>(label: string, v: T, opts: Record<T, string>, f: (v: T) => void): HTMLElement {
  const box = h("div", { class: "seg", role: "radiogroup", "aria-label": label });
  for (const [k, n] of Object.entries(opts) as [T, string][]) {
    box.append(h("button", { type: "button", role: "radio", "aria-checked": String(k === v), onpointerdown: () => glide(box, box.querySelector("[aria-checked=true]")), onclick: (e: Event) => { for (const x of box.children) x.setAttribute("aria-checked", String(x === e.currentTarget)); glide(box, e.currentTarget as Element); f(k); } }, n));
  }
  return h("div", { class: "line" }, h("span", null, label), box);
}
const wrap = (title: string, intro: string | null, ...kids: Kid[]) => h("div", { class: "wrap" }, h("header", { class: "head" }, h("h1", null, title), intro ? h("p", { class: "muted" }, intro) : null), kids);
const empty = (text: string, ...b: Kid[]) => h("div", { class: "empty" }, h("p", null, text), b);

let current = "";
let refresh: (() => void) | null = null;
export const redraw = () => { current = ""; showPage(); };

export function showPage(): void {
  const t = active();
  if (!t) return;
  const p = pageOf(t.url), key = p || (t.dead ? `dead:${t.id}:${t.dead}` : t.loaded ? "web" : `wait:${t.id}`);
  if (key === current) return;
  current = key;
  refresh = null;
  page.className = p ? `p-${p}` : "p-web";
  page.scrollTop = 0;
  const make: Record<string, () => HTMLElement> = { start, settings, design, bookmarks, history, downloads, extensions, apps, about };
  if (p) page.replaceChildren((make[p] ?? start)());
  else if (t.dead) page.replaceChildren(h("div", { class: "dead" }, icon("warn", 36), h("h1", null, t.dead), h("p", { class: "muted" }, t.url), btn("Seite neu laden", () => send("reloadTab", { id: t.id }), "main")));
  // Hinter einer sichtbaren Webseite darf nichts laufen: Eine Animation dort würde dauernd die Grafik wecken.
  else if (t.loaded) page.replaceChildren();
  else page.replaceChildren(h("div", { class: "wait", "aria-label": "Seite wird geladen" }));
}

// ---- Startseite ----
export function background(): HTMLElement {
  const b = h("div", { class: "bgmedia" }), f = D.bg.file;
  // Bild und Farbverlauf liegen bei schwebenden Stilen schon hinter dem ganzen Fenster.
  if (D.material !== "solid" && !(f && isVideo(f))) return b;
  if (f) {
    b.append(isVideo(f) ? h("video", { src: mediaUrl(f), autoplay: true, loop: true, playsinline: true }) : h("img", { src: mediaUrl(f), alt: "" }), h("div", { class: "dim" }));
    const v = b.querySelector("video");
    if (v) { v.muted = true; void v.play().catch(() => undefined); }
  } else b.append(h("div", { class: "lines" }));
  return b;
}
const tileIcons: Record<string, string> = {};
on("tileIcon", (d) => { if (tileIcons[d.url] !== d.data) { tileIcons[d.url] = d.data; if (current === "start") refresh?.(); } });
async function editTile(i: number | null): Promise<void> {
  const l = structuredClone(S.settings.tiles), o: Tile = i === null ? { title: "", url: "" } : l[i]!;
  const r = await form(i === null ? "Kachel hinzufügen" : "Kachel bearbeiten", [{ key: "url", label: "Adresse", value: o.url, hint: "https://…" }, { key: "title", label: "Name", value: o.title }], "Speichern");
  if (!r) return;
  const url = /^https?:\/\//i.test(r.url!) ? r.url! : `https://${r.url}`;
  if (!r.url || !URL.canParse(url)) return toast("Das ist keine gültige Webadresse, zum Beispiel https://example.org.");
  const n = { title: r.title || hostOf(url), url, icon: null };
  if (i === null) l.push(n); else l[i] = n;
  patch({ tiles: l });
  refresh?.();
}
function start(): HTMLElement {
  const q = h("input", { type: "text", placeholder: "Suchen oder Adresse eingeben", "aria-label": "Suchen oder Adresse eingeben", spellcheck: "false" });
  const grid = h("div", { class: "tiles" });
  refresh = () => {
    grid.replaceChildren(...S.settings.tiles.map((t, i) => {
      if (!(t.url in tileIcons)) { tileIcons[t.url] = ""; send("tileIcon", { url: t.url }); }
      const go = (e: MouseEvent) => (e.ctrlKey || e.button === 1 ? send("newTab", { url: t.url, background: true }) : send("navigate", { input: t.url }));
      const b = h("button", { type: "button", class: "tile", title: t.url, "data-i": i, onclick: go, onauxclick: (e: MouseEvent) => { if (e.button === 1) go(e); }, oncontextmenu: (e: MouseEvent) => {
        e.preventDefault();
        menu({ x: e.clientX, y: e.clientY }, [{ label: "In neuem Tab öffnen", icon: "external", run: () => send("newTab", { url: t.url, background: true }) }, { label: "Bearbeiten", icon: "design", run: () => void editTile(i) }, { label: "Entfernen", icon: "trash", danger: true, run: () => { patch({ tiles: S.settings.tiles.filter((_, k) => k !== i) }); refresh?.(); } }]);
      } }, favicon(tileIcons[t.url] || t.icon, t.title, 32), h("span", { class: "t" }, t.title));
      return b;
    }), h("button", { type: "button", class: "tile addt", onclick: () => void editTile(null) }, icon("plus", 26), h("span", { class: "t" }, "Kachel hinzufügen")));
  };
  refresh();
  sortable(grid, "[data-i]", () => {
    const l = S.settings.tiles;
    patch({ tiles: [...grid.querySelectorAll<HTMLElement>("[data-i]")].map((e) => l[Number(e.dataset.i)]!) });
    refresh?.();
  });
  return h("div", { class: "start" }, background(), h("div", { class: "startin" }, h("div", { class: "word" }, logo(44), h("span", null, "Kryvox")),
    isPrivate() ? h("p", { class: "privnote" }, icon("private", 20), h("span", null, "Privates Fenster. Verlauf, Cookies und Websitedaten werden beim Schließen gelöscht. Downloads und Lesezeichen bleiben.")) : null,
    h("form", { class: "search", onsubmit: (e: Event) => { e.preventDefault(); if (q.value.trim()) send("navigate", { input: q.value }); } }, icon("find", 20), q), grid));
}

// ---- Einstellungen ----
const ENGINES = { google: "Google", bing: "Bing", duckduckgo: "DuckDuckGo", ecosia: "Ecosia", startpage: "Startpage", brave: "Brave Search", custom: "Eigene" };
export async function clearDialog(): Promise<void> {
  const kinds: [string, string, boolean][] = [["history", "Verlauf", true], ["cookies", "Cookies (meldet dich von Websites ab)", false], ["cache", "Bilder und Dateien im Cache", true], ["site", "Websitedaten", false], ["downloads", "Downloadliste (Dateien bleiben)", false], ["autofill", "Autofill-Daten", false], ["passwords", "Gespeicherte Passwörter", false]];
  const r = await modal<{ kinds: string[]; hours: number }>("Browserdaten löschen", (done) => {
    const c = kinds.map(([k, n, v]) => ({ k, e: h("input", { type: "checkbox", checked: v }), n }));
    let hours = "24";
    return [line("Zeitraum", select(hours, { 1: "Letzte Stunde", 24: "Letzte 24 Stunden", 168: "Letzte 7 Tage", 672: "Letzte 4 Wochen", 0: "Gesamte Zeit" }, (v) => { hours = v; })), h("div", { class: "checks" }, c.map((x) => h("label", null, x.e, x.n))),
      h("div", { class: "row end" }, btn("Abbrechen", () => done(null)), btn("Daten löschen", () => done({ kinds: c.filter((x) => x.e.checked).map((x) => x.k), hours: Number(hours) }), "danger"))];
  });
  if (r) send("clearData", r);
}
let permBox: HTMLElement | null = null;
on("sitePermissions", (d) => {
  permBox?.replaceChildren(...(d.items.length ? d.items.map((p: any) => row(p.origin, `${p.name}: ${p.allow ? "erlaubt" : "blockiert"}`, btn("Zurücksetzen", () => send("resetPermission", { kind: p.kind, origin: p.origin })))) : [h("p", { class: "muted" }, "Keine Website hat eine gespeicherte Entscheidung.")]));
});
let capture: ((c: string) => void) | null = null;
on("key", (d) => capture?.(d.combo));
function shortcuts(): HTMLElement {
  const box = h("div", { class: "keys" });
  const draw = () => box.replaceChildren(...Object.keys(ACTION_NAMES).filter((a) => a in boot.defaults).map((a) => {
    const k = S.settings.shortcuts[a] ?? "", dup = k && Object.entries(S.settings.shortcuts).some(([b, v]) => b !== a && v === k);
    return h("div", { class: `line${dup ? " dup" : ""}` }, h("span", null, ACTION_NAMES[a]!, dup ? h("small", null, "Doppelt belegt") : null), h("div", { class: "row" },
      k !== boot.defaults[a] ? ib("undo", "Standard wiederherstellen", () => void assign(a, boot.defaults[a]!)) : null,
      h("button", { type: "button", class: "btn key", "aria-label": `Kürzel für ${ACTION_NAMES[a]} ändern`, onclick: () => void record(a) }, k ? keyText(k) : "Nicht belegt")));
  }));
  const assign = async (a: string, c: string) => {
    const other = c ? Object.entries(S.settings.shortcuts).find(([b, v]) => b !== a && v === c)?.[0] : undefined;
    const l = { ...S.settings.shortcuts };
    if (other) {
      if (!(await confirm("Kürzel schon belegt", `${keyText(c)} gehört bereits zu „${ACTION_NAMES[other]}“. Wenn du es übernimmst, verliert diese Aktion ihr Kürzel.`, "Trotzdem übernehmen"))) return;
      l[other] = "";
    }
    l[a] = c;
    patch({ shortcuts: l });
    draw();
  };
  const record = async (a: string) => {
    const c = await modal<string>(ACTION_NAMES[a]!, (done) => {
      send("captureKeys", { on: true });
      const out = h("div", { class: "capture", role: "status" }, "Drücke die neue Tastenkombination");
      capture = (k) => {
        if (k === "Esc") return done(null);
        if (/^(Shift\+)?([A-Z0-9]|Space|Enter|Tab|Backspace|Delete|Plus|Minus|Comma|Period|Hash)$/.test(k)) { out.textContent = `${keyText(k)} braucht zusätzlich Strg oder Alt.`; return; }
        done(k);
      };
      return [out, h("div", { class: "row end" }, btn("Kürzel entfernen", () => done("")), btn("Abbrechen", () => done(null)))];
    });
    capture = null;
    send("captureKeys", { on: false });
    if (c !== null) await assign(a, c);
  };
  draw();
  return h("div", null, box, h("div", { class: "row end" }, btn("Alle Kürzel zurücksetzen", async () => { if (await confirm("Alle Kürzel zurücksetzen?", "Deine eigenen Tastenkürzel werden durch die Standardbelegung ersetzt.", "Zurücksetzen")) { patch({ shortcuts: { ...boot.defaults } }); draw(); } })));
}
function settings(): HTMLElement {
  const s = S.settings;
  const custom = h("input", { type: "text", value: s.customSearch, placeholder: "https://example.org/suche?q=%s", spellcheck: "false" });
  const cbox = h("div", { hidden: s.searchEngine !== "custom" }, line("Eigene Suchadresse", custom, "%s steht für den Suchbegriff"));
  custom.addEventListener("change", () => { if (/^https?:\/\/.+%s/.test(custom.value)) patch({ customSearch: custom.value }); else toast("Die Adresse muss mit https:// beginnen und %s enthalten."); });
  const dir = h("small", null, s.downloadDir || "Windows-Standardordner „Downloads“");
  refresh = () => { dir.textContent = S.settings.downloadDir || "Windows-Standardordner „Downloads“"; };
  permBox = h("div");
  send("sitePermissions");
  const mins = h("input", { type: "number", min: 1, max: 240, value: String(s.suspendMinutes), onchange: () => patch({ suspendMinutes: Math.min(240, Math.max(1, Number(mins.value) || 5)) }) });
  return wrap("Einstellungen", null,
    card("Beim Start", seg("Kryvox öffnet", s.startup, { session: "Letzte Sitzung fortsetzen", start: "Startseite öffnen" }, (v) => patch({ startup: v }))),
    card("Suche", line("Suchmaschine", select(s.searchEngine, ENGINES, (v) => { patch({ searchEngine: v }); cbox.hidden = v !== "custom"; })), cbox, line("Suchvorschläge aus dem Internet", sw(s.onlineSuggest, (v) => patch({ onlineSuggest: v })), "Sendet deine Eingabe beim Tippen an DuckDuckGo. In privaten Fenstern immer aus.")),
    card("Passwörter und Passkeys", line("Passwörter speichern und ausfüllen", sw(s.savePasswords, (v) => patch({ savePasswords: v })), "WebView2 verschlüsselt sie mit deinem Windows-Konto. Kryvox selbst sieht sie nur, während du sie importierst."),
      line("Adressen und Formulardaten ausfüllen", sw(s.autofill, (v) => patch({ autofill: v }))),
      row("Aus anderem Browser übernehmen", "CSV-Datei aus Chrome, Edge, Opera, Brave, Firefox oder einem Passwortmanager", btn("Passwörter importieren", passwordHelp)),
      row("Gespeicherte Passwörter", null, btn("Alle Passwörter löschen", async () => { if (await confirm("Alle gespeicherten Passwörter löschen?", "Kryvox füllt danach keine Anmeldungen mehr aus. Das lässt sich nicht rückgängig machen.", "Passwörter löschen", true)) send("clearData", { kinds: ["passwords"], hours: 0 }); }, "danger")),
      row("Passkeys", "Windows Hello, Handy und Sicherheitsschlüssel werden von Windows verwaltet.", btn("Auf webauthn.io testen", () => send("newTab", { url: "https://webauthn.io/", background: false })))),
    card("Leistung", line("Inaktive Tabs schlafen legen", sw(s.suspend, (v) => patch({ suspend: v })), "Tabs mit Ton bleiben wach."), line("Nach Minuten ohne Nutzung", mins), row("RAM-Ziel und Hot Tabs", null, btn("Control-Panel öffnen", () => act("controlPanel")))),
    card("Downloads", h("div", { class: "line" }, h("span", null, "Speicherort", dir), h("div", { class: "row" }, btn("Ordner ändern", () => send("pickDownloadDir")), btn("Standard", () => { patch({ downloadDir: "" }); refresh?.(); }))), line("Vor jedem Download nach dem Ort fragen", sw(s.askDownload, (v) => patch({ askDownload: v })))),
    card("Datenschutz", row("Browserdaten", "Verlauf, Cookies, Cache und mehr", btn("Daten löschen", () => void clearDialog())), h("h3", null, "Berechtigungen von Websites"), permBox),
    card("Lesezeichen", line("Lesezeichenleiste anzeigen", sw(s.bookmarkBar, (v) => patch({ bookmarkBar: v }))), row("Aus anderem Browser übernehmen", "HTML-Datei, wie sie Chrome, Firefox und Edge exportieren", btn("Datei importieren", () => send("pickBookmarks")))),
    card("Tastenkürzel", shortcuts()));
}

// ---- Design ----
function color(label: string, key: keyof Palette): HTMLElement {
  const p = palette(), c = h("input", { type: "color", value: p[key], "aria-label": label }), t = h("input", { type: "text", class: "hex num", value: p[key], maxlength: 7, "aria-label": `${label} als Hexwert`, spellcheck: "false" });
  const set = (v: string) => { c.value = v; t.value = v; const m = isLight() ? "light" : "dark"; change({ [m]: { ...D[m], [key]: v } }); warn?.(); };
  c.addEventListener("input", () => set(c.value));
  t.addEventListener("change", () => (/^#[0-9a-f]{6}$/i.test(t.value) ? set(t.value.toLowerCase()) : ((t.value = palette()[key]), toast("Farbwerte haben die Form #c8ff2d."))));
  return h("div", { class: "line" }, h("span", null, label), h("div", { class: "row" }, c, t));
}
let warn: (() => void) | null = null;
const FONTS = ["Segoe UI Variable Text", "Segoe UI", "Bahnschrift", "Calibri", "Candara", "Trebuchet MS", "Verdana", "Tahoma", "Consolas", "Cascadia Code"];
function preview(): HTMLElement {
  const m = h("div", { class: "mini-ui", "aria-hidden": "true" }, h("div", { class: "mt" }, logo(14), h("i", { class: "on" }), h("i"), h("i")), h("div", { class: "mb" }), h("div", { class: "mc" }, background(), h("div", { class: "mtiles" }, h("b"), h("b"), h("b"), h("b"))));
  return m;
}
function styles(): HTMLElement {
  const tiles = STYLES.map((s) => {
    const g = s.set.glass ?? D.glass, w = s.id === "solid" || s.id === "soft" ? "var(--bg)" : wall(D.wall === "none" ? "aurora" : D.wall);
    return h("button", { type: "button", "aria-pressed": String(D.material === s.id), onclick: () => { applyStyle(s.id); keepScroll(redraw); } },
      h("span", { class: "sty", "data-mat": s.id, "aria-hidden": "true", style: `--w:${w};--gblur:${g.blur}px;--tint:${g.tint}%;--shine:${g.shine / 100}` }, h("b", null, h("i")), h("b")), h("span", { class: "t" }, s.name), h("small", null, s.hint));
  });
  const glass = (k: keyof Design["glass"]) => (v: number) => change({ glass: { ...D.glass, [k]: v } }), any = D.material !== "solid";
  return card("Stil", h("div", { class: "styles" }, tiles),
    any && D.material !== "soft" ? h("div", null, h("h3", null, "Kulisse"), D.bg.file ? h("p", { class: "muted" }, "Dein eigenes Bild liegt darüber.") : null, h("div", { class: "walls" }, Object.entries(WALLS).map(([k, x]) => h("button", { type: "button", "aria-pressed": String(D.wall === k), onclick: () => { change({ wall: k }); keepScroll(redraw); } }, h("i", { style: `background:${wall(k)}` }), h("small", null, x.name))))) : null,
    any ? range("Rundung", D.round, 6, 28, " px", (v) => change({ round: v })) : null,
    isGlass() || D.material === "frost" ? h("div", null, range("Unschärfe", D.glass.blur, 0, 40, " px", glass("blur")), range("Tönung", D.glass.tint, 5, 95, " %", glass("tint")), D.material === "frost" ? null : range("Lichtbrechung", D.glass.refract, 0, 100, " %", glass("refract")), range("Glanz", D.glass.shine, 0, 100, " %", glass("shine"))) : null,
    seg("Fließende Übergänge", D.morph, { off: "Aus", gentle: "Sanft", bouncy: "Federnd" }, (v) => change({ morph: v })));
}
function themes(): HTMLElement {
  const swatch = (id: string, name: string, d: Partial<Design>, own: boolean) => {
    const p = (d.mode === "light" ? d.light : d.dark) ?? palette();
    return h("div", { class: "theme" }, h("button", { type: "button", onclick: () => { own ? setDesign(sanitize(d)) : applyBuiltin(d); redraw(); } }, h("span", { class: "sw3", style: `background:${p.bg};border-color:${p.tabs}` }, h("i", { style: `background:${p.tabs}` }), h("i", { style: `background:${p.accent}` }), h("i", { style: `background:${p.text}` })), h("span", { class: "t" }, name)),
      own ? h("div", { class: "row" }, ib("external", `${name} exportieren`, () => send("exportTheme", { name, design: d })), ib("trash", `${name} löschen`, async () => { if (await confirm(`Theme „${name}“ löschen?`, "Dein aktuelles Aussehen bleibt, nur das gespeicherte Theme verschwindet.", "Löschen", true)) send("deleteTheme", { id }); })) : null);
  };
  const own = S.themes.map((t) => swatch(t.id, t.name, sanitize(t.design), true));
  return card("Themes", h("div", { class: "themes" }, BUILTIN.map((b) => swatch(b.id, b.name, b.design, false))), own.length ? h("h3", null, "Deine Themes") : null, own.length ? h("div", { class: "themes" }, own) : null,
    h("div", { class: "row" }, btn("Aktuelles Aussehen speichern", async () => { const r = await form("Theme speichern", [{ key: "name", label: "Name", value: "Mein Theme" }], "Speichern"); if (r?.name) send("saveTheme", { name: r.name, design: D }); }, "main"), btn("Aus Datei importieren", () => send("importTheme")), btn("In Datei exportieren", () => send("exportTheme", { name: "Mein Theme", design: D }))));
}
function sorter(items: { id: string; name: string; on: boolean; fixed?: boolean; own?: boolean }[], done: (ids: string[], on: Record<string, boolean>) => void, del?: (id: string) => void): HTMLElement {
  const box = h("div", { class: "sorter" }), on: Record<string, boolean> = Object.fromEntries(items.map((i) => [i.id, i.on]));
  const fire = () => done([...box.children].map((e) => (e as HTMLElement).dataset.s!), on);
  for (const i of items) {
    const e = h("div", { class: "sitem", "data-s": i.id }, h("button", { type: "button", class: "ib grab", title: "Ziehen oder Pfeiltasten zum Verschieben", "aria-label": `${i.name} verschieben` }, icon("drag", 16)), h("span", { class: "grow" }, i.name), i.own ? ib("trash", `${i.name} entfernen`, () => del?.(i.id)) : null, i.fixed ? h("small", { class: "muted" }, "Immer sichtbar") : (() => { const c = sw(i.on, (v) => { on[i.id] = v; fire(); }); c.setAttribute("aria-label", `${i.name} anzeigen`); return c; })());
    e.querySelector(".grab")!.addEventListener("keydown", (k) => {
      const d = (k as KeyboardEvent).key;
      if (d === "ArrowUp" && e.previousElementSibling) e.previousElementSibling.before(e); else if (d === "ArrowDown" && e.nextElementSibling) e.nextElementSibling.after(e); else return;
      k.preventDefault();
      e.querySelector<HTMLElement>(".grab")!.focus();
      fire();
    });
    box.append(e);
  }
  sortable(box, ".sitem", fire, ".grab");
  return box;
}
function design(): HTMLElement {
  const colors = h("div"), pv = h("div", { class: "pv" }), note = h("p", { class: "warn", hidden: true });
  const drawPv = () => pv.replaceChildren(preview());
  drawPv();
  warn = () => { const p = palette(); note.hidden = contrast(p.text, p.bg) >= 4.5 && contrast(p.text, p.tabs) >= 4.5; note.textContent = "Text und Hintergrund liegen farblich nah beieinander. Das wird schwer lesbar."; };
  const drawColors = () => { colors.replaceChildren(h("p", { class: "muted" }, `Du bearbeitest die Farben für ${isLight() ? "Hell" : "Dunkel"}.`), color("Akzent", "accent"), color("Hintergrund", "bg"), color("Tabs und Leisten", "tabs"), color("Text", "text")); warn?.(); };
  drawColors();
  const bgname = h("small", null, D.bg.file ? (isVideo(D.bg.file) ? "Video aktiv" : "Bild aktiv") : "Kein Bild gewählt");
  const css = h("textarea", { rows: 8, spellcheck: "false", placeholder: ".tab { letter-spacing: .02em; }", "aria-label": "Eigenes CSS", value: D.css });
  let ct = 0;
  css.addEventListener("input", () => { clearTimeout(ct); ct = window.setTimeout(() => change({ css: css.value }), 350); });
  const logos = h("div", { class: "logos" }, [...Object.keys(LOGOS), ...(D.logoFile ? ["custom"] : [])].map((id) => h("button", { type: "button", "aria-pressed": String(D.logo === id), onclick: () => { change({ logo: id }); redraw(); } }, logo(52, id), h("span", null, id === "custom" ? "Eigenes" : LOGOS[id]!.name))));
  const files = Object.entries(SOUNDS).map(([k, n]) => row(n, D.sounds.files[k] ? "Eigene Datei" : "Eingebauter Ton", ib("play", `${n} anhören`, () => play(k, true)), btn("Datei wählen", () => send("pickMedia", { slot: `sound:${k}` })), D.sounds.files[k] ? ib("undo", "Eingebauten Ton verwenden", () => { change({ sounds: { ...D.sounds, files: { ...D.sounds.files, [k]: null } } }); redraw(); }) : null));
  refresh = drawPv;
  return wrap("Design", "Jede Änderung gilt sofort.", h("div", { class: "split" }, h("div", { class: "cols" },
    styles(), themes(),
    card("Farben", seg("Modus", D.mode, { dark: "Dunkel", light: "Hell", auto: "Automatisch" }, (v) => { change({ mode: v }); drawColors(); }), colors, note),
    card("Startseite", h("div", { class: "line" }, h("span", null, "Hintergrund", bgname), h("div", { class: "row" }, btn("Bild oder Video wählen", () => send("pickMedia", { slot: "bg" })), D.bg.file ? btn("Entfernen", () => { change({ bg: { ...D.bg, file: null } }); redraw(); }) : null)),
      range("Hintergrund abdunkeln", D.bg.dim, 0, 95, " %", (v) => change({ bg: { ...D.bg, dim: v } })), range("Hintergrund weichzeichnen", D.bg.blur, 0, 40, " px", (v) => change({ bg: { ...D.bg, blur: v } })),
      range("Deckkraft der Kacheln", D.alpha, 10, 100, " %", (v) => change({ alpha: v })), range("Unschärfe hinter Kacheln", D.surfaceBlur, 0, 30, " px", (v) => change({ surfaceBlur: v }))),
    card("Tabs", seg("Position", D.tabPos, { top: "Oben", side: "Seitlich" }, (v) => change({ tabPos: v })), D.material !== "solid" ? null : seg("Form", D.tabShape, { cut: "Geschnitten", square: "Eckig", round: "Rund" }, (v) => change({ tabShape: v })),
      range("Höhe", D.tabHeight, 28, 48, " px", (v) => change({ tabHeight: v })), range("Breite", D.tabWidth, 100, 320, " px", (v) => change({ tabWidth: v }), 5), range("Abstand", D.tabGap, 0, 14, " px", (v) => change({ tabGap: v }))),
    card("Seitenleiste", seg("Position", D.sidebar, { left: "Links", right: "Rechts", off: "Aus" }, (v) => change({ sidebar: v })),
      sorter(S.settings.sidebar.map((x) => ({ id: x.id, name: x.name, on: !x.hidden, own: x.kind === "panel" })), (ids, on) => { const l = S.settings.sidebar; patch({ sidebar: ids.map((i) => ({ ...l.find((x) => x.id === i)!, hidden: !on[i] })) }); renderSide(); }, (id) => { patch({ sidebar: S.settings.sidebar.filter((x) => x.id !== id) }); renderSide(); redraw(); }),
      h("div", { class: "row" }, btn("Webseite hinzufügen", () => void addPanel().then(redraw)))),
    card("Werkzeugleiste", sorter(D.toolbar.map((t) => ({ id: t.id, name: TOOLS[t.id]!, on: t.on, fixed: t.id === "address" || t.id === "menu" })), (ids, on) => change({ toolbar: ids.map((id) => ({ id, on: on[id]! })) }))),
    card("Schrift und Effekte", line("Schriftart", select(D.font, Object.fromEntries([...new Set([D.font, ...FONTS])].map((f) => [f, f])), (v) => change({ font: v }))), range("Schriftgröße", D.fontSize, 11, 18, " px", (v) => change({ fontSize: v })),
      line("Animationen", sw(D.animations, (v) => change({ animations: v }))), line("Leuchteffekte", sw(D.glow, (v) => change({ glow: v }))), range("Leuchtstärke", D.glowStrength, 5, 100, " %", (v) => change({ glowStrength: v }))),
    card("Logo", logos, h("div", { class: "row" }, btn("Eigenes Bild laden", () => send("pickMedia", { slot: "logo" })))),
    card("Sounds", line("Sounds der Oberfläche", sw(D.sounds.on, (v) => change({ sounds: { ...D.sounds, on: v } }))), range("Lautstärke", D.sounds.volume, 0, 100, " %", (v) => change({ sounds: { ...D.sounds, volume: v } })), ...files),
    card("Eigenes CSS", h("p", { class: "muted" }, "Gilt nur für die Oberfläche von Kryvox, nicht für Websites. Falls danach nichts mehr bedienbar ist: Kryvox mit --reset-theme starten."), css),
    card("Zurücksetzen", row("Aussehen auf Standard setzen", "Gespeicherte Themes bleiben erhalten.", btn("Design zurücksetzen", async () => { if (await confirm("Design zurücksetzen?", "Farben, Layout, Logo, Sounds und eigenes CSS werden auf den Standard gesetzt.", "Zurücksetzen", true)) { setDesign(defaults()); redraw(); } }, "danger")))),
    h("aside", { class: "stick" }, h("h2", null, "Vorschau"), pv)));
}
on("design", () => { if (current === "design") refresh?.(); else if (current === "start") redraw(); });
on("themes", (d) => { S.themes = d.themes; if (current === "design") keepScroll(redraw); });
on("media", (d) => {
  const f = d.file as string;
  if (d.slot === "bg") change({ bg: { ...D.bg, file: f } });
  else if (d.slot === "logo") change({ logo: "custom", logoFile: f });
  else change({ sounds: { ...D.sounds, files: { ...D.sounds.files, [d.slot.slice(6)]: f } } });
  if (current === "design") keepScroll(redraw);
});
on("themeImported", async (d) => {
  const x = sanitize(d.design);
  if (x.css && !(await confirm("Theme enthält eigenes CSS", "Eigenes CSS kann Teile der Oberfläche verändern oder verstecken. Übernimm es nur, wenn du der Quelle vertraust.", "Mit CSS übernehmen"))) x.css = "";
  send("saveTheme", { name: String(d.name).slice(0, 60) || "Importiert", design: x });
  setDesign(x);
  if (current === "design") keepScroll(redraw);
});
function keepScroll(f: () => void): void { const y = page.scrollTop; f(); page.scrollTop = y; }

// ---- Lesezeichen ----
function bookmarks(): HTMLElement {
  const q = h("input", { type: "search", placeholder: "Lesezeichen durchsuchen", "aria-label": "Lesezeichen durchsuchen" }), list = h("div", { class: "list" });
  const edit = async (b: Bookmark) => {
    const r = await modal<Record<string, string>>("Lesezeichen bearbeiten", (done) => {
      const i = [b.title, b.url, b.folder].map((v, k) => h("input", { type: "text", value: v, list: k === 2 ? "folders" : null }));
      return [...["Name", "Adresse", "Ordner"].map((n, k) => h("label", { class: "field" }, h("span", null, n), i[k]!)), folderList(), h("div", { class: "row end" }, btn("Abbrechen", () => done(null)), btn("Speichern", () => done({ t: i[0]!.value.trim(), u: i[1]!.value.trim(), f: i[2]!.value.trim() }), "main"))];
    });
    if (r && URL.canParse(r.u!)) send("editBookmark", { id: b.id, url: r.u, title: r.t, folder: r.f });
    else if (r) toast("Die Adresse ist ungültig. Es wurde nichts geändert.");
  };
  refresh = () => {
    const s = q.value.toLowerCase(), l = S.bookmarks.filter((b) => !s || b.title.toLowerCase().includes(s) || b.url.toLowerCase().includes(s));
    const groups = [...new Set(l.map((b) => b.folder))].sort((a, b) => (a === "" ? -1 : b === "" ? 1 : a.localeCompare(b, "de")));
    list.replaceChildren(...groups.flatMap((g) => {
      const box = h("div", null, l.filter((b) => b.folder === g).map((b) => entry(b.icon, b.title || hostOf(b.url), b.url, b.url, [ib("design", "Bearbeiten", () => void edit(b)), ib("trash", "Löschen", () => send("deleteBookmark", { id: b.id }))], b.id)));
      if (!s) sortable(box, ".entry", () => send("orderBookmarks", { ids: groups.flatMap((x) => (x === g ? [...box.children].map((e) => Number((e as HTMLElement).dataset.id)) : S.bookmarks.filter((b) => b.folder === x).map((b) => b.id))) }));
      return [g ? h("h3", null, g) : "", box];
    }));
    if (!l.length) list.replaceChildren(empty(s ? "Kein Lesezeichen passt zur Suche." : "Noch keine Lesezeichen. Setze sie mit dem Stern in der Werkzeugleiste.", s ? btn("Suche leeren", () => { q.value = ""; refresh?.(); }) : btn("Aus HTML-Datei importieren", () => send("pickBookmarks"))));
  };
  q.addEventListener("input", () => refresh?.());
  refresh();
  return wrap("Lesezeichen", null, h("div", { class: "bar" }, q, btn("Aus HTML-Datei importieren", () => send("pickBookmarks"))), list);
}
function entry(ic: string | null, title: string, sub: string, url: string, extra: Kid[], id?: number): HTMLElement {
  return h("div", { class: "entry", "data-id": id }, favicon(ic, title), h("button", { type: "button", class: "link grow", title: url, onclick: (e: MouseEvent) => send("newTab", { url, background: e.ctrlKey }), onauxclick: (e: MouseEvent) => { if (e.button === 1) send("newTab", { url, background: true }); } }, h("span", { class: "t" }, title), h("span", { class: "u" }, sub)), h("span", { class: "row", "data-nodrag": true }, extra));
}
on("bookmarks", () => { if (current === "bookmarks") refresh?.(); });
on("bookmarkFile", (d) => {
  // DOMParser führt weder Skripte aus noch lädt er Inhalte nach.
  const doc = new DOMParser().parseFromString(d.html, "text/html");
  const items = [...doc.querySelectorAll("a[href]")].map((a) => {
    const dl = a.closest("dl"), head = dl?.previousElementSibling ?? dl?.parentElement?.querySelector(":scope > h3");
    const folder = head && head.tagName === "H3" && !head.hasAttribute("personal_toolbar_folder") ? (head.textContent ?? "").trim().slice(0, 100) : "";
    return { url: a.getAttribute("href") ?? "", title: (a.textContent ?? "").trim().slice(0, 300), folder };
  }).filter((x) => /^https?:/i.test(x.url));
  if (items.length) send("importBookmarks", { items }); else toast("In der Datei stehen keine Lesezeichen.");
});

// ---- Verlauf ----
function history(): HTMLElement {
  const q = h("input", { type: "search", placeholder: "Verlauf durchsuchen", "aria-label": "Verlauf durchsuchen" }), list = h("div", { class: "list" }), more = btn("Ältere anzeigen", () => load(n), "wide");
  let n = 0, day = "", t = 0;
  more.hidden = true;
  const load = (offset: number) => send("history", { q: q.value, offset });
  histFill = (d) => {
    if (d.offset === 0) { list.replaceChildren(); n = 0; day = ""; }
    for (const x of d.items) {
      const dt = new Date(x.ts), k = dt.toLocaleDateString("de-DE", { weekday: "long", day: "numeric", month: "long", year: "numeric" });
      if (k !== day) { day = k; list.append(h("h3", null, k)); }
      const e = entry(x.icon, x.title || hostOf(x.url), x.url, x.url, [h("span", { class: "muted num" }, dt.toLocaleTimeString("de-DE", { hour: "2-digit", minute: "2-digit" })), ib("trash", "Aus Verlauf löschen", () => { send("deleteHistory", { id: x.id }); e.remove(); })]);
      list.append(e);
    }
    n += d.items.length;
    more.hidden = d.items.length < 100;
    if (!n) list.replaceChildren(empty(q.value ? "Kein Eintrag passt zur Suche." : "Der Verlauf ist leer.", q.value ? btn("Suche leeren", () => { q.value = ""; load(0); }) : null));
  };
  q.addEventListener("input", () => { clearTimeout(t); t = window.setTimeout(() => load(0), 150); });
  refresh = () => load(0);
  load(0);
  return wrap("Verlauf", null, h("div", { class: "bar" }, q, btn("Browserdaten löschen", () => void clearDialog())), list, more);
}
let histFill: ((d: any) => void) | null = null;
on("history", (d) => { if (current === "history") histFill?.(d); });
on("cleared", () => { if (current === "history") refresh?.(); });

// ---- Downloads ----
function downloads(): HTMLElement {
  const list = h("div", { class: "list" });
  refresh = () => {
    list.replaceChildren(...S.live.map((d) => h("div", { class: "entry" }, icon("download"), h("div", { class: "grow" }, h("span", { class: "t" }, fileName(d.path)), h("span", { class: "u" }, `${bytes(d.got)}${d.total > 0 ? ` von ${bytes(d.total)}` : ""} · ${d.state}${d.speed > 0 && d.state === "läuft" ? ` · ${bytes(d.speed)}/s` : ""}`), h("i", { class: "bar", style: `--v:${d.total > 0 ? (d.got / d.total) * 100 : 0}%` })),
      d.state === "läuft" ? ib("pause", "Pausieren", () => send("downloadOp", { id: d.id, op: "pause" })) : ib("play", "Fortsetzen", () => send("downloadOp", { id: d.id, op: "resume" })), ib("close", "Abbrechen", () => send("downloadOp", { id: d.id, op: "cancel" })))),
      ...S.stored.map((d) => h("div", { class: "entry" }, icon(d.state === "fertig" ? "check" : "warn"), h("button", { type: "button", class: "link grow", disabled: !d.exists || d.state !== "fertig", title: d.path, onclick: () => send("storedDownloadOp", { id: d.id, op: "open" }) }, h("span", { class: "t" }, fileName(d.path)), h("span", { class: "u" }, `${bytes(d.size)} · ${d.state === "fertig" && !d.exists ? "Datei nicht mehr vorhanden" : d.state} · ${hostOf(d.url)} · ${new Date(d.ts).toLocaleString("de-DE", { dateStyle: "short", timeStyle: "short" })}`)),
        ib("folder", "Im Ordner zeigen", () => send("storedDownloadOp", { id: d.id, op: "show" }), { disabled: !d.exists }), d.state !== "fertig" ? ib("reload", "Erneut laden", () => send("newTab", { url: d.url, background: false })) : null, ib("trash", "Aus Liste entfernen (Datei bleibt)", () => send("storedDownloadOp", { id: d.id, op: "forget" })))));
    if (!S.live.length && !S.stored.length) list.append(empty("Noch keine Downloads."));
  };
  refresh();
  send("downloads");
  return wrap("Downloads", null, list);
}
on("downloads", () => { if (current === "downloads") refresh?.(); });

// ---- Erweiterungen ----
function extensions(): HTMLElement {
  const list = h("div", { class: "list" });
  refresh = () => {
    list.replaceChildren(...S.exts.map((x) => h("div", { class: `extcard${x.enabled ? "" : " off"}` }, x.icon ? h("img", { src: x.icon, width: 40, height: 40, alt: "" }) : icon("puzzle", 40), h("div", { class: "grow" }, h("div", { class: "t" }, x.name, h("small", null, x.version)), h("p", { class: "muted" }, x.description), x.warnings.length ? h("p", { class: "warn" }, `Eingeschränkt: ${x.warnings.join("; ")}.`) : null, h("details", null, h("summary", null, "Berechtigungen"), h("ul", null, x.permissions.length ? x.permissions.map((p) => h("li", null, p)) : h("li", null, "Keine besonderen")))),
      h("div", { class: "row" }, x.options ? btn("Optionen", () => send("extOptions", { id: x.id })) : null, x.fromStore ? btn("Aktualisieren", () => send("extStore", { id: x.id })) : null, btn("Entfernen", () => void removeExt(x)), (() => { const s = sw(x.enabled, (v) => send("extEnable", { id: x.id, on: v })); s.setAttribute("aria-label", `${x.name} einschalten`); return s; })()))));
    if (!S.exts.length) list.append(empty("Noch keine Erweiterungen installiert.", btn("Chrome Web Store öffnen", () => send("newTab", { url: "https://chromewebstore.google.com/", background: false }), "main")));
  };
  refresh();
  return wrap("Erweiterungen", "Im Chrome Web Store erscheint in der Adressleiste der Knopf „Zu Kryvox hinzufügen“.", h("div", { class: "bar" }, btn("Chrome Web Store öffnen", () => send("newTab", { url: "https://chromewebstore.google.com/", background: false })), btn("Aus .crx oder .zip", () => send("extPickFile")), btn("Entpackten Ordner laden", () => send("extPickFolder"))), list);
}
on("exts", (d) => { S.exts = d.exts; if (current === "extensions") refresh?.(); });
on("extBusy", () => toast("Erweiterung wird aus dem Store geladen …"));
on("extError", (d) => { storeReady(); void modal<null>("Erweiterung nicht installiert", (done) => [h("p", null, d.text), h("div", { class: "row end" }, btn("Schließen", () => done(null), "main"))]); });
on("extConfirm", async (d) => {
  const x = d.info as Ext;
  const ok = await modal<boolean>(x.unsupported ? "Erweiterung wird nicht unterstützt" : "Erweiterung hinzufügen?", (done) => [
    h("div", { class: "exthead" }, x.icon ? h("img", { src: x.icon, width: 40, height: 40, alt: "" }) : icon("puzzle", 40), h("div", null, h("strong", null, x.name), h("div", { class: "muted" }, `Version ${x.version}`))),
    x.unsupported ? h("p", { class: "warn" }, x.unsupported) : h("div", { class: "perms" }, h("h3", null, "Berechtigungen"), h("ul", null, x.permissions.length ? x.permissions.map((p) => h("li", null, p)) : h("li", null, "Keine besonderen Berechtigungen"))),
    !x.unsupported && x.warnings.length ? h("p", { class: "warn" }, `Kann eingeschränkt laufen: ${x.warnings.join("; ")}.`) : null,
    h("div", { class: "row end" }, btn(x.unsupported ? "Schließen" : "Abbrechen", () => done(null)), x.unsupported ? null : btn("Hinzufügen", () => done(true), "main")),
  ]);
  send("extConfirm", { token: d.token, ok: ok === true });
  storeReady();
});

// ---- Passwörter importieren ----
const EXPORT: Record<string, [string, string]> = {
  chrome: ["Chrome", "Öffne chrome://password-manager/settings und wähle „Passwörter exportieren“."],
  edge: ["Edge", "Öffne edge://settings/autofill/passwords. Wähle über die drei Punkte „Passwörter exportieren“."],
  opera: ["Opera und Opera GX", "Öffne die Einstellungen und suche nach „Passwörter“. Wähle dort „Passwörter exportieren“."],
  brave: ["Brave", "Öffne brave://password-manager/settings und wähle „Passwörter exportieren“."],
  firefox: ["Firefox", "Öffne about:logins. Wähle über die drei Punkte „Passwörter exportieren“."],
  other: ["Anderer Browser oder Passwortmanager", "Suche in den Einstellungen nach „Passwörter exportieren“ und speichere sie als CSV-Datei."],
};
async function passwordHelp(): Promise<void> {
  const go = await modal<boolean>("Passwörter importieren", (done) => {
    const hint = h("p", null, EXPORT.chrome![1]);
    const names = Object.fromEntries(Object.entries(EXPORT).map(([k, v]) => [k, v[0]]));
    return [line("Bisheriger Browser", select("chrome", names, (v) => { hint.textContent = EXPORT[v]![1]; })), hint,
      h("p", { class: "muted" }, "Wähle danach hier die gespeicherte Datei. Passkeys lassen sich so nicht übertragen."),
      h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => done(null) }, "Abbrechen"), h("button", { type: "button", class: "btn main", onclick: () => done(true), "data-first": true }, "CSV-Datei wählen"))];
  });
  if (go) send("pickPasswords");
}
on("passwordFile", async (d) => {
  const n = d.count === 1 ? "1 Passwort" : `${d.count} Passwörter`;
  const r = await modal<{ delete: boolean }>(`${n} importieren?`, (done) => {
    // Übersprungene Zeilen gäbe es sonst nirgends mehr.
    const del = h("input", { type: "checkbox", checked: !d.skipped });
    return [h("p", null, `Gefunden in „${d.file}“.${d.skipped ? ` ${d.skipped === 1 ? "1 Zeile wird" : `${d.skipped} Zeilen werden`} übersprungen (doppelt, ohne Passwort oder ohne passende Website).` : ""}`),
      h("p", null, "Kryvox startet dafür kurz neu. Deine Tabs kommen wieder, private Fenster werden geschlossen. Schon gespeicherte Anmeldungen bleiben unverändert."),
      S.settings.savePasswords ? null : h("p", null, "Das Speichern und Ausfüllen von Passwörtern wird dabei eingeschaltet."),
      h("div", { class: "checks" }, h("label", null, del, "CSV-Datei danach endgültig löschen (sie enthält alle Passwörter lesbar)")),
      h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => done(null) }, "Abbrechen"), h("button", { type: "button", class: "btn main", onclick: () => done({ delete: del.checked }), "data-first": true }, "Importieren und neu starten"))];
  });
  if (r) send("importPasswords", r); else send("dropPasswords");
});
on("passwordsImported", (d) => {
  const text = !d.ok ? "Es wurde nichts übernommen, und deine CSV-Datei ist noch da. Starte Kryvox neu und versuche es noch einmal."
    : [d.added === 1 ? "1 Passwort ist jetzt in Kryvox gespeichert." : `${d.added} Passwörter sind jetzt in Kryvox gespeichert.`, d.existing ? `${d.existing} ${d.existing === 1 ? "war" : "waren"} schon vorhanden und ${d.existing === 1 ? "blieb" : "blieben"} unverändert.` : "",
      d.file === 1 ? "Die CSV-Datei ist gelöscht." : d.file === 2 ? "Die CSV-Datei konnte nicht gelöscht werden. Lösche sie bitte selbst." : "Die CSV-Datei enthält alle Passwörter lesbar. Lösche sie, wenn du sie nicht mehr brauchst."].filter(Boolean).join(" ");
  void modal(d.ok ? "Import abgeschlossen" : "Import nicht möglich", (done) => [h("p", null, text), h("div", { class: "row end" }, h("button", { type: "button", class: "btn main", onclick: () => done(null) }, "Schließen"))]);
});

// ---- Desktop-Apps ----
function apps(): HTMLElement {
  const list = h("div", { class: "list" });
  refresh = () => {
    list.replaceChildren(...S.apps.map((x) => h("div", { class: "entry" }, favicon(x.icon, x.name, 32), h("button", { type: "button", class: "link grow", title: x.url, onclick: () => send("appOpen", { id: x.id }) }, h("span", { class: "t" }, x.name), h("span", { class: "u" }, x.url)),
      h("span", { class: "row" }, btn("Öffnen", () => send("appOpen", { id: x.id })), ib("trash", `${x.name} entfernen`, async () => { if (await confirm(`„${x.name}“ entfernen?`, "App und Verknüpfungen verschwinden. Deine Anmeldung auf der Website bleibt bestehen.", "App entfernen", true)) send("appRemove", { id: x.id }); })))));
    if (!S.apps.length) list.append(empty("Noch keine Apps. Öffne eine Website und wähle in der Werkzeugleiste „Teilen“ und dann „Als Desktop-App speichern“.", btn("YouTube Music öffnen", () => send("newTab", { url: "https://music.youtube.com/", background: false }))));
  };
  refresh();
  return wrap("Desktop-Apps", "Websites mit eigenem Fenster, Symbol und Platz in der Taskleiste.", list);
}
on("apps", (d) => { S.apps = d.apps; if (current === "apps") refresh?.(); });

// ---- Über ----
function about(): HTMLElement {
  return h("div", { class: "wrap about" }, logo(120), h("h1", null, "Kryvox"), h("p", { class: "muted" }, `Version ${boot.version}`), h("dl", null, h("dt", null, "WebView2-Laufzeit"), h("dd", null, boot.runtime), h("dt", null, "Datenordner"), h("dd", null, boot.dataDir), h("dt", null, "Technik"), h("dd", null, "Rust, Win32 und Microsoft WebView2")),
    h("p", { class: "muted" }, "Eigenständiges Projekt, nicht mit Opera oder Microsoft verbunden."));
}
on("settings", () => { if (current === "settings") refresh?.(); });
export const currentPage = () => current;
export const isWeb = () => !isInternal(active()?.url ?? "kryvox://");
