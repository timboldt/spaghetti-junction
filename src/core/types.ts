// Core domain types shared by the generator, validator, and renderer.

export type NodeId = number;
export type EdgeId = number;
export type MovementId = number;

/** Which side of a carriageway a branch attaches to, looking along travel direction. */
export type Side = "L" | "R";

export type NodeKind = "source" | "sink" | "diverge" | "merge";

export interface Vec {
  x: number;
  y: number;
}

/** A road stub on the page perimeter (bidirectional: one incoming + one outgoing carriageway). */
export interface Road {
  index: number;
  label: string;
  /** Where the road centerline meets the page edge. */
  anchor: Vec;
  /** Unit vector pointing into the page. */
  dir: Vec;
  /** Polar angle of the anchor about the page center, radians in [0, 2π). */
  phi: number;
}

/** An origin→destination traffic movement between roads. */
export interface Movement {
  id: MovementId;
  from: number;
  to: number;
}

export interface GNode {
  id: NodeId;
  kind: NodeKind;
  /** source/sink: owning road index. */
  road?: number;
  /** diverge: side its branch leaves; merge: side its branch joins. */
  side?: Side;
}

export interface GEdge {
  id: EdgeId;
  from: NodeId;
  to: NodeId;
  /** This edge is the branch leaving its `from` diverge (vs. continuing the carriageway). */
  branchAtFrom?: boolean;
  /** This edge is the branch joining its `to` merge (vs. continuing the carriageway). */
  branchAtTo?: boolean;
}

export interface InterchangeGraph {
  nodes: GNode[];
  edges: GEdge[];
  movements: Movement[];
}

export interface GenConfig {
  n: number;
  seed: number;
  placement: "even" | "random";
  uTurns: boolean;
}
