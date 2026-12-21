//! The fixed JSON output format.

use crate::graph::{NodeKind, Side};
use crate::Junction;
use std::fmt::Write;

pub fn to_json(j: &Junction) -> String {
    let mut s = format!("{{\"version\":1,\"roads\":{},\"seed\":{},\n\"nodes\":[", j.roads, j.seed);
    for (id, n) in j.graph.nodes.iter().enumerate() {
        let kind = match n.kind {
            NodeKind::Source => "source",
            NodeKind::Sink => "sink",
            NodeKind::Diverge => "diverge",
            NodeKind::Merge => "merge",
        };
        let p = j.node_pos[id];
        let sep = if id == 0 { "" } else { "," };
        let _ = write!(s, "{sep}\n{{\"id\":{id},\"kind\":\"{kind}\",\"x\":{:.2},\"y\":{:.2}", p.x, p.y);
        if let Some(road) = n.road {
            let _ = write!(s, ",\"road\":{road}");
        }
        if let Some(side) = n.side {
            let _ = write!(s, ",\"side\":\"{}\"", if side == Side::L { "L" } else { "R" });
        }
        s.push('}');
    }
    s.push_str("\n],\n\"edges\":[");
    for (id, e) in j.graph.edges.iter().enumerate() {
        let sep = if id == 0 { "" } else { "," };
        let _ = write!(
            s,
            "{sep}\n{{\"id\":{id},\"from\":{},\"to\":{},\"branch_at_from\":{},\"branch_at_to\":{},\"points\":[",
            e.from, e.to, e.branch_at_from, e.branch_at_to
        );
        for (k, p) in j.points[id].iter().enumerate() {
            let sep = if k == 0 { "" } else { "," };
            let _ = write!(s, "{sep}[{:.2},{:.2}]", p.x, p.y);
        }
        s.push_str("]}");
    }
    s.push_str("\n]}\n");
    s
}
