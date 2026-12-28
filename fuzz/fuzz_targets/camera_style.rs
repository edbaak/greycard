//! A raw's head to the style its camera was set to: never a panic.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(Some(style)) = greycard_core::decode::style::camera_style_bytes(data) {
        let _ = (style.summary(), style.group_key());
    }
});
