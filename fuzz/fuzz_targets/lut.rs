//! A look table, a `.cube`'s text or a HaldCLUT's PNG: never a panic, and
//! one that reads has as many nodes as its size says.
#![no_main]

use greycard_core::lut::Lut3d;
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let cube = std::str::from_utf8(data)
        .ok()
        .and_then(|text| Lut3d::from_cube(text).ok());
    for lut in cube.into_iter().chain(Lut3d::from_hald(data).ok()) {
        assert_eq!(lut.data.len(), lut.size.pow(3));
        let _ = lut.apply([0.2, 0.5, 0.8], 1.0);
    }
});
