import { S, on, send } from "./core";
import { D, adopt, apply, play } from "./design";
import { bookmark, build, findBar, onState, renderBookbar, renderSide, renderTabs, renderToolbar, toggleSide } from "./chrome";
import { controlPanel } from "./control";
import { closeFloats, isPrivate, sync, toast } from "./overlay";
import { lenses } from "./lens";
import { clearDialog, redraw, showPage } from "./pages";

document.documentElement.dataset.private = isPrivate() ? "on" : "off";
apply();
build();
lenses();

let first = true;
let struct = "";
const structure = () => [D.tabPos, D.sidebar, D.material === "solid", D.logo, D.logoFile, D.toolbar.map((t) => t.id + t.on).join()].join("|");
struct = structure();

on("state", (d) => {
  const n = S.tabs.length, had = S.active;
  Object.assign(S, { tabs: d.tabs, active: d.active, closed: d.closed, maximized: d.maximized, fullscreen: d.fullscreen, panel: d.panel });
  if (!first && S.tabs.length !== n) play(S.tabs.length > n ? "tabOpen" : "tabClose");
  if (had !== S.active) closeFloats();
  onState();
  showPage();
  if (first) {
    first = false;
    requestAnimationFrame(() => requestAnimationFrame(() => send("painted")));
  }
});
on("icons", (d) => { S.icons = d.icons; renderTabs(); });
on("icon", (d) => { if (d.data) S.icons[d.id] = d.data; else delete S.icons[d.id]; renderTabs(); });
on("settings", (d) => {
  S.settings = d.settings;
  if (adopt(S.settings.design)) redraw();
  renderBookbar();
  renderSide();
  renderToolbar();
  sync();
});
on("exts", () => renderToolbar(true));
on("design", () => {
  const s = structure();
  if (s !== struct) { struct = s; build(); }
  lenses();
  sync();
});
on("toast", (d) => toast(d.text));
on("sound", (d) => play(d.name));
on("action", (d) => {
  switch (d.name) {
    case "focusAddress": document.getElementById("address")?.focus(); break;
    case "find": findBar(); break;
    case "bookmarkPage": void bookmark(); break;
    case "controlPanel": { const a = document.getElementById("ctl") ?? document.querySelector('[data-id="control"]') ?? document.getElementById("address"); if (a) controlPanel(a); break; }
    case "toggleSidebar": toggleSide(); break;
    case "clearData": void clearDialog(); break;
  }
});
addEventListener("contextmenu", (e) => { if (!(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) e.preventDefault(); });
addEventListener("dragover", (e) => e.preventDefault());
addEventListener("drop", (e) => e.preventDefault());
send("ready");
send("apps");
