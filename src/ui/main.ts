import { validate } from "../core/validator";
import type { GenConfig } from "../core/types";
import { generateInterchange } from "../gen/generate";
import { renderInterchange, type ColorMode } from "../render";
import { downloadSvg } from "./export";

interface UiConfig extends GenConfig {
  labels: boolean;
  debug: boolean;
  colorMode: ColorMode;
}

const viewport = document.querySelector<HTMLElement>("#viewport")!;
const sidebar = document.querySelector<HTMLElement>("#sidebar")!;

function configFromHash(): UiConfig {
  const p = new URLSearchParams(location.hash.slice(1));
  const colorMode = p.get("color");
  return {
    n: clamp(Number(p.get("n") ?? 8), 2, 12),
    seed: Number(p.get("seed") ?? 1) >>> 0,
    placement: p.get("placement") === "random" ? "random" : "even",
    uTurns: p.get("uturns") === "1",
    labels: p.get("labels") !== "0",
    debug: p.get("debug") === "1",
    colorMode:
      colorMode === "destination" || colorMode === "mono" ? colorMode : "origin",
  };
}

function hashFromConfig(c: UiConfig): string {
  return (
    `n=${c.n}&seed=${c.seed}&placement=${c.placement}&uturns=${c.uTurns ? 1 : 0}` +
    `&labels=${c.labels ? 1 : 0}&debug=${c.debug ? 1 : 0}&color=${c.colorMode}`
  );
}

function clamp(x: number, lo: number, hi: number): number {
  return Number.isFinite(x) ? Math.min(hi, Math.max(lo, Math.round(x))) : lo;
}

let lastSvg = "";
let lastConfig: UiConfig = configFromHash();

function render(): void {
  const config = configFromHash();
  lastConfig = config;
  const ic = generateInterchange(config);
  const violations = validate(ic.topology.graph);
  if (violations.length > 0) {
    console.error("generator produced an invalid interchange", violations);
  }
  lastSvg = renderInterchange(ic, {
    labels: config.labels,
    debug: config.debug,
    colorMode: config.colorMode,
  });
  viewport.innerHTML = lastSvg;
  buildSidebar(config);
}

function buildSidebar(config: UiConfig): void {
  sidebar.innerHTML = `
    <h1>Spaghetti Junction</h1>
    <p class="hint">Every entrance reaches every exit. No lights, no roundabouts, no weaving.</p>
    <div class="row">
      <label>Roads <span id="nval">${config.n}</span>
        <input id="n" type="range" min="2" max="12" value="${config.n}"></label>
      <label>Seed <input id="seed" type="number" min="0" value="${config.seed}">
        <button id="dice" title="random seed">🎲</button></label>
      <label>Placement
        <select id="placement">
          <option value="even" ${config.placement === "even" ? "selected" : ""}>even</option>
          <option value="random" ${config.placement === "random" ? "selected" : ""}>random</option>
        </select>
      </label>
      <label>Color by
        <select id="color">
          <option value="origin" ${config.colorMode === "origin" ? "selected" : ""}>origin</option>
          <option value="destination" ${config.colorMode === "destination" ? "selected" : ""}>destination</option>
          <option value="mono" ${config.colorMode === "mono" ? "selected" : ""}>mono</option>
        </select>
      </label>
      <label>U-turns <input id="uturns" type="checkbox" ${config.uTurns ? "checked" : ""}></label>
      <label>Labels <input id="labels" type="checkbox" ${config.labels ? "checked" : ""}></label>
      <label>Debug overlay <input id="debug" type="checkbox" ${config.debug ? "checked" : ""}></label>
      <button id="export">Export SVG</button>
      <a href="/gallery.html" class="hint">seed gallery →</a>
    </div>`;

  const read = (): UiConfig => ({
    n: clamp(Number((byId("n") as HTMLInputElement).value), 2, 12),
    seed: Number((byId("seed") as HTMLInputElement).value) >>> 0,
    placement: (byId("placement") as HTMLSelectElement).value === "random" ? "random" : "even",
    uTurns: (byId("uturns") as HTMLInputElement).checked,
    labels: (byId("labels") as HTMLInputElement).checked,
    debug: (byId("debug") as HTMLInputElement).checked,
    colorMode: (byId("color") as HTMLSelectElement).value as ColorMode,
  });
  const apply = () => {
    const next = hashFromConfig(read());
    if (`#${next}` !== location.hash) location.hash = next;
  };
  for (const id of ["n", "seed", "placement", "color", "uturns", "labels", "debug"]) {
    byId(id).addEventListener("change", apply);
  }
  byId("n").addEventListener("input", () => {
    byId("nval").textContent = (byId("n") as HTMLInputElement).value;
  });
  byId("dice").addEventListener("click", () => {
    (byId("seed") as HTMLInputElement).value = String(Math.floor(Math.random() * 1e6));
    apply();
  });
  byId("export").addEventListener("click", () => {
    const c = lastConfig;
    downloadSvg(lastSvg, `spaghetti-n${c.n}-seed${c.seed}.svg`);
  });
}

function byId(id: string): HTMLElement {
  return sidebar.querySelector(`#${id}`)!;
}

window.addEventListener("hashchange", render);
render();
