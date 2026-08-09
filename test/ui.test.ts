// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";

async function loadApp(hash: string): Promise<void> {
  document.body.innerHTML = `<aside id="sidebar"></aside><main id="viewport"></main>`;
  location.hash = hash;
  // Re-import fresh so the module wires against the current DOM.
  vi.resetModules();
  await import("../src/ui/main");
}

describe("main page UI", () => {
  beforeEach(() => {
    document.body.innerHTML = "";
  });

  it("renders an SVG interchange into the viewport on load", async () => {
    await loadApp("#n=6&seed=3&placement=even");
    const svg = document.querySelector("#viewport svg")!;
    expect(svg).toBeTruthy();
    // 6 roads → 30 movements, each a data-movement path.
    expect(svg.querySelectorAll("path[data-movement]")).toHaveLength(30);
  });

  it("builds the sidebar controls reflecting the hash config", async () => {
    await loadApp("#n=5&seed=9&placement=random&uturns=1");
    expect((document.querySelector("#n") as HTMLInputElement).value).toBe("5");
    expect((document.querySelector("#seed") as HTMLInputElement).value).toBe("9");
    expect((document.querySelector("#uturns") as HTMLInputElement).checked).toBe(true);
    const svg = document.querySelector("#viewport svg")!;
    // 5 roads with U-turns → 25 movements.
    expect(svg.querySelectorAll("path[data-movement]")).toHaveLength(25);
  });

  it("re-renders when a control writes a new hash", async () => {
    await loadApp("#n=4&seed=1&placement=even");
    (document.querySelector("#n") as HTMLInputElement).value = "3";
    document.querySelector("#n")!.dispatchEvent(new Event("change"));
    // hashchange is async in happy-dom; wait a tick.
    await new Promise((r) => setTimeout(r, 20));
    const svg = document.querySelector("#viewport svg")!;
    expect(svg.querySelectorAll("path[data-movement]")).toHaveLength(6);
  });
});

describe("gallery page", () => {
  it("renders 12 seed figures", async () => {
    document.body.innerHTML = `
      <div id="controls">
        <input id="n" value="4"><select id="placement"><option value="random" selected>random</option></select>
      </div><div id="grid"></div>`;
    vi.resetModules();
    await import("../src/gallery");
    expect(document.querySelectorAll("#grid figure")).toHaveLength(12);
    expect(document.querySelectorAll("#grid svg")).toHaveLength(12);
  });
});
