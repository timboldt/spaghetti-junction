//! Placeholder for the browser page (build step 6). It only proves that `core`
//! compiles for WASM.

/// Returns the number of edges in the interchange for `roads`/`seed`, or 0 if it can't be routed.
#[no_mangle]
pub extern "C" fn edge_count(roads: u32, seed: u32) -> u32 {
    junction_core::generate(roads, u64::from(seed)).map_or(0, |j| j.graph.edges.len() as u32)
}
