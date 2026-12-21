//! Browser front end (stub). Step 6 of the plan replaces this with the real page.
//!
//! For now it only exposes a tiny C ABI so the core can be driven from JavaScript once built
//! for `wasm32-unknown-unknown`: call `jx_generate`, then read the SVG bytes at `jx_svg_ptr()`
//! (`jx_svg_len()` bytes) and the JSON bytes likewise.

use junction_core::{generate, svg, Options};
use std::sync::Mutex;

static LAST: Mutex<Option<(String, String)>> = Mutex::new(None);

/// Generate an interchange. Returns 0 on success, 2 if the seed cannot be routed, 1 on bad input.
#[no_mangle]
pub extern "C" fn jx_generate(roads: u32, seed: i32) -> i32 {
    if !(3..=12).contains(&roads) {
        return 1;
    }
    // No wall clock in the browser: run without a time budget.
    let opts = Options { time_budget: None, ..Options::default() };
    match generate(roads as usize, seed as i64, &opts) {
        Ok(ic) => {
            *LAST.lock().unwrap() = Some((svg::render(&ic), ic.to_json()));
            0
        }
        Err(_) => 2,
    }
}

fn with_last<T>(f: impl FnOnce(&(String, String)) -> T, default: T) -> T {
    match LAST.lock().unwrap().as_ref() {
        Some(v) => f(v),
        None => default,
    }
}

#[no_mangle]
pub extern "C" fn jx_svg_ptr() -> *const u8 {
    with_last(|v| v.0.as_ptr(), std::ptr::null())
}

#[no_mangle]
pub extern "C" fn jx_svg_len() -> usize {
    with_last(|v| v.0.len(), 0)
}

#[no_mangle]
pub extern "C" fn jx_json_ptr() -> *const u8 {
    with_last(|v| v.1.as_ptr(), std::ptr::null())
}

#[no_mangle]
pub extern "C" fn jx_json_len() -> usize {
    with_last(|v| v.1.len(), 0)
}
