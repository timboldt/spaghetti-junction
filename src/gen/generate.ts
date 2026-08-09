import type { GenConfig, Movement, Road } from "../core/types";
import { buildCorridors, type CorridorSpec, type RampSpec } from "../geom/corridors";
import { defaultParams, type GeomParams } from "../geom/params";
import { placeRoads } from "./placement";
import { allMovements, buildTopology, type Topology } from "./topology";

export interface Interchange {
  config: GenConfig;
  params: GeomParams;
  roads: Road[];
  movements: Movement[];
  corridors: CorridorSpec[];
  specs: RampSpec[];
  topology: Topology;
}

/** Run the generation pipeline: placement → corridor pairing/bands → topology. */
export function generateInterchange(config: GenConfig): Interchange {
  const params = defaultParams(config.n);
  const roads = placeRoads(config, params);
  const movements = allMovements(config.n, config.uTurns);
  const { corridors, specs } = buildCorridors(roads, movements, params);
  const topology = buildTopology(roads, movements, specs);
  return { config, params, roads, movements, corridors, specs, topology };
}
