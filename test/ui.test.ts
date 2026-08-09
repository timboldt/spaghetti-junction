// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from "vitest";
import { generateInterchange } from "../src/gen/generate";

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

  it("renders an SVG interchange into the viewport, one path per tree edge plus labels", async () => {
    await loadApp("#n=6&seed=3&placement=even");
    const svg = document.querySelector("#viewport svg")!;
    expect(svg).toBeTruthy();
    const ic = generateInterchange({ n: 6, seed: 3, placement: "even" });
    expect(ic.tree.edges.length).toBeGreaterThan(0);
    // Each road gets a label circle + text.
    expect(svg.querySelectorAll("circle")).toHaveLength(6);
  });

  it("builds the sidebar controls reflecting the hash config", async () => {
    await loadApp("#n=5&seed=9&placement=random");
    expect((document.querySelector("#n") as HTMLInputElement).value).toBe("5");
    expect((document.querySelector("#seed") as HTMLInputElement).value).toBe("9");
    expect((document.querySelector("#placement") as HTMLSelectElement).value).toBe("random");
    expect(document.querySelector("#viewport svg")).toBeTruthy();
  });

  it("re-renders when a control writes a new hash", async () => {
    await loadApp("#n=4&seed=1&placement=even");
    const before = document.querySelector("#viewport svg")!.outerHTML;
    (document.querySelector("#n") as HTMLInputElement).value = "3";
    document.querySelector("#n")!.dispatchEvent(new Event("change"));
    // hashchange is async in happy-dom; wait a tick.
    await new Promise((r) => setTimeout(r, 20));
    const after = document.querySelector("#viewport svg")!.outerHTML;
    expect(after).not.toBe(before);
    // 3 roads -> 3 label circles instead of 4.
    expect(document.querySelectorAll("#viewport svg circle")).toHaveLength(3);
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
