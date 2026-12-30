//! An XML text's attributes and namespaces counted before it is parsed,
//! and the parse: never a panic, and never a count under what the
//! document holds. What the readers of XMP, GPX, and lens profiles all go
//! through first.
#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    if let Ok(text) = std::str::from_utf8(data) {
        greycard_core::xml::check_count(text);
    }
});
