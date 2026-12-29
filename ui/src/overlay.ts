// Schwebende Flächen und die Meldung ihrer Position an Rust, das sie aus der Seite ausspart.
import { S, active, h, icon, isInternal, on, send } from "./core";
import { D, play } from "./design";
import { isGlass, lensNow } from "./lens";
import { morphIn, morphOut } from "./motion";

export const layer = document.getElementById("layer")!;
let last = "";
let queued = false;

/** Meldet Seitenbereich, Panel und Überlagerungen, wenn sich etwas geändert hat. */
export function sync(): void {
  if (queued) return;
  queued = true;
  requestAnimationFrame(() => {
    queued = false;
    const c = document.getElementById("content"), p = document.getElementById("panel-slot");
    if (!c) return;
    const k = devicePixelRatio, W = innerWidth, H = innerHeight, r = c.getBoundingClientRect(), n = (v: number) => Math.round(v * k);
    let panel = null;
    if (p) {
      const q = p.getBoundingClientRect(), right = document.documentElement.dataset.side === "right";
      panel = { right, off: n(right ? W - q.right : q.left), width: n(q.width), top: n(q.top), bottom: n(H - q.bottom) };
    }
    // Bis der Schnappschuss da ist, bleibt die Seite sichtbar und nur der Dialog liegt darüber.
    const wait = shot === "wait", rad = D.material === "solid" || S.fullscreen ? 0 : n(D.round * 0.8);
    const overlays = [...document.querySelectorAll<HTMLElement>(wait ? ".float,.dialog" : ".float")].filter((e) => e.offsetWidth > 0).slice(0, 24).map((e) => {
      // Ohne laufende Verformung messen: Die Fläche gilt sofort in Endgröße.
      const x = Math.floor(e.offsetLeft * k), y = Math.floor(e.offsetTop * k);
      return [x, y, Math.ceil(e.offsetWidth * k), Math.ceil(e.offsetHeight * k), n(parseFloat(getComputedStyle(e).borderTopLeftRadius) || 0)];
    });
    const layout = { content: [n(r.left), n(r.top), n(W - r.right), n(H - r.bottom)], panel, radius: rad, overlays, modal: !wait && !!document.querySelector(".scrim, .grabbing") };
    const t = JSON.stringify(layout);
    if (t !== last) { last = t; send("layout", { layout }); }
  });
}
new ResizeObserver(sync).observe(document.documentElement);
const sizes = new ResizeObserver(sync);
new MutationObserver((l) => {
  for (const m of l) for (const e of m.addedNodes) if (e instanceof HTMLElement) sizes.observe(e);
  dropShot();
  sync();
}).observe(layer, { childList: true, subtree: true, attributes: true, attributeFilter: ["style", "class", "hidden"] });
export const watch = (e: Element) => sizes.observe(e);

// ---- Schnappschuss der Webseite: Glas und Dialoge zeigen, was wirklich dahinter liegt ----
let shot: "" | "wait" | "on" = "";
let shotTimer = 0;
const pic = h("div", { id: "shot" });
export function snapshot(): void {
  if (shot || isInternal(active()?.url ?? "kryvox://") || !active()?.loaded) return;
  shot = "wait";
  send("backdrop");
  clearTimeout(shotTimer);
  shotTimer = window.setTimeout(() => { if (shot === "wait") { shot = "on"; sync(); } }, 400);
}
function dropShot(): void {
  if (!shot || layer.childElementCount || dragging) return;
  shot = "";
  pic.remove();
  pic.style.backgroundImage = "";
}
on("backdrop", (d) => {
  if (!shot) return;
  const i = new Image(), url = `shot.jpg?${Number(d.n)}`;
  i.onload = () => { if (!shot) return; pic.style.backgroundImage = `url(${i.src})`; document.getElementById("content")?.append(pic); shot = "on"; sync(); };
  i.src = url;
});

type Closer = () => void;
let open: { el: HTMLElement; anchor: Element | null; close: Closer }[] = [];
export function closeFloats(keep?: Element): void {
  for (const o of [...open]) if (!keep || !o.el.contains(keep)) o.close();
}
addEventListener("blur", () => setTimeout(() => { if (!document.hasFocus()) closeFloats(); }, 0));
addEventListener("pointerdown", (e) => {
  const t = e.target as Element;
  const label = (e?: Element | null) => e?.id || e?.getAttribute("aria-label") || "";
  for (const o of [...open]) {
    const b = t.closest("button");
    if (!o.el.contains(t) && !o.anchor?.contains(t) && !(b && label(b) && label(b) === label(o.anchor))) o.close();
  }
}, true);
addEventListener("keydown", (e) => {
  if (e.key === "Escape" && open.length) { e.preventDefault(); e.stopPropagation(); const o = open[open.length - 1]!; o.close(); (o.anchor as HTMLElement | null)?.focus?.(); }
}, true);

