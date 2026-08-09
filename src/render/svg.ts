import { findCrossings, mergeWindows, slicePolyline, type Drawable } from "../geom/crossings";
import { f } from "../geom/path";
import { combGeometry, type Routed } from "../geom/routing";
import { add, dist, mul, rightOf } from "../geom/vec";
import { darkTheme, type Theme } from "./theme";

export type ColorMode = "origin" | "destination" | "mono";

export interface RenderOptions {
  theme?: Theme;
  labels?: boolean;
  colorMode?: ColorMode;
  /** Overlay band circles and crossing markers for tuning. */
  debug?: boolean;
}

/**
 * Render routed geometry to an SVG string with over/under bridges.
 *
 * Technique: drawables are stroked in ascending z (casing then fill). Before an upper
 * road is drawn, background-colored "halo windows" are stroked along its geometry at
 * each crossing where it bridges, erasing the already-drawn lower pavement in a short
 * window — the classic drawn-interchange gap.
 */
export function renderSvg(routed: Routed, options: RenderOptions = {}): string {
  const theme = options.theme ?? darkTheme;
  const labels = options.labels ?? true;
  const { ic } = routed;
  const { w, h } = ic.params.page;
  const roadWidth = ic.params.roadWidth;
  const casingWidth = roadWidth + 2 * ic.params.casing;
  const haloWidth = casingWidth + 2 * ic.params.bridgeGap;

  const drawables: Drawable[] = [];
  for (const spine of routed.spines) {
    drawables.push({
      id: drawables.length,
      kind: "spine",
      ref: spine.road,
      spineKind: spine.kind,
      z: spine.z,
      poly: spine.path.flatten(),
      svgPath: spine.path.svgPathData(),
      color: theme.spineFill,
    });
  }
  const colorMode = options.colorMode ?? "origin";
  for (const ramp of routed.ramps) {
    const movement = ic.movements[ramp.movement]!;
    const color =
      colorMode === "mono"
        ? theme.monoFill
        : theme.roadColor(
            colorMode === "origin" ? movement.from : movement.to,
            ic.roads.length,
          );
    drawables.push({
      id: drawables.length,
      kind: "ramp",
      ref: ramp.movement,
      z: ramp.z,
      poly: ramp.path.flatten(),
      svgPath: ramp.path.svgPathData(),
      color,
    });
  }

  const geom = combGeometry(ic);
  const roadAnchors = ic.roads.map((r) => r.anchor);
  const fanRadius = ic.roads.map(() => 0);
  for (const comb of ic.topology.combs) {
    const ends = geom.spineEnds.get(comb)!;
    const depth = dist(ends.edge, ends.deep) + 4 * roadWidth;
    fanRadius[comb.road] = Math.max(fanRadius[comb.road]!, depth);
  }
  const crossings = findCrossings(drawables, routed, {
    combEpsilon: 3 * roadWidth,
    roadAnchors,
    fanRadius,
  });

  // Halo windows per upper drawable; length adapts to the crossing angle so shallow
  // crossings still fully sever the lower road's casing.
  const windows = new Map<number, [number, number][]>();
  for (const c of crossings) {
    const sin = Math.max(Math.sin(c.angle), 0.12);
    const tan = Math.max(Math.tan(c.angle), 0.12);
    const halfLen = Math.min(
      haloWidth / 2 / tan + casingWidth / 2 / sin + 2.5,
      4 * haloWidth,
    );
    let list = windows.get(c.upper);
    if (!list) windows.set(c.upper, (list = []));
    list.push([c.sUpper - halfLen, c.sUpper + halfLen]);
  }

  const parts: string[] = [
    `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}">`,
    `<rect width="${w}" height="${h}" fill="${theme.background}"/>`,
  ];

  const ordered = [...drawables].sort((a, b) => a.z - b.z || a.id - b.id);
  for (const d of ordered) {
    for (const [s0, s1] of mergeWindows(windows.get(d.id) ?? [])) {
      const pts = slicePolyline(d.poly, s0, s1);
      if (pts.length < 2) continue;
      const data = `M ${pts.map((p) => `${f(p.x)} ${f(p.y)}`).join(" L ")}`;
      parts.push(
        `<path d="${data}" fill="none" stroke="${theme.background}" stroke-width="${f(haloWidth)}" stroke-linecap="butt"/>`,
      );
    }
    const movementAttr =
      d.kind === "ramp"
        ? ` data-movement="${ic.movements[d.ref]!.from}→${ic.movements[d.ref]!.to}"`
        : "";
    parts.push(
      `<path d="${d.svgPath}" fill="none" stroke="${theme.casing}" stroke-width="${f(casingWidth)}" stroke-linecap="round"/>`,
      `<path d="${d.svgPath}" fill="none" stroke="${d.color}" stroke-width="${f(roadWidth)}" stroke-linecap="round"${movementAttr}/>`,
    );
  }

  if (labels) {
    for (const road of ic.roads) {
      const raw = add(add(road.anchor, mul(road.dir, 22)), mul(rightOf(road.dir), 32));
      const p = {
        x: Math.min(w - 16, Math.max(16, raw.x)),
        y: Math.min(h - 16, Math.max(16, raw.y)),
      };
      parts.push(
        `<circle cx="${f(p.x)}" cy="${f(p.y)}" r="11" fill="#1c2432" stroke="#38445a" stroke-width="1"/>`,
        `<text x="${f(p.x)}" y="${f(p.y)}" fill="${theme.labelColor}" font-size="13" font-weight="600" ` +
          `font-family="system-ui" text-anchor="middle" dominant-baseline="central">${road.label}</text>`,
      );
    }
  }

  if (options.debug) {
    for (const spec of ic.specs) {
      parts.push(
        `<circle cx="${f(ic.params.center.x)}" cy="${f(ic.params.center.y)}" r="${f(spec.radius)}" ` +
          `fill="none" stroke="#3a4a62" stroke-width="0.4" stroke-dasharray="3 5"/>`,
      );
    }
    for (const c of crossings) {
      const shallow = c.angle < ic.params.minCrossingAngle;
      parts.push(
        `<circle cx="${f(c.point.x)}" cy="${f(c.point.y)}" r="2.4" fill="none" ` +
          `stroke="${shallow ? "#ff5566" : "#4dd08c"}" stroke-width="0.8"/>`,
      );
    }
  }

  parts.push("</svg>");
  return parts.join("\n");
}
