//! Temporary, full-resolution wavelet component pictures for the viewport.
//!
//! These are diagnostic pictures, not edits: callers must not use them
//! for exports or apply the photograph's look to a detail visualization.

use std::ops::RangeInclusive;

use greycard_core::color::srgb_decode;
use greycard_core::error::{Error, Result};
use greycard_core::image::WorkingImage;
use greycard_core::wavelet::{self, Component};

/// A single detail, adjacent details combined, or the low-frequency image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Detail(RangeInclusive<usize>),
    Residual,
}

/// Replace an owned copy of the full working image with a component picture.
///
/// Detail is shown around mid-gray on the sRGB curve, with the largest
/// absolute coefficient across all channels reaching black or white.
/// A zero detail is mid-gray. The residual is left in working space.
/// Scales are one-based; an invalid selection leaves the image unchanged.
pub fn render(image: &mut WorkingImage, scales: usize, selection: Selection) -> Result<()> {
    if image.data.iter().any(|value| !value.is_finite()) {
        return Err(Error::Unsupported(
            "wavelet preview: image contains non-finite samples".into(),
        ));
    }

    let group = match &selection {
        Selection::Detail(range) => {
            if range.is_empty() || *range.start() == 0 || *range.end() > scales {
                return Err(Error::Unsupported(
                    "wavelet preview: invalid detail selection".into(),
                ));
            }
            (range.start() != range.end()).then(|| range.clone())
        }
        Selection::Residual => None,
    };

    wavelet::process_image(image, scales, group, |component, values| {
        let selected = match (&selection, component) {
            (Selection::Detail(range), Component::Detail { first, last }) => {
                first == *range.start() && last == *range.end()
            }
            (Selection::Residual, Component::Residual) => true,
            _ => false,
        };
        if !selected {
            values.fill(0.0);
        }
    })?;

    if image.data.iter().any(|value| !value.is_finite()) {
        return Err(Error::Unsupported(
            "wavelet preview: component contains non-finite samples".into(),
        ));
    }

    if matches!(selection, Selection::Detail(_)) {
        let largest = image
            .data
            .iter()
            .fold(0.0_f32, |largest, value| largest.max(value.abs()));
        for value in &mut image.data {
            let signed = if largest == 0.0 {
                0.0
            } else {
                *value / largest
            };
            *value = srgb_decode(0.5 + 0.5 * signed);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> WorkingImage {
        let data = (0..9 * 9 * 3)
            .map(|i| (i % 23) as f32 / 7.0 - 1.0)
            .collect();
        WorkingImage::from_data(9, 9, data).unwrap()
    }

    #[test]
    fn detail_and_groups_show_signed_coefficients_with_automatic_contrast() {
        for range in [1..=1, 1..=2, 2..=3] {
            let mut reference = image();
            let mut details = Vec::new();
            wavelet::process_image(&mut reference, 3, None, |component, values| {
                if matches!(component, Component::Detail { .. }) {
                    details.push(values.to_vec());
                }
            })
            .unwrap();
            let selected: Vec<f32> = (0..reference.data.len())
                .map(|i| range.clone().map(|scale| details[scale - 1][i]).sum())
                .collect();
            let largest = selected.iter().fold(0.0_f32, |a, b| a.max(b.abs()));
            let mut preview = image();
            render(&mut preview, 3, Selection::Detail(range)).unwrap();
            for (&actual, &value) in preview.data.iter().zip(&selected) {
                let expected = srgb_decode(0.5 + 0.5 * value / largest);
                assert!((actual - expected).abs() < 1e-6);
            }
        }
    }

    #[test]
    fn constant_detail_is_neutral_gray_and_residual_is_the_low_frequency_image() {
        let mut constant = WorkingImage::from_data(5, 5, vec![2.0; 5 * 5 * 3]).unwrap();
        render(&mut constant, 2, Selection::Detail(1..=1)).unwrap();
        assert!(constant.data.iter().all(|&value| value == srgb_decode(0.5)));

        let mut reference = image();
        let mut residual = Vec::new();
        wavelet::process_image(&mut reference, 3, None, |component, values| {
            if component == Component::Residual {
                residual = values.to_vec();
            }
        })
        .unwrap();
        let mut preview = image();
        render(&mut preview, 3, Selection::Residual).unwrap();
        assert_eq!(preview.data, residual);
    }

    #[test]
    fn invalid_selection_leaves_the_picture_untouched() {
        for range in [0..=1, std::ops::RangeInclusive::new(2, 1), 1..=4] {
            let mut preview = image();
            let original = preview.clone();
            assert!(render(&mut preview, 3, Selection::Detail(range)).is_err());
            assert_eq!(preview, original);
        }
        let mut preview = image();
        preview.data[0] = f32::INFINITY;
        assert!(render(&mut preview, 3, Selection::Residual).is_err());
        assert_eq!(preview.data[0], f32::INFINITY);

        let mut overflow = WorkingImage::from_data(3, 3, vec![f32::MAX; 3 * 3 * 3]).unwrap();
        assert!(render(&mut overflow, 1, Selection::Residual).is_err());
    }
}