export interface Float { el: HTMLElement; close: Closer }
/** Öffnet eine Fläche an einem Anker oder Punkt. Erneuter Aufruf mit demselben Anker schließt sie. */
export function float(el: HTMLElement, at: Element | { x: number; y: number }, opt: { side?: boolean; onclose?: Closer } = {}): Float | null {
  const anchor = at instanceof Element ? at : null;
  // Die Werkzeugleiste baut ihre Knöpfe neu auf; der Name bleibt dabei gleich.
  const name = anchor?.id || anchor?.getAttribute("aria-label");
  const same = anchor && open.find((o) => o.anchor === anchor || (!!name && name === (o.anchor?.id || o.anchor?.getAttribute("aria-label"))));
  if (same) { same.close(); return null; }
  closeFloats(anchor ?? undefined);
  el.classList.add("float");
  if (isGlass()) snapshot();
  layer.append(el);
  let rect = anchor?.getBoundingClientRect();
  const place = () => {
    if (anchor?.isConnected) rect = anchor.getBoundingClientRect();
    const w = el.offsetWidth, ht = el.offsetHeight, m = 8;
    let x: number, y: number;
    if (rect) {
      const r = rect;
      if (opt.side) { x = r.right + 8 + w > innerWidth ? r.left - w - 8 : r.right + 8; y = r.top; }
      else { x = r.left + w > innerWidth - m ? r.right - w : r.left; y = r.bottom + 6; }
    } else ({ x, y } = at as { x: number; y: number });
    el.style.left = `${Math.max(m, Math.min(x, innerWidth - w - m))}px`;
    el.style.top = `${Math.max(m, Math.min(y, innerHeight - ht - m))}px`;
  };
  place();
  if (isGlass()) lensNow();
  morphIn(el, rect);
  const ro = new ResizeObserver(place);
  ro.observe(el);
  const f = {
    el, anchor, close: () => {
      if (!open.includes(f)) return;
      open = open.filter((o) => o !== f);
      ro.disconnect();
      morphOut(el, () => el.remove());
      anchor?.removeAttribute("data-open");
      opt.onclose?.();
    },
  };
  anchor?.setAttribute("data-open", "");
  open.push(f);
  return f;
}

export interface Item { label: string; icon?: string; hint?: string; run?: () => void; danger?: boolean; off?: boolean }
export function menu(at: Element | { x: number; y: number }, items: (Item | null)[]): void {
  const box = h("div", { class: "menu", role: "menu" });
  for (const it of items) {
    if (!it) { box.append(h("hr")); continue; }
    box.append(h("button", { type: "button", role: "menuitem", class: it.danger ? "danger" : "", disabled: !!it.off, onclick: () => { f?.close(); it.run?.(); } },
      it.icon ? icon(it.icon, 16) : h("span", { class: "gap" }), h("span", null, it.label), it.hint ? h("kbd", null, it.hint) : null));
  }
  box.addEventListener("keydown", (e) => {
    const l = [...box.querySelectorAll<HTMLButtonElement>("button:enabled")], i = l.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "ArrowDown") l[(i + 1) % l.length]?.focus();
    else if (e.key === "ArrowUp") l[(i - 1 + l.length) % l.length]?.focus();
    else return;
    e.preventDefault();
  });
  const f = float(box, at);
  box.querySelector<HTMLButtonElement>("button:enabled")?.focus();
}

let toastBox: HTMLElement | null = null;
export function toast(text: string): void {
  toastBox?.remove();
  const t = (toastBox = h("div", { class: "toast float", role: "status" }, text));
  layer.append(t);
  morphIn(t);
  setTimeout(() => morphOut(t, () => t.remove()), 3800);
}

/** Dialog über der ganzen Oberfläche. Liefert beim Schließen `null`, sonst den Wert von `done`. */
export function modal<T>(title: string, build: (done: (v: T | null) => void) => (Node | string | null)[]): Promise<T | null> {
  return new Promise((res) => {
    const before = document.activeElement as HTMLElement | null;
    const from = before?.closest("button")?.getBoundingClientRect();
    closeFloats();
    snapshot();
    const done = (v: T | null) => { scrim.remove(); removeEventListener("keydown", key, true); before?.focus?.(); sync(); res(v); };
    const box = h("div", { class: "dialog", role: "dialog", "aria-modal": "true", "aria-label": title }, h("h2", null, title));
    const scrim = h("div", { class: "scrim", onpointerdown: (e: Event) => { if (e.target === scrim) done(null); } }, box);
    for (const c of build(done)) if (c) box.append(c);
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") { e.stopPropagation(); e.preventDefault(); done(null); }
      if (e.key === "Tab") {
        const l = [...box.querySelectorAll<HTMLElement>("button:enabled,input,select,textarea")];
        const a = l[0], b = l[l.length - 1];
        if (e.shiftKey && document.activeElement === a) { e.preventDefault(); b?.focus(); }
        else if (!e.shiftKey && document.activeElement === b) { e.preventDefault(); a?.focus(); }
      }
    };
    addEventListener("keydown", key, true);
    layer.append(scrim);
    if (isGlass()) lensNow();
    morphIn(box, from);
    (box.querySelector<HTMLElement>("[data-first]") ?? box.querySelector<HTMLElement>("input,button"))?.focus();
  });
}
export const confirm = (title: string, text: string, yes: string, danger = false): Promise<boolean> =>
  modal<boolean>(title, (done) => [
    h("p", null, text),
    h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => done(null), "data-first": danger }, "Abbrechen"),
      h("button", { type: "button", class: danger ? "btn danger" : "btn main", onclick: () => done(true), "data-first": !danger }, yes)),
  ]).then((v) => v === true);

