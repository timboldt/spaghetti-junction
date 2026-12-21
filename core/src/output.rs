//! The finished interchange: exact geometry, JSON export and an independent self-check.

use crate::audit::*;
use crate::geom::*;
use crate::graph::*;
use crate::net::*;
use crate::validator;

pub struct IEdge {
    pub path: Path,
    /// Driven centerline, 5 to 20 ft apart.
    pub pts: Vec<V2>,
    pub lanes: usize,
    pub z: usize,
    pub spine: bool,
    pub moves: Vec<(usize, usize)>,
}

pub struct Interchange {
    pub n: usize,
    pub seed: i64,
    pub half: f64,
    pub roads: Vec<Road>,
    pub graph: Graph,
    pub node_pos: Vec<V2>,
    pub edges: Vec<IEdge>,
}

pub const OUT_STEP: f64 = 12.0;

impl Interchange {
    pub fn from_net(net: &Net, seed: i64) -> Interchange {
        let mut graph = net.graph();
        graph.movements = Vec::new();
        let mut id = 0;
        for i in 0..net.n {
            for j in 0..net.n {
                if i != j {
                    graph.movements.push(Movement { id, from: i, to: j });
                    id += 1;
                }
            }
        }
        let node_pos: Vec<V2> = net.nodes.iter().map(|n| n.pos).collect();
        let edges = net
            .edges
            .iter()
            .map(|e| {
                let len = e.path.len();
                let k = ((len / OUT_STEP).ceil() as usize).max(1);
                let mut pts: Vec<V2> = (0..=k).map(|i| e.path.pose_at(len * i as f64 / k as f64).p).collect();
                pts[0] = node_pos[e.from];
                pts[k] = node_pos[e.to];
                IEdge {
                    path: e.path.clone(),
                    pts,
                    lanes: lanes_for(e.moves.len(), e.spine),
                    z: e.z,
                    spine: e.spine,
                    moves: e.moves.clone(),
                }
            })
            .collect();
        Interchange { n: net.n, seed, half: net.half, roads: net.roads.clone(), graph, node_pos, edges }
    }

    pub fn to_json(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("{{\"version\":1,\"roads\":{},\"seed\":{},\"nodes\":[", self.n, self.seed));
        for (i, n) in self.graph.nodes.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            let p = self.node_pos[n.id];
            s.push_str(&format!(
                "{{\"id\":{},\"kind\":\"{}\",\"x\":{},\"y\":{}",
                n.id,
                n.kind.as_str(),
                num(p.x),
                num(p.y)
            ));
            if let Some(r) = n.road {
                s.push_str(&format!(",\"road\":{r}"));
            }
            if let Some(side) = n.side {
                s.push_str(&format!(",\"side\":\"{}\"", side.as_str()));
            }
            s.push('}');
        }
        s.push_str("],\"edges\":[");
        for (i, e) in self.graph.edges.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"id\":{},\"from\":{},\"to\":{},\"branch_at_from\":{},\"branch_at_to\":{},\"points\":[",
                e.id, e.from, e.to, e.branch_at_from, e.branch_at_to
            ));
            for (k, p) in self.edges[e.id].pts.iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                s.push_str(&format!("[{},{}]", num(p.x), num(p.y)));
            }
            s.push_str("]}");
        }
        s.push_str("]}\n");
        s
    }

    /// Independent check of everything the output must satisfy. Empty = fine.
    pub fn check(&self) -> Vec<String> {
        let mut issues = Vec::new();
        for v in validator::validate(&self.graph) {
            issues.push(v.to_string());
        }
        if !issues.is_empty() {
            return issues;
        }
        let g = &self.graph;
        for e in &g.edges {
            let pts = &self.edges[e.id].pts;
            for w in pts.windows(2) {
                let d = w[0].dist(w[1]);
                if !(5.0..=20.0).contains(&d) {
                    issues.push(format!("edge {} has point spacing {d:.2}", e.id));
                    break;
                }
            }
            if pts[0].dist(self.node_pos[e.from]) > 40.0 || pts[pts.len() - 1].dist(self.node_pos[e.to]) > 40.0 {
                issues.push(format!("edge {} does not reach its nodes", e.id));
            }
            for t in pts.windows(3) {
                let (a, b, c) = (t[0], t[1], t[2]);
                let area2 = (b - a).cross(c - a).abs();
                let r = if area2 < 1e-9 { f64::INFINITY } else { a.dist(b) * b.dist(c) * a.dist(c) / (2.0 * area2) };
                if r < 150.0 {
                    issues.push(format!("edge {} has radius {r:.1} ft", e.id));
                    break;
                }
            }
        }
        // Heading continuity at nodes.
        let adj = adjacency(g);
        for nd in &g.nodes {
            let mut hs = Vec::new();
            for &e in &adj.in_edges[nd.id] {
                let p = &self.edges[e].pts;
                hs.push((p[p.len() - 1] - p[p.len() - 2]).heading());
            }
            for &e in &adj.out_edges[nd.id] {
                let p = &self.edges[e].pts;
                hs.push((p[1] - p[0]).heading());
            }
            for a in &hs {
                for b in &hs {
                    if wrap_pi(a - b).abs().to_degrees() > 10.0 {
                        issues.push(format!("node {} headings differ by {:.1} degrees", nd.id, wrap_pi(a - b).abs().to_degrees()));
                    }
                }
            }
        }
        // Side labels must agree with the geometry.
        for nd in &g.nodes {
            let (Some(side), true) = (nd.side, matches!(nd.kind, NodeKind::Diverge | NodeKind::Merge)) else { continue };
            let diverge = nd.kind == NodeKind::Diverge;
            let (own, cont) = if diverge {
                let outs = &adj.out_edges[nd.id];
                let b = *outs.iter().find(|&&e| g.edges[e].branch_at_from).unwrap();
                (b, *outs.iter().find(|&&e| e != b).unwrap())
            } else {
                let ins = &adj.in_edges[nd.id];
                let b = *ins.iter().find(|&&e| g.edges[e].branch_at_to).unwrap();
                (b, *ins.iter().find(|&&e| e != b).unwrap())
            };
            let at = |e: usize| -> (V2, V2) {
                // Point 100 ft from the node along edge `e`, and the travel direction there.
                let ie = &self.edges[e];
                let len = ie.path.len();
                let s = if diverge { 100.0f64.min(len) } else { (len - 100.0).max(0.0) };
                let p = ie.path.pose_at(s);
                (p.p, V2::dir(p.h))
            };
            let (pb, _) = at(own);
            let (pc, dc) = at(cont);
            let lat = dc.cross(pb - pc);
            let want_right = side == Side::R;
            if (lat > 0.0) != want_right || lat.abs() < 4.0 {
                issues.push(format!("node {} side {:?} disagrees with geometry (lateral {lat:.1})", nd.id, side));
            }
        }
        let aedges: Vec<AEdge> = g.edges.iter().map(|e| AEdge { from: e.from, to: e.to, pts: &self.edges[e.id].pts }).collect();
        issues.extend(audit(&aedges, 12.0, 400.0, 20.0, OUT_STEP));
        issues
    }
}

fn num(v: f64) -> String {
    let r = (v * 100.0).round() / 100.0;
    let r = if r == 0.0 { 0.0 } else { r };
    format!("{r:.2}")
}
