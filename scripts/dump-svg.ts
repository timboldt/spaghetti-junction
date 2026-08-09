// Dev utility: render an interchange to an SVG file from Node.
// Usage: npx vite-node scripts/dump-svg.ts -- <outfile> [n] [seed] [placement] [uturns] [debug]
import { writeFileSync } from "node:fs";
import { generateInterchange } from "../src/gen/generate";
import { renderInterchange } from "../src/render";

const args = process.argv.slice(2).filter((a) => a !== "--");
const outfile = args[0] ?? "out.svg";
const n = Number(args[1] ?? 8);
const seed = Number(args[2] ?? 1);
const placement = args[3] === "random" ? "random" : "even";
const uTurns = args[4] === "1";
const debug = args[5] === "1";

const ic = generateInterchange({ n, seed, placement, uTurns });
writeFileSync(outfile, renderInterchange(ic, { debug }));
console.log(`wrote ${outfile}`);
