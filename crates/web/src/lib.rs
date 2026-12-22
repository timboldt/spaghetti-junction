//! Placeholder for the browser page (step 6 of PLAN.md). It only proves that the core
//! library builds for WASM; there is no page yet.

/// Number of edges in the interchange for this seed, or -1 if it can't be routed.
#[no_mangle]
pub extern "C" fn edge_count(roads: u32, seed: u32) -> i32 {
    match interchange_core::generate(roads as usize, seed as u64, interchange_core::DEFAULT_DENSITY) {
        Ok(ic) => ic.layout.graph.edges.len() as i32,
        Err(_) => -1,
    }
}
