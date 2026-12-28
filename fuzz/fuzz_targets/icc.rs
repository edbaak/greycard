//! An ICC profile a picture embeds: never a panic.
#![no_main]

use greycard_core::picture::MatrixTrc;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Some(profile) = MatrixTrc::parse(data) {
        let _ = profile.white_point();
    }
});
