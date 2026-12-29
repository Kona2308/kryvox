// Control-Panel mit echten Messwerten und Hot Tabs.
import { S, bytes, favicon, h, ib, icon, on, patch, pct, send } from "./core";
import { fill, float } from "./overlay";
import { titleOf } from "./chrome";

interface Row { key: string; cpu: number; mem: number; shared: boolean }
interface M { sysCpu: number; ramTotal: number; ramUsed: number; cpu: number; mem: number; rows: Row[]; parts: { kind: string; cpu: number; mem: number }[]; procs: number }
const hist: { cpu: number; mem: number }[] = [];
let draw: ((m: M) => void) | null = null;
on("metrics", (m: M) => { hist.push({ cpu: m.sysCpu, mem: (m.ramUsed / m.ramTotal) * 100 }); if (hist.length > 60) hist.shift(); draw?.(m); });

export function controlPanel(at: Element, side = false): void {
  const st = S.settings;
  const meter = (label: string) => {
    const v = h("b", { class: "num" }, "–"), sub = h("span", { class: "muted" }, "Messung läuft"), line = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    line.setAttribute("viewBox", "0 0 59 100");
    line.setAttribute("preserveAspectRatio", "none");
    line.innerHTML = '<path class="a"/><path class="l" vector-effect="non-scaling-stroke"/>';
    return { el: h("div", { class: "meter" }, h("span", null, label), v, line as unknown as Node, sub), set: (big: string, small: string, k: "cpu" | "mem") => {
      v.textContent = big; sub.textContent = small;
      const p = hist.map((x, i) => `${59 - (hist.length - 1 - i)},${(100 - x[k]).toFixed(1)}`);
      line.querySelector(".l")!.setAttribute("d", p.length > 1 ? `M${p.join("L")}` : "");
      line.querySelector(".a")!.setAttribute("d", p.length > 1 ? `M${60 - hist.length},100L${p.join("L")}L59,100Z` : "");
    } };
  };
  const cpu = meter("CPU"), ram = meter("RAM"), own = h("p", { class: "muted" }), list = h("div", { class: "hot" }), max = Math.max(2048, 1024 * Math.round((navigator as any).deviceMemory ?? 8));
  const out = h("output", { class: "num" }), range = h("input", { type: "range", min: 512, max: String(max), step: 256, "aria-label": "RAM-Ziel" });
  range.value = String(st.ramTargetMb);
  fill(range);
  const show = () => { out.textContent = bytes(Number(range.value) * 1048576); range.disabled = !st.ramTargetOn; };
  range.addEventListener("input", show);
  range.addEventListener("change", () => patch({ ramTargetMb: Number(range.value) }));
  const onoff = h("input", { type: "checkbox", class: "sw", checked: st.ramTargetOn, onchange: () => { patch({ ramTargetOn: onoff.checked }); show(); } });
  const unload = h("input", { type: "checkbox", class: "sw", checked: st.ramUnload, onchange: () => patch({ ramUnload: unload.checked }) });
  show();
  const box = h("div", { class: "pop control" }, h("h3", null, "Control-Panel"), h("div", { class: "meters" }, cpu.el, ram.el), own,
    h("label", { class: "line" }, h("span", null, "RAM-Ziel für Kryvox"), out, onoff), range,
    h("label", { class: "line small" }, h("span", null, "Tabs auch ganz entladen, wenn Schlafen nicht reicht"), unload),
    h("h4", null, "Hot Tabs"), list);
  draw = (m) => {
    cpu.set(pct(m.sysCpu), `Kryvox: ${pct(m.cpu)}`, "cpu");
    ram.set(pct((m.ramUsed / m.ramTotal) * 100), `${bytes(m.ramUsed)} von ${bytes(m.ramTotal)}`, "mem");
    if (Number(range.max) !== Math.round(m.ramTotal / 1048576 / 256) * 256) { const v = st.ramTargetMb; range.max = String(Math.round(m.ramTotal / 1048576 / 256) * 256); range.value = String(v); show(); }
    const over = st.ramTargetOn && m.mem > st.ramTargetMb * 1048576;
    own.textContent = `Kryvox nutzt ${bytes(m.mem)} in ${m.procs} Prozessen.${over ? " Über dem Ziel, inaktive Tabs werden schlafen gelegt." : ""}`;
    const rows = m.rows.map((r) => {
      const [kind, , id] = r.key.split(":"), t = kind === "tab" ? S.tabs.find((x) => x.id === Number(id)) : null, p = kind === "panel" ? S.settings.sidebar.find((x) => x.id === id) : null;
      const w = kind === "app" ? S.apps.find((x) => x.id === id) : null;
      return t || p || w ? { r, t, w, name: t ? titleOf(t) : p ? `Panel: ${p.name}` : `App: ${w!.name}` } : null;
    }).filter((x) => x !== null).sort((a, b) => b.r.mem - a.r.mem);
    const top = Math.max(1, ...rows.map((x) => x.r.mem));
    list.replaceChildren(...rows.map(({ r, t, w, name }) => h("div", { class: "hrow", style: `--v:${(r.mem / top) * 100}%` }, t ? favicon(S.icons[t.id], name) : icon("external", 16), h("span", { class: "t", title: name }, name), t?.sleeping ? icon("moon", 13) : null,
      h("span", { class: "num", title: r.shared ? "Dieser Prozess wird von mehreren Tabs gemeinsam genutzt." : "" }, `${r.shared ? "geteilt " : ""}${bytes(r.mem)}`), h("span", { class: "num cpu" }, pct(r.cpu)),
      t ? ib("moon", "Schlafen legen", () => send("sleepTab", { id: t.id }), { disabled: t.id === S.active || t.sleeping }) : null, t ? ib("close", "Tab beenden (bleibt in der Leiste)", () => send("killTab", { id: t.id })) : w ? null : ib("close", "Panel schließen", () => send("panel", { id: null })))));
    if (!rows.length) list.append(h("p", { class: "muted" }, "Gerade ist keine Webseite geladen."));
    const rest = m.parts.filter((p) => p.kind !== "renderer").reduce((a, p) => a + p.mem, 0);
    list.append(h("p", { class: "muted" }, `Browserkern, Grafik und Oberfläche: ${bytes(rest)}`));
  };
  if (float(box, at, { side, onclose: () => { draw = null; send("metrics", { on: false }); } })) send("metrics", { on: true });
}
