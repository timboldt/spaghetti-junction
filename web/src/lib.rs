//! Web front end (stub). The full page (seed, road count, growth replay) is build-order
//! step 6; for now this crate only exposes a minimal C-ABI entry point so that
//! `cargo check -p web --target wasm32-unknown-unknown` keeps the core wasm-clean.

/// Number of movements an interchange with `roads` roads must serve.
#[no_mangle]
pub extern "C" fn movement_count(roads: u32) -> u32 {
    spaghetti_core::graph::all_movements(roads as usize).len() as u32
}
