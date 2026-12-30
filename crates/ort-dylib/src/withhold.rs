//! Linked into `libonnxruntime.so` on x86-64 Linux: where ONNX Runtime
//! puts the weights of the next model it opens on WebGPU.
//!
//! Where Dawn lets every kind of buffer be mapped, ONNX Runtime makes a
//! model's weights in memory that is both on the card and visible to
//! the CPU, and writes them in place; else it uploads them to the
//! card's own. Dawn lets it on every vendor's card but NVIDIA's,
//! whatever there is of that memory. A discrete card without Resizable
//! BAR has 256 MiB: the driver puts the rest in system RAM, and the
//! card reads the weights over PCIe on every run, some eight times
//! slower for the remove's UNet.
//!
//! ONNX Runtime asks itself which way to take in one function,
//! `BufferManager::SupportsUMA`, once for each session, as the session
//! is made. The library is linked with that function wrapped, so the
//! call comes here, and we answer no when greycard-ai has said the next
//! weights go on the card. It decides (`runtime/weights.rs`), and holds
//! the device's turn from saying so until the session is made; here is
//! one word of state and nothing else.
//!
//! This file is compiled on its own, by the `rustc` that built this
//! program, with `#![no_std]` put before it (`main.rs`, `SHIM_FLAGS`):
//! it can use `core` alone and nothing of the crate. The tests build it
//! as a module.

use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, Ordering};

/// The SHA-256 of pyke's archive in which the wrapped function was read
/// to do this and no more: its one caller is the constructor of the
/// allocator a session has for its weights. To move it: run
/// greycard-ai's tests with the new library, whose
/// `weights_go_on_the_card_when_told` fails where the function is no
/// longer asked, and see that nothing else asks it. A function no
/// longer there fails the link.
#[cfg(test)]
pub const CHECKED_AGAINST: &str =
    "68406bc32de516ee8baeaa4c5f2de2bb0031269f19ce8b76d64988c0498b93be";

/// ONNX Runtime's own answer stands.
const AS_IT_WOULD: u32 = 0;
/// The next session's weights go on the card.
const ON_THE_CARD: u32 = 1;
/// The same, and a session has been told.
const TOLD: u32 = 2;

static WEIGHTS: AtomicU32 = AtomicU32::new(AS_IT_WOULD);

unsafe extern "C" {
    /// `onnxruntime::webgpu::BufferManager::SupportsUMA() const`.
    #[link_name = "__real__ZNK11onnxruntime6webgpu13BufferManager11SupportsUMAEv"]
    fn supports_uma(this: *const c_void) -> bool;
}

/// The library's second export: whether the weights of the sessions made
/// from now on go on the card. Answers whether one was told so since the
/// last call.
#[unsafe(no_mangle)]
pub extern "C" fn greycard_weights_on_card(on: bool) -> bool {
    let now = if on { ON_THE_CARD } else { AS_IT_WOULD };
    WEIGHTS.swap(now, Ordering::SeqCst) == TOLD
}

/// # Safety
/// As the function wrapped: `this` is a live `BufferManager`.
#[unsafe(export_name = "__wrap__ZNK11onnxruntime6webgpu13BufferManager11SupportsUMAEv")]
pub unsafe extern "C" fn answer(this: *const c_void) -> bool {
    if WEIGHTS.load(Ordering::SeqCst) == AS_IT_WOULD {
        return unsafe { supports_uma(this) };
    }
    WEIGHTS.store(TOLD, Ordering::SeqCst);
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[unsafe(export_name = "__real__ZNK11onnxruntime6webgpu13BufferManager11SupportsUMAEv")]
    extern "C" fn fake(this: *const c_void) -> bool {
        unsafe { *this.cast::<bool>() }
    }

    /// Untold, the answer is ONNX Runtime's own, either way; told, it is
    /// no until told otherwise, and whether anyone asked is said once.
    /// One test, the state being the process's.
    #[test]
    fn the_answer_is_onnx_runtimes_until_told() {
        let ask = |own: bool| unsafe { answer((&raw const own).cast()) };
        assert!(ask(true) && !ask(false));
        assert!(!greycard_weights_on_card(true), "nobody told yet");
        assert!(!greycard_weights_on_card(false), "nobody asked");
        assert!(ask(true));
        greycard_weights_on_card(true);
        assert!(!ask(true) && !ask(true) && !ask(false));
        assert!(greycard_weights_on_card(false));
        assert!(ask(true) && !ask(false));
        assert!(!greycard_weights_on_card(false));
    }
}
