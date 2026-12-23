//! What cars need to know to drive on a finished interchange, as JSON for the web page.

use crate::curve::Curve;
use crate::heights::Heights;
use crate::network::*;
use crate::render;
use std::fmt::Write;

/// Spacing of points along each strand.
const EVERY: f64 = 10.0;
/// Speeds in feet per second: about 62 mph on a freeway, 45 mph on a straight ramp.
const FREEWAY: f64 = 91.0;
const RAMP: f64 = 66.0;
/// Sideways push that drivers put up with in a curve, and how hard they brake for one, in ft/s2.
const PUSH: f64 = 8.0;
const BRAKE: f64 = 5.0;

/// How fast to drive every `EVERY` feet, slowing down in time for each curve.
fn speeds(c: &Curve, top: f64) -> Vec<f64> {
    let n = (c.len / EVERY).ceil() as usize;
    let mut v: Vec<f64> = (0..=n).map(|k| (k as f64 * EVERY).min(c.len)).map(|s| (PUSH / c.curvature(s).abs().max(1e-6)).sqrt().min(top)).collect();
    for k in (0..n).rev() {
        v[k] = v[k].min((v[k + 1] * v[k + 1] + 2.0 * BRAKE * EVERY).sqrt());
    }
    v
}

fn end(e: End) -> String {
    match e {
        End::Road(r) => format!("{{\"road\":{r}}}"),
        End::Join { strand, s, side } => format!("{{\"strand\":{strand},\"s\":{s:.1},\"side\":{}}}", side.sign()),
    }
}

/// `roads` is the shape of the network. `decks` are the bridges as SVG path data. A strand's
/// `under` lists where it passes below one: how far along, for how far each way, and which.
pub fn json(net: &Network, tall: &Heights) -> String {
    let decks: Vec<(usize, f64, f64, String)> = (0..net.strands.len()).flat_map(|i| render::deck_shapes(net, tall, i)).collect();
    let list = |v: Vec<String>| v.join(",");
    let mut o = format!("{{\"page\":{},\"roads\":{},\"every\":{EVERY},\"strands\":[", net.plan.page, net.plan.roads.len());
    for (i, st) in net.strands.iter().enumerate() {
        let n = (st.curve.len / EVERY).ceil() as usize;
        let xy = (0..=n).map(|k| st.curve.at((k as f64 * EVERY).min(st.curve.len))).map(|p| format!("{:.1},{:.1}", p.x, p.y)).collect();
        let v = speeds(&st.curve, if st.lanes > 1 { FREEWAY } else { RAMP }).iter().map(|v| format!("{v:.0}")).collect();
        let events = (0..st.events.len())
            .map(|k| {
                let (e, (a, b)) = (st.events[k], st.aux_range(k));
                format!("{{\"s\":{:.1},\"merge\":{},\"side\":{},\"child\":{},\"from\":{a:.1},\"to\":{b:.1}}}", e.s, e.merge, e.side.sign(), e.child)
            })
            .collect();
        let under = net
            .crossings
            .iter()
            .filter(|c| c.lower == i)
            .filter_map(|c| {
                let deck = decks.iter().position(|d| d.0 == c.upper && d.1 <= c.s_upper && c.s_upper <= d.2)?;
                let reach = (net.strands[c.upper].half_paved() + LANE) / c.angle.sin() + st.half_paved() / c.angle.tan() + 30.0;
                Some(format!("[{:.0},{reach:.0},{deck}]", c.s_lower))
            })
            .collect();
        write!(
            o,
            "{}\n{{\"lanes\":{},\"len\":{:.1},\"start\":{},\"end\":{},\"events\":[{}],\"under\":[{}],\"v\":[{}],\"xy\":[{}]}}",
            if i > 0 { "," } else { "" },
            st.lanes,
            st.curve.len,
            end(st.start),
            end(st.end),
            list(events),
            list(under),
            list(v),
            list(xy)
        )
        .unwrap();
    }
    write!(o, "],\n\"decks\":[{}]}}\n", list(decks.iter().map(|d| format!("\"{}\"", d.3)).collect())).unwrap();
    o
}