export function form(title: string, fields: { key: string; label: string; value: string; hint?: string }[], yes: string): Promise<Record<string, string> | null> {
  return modal<Record<string, string>>(title, (done) => {
    const inputs = fields.map((f) => h("input", { type: "text", value: f.value, placeholder: f.hint, spellcheck: "false" }));
    const ok = () => done(Object.fromEntries(fields.map((f, i) => [f.key, inputs[i]!.value.trim()])));
    return [h("form", { onsubmit: (e: Event) => { e.preventDefault(); ok(); } },
      fields.map((f, i) => h("label", { class: "field" }, h("span", null, f.label), inputs[i]!)),
      h("div", { class: "row end" }, h("button", { type: "button", class: "btn", onclick: () => done(null) }, "Abbrechen"), h("button", { type: "submit", class: "btn main" }, yes)))];
  });
}

/** Sortieren per Ziehen. Die Reihenfolge im DOM ändert sich schon beim Ziehen. */
export let dragging = false;
export function sortable(box: HTMLElement, sel: string, done: (el: HTMLElement, index: number) => void, handle?: string): void {
  box.addEventListener("pointerdown", (e) => {
    const t = e.target as HTMLElement, el = t.closest<HTMLElement>(sel);
    if (e.button !== 0 || !el || !box.contains(el) || (handle ? !t.closest(handle) : !!t.closest("[data-nodrag]"))) return;
    let ox = e.clientX, oy = e.clientY, active = false;
    const move = (m: PointerEvent) => {
      if (!active) {
        if (Math.hypot(m.clientX - ox, m.clientY - oy) < 6) return;
        active = dragging = true;
        box.setPointerCapture(e.pointerId);
        el.classList.add("dragged");
        document.body.classList.add("grabbing");
        snapshot();
        sync();
      }
      const over = [...box.querySelectorAll<HTMLElement>(sel)].find((o) => {
        if (o === el) return false;
        const r = o.getBoundingClientRect();
        return m.clientX >= r.left && m.clientX <= r.right && m.clientY >= r.top && m.clientY <= r.bottom;
      });
      if (over) {
        const l = [...box.querySelectorAll<HTMLElement>(sel)], a = el.getBoundingClientRect();
        el.style.transform = "";
        if (l.indexOf(over) > l.indexOf(el)) over.after(el); else over.before(el);
        const b = el.getBoundingClientRect();
        ox = m.clientX - (a.left - b.left);
        oy = m.clientY - (a.top - b.top);
      }
      el.style.transform = `translate(${m.clientX - ox}px,${m.clientY - oy}px)`;
    };
    const up = () => {
      removeEventListener("pointermove", move);
      removeEventListener("pointerup", up);
      removeEventListener("pointercancel", up);
      if (!active) return;
      dragging = false;
      el.style.transform = "";
      el.classList.remove("dragged");
      document.body.classList.remove("grabbing");
      dropShot();
      addEventListener("click", (c) => { c.stopPropagation(); c.preventDefault(); }, { capture: true, once: true });
      setTimeout(() => dispatchEvent(new Event("click")), 0);
      sync();
      done(el, [...box.querySelectorAll<HTMLElement>(sel)].indexOf(el));
    };
    addEventListener("pointermove", move);
    addEventListener("pointerup", up);
    addEventListener("pointercancel", up);
  });
}
addEventListener("click", (e) => { if ((e.target as Element | null)?.closest?.("button")) play("click"); });
/** Färbt die Spur eines Reglers bis zum Griff. */
export function fill<T extends HTMLInputElement>(e: T): T {
  const f = () => { const a = Number(e.min), b = Number(e.max); e.style.setProperty("--p", `${b > a ? ((Number(e.value) - a) / (b - a)) * 100 : 0}%`); };
  e.addEventListener("input", f);
  queueMicrotask(f);
  return e;
}
export const isPrivate = () => window.__BOOT__.private;
export const settings = () => S.settings;
