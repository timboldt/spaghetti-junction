import { generateInterchange } from "./gen/generate";
import { renderInterchange } from "./render";

const grid = document.querySelector<HTMLElement>("#grid")!;
const nInput = document.querySelector<HTMLInputElement>("#n")!;
const placementInput = document.querySelector<HTMLSelectElement>("#placement")!;

function render(): void {
  const n = Math.min(12, Math.max(2, Number(nInput.value) || 8));
  const placement = placementInput.value === "even" ? "even" : "random";
  grid.innerHTML = "";
  for (let seed = 1; seed <= 12; seed++) {
    const svg = renderInterchange(
      generateInterchange({ n, seed, placement, uTurns: false }),
      { labels: false },
    );
    const fig = document.createElement("figure");
    fig.innerHTML = `${svg}<figcaption>n=${n} seed=${seed} ${placement}</figcaption>`;
    fig.querySelector("svg")!.removeAttribute("width");
    fig.querySelector("svg")!.removeAttribute("height");
    const link = document.createElement("a");
    link.href = `/index.html#n=${n}&seed=${seed}&placement=${placement}`;
    grid.appendChild(fig);
    fig.addEventListener("click", () => (location.href = link.href));
  }
}

nInput.addEventListener("change", render);
placementInput.addEventListener("change", render);
render();
