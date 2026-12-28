//! A picture's head as a folder's listing reads it, a JPEG's, a PNG's, a
//! TIFF's, or a HEIF's boxes: never a panic, whatever its segments say.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| greycard_core::testing::heads::picture(data));
