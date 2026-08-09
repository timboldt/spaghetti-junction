import type { Interchange } from "../gen/generate";
import { routeInterchange } from "../geom/routing";
import { renderSvg, type RenderOptions } from "./svg";

export type { ColorMode, RenderOptions } from "./svg";

/** Route and render an interchange to an SVG string. */
export function renderInterchange(ic: Interchange, options: RenderOptions = {}): string {
  const routed = routeInterchange(ic);
  if (routed.warnings.length > 0) {
    console.warn("routing warnings:", routed.warnings);
  }
  return renderSvg(routed, options);
}
