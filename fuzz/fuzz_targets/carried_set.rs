//! A collection, a smart one, a stack, or a deletion as a folder carries
//! it: never a panic, and one that reads can be written for that folder
//! and read again. The first byte says which.
#![no_main]

use std::path::Path;

use greycard_library::carry::{Parsed, parse, to_text};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Some((which, bytes)) = data.split_first() else {
        return;
    };
    let folder = Path::new("/shoot");
    let ends = [".json", ".smart.json", ".stack.json", ".gone.json"];
    let name = format!("a{}", ends[usize::from(which % 4)]);
    if let Ok(Parsed::Item(item)) = parse(folder, &name, bytes) {
        let text = to_text(&item, folder);
        let back = parse(folder, &name, text.as_bytes());
        assert!(matches!(back, Ok(Parsed::Item(_))), "{back:?}\n{text}");
    }
});
