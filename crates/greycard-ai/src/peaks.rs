//! What the largest models ask of a card at their peak, their weights in
//! its own memory: what greycard-engine's checks ask for before a run,
//! and what is asked before a model's weights are kept off the system's
//! memory (`runtime::weights`). Measured on an RTX 5070 Ti under ONNX
//! Runtime's WebGPU provider; greycard-engine's `ai::memory` says how.

/// Bytes in a tenth of a GiB, the precision the peaks were read to.
pub const TENTH_GIB: u64 = (1 << 30) / 10;

/// A removal at 1024, or at 512 with its UNet held.
pub const REMOVE: u64 = 66 * TENTH_GIB;
pub const SKY: u64 = 9 * TENTH_GIB;
pub const SUBJECT: u64 = 60 * TENTH_GIB;
pub const SAM: u64 = 25 * TENTH_GIB;
pub const PEOPLE: u64 = 45 * TENTH_GIB;
pub const DEPTH: u64 = 20 * TENTH_GIB;
pub const LAMA: u64 = 22 * TENTH_GIB;
