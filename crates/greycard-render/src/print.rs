//! Single-image paper layouts, inspired by Ed Baak's Evoque Qt
//! `borderspanel.cpp`, but keeping the whole image in every mode.
//! The layout and raster are independent of the editor and printer driver.

use anyhow::{Context, Result, bail, ensure};
use image::{ImageBuffer, Rgb, imageops};

use crate::export::{Pixels, Rendered};

pub const PPI: u32 = 300;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    A4,
    A3,
    A2,
}

impl Paper {
    pub const ALL: [Self; 3] = [Self::A4, Self::A3, Self::A2];

    pub fn name(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::A2 => "A2",
        }
    }

    pub fn millimeters(self) -> (f64, f64) {
        match self {
            Self::A4 => (210.0, 297.0),
            Self::A3 => (297.0, 420.0),
            Self::A2 => (420.0, 594.0),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub paper: Paper,
    pub landscape: bool,
    pub mode: Mode,
    /// Minimum margin on every side.
    pub margin_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mode {
    Centered,
    Balanced,
    PassePartout { width_mm: f64, height_mm: f64 },
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Self::Centered => "Centered",
            Self::Balanced => "Balanced",
            Self::PassePartout { .. } => "Passe-Partout",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    pub width: u32,
    pub height: u32,
    pub image_width: u32,
    pub image_height: u32,
    pub left: u32,
    pub top: u32,
    pub opening: Option<Opening>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grid {
    Two,
    Three,
    Four,
}

impl Grid {
    fn dimensions(self) -> (u32, u32) {
        match self {
            Self::Two => (2, 1),
            Self::Three => (3, 1),
            Self::Four => (2, 2),
        }
    }

    pub fn capacity(self) -> usize {
        let (columns, rows) = self.dimensions();
        (columns * rows) as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Contain,
    Cover,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MultiLayout {
    pub page: Layout,
    pub grid: Grid,
    pub fit: Fit,
    pub spacing_mm: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placement {
    pub source: Opening,
    pub destination: Opening,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MultiPage {
    pub width: u32,
    pub height: u32,
    pub opening: Option<Opening>,
    pub placements: Vec<Placement>,
}

pub struct PageComposer {
    layout: MultiLayout,
    count: usize,
    tiles: Vec<(Opening, ImageBuffer<Rgb<u16>, Vec<u16>>)>,
}

impl PageComposer {
    pub fn new(layout: MultiLayout, count: usize) -> Result<Self> {
        ensure!(
            count > 0 && count <= layout.grid.capacity(),
            "Invalid number of print images"
        );
        layout.page(&vec![(1, 1); count])?;
        Ok(Self {
            layout,
            count,
            tiles: Vec::with_capacity(count),
        })
    }

    pub fn push(&mut self, image: Rendered) -> Result<()> {
        ensure!(self.tiles.len() < self.count, "Too many print images");
        let mut layout = self.layout;
        if layout.page.mode == Mode::Balanced {
            layout.page.mode = Mode::Centered;
        }
        let mut sizes = vec![(1, 1); self.count];
        sizes[self.tiles.len()] = (image.width, image.height);
        let placement = layout.page(&sizes)?.placements[self.tiles.len()];
        let Pixels::Sixteen(pixels) = image.pixels else {
            bail!("Print layout requires a 16-bit RGB export");
        };
        let samples = (image.width as usize)
            .checked_mul(image.height as usize)
            .and_then(|n| n.checked_mul(3))
            .context("Invalid print image dimensions")?;
        ensure!(pixels.len() == samples, "Invalid print image buffer");
        let source: ImageBuffer<Rgb<u16>, Vec<u16>> =
            ImageBuffer::from_raw(image.width, image.height, pixels)
                .context("Invalid print image buffer")?;
        let crop = placement.source;
        let cropped = imageops::crop_imm(&source, crop.left, crop.top, crop.width, crop.height);
        let target = placement.destination;
        let tile = imageops::resize(
            &*cropped,
            target.width,
            target.height,
            imageops::FilterType::Lanczos3,
        );
        self.tiles.push((target, tile));
        Ok(())
    }

    pub fn finish(self) -> Result<Rendered> {
        ensure!(self.tiles.len() == self.count, "A print image is missing");
        let bounds = self.layout.page.bounds()?;
        let shift = if self.layout.page.mode == Mode::Balanced {
            let top = self
                .tiles
                .iter()
                .map(|(p, _)| p.top)
                .min()
                .context("No images to print")?;
            let bottom = self
                .tiles
                .iter()
                .map(|(p, _)| p.top + p.height)
                .max()
                .context("No images to print")?;
            let desired = bounds
                .margin
                .max(((u64::from(bounds.height - (bottom - top)) * 2) / 5) as u32);
            i64::from(desired) - i64::from(top)
        } else {
            0
        };
        let mut raster = ImageBuffer::from_pixel(bounds.width, bounds.height, Rgb([u16::MAX; 3]));
        for (position, tile) in self.tiles {
            imageops::replace(
                &mut raster,
                &tile,
                i64::from(position.left),
                i64::from(position.top) + shift,
            );
        }
        Ok(Rendered {
            width: bounds.width,
            height: bounds.height,
            pixels: Pixels::Sixteen(raster.into_raw()),
            picture: None,
        })
    }
}

struct Bounds {
    width: u32,
    height: u32,
    area: Opening,
    opening: Option<Opening>,
    margin: u32,
}

impl Layout {
    fn bounds(self) -> Result<Bounds> {
        let (mut width, mut height) = self.paper.millimeters();
        if self.landscape {
            std::mem::swap(&mut width, &mut height);
        }
        let pixels = |mm: f64| (mm * f64::from(PPI) / 25.4).round() as u32;
        let (paper_width, paper_height) = (width, height);
        let (width, height) = (pixels(width), pixels(height));
        let (available_width, available_height, margin, opening) = match self.mode {
            Mode::PassePartout {
                width_mm,
                height_mm,
            } => {
                ensure!(
                    width_mm.is_finite()
                        && height_mm.is_finite()
                        && width_mm > 0.0
                        && height_mm > 0.0
                        && width_mm <= paper_width
                        && height_mm <= paper_height,
                    "The opening must fit on the selected paper"
                );
                let (w, h) = (pixels(width_mm), pixels(height_mm));
                ensure!(w > 0 && h > 0, "The opening is too small");
                (
                    w,
                    h,
                    0,
                    Some(Opening {
                        left: (width - w) / 2,
                        top: (height - h) / 2,
                        width: w,
                        height: h,
                    }),
                )
            }
            _ => {
                ensure!(
                    self.margin_mm.is_finite() && self.margin_mm >= 0.0,
                    "The margin must be a finite, non-negative number"
                );
                ensure!(
                    self.margin_mm * 2.0 < paper_width.min(paper_height),
                    "The margins leave no room for the image"
                );
                let margin = pixels(self.margin_mm);
                (
                    width.saturating_sub(2 * margin),
                    height.saturating_sub(2 * margin),
                    margin,
                    None,
                )
            }
        };
        ensure!(
            available_width > 0 && available_height > 0,
            "The margins leave no room for the image"
        );
        Ok(Bounds {
            width,
            height,
            area: opening.unwrap_or(Opening {
                left: margin,
                top: margin,
                width: available_width,
                height: available_height,
            }),
            opening,
            margin,
        })
    }

    pub fn page(self, image_width: u32, image_height: u32) -> Result<Page> {
        ensure!(
            image_width > 0 && image_height > 0,
            "No image dimensions available"
        );
        let Bounds {
            width,
            height,
            area,
            opening,
            margin,
        } = self.bounds()?;
        let available_width = area.width;
        let available_height = area.height;
        let scale = (f64::from(available_width) / f64::from(image_width))
            .min(f64::from(available_height) / f64::from(image_height));
        let target_width = (f64::from(image_width) * scale).round() as u32;
        let target_height = (f64::from(image_height) * scale).round() as u32;
        ensure!(
            target_width > 0 && target_height > 0,
            "The image is too narrow for this layout"
        );
        let spare_height = height - target_height;
        let top = match self.mode {
            Mode::Centered | Mode::PassePartout { .. } => spare_height / 2,
            Mode::Balanced => margin.max(((u64::from(spare_height) * 2) / 5) as u32),
        };
        Ok(Page {
            width,
            height,
            image_width: target_width,
            image_height: target_height,
            left: (width - target_width) / 2,
            top,
            opening,
        })
    }

    pub fn compose(self, rendered: &Rendered) -> Result<Rendered> {
        let page = self.page(rendered.width, rendered.height)?;
        let Pixels::Sixteen(pixels) = &rendered.pixels else {
            bail!("Print layout requires a 16-bit RGB export");
        };
        let samples = (rendered.width as usize)
            .checked_mul(rendered.height as usize)
            .and_then(|n| n.checked_mul(3))
            .context("Invalid print image dimensions")?;
        ensure!(
            pixels.len() == samples,
            "Print layout requires a 16-bit RGB export"
        );
        let source: ImageBuffer<Rgb<u16>, &[u16]> =
            ImageBuffer::from_raw(rendered.width, rendered.height, pixels.as_slice())
                .ok_or_else(|| anyhow::anyhow!("Invalid print image buffer"))?;
        let fitted = imageops::resize(
            &source,
            page.image_width,
            page.image_height,
            imageops::FilterType::Lanczos3,
        );
        let mut raster = ImageBuffer::from_pixel(page.width, page.height, Rgb([u16::MAX; 3]));
        imageops::replace(
            &mut raster,
            &fitted,
            i64::from(page.left),
            i64::from(page.top),
        );
        Ok(Rendered {
            width: page.width,
            height: page.height,
            pixels: Pixels::Sixteen(raster.into_raw()),
            picture: None,
        })
    }
}

impl MultiLayout {
    pub fn page(self, sizes: &[(u32, u32)]) -> Result<MultiPage> {
        ensure!(
            !sizes.is_empty() && sizes.len() <= self.grid.capacity(),
            "The number of images does not fit the selected layout"
        );
        ensure!(
            self.spacing_mm.is_finite() && self.spacing_mm >= 0.0,
            "The image spacing must be a finite, non-negative number"
        );
        let bounds = self.page.bounds()?;
        let spacing = (self.spacing_mm * f64::from(PPI) / 25.4).round();
        ensure!(
            spacing <= f64::from(u32::MAX),
            "The image spacing is too large"
        );
        let spacing = spacing as u32;
        let (columns, rows) = self.grid.dimensions();
        let horizontal_gap = spacing
            .checked_mul(columns - 1)
            .context("The image spacing is too large")?;
        let vertical_gap = spacing
            .checked_mul(rows - 1)
            .context("The image spacing is too large")?;
        let cell_width = bounds.area.width.checked_sub(horizontal_gap).unwrap_or(0) / columns;
        let cell_height = bounds.area.height.checked_sub(vertical_gap).unwrap_or(0) / rows;
        ensure!(
            cell_width > 0 && cell_height > 0,
            "The image spacing leaves no room for the images"
        );

        let mut placements = Vec::with_capacity(sizes.len());
        for (index, &(width, height)) in sizes.iter().enumerate() {
            ensure!(width > 0 && height > 0, "No image dimensions available");
            let column = index as u32 % columns;
            let row = index as u32 / columns;
            let cell_left = bounds.area.left + column * (cell_width + spacing);
            let cell_top = bounds.area.top + row * (cell_height + spacing);
            let (source, destination) = match self.fit {
                Fit::Contain => {
                    let scale = (f64::from(cell_width) / f64::from(width))
                        .min(f64::from(cell_height) / f64::from(height));
                    let w = (f64::from(width) * scale).round() as u32;
                    let h = (f64::from(height) * scale).round() as u32;
                    ensure!(w > 0 && h > 0, "An image is too narrow for this layout");
                    (
                        Opening {
                            left: 0,
                            top: 0,
                            width,
                            height,
                        },
                        Opening {
                            left: cell_left + (cell_width - w) / 2,
                            top: cell_top + (cell_height - h) / 2,
                            width: w,
                            height: h,
                        },
                    )
                }
                Fit::Cover => {
                    let (w, h) = if u64::from(width) * u64::from(cell_height)
                        > u64::from(height) * u64::from(cell_width)
                    {
                        (
                            (u64::from(height) * u64::from(cell_width) / u64::from(cell_height))
                                .max(1) as u32,
                            height,
                        )
                    } else {
                        (
                            width,
                            (u64::from(width) * u64::from(cell_height) / u64::from(cell_width))
                                .max(1) as u32,
                        )
                    };
                    (
                        Opening {
                            left: (width - w) / 2,
                            top: (height - h) / 2,
                            width: w,
                            height: h,
                        },
                        Opening {
                            left: cell_left,
                            top: cell_top,
                            width: cell_width,
                            height: cell_height,
                        },
                    )
                }
            };
            placements.push(Placement {
                source,
                destination,
            });
        }
        if self.page.mode == Mode::Balanced {
            let top = placements
                .iter()
                .map(|p| p.destination.top)
                .min()
                .context("No images to print")?;
            let bottom = placements
                .iter()
                .map(|p| p.destination.top + p.destination.height)
                .max()
                .context("No images to print")?;
            let desired = bounds
                .margin
                .max(((u64::from(bounds.height - (bottom - top)) * 2) / 5) as u32);
            let shift = i64::from(desired) - i64::from(top);
            for placement in &mut placements {
                placement.destination.top = (i64::from(placement.destination.top) + shift) as u32;
            }
        }
        Ok(MultiPage {
            width: bounds.width,
            height: bounds.height,
            opening: bounds.opening,
            placements,
        })
    }

    pub fn compose(self, images: &[Rendered]) -> Result<Rendered> {
        self.compose_at(images, None)
    }

    pub fn preview(self, images: &[Rendered], edge: u32) -> Result<Rendered> {
        ensure!(edge > 0, "The preview size must be positive");
        self.compose_at(images, Some(edge))
    }

    fn compose_at(self, images: &[Rendered], edge: Option<u32>) -> Result<Rendered> {
        let sizes = images
            .iter()
            .map(|image| (image.width, image.height))
            .collect::<Vec<_>>();
        let page = self.page(&sizes)?;
        let scale = edge.map_or(1.0, |edge| {
            (f64::from(edge) / f64::from(page.width.max(page.height))).min(1.0)
        });
        let scaled = |n: u32| (f64::from(n) * scale).round() as u32;
        let width = scaled(page.width).max(1);
        let height = scaled(page.height).max(1);
        let mut raster = ImageBuffer::from_pixel(width, height, Rgb([u16::MAX; 3]));
        for (image, placement) in images.iter().zip(&page.placements) {
            let Pixels::Sixteen(pixels) = &image.pixels else {
                bail!("Print layout requires a 16-bit RGB export");
            };
            let samples = (image.width as usize)
                .checked_mul(image.height as usize)
                .and_then(|n| n.checked_mul(3))
                .context("Invalid print image dimensions")?;
            ensure!(
                pixels.len() == samples,
                "Print layout requires a 16-bit RGB export"
            );
            let source: ImageBuffer<Rgb<u16>, &[u16]> =
                ImageBuffer::from_raw(image.width, image.height, pixels.as_slice())
                    .context("Invalid print image buffer")?;
            let crop = placement.source;
            let cropped = imageops::crop_imm(&source, crop.left, crop.top, crop.width, crop.height);
            let target = placement.destination;
            let left = scaled(target.left);
            let top = scaled(target.top);
            let right = scaled(target.left + target.width).min(width);
            let bottom = scaled(target.top + target.height).min(height);
            ensure!(
                right > left && bottom > top,
                "The preview is too small for this layout"
            );
            let fitted = imageops::resize(
                &*cropped,
                right - left,
                bottom - top,
                imageops::FilterType::Lanczos3,
            );
            imageops::replace(&mut raster, &fitted, i64::from(left), i64::from(top));
        }
        Ok(Rendered {
            width,
            height,
            pixels: Pixels::Sixteen(raster.into_raw()),
            picture: None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn multi(grid: Grid, fit: Fit) -> MultiLayout {
        MultiLayout {
            page: Layout {
                paper: Paper::A4,
                landscape: false,
                mode: Mode::Centered,
                margin_mm: 10.0,
            },
            grid,
            fit,
            spacing_mm: 5.0,
        }
    }

    #[test]
    fn multi_layout_places_images_in_rows_or_a_grid_and_accepts_partial_pages() {
        for (grid, count, columns) in [(Grid::Two, 2, 2), (Grid::Three, 3, 3), (Grid::Four, 4, 2)] {
            let layout = multi(grid, Fit::Contain);
            let sizes = vec![(4000, 3000); count];
            let page = layout.page(&sizes).unwrap();
            assert_eq!(page.placements.len(), count);
            for (index, placement) in page.placements.iter().enumerate() {
                assert_eq!(
                    placement.source,
                    Opening {
                        left: 0,
                        top: 0,
                        width: 4000,
                        height: 3000
                    }
                );
                assert!(placement.destination.left + placement.destination.width <= page.width);
                assert!(placement.destination.top + placement.destination.height <= page.height);
                if index % columns != 0 {
                    let previous = page.placements[index - 1].destination;
                    assert!(placement.destination.left > previous.left + previous.width);
                }
                if index >= columns {
                    assert!(
                        placement.destination.top
                            > page.placements[index - columns].destination.top
                    );
                }
            }
            assert_eq!(layout.page(&sizes[..1]).unwrap().placements.len(), 1);
            assert!(layout.page(&[]).is_err());
            assert!(layout.page(&vec![(1, 1); count + 1]).is_err());
        }
    }

    #[test]
    fn multi_layout_cover_crops_around_the_center_and_rejects_bad_spacing() {
        let layout = multi(Grid::Two, Fit::Cover);
        let page = layout.page(&[(4000, 1000), (1000, 4000)]).unwrap();
        let wide = page.placements[0];
        let tall = page.placements[1];
        assert!(wide.source.width < 4000);
        assert!(tall.source.height < 4000);
        assert_eq!(wide.source.left, (4000 - wide.source.width) / 2);
        assert_eq!(tall.source.top, (4000 - tall.source.height) / 2);
        assert_eq!(wide.destination.width, tall.destination.width);
        assert_eq!(wide.destination.height, tall.destination.height);
        assert!(
            MultiLayout {
                spacing_mm: f64::NAN,
                ..layout
            }
            .page(&[(1, 1)])
            .is_err()
        );
        assert!(
            MultiLayout {
                spacing_mm: 1000.0,
                ..layout
            }
            .page(&[(1, 1)])
            .is_err()
        );
        assert!(layout.page(&[(0, 1)]).is_err());
    }

    #[test]
    fn multi_layout_composes_each_image_and_leaves_paper_white() {
        let layout = multi(Grid::Two, Fit::Contain);
        let image = |color: [u16; 3]| Rendered {
            width: 2,
            height: 2,
            pixels: Pixels::Sixteen(color.repeat(4)),
            picture: None,
        };
        let page = layout.page(&[(2, 2), (2, 2)]).unwrap();
        let rendered = layout
            .compose(&[image([u16::MAX, 0, 0]), image([0, 0, u16::MAX])])
            .unwrap();
        let Pixels::Sixteen(pixels) = rendered.pixels else {
            panic!("expected 16-bit RGB")
        };
        assert_eq!(&pixels[..3], &[u16::MAX; 3]);
        for (placement, expected) in page
            .placements
            .iter()
            .zip([[u16::MAX, 0, 0], [0, 0, u16::MAX]])
        {
            let rect = placement.destination;
            let index = (((rect.top + rect.height / 2) * page.width + rect.left + rect.width / 2)
                * 3) as usize;
            assert_eq!(&pixels[index..index + 3], &expected);
        }
    }

    #[test]
    fn sequential_multi_composition_matches_balanced_partial_page() {
        let layout = MultiLayout {
            page: Layout {
                mode: Mode::Balanced,
                margin_mm: 80.0,
                ..multi(Grid::Four, Fit::Contain).page
            },
            ..multi(Grid::Four, Fit::Contain)
        };
        let images = || {
            vec![
                Rendered {
                    width: 4,
                    height: 2,
                    pixels: Pixels::Sixteen([12000, 23000, 34000].repeat(8)),
                    picture: None,
                },
                Rendered {
                    width: 2,
                    height: 4,
                    pixels: Pixels::Sixteen([45000, 32000, 21000].repeat(8)),
                    picture: None,
                },
                Rendered {
                    width: 2,
                    height: 2,
                    pixels: Pixels::Sixteen([5000, 33000, 50000].repeat(4)),
                    picture: None,
                },
            ]
        };
        let expected = layout.compose(&images()).unwrap();
        let mut composer = PageComposer::new(layout, 3).unwrap();
        for image in images() {
            composer.push(image).unwrap();
        }
        let actual = composer.finish().unwrap();
        assert_eq!(
            (actual.width, actual.height),
            (expected.width, expected.height)
        );
        let (Pixels::Sixteen(actual), Pixels::Sixteen(expected)) = (actual.pixels, expected.pixels)
        else {
            panic!("expected 16-bit RGB");
        };
        assert_eq!(actual, expected);
    }

    #[test]
    fn paper_layout_fits_and_centers_without_cropping() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            mode: Mode::Centered,
            margin_mm: 10.0,
        };
        let page = layout.page(6000, 4000).unwrap();
        assert_eq!((page.width, page.height), (2480, 3508));
        assert_eq!((page.image_width, page.image_height), (2244, 1496));
        assert_eq!((page.left, page.top), (118, 1006));
        let rotated = Layout {
            landscape: true,
            ..layout
        }
        .page(4000, 6000)
        .unwrap();
        assert_eq!((rotated.width, rotated.height), (3508, 2480));
        assert_eq!((rotated.image_width, rotated.image_height), (1496, 2244));
        for (paper, dimensions) in [
            (Paper::A4, (2480, 3508)),
            (Paper::A3, (3508, 4961)),
            (Paper::A2, (4961, 7016)),
        ] {
            let page = Layout { paper, ..layout }.page(6000, 4000).unwrap();
            assert_eq!((page.width, page.height), dimensions);
            assert!(page.left >= 118 && page.top >= 118);
        }
    }

    #[test]
    fn invalid_layouts_are_refused() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            mode: Mode::Centered,
            margin_mm: 10.0,
        };
        for margin_mm in [-1.0, f64::NAN, f64::INFINITY, 105.0] {
            assert!(
                Layout {
                    margin_mm,
                    ..layout
                }
                .page(100, 100)
                .is_err()
            );
        }
        assert!(layout.page(0, 100).is_err());
        assert!(layout.page(u32::MAX, 1).is_err());
    }

    #[test]
    fn passe_partout_fits_the_full_image_inside_a_centered_opening() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            margin_mm: 10.0,
            mode: Mode::PassePartout {
                width_mm: 100.0,
                height_mm: 150.0,
            },
        };
        let page = layout.page(6000, 4000).unwrap();
        let opening = page.opening.unwrap();
        assert_eq!(
            (opening.left, opening.top, opening.width, opening.height),
            (649, 868, 1181, 1772)
        );
        assert_eq!(
            (page.left, page.top, page.image_width, page.image_height),
            (649, 1360, 1181, 787)
        );
        let portrait = Layout {
            landscape: true,
            ..layout
        }
        .page(4000, 6000)
        .unwrap();
        let portrait_opening = portrait.opening.unwrap();
        assert!(portrait.left >= portrait_opening.left && portrait.top >= portrait_opening.top);
        assert!(
            portrait.left + portrait.image_width <= portrait_opening.left + portrait_opening.width
        );
        assert!(
            portrait.top + portrait.image_height <= portrait_opening.top + portrait_opening.height
        );
        for (width_mm, height_mm) in [
            (0.0, 100.0),
            (f64::NAN, 100.0),
            (211.0, 100.0),
            (100.0, 298.0),
        ] {
            assert!(
                Layout {
                    mode: Mode::PassePartout {
                        width_mm,
                        height_mm
                    },
                    ..layout
                }
                .page(6000, 4000)
                .is_err()
            );
        }
        let source = Rendered {
            width: 2,
            height: 1,
            pixels: Pixels::Sixteen(vec![12345, 23456, 34567, 12345, 23456, 34567]),
            picture: None,
        };
        let composed = layout.compose(&source).unwrap();
        let Pixels::Sixteen(pixels) = composed.pixels else {
            panic!("not sixteen bits")
        };
        let pixel = |x: u32, y: u32| {
            let i = (y as usize * page.width as usize + x as usize) * 3;
            &pixels[i..i + 3]
        };
        assert_eq!(
            pixel(opening.left, opening.top),
            &[u16::MAX; 3],
            "the opening guide is not rendered"
        );
        assert_eq!(
            pixel(
                page.left + page.image_width / 2,
                page.top + page.image_height / 2
            ),
            &[12345, 23456, 34567]
        );
    }

    #[test]
    fn raster_keeps_sixteen_bit_pixels_and_white_margins() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            mode: Mode::Centered,
            margin_mm: 80.0,
        };
        let source = Rendered {
            width: 2,
            height: 1,
            pixels: Pixels::Sixteen(vec![12345, 23456, 34567, 12345, 23456, 34567]),
            picture: None,
        };
        let page = layout.page(2, 1).unwrap();
        let rendered = layout.compose(&source).unwrap();
        let Pixels::Sixteen(pixels) = rendered.pixels else {
            panic!("not sixteen bits")
        };
        assert_eq!(&pixels[..3], &[65535; 3]);
        let at = ((page.top + page.image_height / 2) * page.width
            + page.left
            + page.image_width / 2) as usize
            * 3;
        assert_eq!(&pixels[at..at + 3], &[12345, 23456, 34567]);
    }

    #[test]
    fn balanced_fits_the_whole_image_with_a_heavier_bottom_border() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            mode: Mode::Balanced,
            margin_mm: 10.0,
        };
        let page = layout.page(6000, 4000).unwrap();
        assert_eq!((page.left, page.top), (118, 804));
        assert_eq!(page.width - page.left - page.image_width, 118);
        assert_eq!(page.height - page.top - page.image_height, 1208);
        assert_eq!((page.image_width, page.image_height), (2244, 1496));
        let landscape = Layout {
            landscape: true,
            margin_mm: 25.7,
            ..layout
        }
        .page(4000, 6000)
        .unwrap();
        assert_eq!((landscape.width, landscape.height), (3508, 2480));
        assert_eq!(
            (landscape.image_width, landscape.image_height),
            (1248, 1872)
        );
        assert_eq!((landscape.left, landscape.top), (1130, 304));
    }

    #[test]
    fn balanced_composition_keeps_both_edges() {
        let layout = Layout {
            paper: Paper::A4,
            landscape: false,
            mode: Mode::Balanced,
            margin_mm: 80.0,
        };
        let mut pixels = vec![0; 9 * 3 * 3];
        for y in 0..3 {
            for x in 3..6 {
                pixels[(y * 9 + x) * 3..(y * 9 + x + 1) * 3].fill(32000);
            }
        }
        let source = Rendered {
            width: 9,
            height: 3,
            pixels: Pixels::Sixteen(pixels),
            picture: None,
        };
        let page = layout.page(9, 3).unwrap();
        let output = layout.compose(&source).unwrap();
        let Pixels::Sixteen(pixels) = output.pixels else {
            panic!("not sixteen bits")
        };
        let at = ((page.top + page.image_height / 2) * page.width
            + page.left
            + page.image_width / 2) as usize
            * 3;
        assert_eq!(&pixels[..3], &[u16::MAX; 3]);
        assert!(pixels[at..at + 3].iter().all(|v| v.abs_diff(32000) <= 2));
        let left = ((page.top + page.image_height / 2) * page.width
            + page.left
            + page.image_width / 6) as usize
            * 3;
        let right = ((page.top + page.image_height / 2) * page.width
            + page.left
            + page.image_width * 5 / 6) as usize
            * 3;
        assert!(pixels[left..left + 3].iter().all(|v| *v < 5000));
        assert!(pixels[right..right + 3].iter().all(|v| *v < 5000));
    }
}
