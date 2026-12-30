//! A TIFF's directories as they are judged before anything reads them:
//! never a panic, whatever they name.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| greycard_core::testing::heads::tiff(data));
