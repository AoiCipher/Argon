//! Real GPU inventory: who is on the bus, so execution-provider and render-GPU
//! choices are made from hardware facts instead of a fixed fallback order.

mod detect;
mod inventory;
mod rank;
mod table;

pub use detect::detect;
pub use inventory::{
    Candidate, EpKind, GpuInfo, VENDOR_AMD, VENDOR_AMD_LEGACY, VENDOR_INTEL, VENDOR_NVIDIA,
};
pub use rank::{by_cuda_ordinal, by_index, by_name, find_wgpu_match, rank_candidates};
pub use table::print_table;

#[cfg(test)]
mod tests;
