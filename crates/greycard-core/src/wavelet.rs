//! Streaming, undecimated wavelet decomposition and reconstruction.
//!
//! The separable hat transform and reflected boundaries are adapted from
//! darktable's `src/common/dwt.c` at
//! bc1c87af7a22fb3920799fa7f7a2e84f5dd9af70, copyright 2017-2026
//! darktable developers, GPL-3.0-or-later. That source credits Marco
//! Rossini's GIMP Wavelet Decompose plugin. This implementation accepts
//! one- or three-channel images, processes a contiguous range of scales
//! as one component when requested, and does not implement preview scaling.
//!
//! Each detail is the difference between successive smoothed images. A
//! callback may inspect or modify it before it is added to the result;
//! the final callback receives the residual. Modifications do not affect
//! the decomposition of subsequent scales.

use std::ops::RangeInclusive;

use crate::error::{Error, Result};
use crate::image::WorkingImage;

/// A detail component (numbered from one), or the final low-frequency image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Component {
    Detail { first: usize, last: usize },
    Residual,
}

/// Maximum full-resolution detail scales accepted for these dimensions.
///
/// The pinned reference requires `2^scales` to be less than the smaller
/// dimension. Empty dimensions have no valid scales.
pub fn max_scales(width: usize, height: usize) -> usize {
    let smaller = width.min(height);
    if smaller <= 1 {
        0
    } else {
        (usize::BITS - 1 - (smaller - 1).leading_zeros()) as usize
    }
}

/// Decompose, visit components from finest to coarsest, and reconstruct.
///
/// `data` is a row-major, interleaved one- or three-channel image. The
/// optional inclusive range combines adjacent, one-based detail scales
/// before calling `visit`. With zero scales the callback sees the whole
/// input as the residual. Parameters and allocations are checked before
/// the image is modified. An invalid request returns an error.
///
/// The callback's slice is temporary. Copy a component if it must remain
/// available after the callback returns. In addition to `data`, this
/// uses two image-sized buffers and one row; a grouped range requires one
/// more image-sized buffer.
pub fn process(
    data: &mut [f32],
    width: usize,
    height: usize,
    channels: usize,
    scales: usize,
    group: Option<RangeInclusive<usize>>,
    mut visit: impl FnMut(Component, &mut [f32]),
) -> Result<()> {
    let invalid = |why: &str| Error::Unsupported(format!("wavelet: {why}"));
    if width == 0 || height == 0 || !matches!(channels, 1 | 3) {
        return Err(invalid(
            "expected nonempty image with one or three channels",
        ));
    }
    let len = width
        .checked_mul(height)
        .and_then(|n| n.checked_mul(channels))
        .filter(|&n| n <= isize::MAX as usize / size_of::<f32>())
        .ok_or_else(|| invalid("image dimensions overflow"))?;
    if data.len() != len {
        return Err(invalid("sample count does not match image dimensions"));
    }
    if scales > max_scales(width, height) {
        return Err(invalid("too many scales for image dimensions"));
    }
    if let Some(range) = &group
        && (range.is_empty() || *range.start() == 0 || *range.end() > scales)
    {
        return Err(invalid("invalid detail scale group"));
    }
    if scales == 0 {
        visit(Component::Residual, data);
        return Ok(());
    }

    fn buffer(len: usize) -> Result<Vec<f32>> {
        let mut v = Vec::new();
        v.try_reserve_exact(len)
            .map_err(|e| Error::Unsupported(format!("wavelet allocation failed: {e}")))?;
        v.resize(len, 0.0);
        Ok(v)
    }

    let mut work = buffer(len)?;
    let mut result = buffer(len)?;
    let mut row = buffer(width * channels)?;
    let mut merged = group.as_ref().map(|_| buffer(len)).transpose()?;
    let mut current = &mut *data;
    let mut coarse = work.as_mut_slice();
    for level in 1..=scales {
        let step = 1usize << (level - 1);
        for y in 0..height {
            let above = y.abs_diff(step);
            let below = if y + step < height {
                y + step
            } else {
                2 * (height - 1) - (y + step)
            };
            for x in 0..width * channels {
                let i = y * width * channels + x;
                coarse[i] = 2.0 * current[i]
                    + current[above * width * channels + x]
                    + current[below * width * channels + x];
            }
        }
        for y in 0..height {
            let offset = y * width * channels;
            for x in 0..width {
                let left = x.abs_diff(step);
                let right = if x + step < width {
                    x + step
                } else {
                    2 * (width - 1) - (x + step)
                };
                for c in 0..channels {
                    let i = offset + x * channels + c;
                    let smooth = (2.0 * coarse[i]
                        + coarse[offset + left * channels + c]
                        + coarse[offset + right * channels + c])
                        / 16.0;
                    row[x * channels + c] = smooth;
                    current[i] -= smooth;
                }
            }
            coarse[offset..offset + row.len()].copy_from_slice(&row);
        }

        if let Some(range) = &group
            && range.contains(&level)
        {
            let combined = merged.as_mut().expect("group buffer allocated");
            for (sum, &value) in combined.iter_mut().zip(current.iter()) {
                *sum += value;
            }
            if level == *range.end() {
                visit(
                    Component::Detail {
                        first: *range.start(),
                        last: *range.end(),
                    },
                    combined,
                );
                for (sum, &value) in result.iter_mut().zip(combined.iter()) {
                    *sum += value;
                }
            }
        } else {
            visit(
                Component::Detail {
                    first: level,
                    last: level,
                },
                current,
            );
            for (sum, &value) in result.iter_mut().zip(current.iter()) {
                *sum += value;
            }
        }
        std::mem::swap(&mut current, &mut coarse);
    }
    visit(Component::Residual, current);
    for (sum, &value) in result.iter_mut().zip(current.iter()) {
        *sum += value;
    }
    data.copy_from_slice(&result);
    Ok(())
}

/// Process an existing linear working-space RGB image.
pub fn process_image(
    image: &mut WorkingImage,
    scales: usize,
    group: Option<RangeInclusive<usize>>,
    visit: impl FnMut(Component, &mut [f32]),
) -> Result<()> {
    process(
        &mut image.data,
        image.width,
        image.height,
        WorkingImage::CHANNELS,
        scales,
        group,
        visit,
    )
}

#[cfg(test)]
#[path = "wavelet_tests.rs"]
mod tests;
