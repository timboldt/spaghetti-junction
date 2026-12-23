//! The generator for a web page, without any glue library: plain numbers go in, and text comes
//! out through a pointer and a length. Each worker on the page runs its own copy of this
//! module, and each copy grows one interchange.

use interchange_core::{finish, grow::Solo, render, traffic, Interchange};
use std::cell::RefCell;

#[derive(Default)]
struct State {
    solo: Option<Solo>,
    done: Option<Interchange>,
    seed: u64,
    text: String,
}

thread_local!(static STATE: RefCell<State> = RefCell::default());

fn with<T>(f: impl FnOnce(&mut State) -> T) -> T {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Begin growth number `k` for these settings. Returns the work one picture takes.
#[no_mangle]
pub extern "C" fn start(roads: u32, seed: u32, density: f64, k: u32) -> f64 {
    let roads = (roads as usize).clamp(3, 12);
    with(|s| {
        let solo = Solo::new(roads, seed as u64, density.clamp(0.0, 1.0), k as u64);
        *s = State { solo: Some(solo), seed: seed as u64, ..State::default() };
    });
    Solo::effort(roads) as f64
}

/// Work for a while. Returns how bad the picture is, or infinity if there is none yet.
#[no_mangle]
pub extern "C" fn advance(work: f64) -> f64 {
    with(|s| s.solo.as_mut().and_then(|g| g.advance(work as u64)).unwrap_or(f64::INFINITY))
}

/// Take the picture as it is now, ready to draw. Returns the number of roads and ramps laid,
/// or 0 if it isn't sound.
#[no_mangle]
pub extern "C" fn take() -> u32 {
    with(|s| {
        let seed = s.seed;
        s.done = s.solo.as_ref().and_then(Solo::picture).and_then(|(net, choice)| finish(net, &choice, seed).ok());
        s.done.as_ref().map_or(0, |d| d.network.strands.len() as u32)
    })
}

/// Draw into the text buffer and return its length. `part` is 0 for everything, 1 for the
/// landscape, 2 for the roads, of which only the first `count` are drawn, and 3 for what cars
/// need to know, as JSON.
#[no_mangle]
pub extern "C" fn draw(part: u32, count: u32, by_route: u32) -> u32 {
    with(|s| {
        let Some(d) = &s.done else { return 0 };
        let color = if by_route > 0 { render::ColorMode::Route } else { render::ColorMode::Asphalt };
        s.text = match part {
            1 => render::ground_svg(&d.network, s.seed),
            2 => render::roads_svg(&d.network.first(count as usize), &d.heights, color),
            3 => traffic::json(&d.network, &d.heights),
            _ => render::svg(&d.network, &d.heights, s.seed, color),
        };
        s.text.len() as u32
    })
}

/// Where the text buffer is.
#[no_mangle]
pub extern "C" fn text() -> *const u8 {
    with(|s| s.text.as_ptr())
}
