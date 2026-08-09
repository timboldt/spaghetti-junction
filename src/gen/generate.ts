import type { GenConfig, Movement, Road } from "../core/types";
import { pairMovements, type CorridorPair, type RampSpec } from "./corridors";
import { defaultParams, type GeomParams } from "../geom/params";
import { placeRoads } from "./placement";
import { allMovements, buildTopology, type Topology } from "./topology";
import { growTree, type GrowthTree } from "./tree";

export interface Interchange {
  config: GenConfig;
  params: GeomParams;
  roads: Road[];
  movements: Movement[];
  corridors: CorridorPair[];
  specs: RampSpec[];
  topology: Topology;
  /** The incrementally-grown organic skeleton — a purely geometric guide for how
   *  each corridor's curve bends; the graph above is topologically flat and
   *  independent of it. */
  tree: GrowthTree;
}

/** Run the generation pipeline: placement → flat pairing/topology (correctness) →
 *  incremental tree growth (the geometric guide for the organic look). */
export function generateInterchange(config: GenConfig): Interchange {
  const params = defaultParams(config.n);
  const roads = placeRoads(config, params);
  const movements = allMovements(config.n);
  const { corridors, specs } = pairMovements(roads, movements);
  const topology = buildTopology(roads, movements, specs);
  const tree = growTree(roads, config.seed, params);
  return { config, params, roads, movements, corridors, specs, topology, tree };
}
