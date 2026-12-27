//! A Bayer raw of our own, for what asks a file's mosaic: the learned
//! denoiser, which a linear DNG never reaches.

use ::rawler::cfa::{CFA, PlaneColor};
use ::rawler::decoders::Camera;
use ::rawler::dng::writer::DngWriter;
use ::rawler::dng::{
    CompressionParams, CropMode, DNG_VERSION_V1_4, DngCompression, DngPhotometricConversion,
};
use ::rawler::pixarray::PixU16;
use ::rawler::rawimage::{
    BlackLevel, CFAConfig, RawImage, RawPhotometricInterpretation, WhiteLevel,
};

/// A `w` by `h` RGGB DNG, uncompressed, a texture over black 100 and
/// under white 4000; `seed` moves it, so two files are two frames.
pub fn bayer_dng(w: usize, h: usize, seed: u16) -> Vec<u8> {
    let data: Vec<u16> = (0..w * h)
        .map(|i| 600 + ((i % w) as u16 * 7 + (i / w) as u16 * 13 + seed * 29) % 900)
        .collect();
    let cfa = CFA::new("RGGB");
    let mut camera = Camera::new();
    camera.make = "Test".into();
    camera.model = "Mosaic".into();
    camera.clean_make = camera.make.clone();
    camera.clean_model = camera.model.clone();
    camera.cfa = cfa.clone();
    // The camera's colors are linear sRGB's.
    camera.color_matrix.insert(
        ::rawler::imgop::xyz::Illuminant::D65,
        vec![
            3.2406, -1.5372, -0.4986, -0.9689, 1.8758, 0.0415, 0.0557, -0.2040, 1.0570,
        ],
    );
    let raw = RawImage::new(
        camera,
        PixU16::new_with(data, w, h),
        1,
        [2.0, 1.0, 1.5, f32::NAN],
        RawPhotometricInterpretation::Cfa(CFAConfig::new(&cfa, &PlaneColor::default())),
        Some(BlackLevel::new(&[100u16], 1, 1, 1)),
        Some(WhiteLevel::new(vec![4000])),
        false,
    );
    let mut file = std::io::Cursor::new(Vec::new());
    let mut dng = DngWriter::new(&mut file, DNG_VERSION_V1_4).expect("a writer");
    let mut main = dng.subframe_on_root(0);
    main.raw_image(
        &raw,
        CropMode::ActiveArea,
        DngCompression::Uncompressed,
        DngPhotometricConversion::Original,
        &CompressionParams::default(),
    )
    .expect("the raw image written");
    main.finalize().expect("the raw image's IFD");
    dng.load_base_tags(&raw).expect("the base tags");
    dng.close().expect("the DNG closed");
    file.into_inner()
}
