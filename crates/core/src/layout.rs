//! The finished interchange as nodes and edges, exactly as written to JSON.

use crate::graph::*;
use crate::heights::Heights;
use crate::network::{End, Network};
use std::fmt::Write;

#[derive(Clone, Debug)]
pub struct Layout {
    pub roads: usize,
    pub seed: u64,
    pub graph: Graph,
    pub node_at: Vec<(f64, f64)>,
    /// Per edge: the driven centerline, rounded to 0.001 ft.
    pub points: Vec<Vec<(f64, f64)>>,
    /// Per edge: feet above the ground at each of its points.
    pub heights: Vec<Vec<f64>>,
}

fn round(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0 + 0.0
}

impl Layout {
    pub fn new(net: &Network, tall: &Heights, seed: u64) -> Layout {
        let roads = net.plan.roads.len();
        let mut g = Graph { movements: all_movements(roads), ..Default::default() };
        let mut node_at = Vec::new();
        let mut points = Vec::new();
        let mut heights = Vec::new();
        // Nodes first: an edge may lead to a strand that comes later.
        let mut nodes: Vec<Vec<(f64, NodeId)>> = Vec::new();
        for st in &net.strands {
            let mut on = Vec::new();
            let mut put = |s: f64, kind| {
                let p = st.curve.at(s);
                node_at.push((round(p.x), round(p.y)));
                on.push((s, g.node(kind)));
            };
            if let End::Road(r) = st.start {
                put(0.0, NodeKind::Source(r));
            }
            for e in &st.events {
                put(e.s, if e.merge { NodeKind::Merge(e.side) } else { NodeKind::Diverge(e.side) });
            }
            if let End::Road(r) = st.end {
                put(st.curve.len, NodeKind::Sink(r));
            }
            nodes.push(on);
        }
        let find = |strand: usize, s: f64| nodes[strand].iter().find(|n| n.0 == s).expect("event exists").1;
        for (i, st) in net.strands.iter().enumerate() {
            let mut stops: Vec<(f64, NodeId, bool)> = nodes[i].iter().map(|n| (n.0, n.1, false)).collect();
            if let End::Join { strand, s, .. } = st.start {
                stops.insert(0, (0.0, find(strand, s), true));
            }
            if let End::Join { strand, s, .. } = st.end {
                stops.push((st.curve.len, find(strand, s), true));
            }
            for w in stops.windows(2) {
                g.edge(w[0].1, w[1].1, w[0].2, w[1].2);
                let pts: Vec<_> = st.curve.span(w[0].0, w[1].0, 12.0).iter().map(|p| (round(p.x), round(p.y))).collect();
                let part = (w[1].0 - w[0].0) / (pts.len() - 1) as f64;
                heights.push((0..pts.len()).map(|k| round(tall.at(i, w[0].0 + k as f64 * part))).collect());
                points.push(pts);
            }
        }
        Layout { roads, seed, graph: g, node_at, points, heights }
    }

    pub fn to_json(&self) -> String {
        let mut o = format!("{{\"version\":1,\"roads\":{},\"seed\":{},\"nodes\":[", self.roads, self.seed);
        for (i, (kind, (x, y))) in self.graph.nodes.iter().zip(&self.node_at).enumerate() {
            let (name, extra) = match kind {
                NodeKind::Source(r) => ("source", format!("\"road\":{r}")),
                NodeKind::Sink(r) => ("sink", format!("\"road\":{r}")),
                NodeKind::Diverge(s) => ("diverge", format!("\"side\":\"{}\"", s.name())),
                NodeKind::Merge(s) => ("merge", format!("\"side\":\"{}\"", s.name())),
            };
            let comma = if i > 0 { "," } else { "" };
            write!(o, "{comma}\n{{\"id\":{i},\"kind\":\"{name}\",\"x\":{x},\"y\":{y},{extra}}}").unwrap();
        }
        o.push_str("],\n\"edges\":[");
        for (i, (e, pts)) in self.graph.edges.iter().zip(&self.points).enumerate() {
            let comma = if i > 0 { "," } else { "" };
            write!(
                o,
                "{comma}\n{{\"id\":{i},\"from\":{},\"to\":{},\"branch_at_from\":{},\"branch_at_to\":{},\"points\":[",
                e.from, e.to, e.branch_at_from, e.branch_at_to
            )
            .unwrap();
            for (j, (x, y)) in pts.iter().enumerate() {
                write!(o, "{}[{x},{y}]", if j > 0 { "," } else { "" }).unwrap();
            }
            o.push_str("],\"heights\":[");
            for (j, z) in self.heights[i].iter().enumerate() {
                write!(o, "{}{z}", if j > 0 { "," } else { "" }).unwrap();
            }
            o.push_str("]}");
        }
        o.push_str("]}\n");
        o
    }
}
