// Fließende Bewegungen: Federkurven, Übergänge vom Knopf ins Menü und gleitende Auswahl.
import { D } from "./design";

const calm = matchMedia("(prefers-reduced-motion: reduce)");
export const moving = () => D.animations && D.morph !== "off" && !calm.matches;

/** Gedämpfte Feder als CSS-Kurve. So rechnet der Compositor, nicht das Skript. */
function spring(damping: number, turns: number): string {
  const n = 28, p: string[] = [];
  for (let i = 0; i <= n; i++) {
    const t = i / n;
    p.push((1 - Math.exp(-damping * t) * Math.cos(turns * t)).toFixed(4));
  }
  p[n] = "1";
  return `linear(${p.join(",")})`;
}
const CURVES = { gentle: { easing: spring(8, 4), duration: 380 }, bouncy: { easing: spring(6.2, 9), duration: 560 } };
const curve = () => CURVES[D.morph === "bouncy" ? "bouncy" : "gentle"];

/** Lässt eine Fläche aus ihrem Knopf herauswachsen. */
export function morphIn(el: HTMLElement, from?: DOMRect | null): void {
  if (!moving()) return;
  const r = el.getBoundingClientRect();
  if (!r.width || !r.height) return;
  let start = "scale(.9)";
  if (from?.width) {
    const dx = from.left + from.width / 2 - (r.left + r.width / 2), dy = from.top + from.height / 2 - (r.top + r.height / 2);
    start = `translate(${dx}px,${dy}px) scale(${Math.max(0.12, Math.min(1, from.width / r.width))},${Math.max(0.12, Math.min(1, from.height / r.height))})`;
  }
  const c = curve();
  el.animate([{ transform: start }, { transform: "none" }], c);
  el.animate([{ opacity: 0 }, { opacity: 1 }], { duration: c.duration * 0.3, easing: "ease-out" });
}
/** Zieht eine Fläche zusammen und ruft danach `done`. */
export function morphOut(el: HTMLElement, done: () => void): void {
  if (!moving() || document.hidden) return done();
  el.inert = true;
  const a = el.animate([{ opacity: 1, transform: "none" }, { opacity: 0, transform: "scale(.94)" }], { duration: 110, easing: "ease-in", fill: "forwards" });
  a.onfinish = a.oncancel = done;
}

const seen = new WeakMap<Element, { x: number; y: number; w: number; h: number; el: Element }>();
/** Die Markierung (`::before`) gleitet vom vorigen zum neuen Eintrag und dehnt sich unterwegs. */
export function glide(box: Element, el: Element | null | undefined, id: Element = box): void {
  if (!el) return;
  const b = box.getBoundingClientRect(), r = el.getBoundingClientRect();
  const n = { x: r.left + r.width / 2 - b.left + box.scrollLeft, y: r.top + r.height / 2 - b.top + box.scrollTop, w: r.width, h: r.height, el };
  const o = seen.get(id);
  seen.set(id, n);
  if (!o || !n.w || !o.w || o.el === el || !moving() || document.documentElement.dataset.float !== "on") return;
  const dx = o.x - n.x, dy = o.y - n.y, far = Math.hypot(dx, dy);
  if (far < 2) return;
  const flat = Math.abs(dx) >= Math.abs(dy), pull = 1 + Math.min(0.35, far / 900), thin = 0.86;
  const c = curve();
  el.animate([
    { transform: `translate(${dx}px,${dy}px) scale(${o.w / n.w},${o.h / n.h})` },
    { transform: `translate(${dx * 0.4}px,${dy * 0.4}px) scale(${flat ? pull : thin},${flat ? thin : pull})`, offset: 0.3 },
    { transform: "none" },
  ], { duration: c.duration, easing: c.easing, pseudoElement: "::before" });
}
