//! Clone and heal: a region of the picture replaced from another
//! part of it. Clone copies the source under a soft edge. Heal keeps
//! the source's texture and gives it the destination's color and
//! light, the classic frequency separation, with the destination's
//! low frequencies taken from outside the region so the blemish being
//! removed does not color its own replacement, and carried across it
//! along the surroundings' slope, so a sky keeps its gradient, as far
//! as the picture at the region's own rim bears the slope out.

use crate::image::WorkingImage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Clone,
    Heal,
}

/// A destination: a window of the picture, each pixel's coverage (0
/// to 1, the region itself with its soft edge) and the ring just
/// outside it that says what the region's surroundings look like.
#[derive(Debug, Clone)]
pub struct Region {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub cover: Vec<f32>,
    pub ring: Vec<f32>,
}

impl Region {
    /// The region's own size, in pixels: the extent of its coverage.
    fn radius(&self) -> f32 {
        let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
        for y in 0..self.height {
            for x in 0..self.width {
                if self.cover[y * self.width + x] > 0.0 {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        if x0 == usize::MAX {
            return 1.0;
        }
        ((x1 - x0).max(y1 - y0) as f32 / 2.0).max(1.0)
    }

    /// Half the region's width where it is widest, in pixels: a spot's
    /// radius, a stroke's however long it is. The way from its deepest
    /// pixel to the nearest one it leaves alone, by steps along rows,
    /// columns, and diagonals. A region cut by the picture's edge is taken
    /// to go on past it, so this may be more than [`Self::radius`].
    fn half_width(&self) -> f32 {
        // Every pixel of a small region, and some 700 across a large
        // one: a stroke narrower than 20 of those has the sigma its
        // length allows it ([`Self::sigma`]), whatever its width.
        let step = (self.width.max(self.height) / 700).max(1);
        let (w, h) = (self.width.div_ceil(step), self.height.div_ceil(step));
        const FAR: f32 = 1e9;
        // A border of FAR around it, so no neighbor needs a check.
        let stride = w + 2;
        let mut way = vec![FAR; stride * (h + 2)];
        for y in 0..h {
            for x in 0..w {
                if self.cover[y * step * self.width + x * step] <= 0.0 {
                    way[(y + 1) * stride + x + 1] = 0.0;
                }
            }
        }
        let aslant = std::f32::consts::SQRT_2;
        let nearer = |way: &mut [f32], i: usize, from: [usize; 4]| {
            let [beside, over, left, right] = from.map(|j| way[j]);
            way[i] = way[i]
                .min(beside.min(over) + 1.0)
                .min(left.min(right) + aslant);
        };
        for y in 1..=h {
            for i in y * stride + 1..=y * stride + w {
                let up = i - stride;
                nearer(&mut way, i, [i - 1, up, up - 1, up + 1]);
            }
        }
        let mut most = 0.0f32;
        for y in (1..=h).rev() {
            for i in (y * stride + 1..=y * stride + w).rev() {
                let down = i + stride;
                nearer(&mut way, i, [i + 1, down, down + 1, down - 1]);
                most = most.max(way[i]);
            }
        }
        (most * step as f32).max(1.0)
    }

    /// The sigma a Heal of the region parts texture from light at: half
    /// a spot's radius. A stroke's goes with its width, so its light
    /// comes from beside it and not from along it: a little wider than
    /// a spot's, since a stroke has less around each of its pixels to
    /// outweigh what its soft edge lets in. Never under a 25th of half
    /// the region's extent, which bounds the grids ([`grid_cell`]).
    fn sigma(&self) -> f32 {
        let radius = self.radius();
        (self.half_width() * 0.7)
            .max(radius / 25.0)
            .min(radius / 2.0)
            .max(1.5)
    }
}

/// Where to take the source from: the offset whose surroundings match
/// the region's ring best, from candidates on two rings around it.
pub fn find_source(image: &WorkingImage, region: &Region) -> (i32, i32) {
    let r = region.radius();
    let mut best = ((0, 0), f32::INFINITY);
    for &scale in &[2.2f32, 3.2] {
        for k in 0..16 {
            let angle = k as f32 * std::f32::consts::TAU / 16.0;
            let offset = (
                (angle.cos() * r * scale).round() as i32,
                (angle.sin() * r * scale).round() as i32,
            );
            if !inside(image, region, offset) {
                continue;
            }
            let score = ring_score(image, region, offset);
            if score < best.1 {
                best = (offset, score);
            }
        }
    }
    best.0
}

fn inside(image: &WorkingImage, region: &Region, offset: (i32, i32)) -> bool {
    let x0 = region.x as i32 + offset.0;
    let y0 = region.y as i32 + offset.1;
    x0 >= 0
        && y0 >= 0
        && x0 + region.width as i32 <= image.width as i32
        && y0 + region.height as i32 <= image.height as i32
}

/// The mean squared difference over the ring between the picture and
/// the picture shifted by `offset`.
fn ring_score(image: &WorkingImage, region: &Region, offset: (i32, i32)) -> f32 {
    let (mut sum, mut weight) = (0.0f32, 0.0f32);
    for y in 0..region.height {
        for x in 0..region.width {
            let w = region.ring[y * region.width + x];
            if w <= 0.0 {
                continue;
            }
            let d = pixel(image, region.x + x, region.y + y);
            let s = pixel(
                image,
                (region.x as i32 + x as i32 + offset.0) as usize,
                (region.y as i32 + y as i32 + offset.1) as usize,
            );
            sum += w * ((d[0] - s[0]).powi(2) + (d[1] - s[1]).powi(2) + (d[2] - s[2]).powi(2));
            weight += w;
        }
    }
    if weight > 0.0 {
        sum / weight
    } else {
        f32::INFINITY
    }
}

fn pixel(image: &WorkingImage, x: usize, y: usize) -> [f32; 3] {
    let x = x.min(image.width - 1);
    let y = y.min(image.height - 1);
    let i = (y * image.width + x) * 3;
    [image.data[i], image.data[i + 1], image.data[i + 2]]
}

/// Replace the region from the picture `offset` away, by `method`, at
/// `opacity`.
pub fn apply(
    image: &mut WorkingImage,
    region: &Region,
    offset: (i32, i32),
    method: Method,
    opacity: f32,
) {
    use rayon::prelude::*;
    let (w, h) = (region.width, region.height);
    // The source window, clamped at the picture's edge.
    let mut src = vec![0.0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let sx = ((region.x + x) as i32).saturating_add(offset.0).max(0) as usize;
            let sy = ((region.y + y) as i32).saturating_add(offset.1).max(0) as usize;
            src[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&pixel(image, sx, sy));
        }
    }
    let replacement = match method {
        Method::Clone => src,
        Method::Heal => {
            let mut dst = vec![0.0f32; w * h * 3];
            for y in 0..h {
                for x in 0..w {
                    dst[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(&pixel(
                        image,
                        region.x + x,
                        region.y + y,
                    ));
                }
            }
            let sigma = region.sigma();
            let cell = grid_cell(sigma, w, h);
            let outside: Vec<f32> = region.cover.iter().map(|c| 1.0 - c).collect();
            // One after the other: each blur is bound by memory, not
            // threads, so running them together saves no time and holds
            // a third window of floats.
            let mut src_low = blur(&src, w, h, sigma, None);
            let mut dst_low = blur(&dst, w, h, sigma, Some(&outside));
            let mut light: Vec<f32> = dst_low
                .par_iter()
                .zip(&src_low)
                .map(|(d, s)| d - s)
                .collect();
            Tilt::of(&src, w, h, sigma, None, cell).add_to(&mut src_low, w);
            Tilt::of(&dst, w, h, sigma, Some(&outside), cell).add_to(&mut dst_low, w);
            Rim::of(&src, &dst, region, sigma, cell).hold(&mut light, &src_low, &dst_low, w);
            drop((dst, src_low, dst_low));
            light.par_iter_mut().zip(&src).for_each(|(l, s)| *l += s);
            light
        }
    };
    apply_replacement(image, region, &replacement, opacity);
}

/// Blend `replacement`, the region's window in the picture's own
/// values, into the picture under the coverage at `opacity`. Its
/// values may be kept in any element that widens to f32 exactly: a
/// fill kept at half precision is blended from where it is kept, with
/// no copy, to the bit as its values widened first would be.
pub fn apply_replacement<T: Copy>(
    image: &mut WorkingImage,
    region: &Region,
    replacement: &[T],
    opacity: f32,
) where
    f32: From<T>,
{
    let w = region.width;
    for y in 0..region.height {
        for x in 0..w {
            let a = (region.cover[y * w + x] * opacity).clamp(0.0, 1.0);
            if a <= 0.0 {
                continue;
            }
            let i = ((region.y + y) * image.width + region.x + x) * 3;
            let j = (y * w + x) * 3;
            for c in 0..3 {
                image.data[i + c] += (f32::from(replacement[j + c]) - image.data[i + c]) * a;
            }
        }
    }
}

/// A region's replacement ([`apply_replacement`]), whatever its values
/// are kept in.
pub trait Replacement {
    /// Blend it into `image` under the region's coverage at `opacity`.
    fn blend(&self, image: &mut WorkingImage, region: &Region, opacity: f32);
}

impl<T: Copy> Replacement for [T]
where
    f32: From<T>,
{
    fn blend(&self, image: &mut WorkingImage, region: &Region, opacity: f32) {
        apply_replacement(image, region, self, opacity);
    }
}

impl<T: Copy> Replacement for Vec<T>
where
    f32: From<T>,
{
    fn blend(&self, image: &mut WorkingImage, region: &Region, opacity: f32) {
        apply_replacement(image, region, self, opacity);
    }
}

impl<T: Copy> Replacement for std::sync::Arc<[T]>
where
    f32: From<T>,
{
    fn blend(&self, image: &mut WorkingImage, region: &Region, opacity: f32) {
        apply_replacement(image, region, self, opacity);
    }
}

/// The side of the cells a [`Tilt`] and a [`Rim`] are worked out on: a
/// tenth of `sigma`, or for a stroke long for its width what keeps the
/// window under 300 cells a side.
fn grid_cell(sigma: f32, w: usize, h: usize) -> usize {
    ((sigma / 10.0) as usize).max(w.max(h).div_ceil(300)).max(1)
}

/// The radius of the box that three times over is a Gaussian of `sigma`.
fn box_radius(sigma: f32) -> usize {
    (((4.0 * sigma * sigma + 1.0).sqrt() - 1.0) / 2.0)
        .round()
        .max(1.0) as usize
}

/// How much wider than the blur the slope is read: wide enough that
/// noise at the rim and what the soft edge lets in do not tilt it,
/// narrow enough that an edge past the far side of the region hardly
/// does.
const SLOPE_WIDER: f32 = 1.2;

/// What a weighted blur is off by over a slope. Under the region's
/// cover the blur is a mean of pixels to one side, so it is the
/// picture's value at their center of weight and not at the pixel: too
/// dark on a gradient's dark side, too light on its light side, a step
/// at each rim. This is the slope about each pixel, the weighted least
/// squares plane's, times the way from that center to the pixel.
///
/// It is worked out on a grid of `cell` pixels and read between: at a
/// tenth of the blur's sigma, within a hundredth of the blur's miss of
/// what every pixel's own would be ([`grid_cell`]).
struct Tilt {
    cell: usize,
    across: Vec<usize>,
    /// Each cell's three channels, row by row.
    add: Vec<[f32; 3]>,
    /// The least and the most of each channel where the weight is
    /// whole: the slope never carries the blur past them.
    range: Range,
    down: Vec<usize>,
}

/// The sums a [`Tilt`] is made from: the weight, and by the weight x, y,
/// xx, yy, xy, then each channel's value, value x, and value y.
const SUMS: usize = 15;

/// The least and the most of each channel.
type Range = [(f32, f32); 3];

/// Where a box over cells starts or ends: a cell, and the pixels into
/// it.
type Place = (usize, f64);

impl Tilt {
    fn of(
        data: &[f32],
        w: usize,
        h: usize,
        sigma: f32,
        weight: Option<&[f32]>,
        cell: usize,
    ) -> Self {
        use rayon::prelude::*;
        let cell = cell.max(1);
        // The cells' edges, in pixels, the last cell cut at the window's.
        let (across, down) = (edges(w, cell), edges(h, cell));
        let (cw, ch) = (across.len() - 1, down.len() - 1);
        let mut range = [(f32::INFINITY, f32::NEG_INFINITY); 3];
        if cw == 0 || ch == 0 {
            return Self {
                cell,
                across,
                add: Vec::new(),
                range,
                down,
            };
        }
        // Values from the first pixel's, so an even field sums to nothing
        // and is blurred as it always was, to the bit.
        let from = [data[0], data[1], data[2]];
        let at = |x: usize, half: usize| x as f64 - half as f64;
        let rows: Vec<(Vec<[f64; SUMS]>, Range)> = (0..ch)
            .into_par_iter()
            .map(|cy| {
                let mut sums = vec![[0.0f64; SUMS]; cw];
                let mut range = [(f32::INFINITY, f32::NEG_INFINITY); 3];
                for y in down[cy]..down[cy + 1] {
                    let py = at(y, h / 2);
                    for x in 0..w {
                        let i = y * w + x;
                        let wt = weight.map_or(1.0, |m| m[i]);
                        if wt <= 0.0 {
                            continue;
                        }
                        let px = at(x, w / 2);
                        let v = &data[i * 3..i * 3 + 3];
                        let s = &mut sums[x / cell];
                        let m = f64::from(wt);
                        for (o, k) in s.iter_mut().zip([1.0, px, py, px * px, py * py, px * py]) {
                            *o += m * k;
                        }
                        for c in 0..3 {
                            let d = m * f64::from(v[c] - from[c]);
                            s[6 + c * 3] += d;
                            s[7 + c * 3] += d * px;
                            s[8 + c * 3] += d * py;
                            if wt >= 1.0 {
                                range[c] = (range[c].0.min(v[c]), range[c].1.max(v[c]));
                            }
                        }
                    }
                }
                (sums, range)
            })
            .collect();
        for (_, r) in &rows {
            for c in 0..3 {
                range[c] = (range[c].0.min(r[c].0), range[c].1.max(r[c].1));
            }
        }
        // Each sum a plane of its own, a mean over the cell's pixels.
        let area = |cx: usize, cy: usize| {
            ((across[cx + 1] - across[cx]) * (down[cy + 1] - down[cy])) as f64
        };
        let plane = |k: usize, r: usize| -> Vec<f64> {
            let mut p: Vec<f64> = rows
                .iter()
                .enumerate()
                .flat_map(|(cy, (row, _))| {
                    row.iter()
                        .enumerate()
                        .map(move |(cx, s)| (cx, cy, s[k]))
                        .collect::<Vec<_>>()
                })
                .map(|(cx, cy, s)| s / area(cx, cy))
                .collect();
            for _ in 0..3 {
                box_cells(&mut p, &across, &down, r);
            }
            p
        };
        let near: Vec<Vec<f64>> = (0..3)
            .into_par_iter()
            .map(|k| plane(k, box_radius(sigma)))
            .collect();
        let wide: Vec<Vec<f64>> = (0..SUMS)
            .into_par_iter()
            .map(|k| plane(k, box_radius(sigma * SLOPE_WIDER)))
            .collect();
        let middle =
            |e: &[usize], i: usize, half: usize| (e[i] + e[i + 1] - 1) as f64 / 2.0 - half as f64;
        let add = (0..cw * ch)
            .into_par_iter()
            .map(|i| {
                let (n, m) = (near[0][i], wide[0][i]);
                // As the blur has it: no weight in reach, nothing to say.
                if n <= 1e-6 || m <= 1e-6 {
                    return [0.0; 3];
                }
                let to = (
                    middle(&across, i % cw, w / 2) - near[1][i] / n,
                    middle(&down, i / cw, h / 2) - near[2][i] / n,
                );
                let of = |k: usize| wide[k][i] / m;
                let (mx, my) = (of(1), of(2));
                let (xx, yy, xy) = (of(3) - mx * mx, of(4) - my * my, of(5) - mx * my);
                // A little held back, so weight all in a line (a region
                // along the picture's edge) has a slope along it only.
                let held = (xx + yy) * 5e-4 + 1e-9;
                let (xx, yy) = (xx + held, yy + held);
                let det = xx * yy - xy * xy;
                std::array::from_fn(|c| {
                    let v = of(6 + c * 3);
                    let (vx, vy) = (of(7 + c * 3) - v * mx, of(8 + c * 3) - v * my);
                    let slope = ((yy * vx - xy * vy) / det, (xx * vy - xy * vx) / det);
                    (slope.0 * to.0 + slope.1 * to.1) as f32
                })
            })
            .collect();
        Self {
            cell,
            across,
            add,
            range,
            down,
        }
    }

    /// Add it to `low`, the blur it was made for, `w` pixels a row.
    fn add_to(&self, low: &mut [f32], w: usize) {
        use rayon::prelude::*;
        if self.add.is_empty() {
            return;
        }
        let cw = self.across.len() - 1;
        let columns: Vec<_> = (0..w)
            .map(|x| between(&self.across, self.cell, x))
            .collect();
        low.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            let (y0, y1, ty) = between(&self.down, self.cell, y);
            let (above, below) = (&self.add[y0 * cw..][..cw], &self.add[y1 * cw..][..cw]);
            for (px, &(x0, x1, tx)) in row.as_chunks_mut::<3>().0.iter_mut().zip(&columns) {
                for (c, v) in px.iter_mut().enumerate() {
                    let a = above[x0][c] + (above[x1][c] - above[x0][c]) * tx;
                    let b = below[x0][c] + (below[x1][c] - below[x0][c]) * tx;
                    let (least, most) = self.range[c];
                    *v = (*v + a + (b - a) * ty).max(least.min(*v)).min(most.max(*v));
                }
            }
        });
    }
}

/// The edges of cells of `cell` pixels over `n`, in pixels, the last
/// cell cut at the window's.
fn edges(n: usize, cell: usize) -> Vec<usize> {
    (0..=n.div_ceil(cell)).map(|i| (i * cell).min(n)).collect()
}

/// The two cells whose middles pixel `p` lies between, and how far it is
/// to the second; past the outer middles, the line through the nearest
/// two carried on.
fn between(edges: &[usize], cell: usize, p: usize) -> (usize, usize, f32) {
    let last = edges.len() - 2;
    if last == 0 {
        return (0, 0, 0.0);
    }
    let middle = |i: usize| (edges[i] + edges[i + 1] - 1) as f32 / 2.0;
    let own = p / cell;
    let a = if (p as f32) < middle(own) {
        own.saturating_sub(1)
    } else {
        own.min(last - 1)
    };
    let t = (p as f32 - middle(a)) / (middle(a + 1) - middle(a));
    (a, a + 1, t)
}

/// What the picture right at the region's rim says its light is: the
/// destination less the source there, carried under the cover as a
/// membrane stretched over the rim, each cell the mean of the four
/// around it. A ramp comes out as the ramp, as a [`Tilt`] has it, but a
/// band a little way past the rim has no part in it. By itself it makes
/// too much of whatever lies on the rim, a twig or a grain; what it is
/// for is to say whether the slope is to be believed ([`Rim::hold`]).
struct Rim {
    cell: usize,
    across: Vec<usize>,
    down: Vec<usize>,
    /// Each cell's place in `light`, or none where the region's window
    /// has neither cover nor ring.
    at: Vec<Option<usize>>,
    light: Vec<[f32; 3]>,
}

impl Rim {
    fn of(src: &[f32], dst: &[f32], region: &Region, sigma: f32, cell: usize) -> Self {
        use rayon::prelude::*;
        let (w, h) = (region.width, region.height);
        let (across, down) = (edges(w, cell), edges(h, cell));
        let (cw, ch) = (across.len() - 1, down.len() - 1);
        // Each cell's weight, the difference by it, and whether it is in
        // the region at all.
        let cells: Vec<([f64; 4], bool)> = (0..ch)
            .into_par_iter()
            .flat_map_iter(|cy| {
                let mut row = vec![([0.0f64; 4], false); cw];
                for y in down[cy]..down[cy + 1] {
                    for x in 0..w {
                        let i = y * w + x;
                        let cover = region.cover[i];
                        if cover <= 0.0 && region.ring[i] <= 0.0 {
                            continue;
                        }
                        let (sum, on) = &mut row[x / cell];
                        *on = true;
                        // Only the outer half of the soft edge: further
                        // in, the blemish may show through it.
                        let m = f64::from(1.0 - 2.0 * cover);
                        if m > 0.0 {
                            sum[0] += m;
                            for c in 0..3 {
                                sum[c + 1] += m * f64::from(dst[i * 3 + c] - src[i * 3 + c]);
                            }
                        }
                    }
                }
                row
            })
            .collect();
        let mut at = vec![None; cw * ch];
        let mut on = Vec::new();
        for (i, (_, is)) in cells.iter().enumerate() {
            if *is {
                at[i] = Some(on.len());
                on.push(i);
            }
        }
        let beside: Vec<[Option<usize>; 4]> = on
            .iter()
            .map(|&i| {
                let (x, y) = (i % cw, i / cw);
                [
                    (x > 0).then(|| at[i - 1]).flatten(),
                    (x + 1 < cw).then(|| at[i + 1]).flatten(),
                    (y > 0).then(|| at[i - cw]).flatten(),
                    (y + 1 < ch).then(|| at[i + cw]).flatten(),
                ]
            })
            .collect();
        // The rim is read over about a tenth of sigma: a cell where the
        // cells are that, less of one where they are larger. At a whole
        // cell the picture would hold as hard as a neighbor does.
        let reach = f64::from(sigma) / 10.0;
        let area = reach.min(cell as f64).powi(2);
        let hold: Vec<f64> = on.iter().map(|&i| cells[i].0[0] / area).collect();
        let channels: Vec<Vec<f64>> = (0..3)
            .into_par_iter()
            .map(|c| {
                let pull: Vec<f64> = on
                    .iter()
                    .zip(&hold)
                    .map(|(&i, k)| {
                        let sum = &cells[i].0;
                        if sum[0] > 0.0 {
                            k * sum[c + 1] / sum[0]
                        } else {
                            0.0
                        }
                    })
                    .collect();
                membrane(&hold, &pull, &beside)
            })
            .collect();
        let light = (0..on.len())
            .map(|i| std::array::from_fn(|c| channels[c][i] as f32))
            .collect();
        Self {
            cell,
            across,
            down,
            at,
            light,
        }
    }

    /// Carry `light`, the destination's blur less the source's, toward
    /// what the two are along their slopes, `src_low` and `dst_low`, as
    /// far as the rim's own light goes that way: the middle one of the
    /// three. It lies between the first two whatever the rim says, so the
    /// worst it can be is one of them.
    fn hold(&self, light: &mut [f32], src_low: &[f32], dst_low: &[f32], w: usize) {
        use rayon::prelude::*;
        if self.light.is_empty() {
            return;
        }
        let cw = self.across.len() - 1;
        let columns: Vec<_> = (0..w)
            .map(|x| between(&self.across, self.cell, x))
            .collect();
        light
            .par_chunks_mut(w * 3)
            .zip(src_low.par_chunks(w * 3))
            .zip(dst_low.par_chunks(w * 3))
            .enumerate()
            .for_each(|(y, ((row, src), dst))| {
                let (y0, y1, ty) = between(&self.down, self.cell, y);
                for (x, &(x0, x1, tx)) in columns.iter().enumerate() {
                    // The cells about the pixel, those off the region
                    // left out.
                    let (mut rim, mut weight) = ([0.0f32; 3], 0.0f32);
                    for (cx, cy, m) in [
                        (x0, y0, (1.0 - tx) * (1.0 - ty)),
                        (x1, y0, tx * (1.0 - ty)),
                        (x0, y1, (1.0 - tx) * ty),
                        (x1, y1, tx * ty),
                    ] {
                        if let Some(i) = self.at[cy * cw + cx] {
                            weight += m;
                            for (r, l) in rim.iter_mut().zip(&self.light[i]) {
                                *r += m * l;
                            }
                        }
                    }
                    if weight <= 0.0 {
                        continue;
                    }
                    for (c, rim) in rim.into_iter().enumerate() {
                        let i = x * 3 + c;
                        let (level, sloped) = (row[i], dst[i] - src[i]);
                        let toward = level.min(sloped).max(rim / weight);
                        row[i] = level.max(sloped).min(toward);
                    }
                }
            });
    }
}

/// The values over cells that lie as near `pull` over `hold`, by
/// `hold`, as they lie to the cells `beside` them: conjugate gradients,
/// each step divided by the cell's own share. Its count of steps goes
/// with a region's width in cells, some 20 a side, and not its length.
fn membrane(hold: &[f64], pull: &[f64], beside: &[[Option<usize>; 4]]) -> Vec<f64> {
    let total: f64 = hold.iter().sum();
    if total <= 0.0 {
        return vec![0.0; hold.len()];
    }
    let own: Vec<f64> = hold
        .iter()
        .zip(beside)
        .map(|(k, b)| k + b.iter().flatten().count() as f64 + 1e-9)
        .collect();
    let left = |v: &[f64], i: usize| {
        own[i] * v[i] - beside[i].iter().flatten().map(|&j| v[j]).sum::<f64>()
    };
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let mut v = vec![pull.iter().sum::<f64>() / total; hold.len()];
    let mut off: Vec<f64> = (0..v.len()).map(|i| pull[i] - left(&v, i)).collect();
    let mut step: Vec<f64> = off.iter().zip(&own).map(|(o, d)| o / d).collect();
    let mut size = dot(&off, &step);
    let enough = size * 1e-9;
    let mut to = step.clone();
    let mut along = vec![0.0; v.len()];
    for _ in 0..500 {
        // Not a number compares as not over, and stops it too.
        if !(size > enough && size > 1e-20) {
            break;
        }
        for (i, a) in along.iter_mut().enumerate() {
            *a = left(&to, i);
        }
        let far = size / dot(&to, &along);
        for i in 0..v.len() {
            v[i] += far * to[i];
            off[i] -= far * along[i];
            step[i] = off[i] / own[i];
        }
        let next = dot(&off, &step);
        for (t, s) in to.iter_mut().zip(&step) {
            *t = s + *t * (next / size);
        }
        size = next;
    }
    v
}

/// One box blur of `p` in place, a value a cell, the cells' `across` and
/// `down` edges in pixels: at each cell's middle the mean over 2`r` + 1
/// pixels, cut at the window's edge as [`box_pass`] cuts it, a cell the
/// box ends in counted by the share of it inside.
fn box_cells(p: &mut [f64], across: &[usize], down: &[usize], r: usize) {
    let cw = across.len() - 1;
    let reach = |edges: &[usize]| -> Vec<(Place, Place, f64)> {
        let n = edges[edges.len() - 1] as f64;
        let cell = edges[1];
        // A place in pixels as a cell and the pixels into it.
        let split = |e: f64| {
            let i = (e as usize / cell).min(edges.len() - 2);
            (i, e - edges[i] as f64)
        };
        edges
            .windows(2)
            .map(|e| {
                let middle = (e[0] + e[1]) as f64 / 2.0;
                let half = r as f64 + 0.5;
                let (a, b) = ((middle - half).max(0.0), (middle + half).min(n));
                (split(a), split(b), b - a)
            })
            .collect()
    };
    let (xs, ys) = (reach(across), reach(down));
    let mut sum = vec![0.0f64; cw + 1];
    let mut line = vec![0.0f64; cw];
    for row in p.chunks_exact_mut(cw) {
        for x in 0..cw {
            sum[x + 1] = sum[x] + row[x] * (across[x + 1] - across[x]) as f64;
        }
        for (o, &((a, ia), (b, ib), n)) in line.iter_mut().zip(&xs) {
            *o = (sum[b] + row[b] * ib - sum[a] - row[a] * ia) / n;
        }
        row.copy_from_slice(&line);
    }
    let rows = p.to_vec();
    let mut sums = vec![0.0f64; rows.len() + cw];
    for y in 0..down.len() - 1 {
        let tall = (down[y + 1] - down[y]) as f64;
        let (made, next) = sums.split_at_mut((y + 1) * cw);
        for x in 0..cw {
            next[x] = made[y * cw + x] + rows[y * cw + x] * tall;
        }
    }
    for (row, &((a, ia), (b, ib), n)) in p.chunks_exact_mut(cw).zip(&ys) {
        for (x, o) in row.iter_mut().enumerate() {
            let to = |y: usize, into: f64| sums[y * cw + x] + rows[y * cw + x] * into;
            *o = (to(b, ib) - to(a, ia)) / n;
        }
    }
}

/// A Gaussian blur of three-channel `data`, as three box blurs. With
/// `weight` the blur is normalized by the blurred weight, so pixels
/// weighted nothing take their value from those around them.
fn blur(data: &[f32], w: usize, h: usize, sigma: f32, weight: Option<&[f32]>) -> Vec<f32> {
    use rayon::prelude::*;
    let r = box_radius(sigma);
    let mut v: Vec<f32> = match weight {
        Some(wt) => data
            .par_iter()
            .enumerate()
            .map(|(i, d)| d * wt[i / 3])
            .collect(),
        None => data.to_vec(),
    };
    let mut wt: Option<Vec<f32>> = weight.map(|w| w.to_vec());
    let mut scratch = vec![0.0f32; v.len()];
    for _ in 0..3 {
        box_pass(&mut v, &mut scratch, w, h, 3, r);
    }
    if let Some(m) = &mut wt {
        scratch.truncate(m.len());
        for _ in 0..3 {
            box_pass(m, &mut scratch, w, h, 1, r);
        }
    }
    drop(scratch);
    match wt {
        Some(m) => v
            .par_iter()
            .enumerate()
            .map(|(i, x)| x / m[i / 3].max(1e-6))
            .collect(),
        None => v,
    }
}

/// How many floats of a row the column pass of [`box_pass`] takes at
/// once: each strip's rows are read and written whole.
const STRIP: usize = 128;

/// One box blur of `data` in place, rows then columns, `ch` channels,
/// window clamped at the edges, `scratch` (as long as `data`) holding
/// the rows' pass: each output the mean of its window, taken as the
/// difference of two running sums. Rows are summed one per task; the
/// columns a strip of [`STRIP`] floats at a time, down the rows in
/// order, keeping only the running sums the window still reaches. Every
/// sum adds the same values in the same order as one column summed
/// alone, so the result is that one's to the bit (the tests'
/// `box_pass_plain`, the pass as it was).
fn box_pass(data: &mut [f32], scratch: &mut [f32], w: usize, h: usize, ch: usize, r: usize) {
    use rayon::prelude::*;
    let stride = w * ch;
    if stride == 0 || h == 0 {
        return;
    }
    scratch
        .par_chunks_mut(stride)
        .zip(data.par_chunks(stride))
        .for_each_init(
            // Every channel's running sums at once, interleaved as the
            // row is.
            || vec![0.0f32; stride + ch],
            |sum, (out, row)| {
                for i in 0..stride {
                    sum[i + ch] = sum[i] + row[i];
                }
                for x in 0..w {
                    let a = x.saturating_sub(r);
                    let b = (x + r + 1).min(w);
                    let count = (b - a) as f32;
                    for c in 0..ch {
                        out[x * ch + c] = (sum[b * ch + c] - sum[a * ch + c]) / count;
                    }
                }
            },
        );
    // Each strip of whole pixels: its piece of every row of `data`,
    // written by that strip's task alone.
    let sw = (STRIP / ch).max(1) * ch;
    let mut strips: Vec<Vec<&mut [f32]>> = (0..stride.div_ceil(sw))
        .map(|_| Vec::with_capacity(h))
        .collect();
    for row in data.chunks_mut(stride) {
        for (k, piece) in row.chunks_mut(sw).enumerate() {
            strips[k].push(piece);
        }
    }
    // The running sums from row a to row b, b - a at most 2r + 1: a
    // ring of 2r + 2 of them, or every one for a short picture.
    let held = (h + 1).min(2 * r + 2);
    let scratch = &*scratch;
    strips.into_par_iter().enumerate().for_each_init(
        Vec::new,
        |ring: &mut Vec<f32>, (k, mut out)| {
            let x0 = k * sw;
            let n = out[0].len();
            ring.clear();
            ring.resize(held * n, 0.0);
            // The sums at rows 0 to `made` are made, row i's in slot
            // i % held.
            let mut made = 0;
            for (y, piece) in out.iter_mut().enumerate() {
                let a = y.saturating_sub(r);
                let b = (y + r + 1).min(h);
                while made < b {
                    let row = &scratch[made * stride + x0..made * stride + x0 + n];
                    let (from, to) = ((made % held) * n, ((made + 1) % held) * n);
                    for j in 0..n {
                        ring[to + j] = ring[from + j] + row[j];
                    }
                    made += 1;
                }
                let count = (b - a) as f32;
                let (sa, sb) = ((a % held) * n, (b % held) * n);
                for (j, o) in piece.iter_mut().enumerate() {
                    *o = (ring[sb + j] - ring[sa + j]) / count;
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64×64 picture: a horizontal gradient, a dark blemish at
    /// (20, 32) of radius 4, and a region over the blemish.
    fn scene() -> (WorkingImage, Region) {
        let (w, h) = (64usize, 64usize);
        let mut data = Vec::with_capacity(w * h * 3);
        for y in 0..h {
            for x in 0..w {
                let base = 0.2 + 0.6 * x as f32 / w as f32;
                let d = ((x as f32 - 20.0).powi(2) + (y as f32 - 32.0).powi(2)).sqrt();
                let v = if d < 4.0 { 0.02 } else { base };
                data.extend([v, v * 0.9, v * 0.8]);
            }
        }
        let image = WorkingImage {
            width: w,
            height: h,
            data,
        };
        let (r, ring) = (6.0f32, 10.0f32);
        let (x0, y0) = (20 - 10, 32 - 10);
        let (rw, rh) = (21usize, 21usize);
        let mut cover = Vec::new();
        let mut ringw = Vec::new();
        for y in 0..rh {
            for x in 0..rw {
                let d =
                    (((x0 + x) as f32 - 20.0).powi(2) + ((y0 + y) as f32 - 32.0).powi(2)).sqrt();
                cover.push(if d <= r { 1.0 } else { 0.0 });
                ringw.push(if d > r && d <= ring { 1.0 } else { 0.0 });
            }
        }
        let region = Region {
            x: x0,
            y: y0,
            width: rw,
            height: rh,
            cover,
            ring: ringw,
        };
        (image, region)
    }

    /// A source past what an `i32` holds arrives as its end, and reads
    /// the picture's edge on that side, as any source off it does.
    #[test]
    fn a_far_source_reads_the_edge_on_its_side() {
        for method in [Method::Clone, Method::Heal] {
            let of = |offset: (i32, i32)| {
                let (mut image, region) = scene();
                apply(&mut image, &region, offset, method, 1.0);
                image.data
            };
            for (far, near) in [
                ((i32::MAX, 0), (1000, 0)),
                ((i32::MIN, 0), (-1000, 0)),
                ((0, i32::MAX), (0, 1000)),
                ((i32::MIN, i32::MAX), (-1000, 1000)),
            ] {
                assert_eq!(of(far), of(near), "{method:?} {far:?}");
            }
        }
    }

    #[test]
    fn a_clone_copies_the_source_under_the_cover() {
        let (mut image, region) = scene();
        let before = image.clone();
        apply(&mut image, &region, (0, 20), Method::Clone, 1.0);
        // Inside: the source's value; outside: untouched.
        assert_eq!(pixel(&image, 20, 32), pixel(&before, 20, 52));
        assert_eq!(pixel(&image, 5, 5), pixel(&before, 5, 5));
        assert_eq!(pixel(&image, 20, 45), pixel(&before, 20, 45));
    }

    #[test]
    fn a_heal_takes_the_blemish_out_and_keeps_the_gradient() {
        let (mut image, region) = scene();
        let before = image.clone();
        // A source above: clean gradient, same columns.
        apply(&mut image, &region, (0, -20), Method::Heal, 1.0);
        for x in 16..=24 {
            let healed = pixel(&image, x, 32)[0];
            let expected = 0.2 + 0.6 * x as f32 / 64.0;
            assert!(
                (healed - expected).abs() < 0.03,
                "x {x}: healed {healed} expected {expected}"
            );
        }
        assert_eq!(pixel(&image, 5, 5), pixel(&before, 5, 5));
    }

    #[test]
    fn opacity_halves_the_change() {
        let (mut full, region) = scene();
        let mut half = full.clone();
        let before = full.clone();
        apply(&mut full, &region, (0, 20), Method::Clone, 1.0);
        apply(&mut half, &region, (0, 20), Method::Clone, 0.5);
        let (b, f, hf) = (
            pixel(&before, 20, 32)[0],
            pixel(&full, 20, 32)[0],
            pixel(&half, 20, 32)[0],
        );
        assert!((hf - (b + f) / 2.0).abs() < 1e-5);
    }

    #[test]
    fn a_replacement_is_blended_under_its_coverage() {
        let (mut image, mut region) = scene();
        let before = image.clone();
        // Half the cover at (21, 32), and all of it at an opacity of a
        // half.
        region.cover[10 * region.width + 11] = 0.5;
        let replacement = vec![1.0f32; region.width * region.height * 3];
        apply_replacement(&mut image, &region, &replacement, 0.5);
        let at = |im: &WorkingImage, x, y| pixel(im, x, y)[0];
        // Covered: half way to the replacement; a quarter where the
        // cover is a half; outside the cover, untouched.
        let b = at(&before, 20, 32);
        assert_eq!(at(&image, 20, 32), b + (1.0 - b) * 0.5);
        let b = at(&before, 21, 32);
        assert_eq!(at(&image, 21, 32), b + (1.0 - b) * 0.25);
        assert_eq!(pixel(&image, 10, 22), pixel(&before, 10, 22));
        assert_eq!(pixel(&image, 5, 5), pixel(&before, 5, 5));
    }

    #[test]
    fn a_replacement_kept_narrower_blends_as_widened() {
        // Values kept in an element narrower than f32 that widens to it
        // exactly, as a fill kept at half precision is, blend to the
        // bit as the same values widened first.
        let (image, region) = scene();
        let narrow: Vec<u16> = (0..region.width * region.height * 3)
            .map(|i| (i * 7919 % 65536) as u16)
            .collect();
        let wide: Vec<f32> = narrow.iter().map(|&v| f32::from(v)).collect();
        let bits = |im: &WorkingImage| im.data.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        let mut from_wide = image.clone();
        apply_replacement(&mut from_wide, &region, &wide, 0.7);
        let mut from_narrow = image.clone();
        apply_replacement(&mut from_narrow, &region, &narrow, 0.7);
        assert_eq!(bits(&from_narrow), bits(&from_wide));
        let shared: std::sync::Arc<[u16]> = narrow.into();
        let mut from_shared = image.clone();
        shared.blend(&mut from_shared, &region, 0.7);
        assert_eq!(bits(&from_shared), bits(&from_wide));
    }

    #[test]
    fn the_source_finder_prefers_matching_surroundings() {
        // The gradient runs along x, so a source straight above or
        // below matches the ring; one to the side does not.
        let (image, region) = scene();
        let (dx, dy) = find_source(&image, &region);
        assert!(dx.abs() <= 2, "offset ({dx}, {dy}) should be vertical");
        assert!(dy.abs() >= 10);
    }

    /// [`box_pass`] as it was, one column at a time on one thread:
    /// the reference the parallel one is held to, bit for bit.
    fn box_pass_plain(src: &[f32], w: usize, h: usize, ch: usize, r: usize) -> Vec<f32> {
        let mut rows = vec![0.0f32; src.len()];
        for y in 0..h {
            for c in 0..ch {
                let mut sum = vec![0.0f32; w + 1];
                for x in 0..w {
                    sum[x + 1] = sum[x] + src[(y * w + x) * ch + c];
                }
                for x in 0..w {
                    let a = x.saturating_sub(r);
                    let b = (x + r + 1).min(w);
                    rows[(y * w + x) * ch + c] = (sum[b] - sum[a]) / (b - a) as f32;
                }
            }
        }
        let mut out = vec![0.0f32; src.len()];
        for x in 0..w {
            for c in 0..ch {
                let mut sum = vec![0.0f32; h + 1];
                for y in 0..h {
                    sum[y + 1] = sum[y] + rows[(y * w + x) * ch + c];
                }
                for y in 0..h {
                    let a = y.saturating_sub(r);
                    let b = (y + r + 1).min(h);
                    out[(y * w + x) * ch + c] = (sum[b] - sum[a]) / (b - a) as f32;
                }
            }
        }
        out
    }

    /// The box pass in strips and on every thread gives what the plain
    /// one gives, to the bit: one and three channels, widths that are
    /// and are not a whole number of strips, a radius past the picture.
    #[test]
    fn the_box_pass_is_the_plain_ones_to_the_bit() {
        let noise = |n: usize| -> Vec<f32> {
            (0..n as u32)
                .map(|i| (i.wrapping_mul(2654435761) >> 8) as f32 / (1 << 24) as f32 * 3.0 - 0.5)
                .collect()
        };
        for (w, h) in [(1, 1), (1, 37), (37, 1), (21, 64), (64, 21), (130, 97)] {
            for ch in [1, 3] {
                let src = noise(w * h * ch);
                for r in [1, 4, 50] {
                    let bits = |v: Vec<f32>| v.into_iter().map(f32::to_bits).collect::<Vec<_>>();
                    assert_eq!(
                        bits({
                            let (mut data, mut scratch) = (src.clone(), vec![0.0; src.len()]);
                            box_pass(&mut data, &mut scratch, w, h, ch, r);
                            data
                        }),
                        bits(box_pass_plain(&src, w, h, ch, r)),
                        "{w}x{h}, {ch} channels, radius {r}"
                    );
                }
            }
        }
    }

    /// A round spot of radius `r` in the middle of a picture `n` wide,
    /// its edge feathered over the outer 0.3 as the editor's is.
    fn spot(n: usize, r: f32, at: (usize, usize)) -> Region {
        stroke(n, r, at, 0)
    }

    /// [`spot`] drawn `half` pixels to the left and to the right.
    fn stroke(n: usize, r: f32, (cx, cy): (usize, usize), half: usize) -> Region {
        let reach = (r * 1.7).ceil() as usize + 1;
        let (x, y) = (cx.saturating_sub(reach + half), cy.saturating_sub(reach));
        let (width, height) = (
            (cx + half + reach + 1).min(n) - x,
            (cy + reach + 1).min(n) - y,
        );
        let (mut cover, mut ring) = (Vec::new(), Vec::new());
        for j in 0..height {
            for i in 0..width {
                let dx = (x + i) as f32 - cx as f32;
                let dx = (dx.abs() - half as f32).max(0.0);
                let dy = (y + j) as f32 - cy as f32;
                let q = dx.hypot(dy) / r;
                let t = ((q - 0.7) / 0.3).clamp(0.0, 1.0);
                cover.push(1.0 - t * t * (3.0 - 2.0 * t));
                ring.push(if q > 1.0 && q <= 1.7 { 1.0 } else { 0.0 });
            }
        }
        Region {
            x,
            y,
            width,
            height,
            cover,
            ring,
        }
    }

    /// `n`×`n` of `of`, a value by the place, with noise of `noise`
    /// either way, the same each time.
    fn painted(n: usize, noise: f32, of: impl Fn(f32, f32) -> f32) -> WorkingImage {
        let mut data = Vec::with_capacity(n * n * 3);
        for i in 0..n * n {
            let v = of((i % n) as f32, (i / n) as f32);
            for (c, k) in [1.0, 0.9, 0.8].into_iter().enumerate() {
                let bits = ((i * 3 + c) as u32).wrapping_mul(2654435761);
                let bits = (bits ^ (bits >> 15)).wrapping_mul(0x85eb_ca6b);
                let bits = bits ^ (bits >> 13);
                data.push(v * k + noise * ((bits >> 8) as f32 / (1 << 23) as f32 - 1.0));
            }
        }
        WorkingImage {
            width: n,
            height: n,
            data,
        }
    }

    /// The most and the root mean square of what a Heal of a spot of
    /// radius `r` is off from `of` by, over its cover: a blemish healed
    /// from three radii above, each error a mean over a small square so
    /// noise does not stand for a step.
    fn heal_error(
        r: f32,
        at: (usize, usize),
        noise: f32,
        of: impl Fn(f32, f32) -> f32,
    ) -> (f32, f32) {
        let n = (r * 10.0) as usize;
        let mut image = painted(n, noise, &of);
        let region = spot(n, r, at);
        for y in 0..n {
            for x in 0..n {
                if (x as f32 - at.0 as f32).hypot(y as f32 - at.1 as f32) < r * 0.6 {
                    image.data[(y * n + x) * 3..(y * n + x) * 3 + 3].fill(0.02);
                }
            }
        }
        let offset = if at.1 as f32 > r * 5.0 - 1.0 {
            -3.2
        } else {
            3.2
        };
        apply(
            &mut image,
            &region,
            (0, (offset * r) as i32),
            Method::Heal,
            1.0,
        );
        let k = if noise > 0.0 {
            (r / 8.0).ceil() as usize
        } else {
            0
        };
        let (mut most, mut sum, mut count) = (0.0f32, 0.0f32, 0);
        for (i, _) in region.cover.iter().enumerate().filter(|(_, c)| **c > 0.02) {
            let (x, y) = (region.x + i % region.width, region.y + i / region.width);
            let (mut e, mut m) = (0.0, 0.0);
            for v in y.saturating_sub(k)..=(y + k).min(n - 1) {
                for u in x.saturating_sub(k)..=(x + k).min(n - 1) {
                    e += image.data[(v * n + u) * 3] - of(u as f32, v as f32);
                    m += 1.0;
                }
            }
            most = most.max((e / m).abs());
            sum += (e / m).powi(2);
            count += 1;
        }
        (most, (sum / count as f32).sqrt())
    }

    /// Heals of three sizes over what a sky or a wall does: a ramp comes
    /// out as the ramp, up to the picture's edge too, and a glow within a
    /// sixth of its rise over the radius. The blur alone was off by two
    /// fifths of the rise at each rim, one side dark and the other light.
    #[test]
    fn a_heal_follows_a_soft_gradient() {
        for r in [5.0f32, 12.0, 40.0] {
            let mid = (r * 5.0) as usize;
            let c = mid as f32;
            let ramp = |x: f32, y: f32| 0.4 + 0.05 * (x - c) / r + 0.03 * (y - c) / r;
            let glow = |x: f32, y: f32| {
                0.5 - 0.02 * (((x - c) / r - 1.5).powi(2) + ((y - c) / r - 0.5).powi(2))
            };
            let (most, _) = heal_error(r, (mid, mid), 0.0, ramp);
            assert!(most < 0.0012, "radius {r}, a ramp: off by {most}");
            let (most, _) = heal_error(r, (mid, mid), 0.01, ramp);
            assert!(most < 0.006, "radius {r}, a ramp with noise: off by {most}");
            let (most, rms) = heal_error(r, (mid, mid), 0.0, glow);
            assert!(
                most < 0.014 && rms < 0.009,
                "radius {r}, a glow: off by {most}, {rms}"
            );
            // Half off the picture's left side.
            let (most, _) = heal_error(r, (2, mid), 0.0, ramp);
            assert!(most < 0.003, "radius {r}, at the edge: off by {most}");
        }
    }

    /// The most any channel of a Heal from `offset` is off by, over its
    /// cover, where nothing was wrong with `image`, as a share of what
    /// is there.
    fn most_off(image: &WorkingImage, region: &Region, offset: (i32, i32)) -> f32 {
        let mut healed = image.clone();
        apply(&mut healed, region, offset, Method::Heal, 1.0);
        healed
            .data
            .iter()
            .zip(&image.data)
            .map(|(h, i)| (h / i - 1.0).abs())
            .fold(0.0, f32::max)
    }

    /// Shade with a sunlit, warmer band past the spot's rim, the source
    /// beside the spot with the band past its own: the slope between the
    /// two is no slope of the shade's, and alone it left the spot's side
    /// by the band dark and blue.
    #[test]
    fn a_heal_near_a_bright_band_is_not_tilted_by_it() {
        for r in [12.0f32, 40.0] {
            let mid = (r * 5.0) as usize;
            let mut image = painted(mid * 2, 0.0, |_, _| 0.2);
            let band = (mid as f32 - 1.4 * r) as usize;
            for y in 0..band {
                for x in 0..mid * 2 {
                    let i = (y * mid * 2 + x) * 3;
                    image.data[i..i + 3].copy_from_slice(&[1.6, 1.0, 0.4]);
                }
            }
            let region = spot(mid * 2, r, (mid, mid));
            let from = ((2.4 * r) as i32, 0);
            let off = most_off(&image, &region, from);
            assert!(off < 0.03, "radius {r}: off by {off}");
        }
    }

    /// A long stroke in a sky just above a roof, healed from the sky:
    /// its light comes from across its width, not from along its length,
    /// where a wider blur took in the roof.
    #[test]
    fn a_long_stroke_beside_an_edge_takes_little_of_it() {
        for r in [6.0f32, 20.0] {
            let n = (r * 22.0) as usize;
            let mid = n / 2;
            let sky = |_: f32, y: f32| {
                let y = (y - mid as f32) / r;
                if y > 1.4 { 0.05 } else { 0.5 + 0.02 * y }
            };
            let image = painted(n, 0.0, sky);
            for half in [2.0, 8.0] {
                let region = stroke(n, r, (mid, mid), (half * r) as usize);
                let off = most_off(&image, &region, (0, (-3.2 * r) as i32));
                assert!(
                    off < 0.17,
                    "radius {r}, {half} radii each way: off by {off}"
                );
            }
        }
    }

    /// A region's half width is a spot's radius and a stroke's, however
    /// long and however it lies, cut by the picture's edge or not; and a
    /// spot's sigma is half its radius, as it was.
    #[test]
    fn a_strokes_width_is_not_its_length() {
        let (n, r) = (400, 20.0f32);
        let near = |region: &Region| {
            let half = region.half_width();
            assert!((half - r).abs() < 1.6, "{half}");
        };
        for at in [(200, 200), (0, 200)] {
            let region = spot(n, r, at);
            near(&region);
            assert_eq!(region.sigma(), region.radius() / 2.0);
        }
        let long = stroke(n, r, (200, 200), 120);
        near(&long);
        assert!((long.sigma() - 14.0).abs() < 1.2, "{}", long.sigma());
        // The same on its side.
        let mut tall = long.clone();
        (tall.width, tall.height) = (long.height, long.width);
        for y in 0..tall.height {
            for x in 0..tall.width {
                tall.cover[y * tall.width + x] = long.cover[x * long.width + y];
            }
        }
        near(&tall);
        // Nothing covered, and all of it.
        for cover in [0.0, 1.0] {
            let mut region = spot(n, r, (200, 200));
            region.cover.fill(cover);
            assert!(region.half_width().is_finite());
        }
    }

    /// Windows of a few pixels, with no ring, all covered or none, come
    /// out finite.
    #[test]
    fn a_heal_of_next_to_nothing_is_finite() {
        for (w, h) in [(1usize, 1usize), (2, 1), (3, 3), (1, 9)] {
            for cover in [0.0f32, 0.5, 1.0] {
                let data = (0..w * h * 3).map(|i| i as f32 * 0.01).collect();
                let mut image = WorkingImage {
                    width: w,
                    height: h,
                    data,
                };
                let region = Region {
                    x: 0,
                    y: 0,
                    width: w,
                    height: h,
                    cover: vec![cover; w * h],
                    ring: vec![0.0; w * h],
                };
                apply(&mut image, &region, (0, 0), Method::Heal, 1.0);
                assert!(image.data.iter().all(|v| v.is_finite()), "{w}x{h}, {cover}");
            }
        }
    }

    /// A Heal beside a dark edge takes less of it than the blur alone
    /// did, and never goes past what is around it.
    #[test]
    fn a_heal_beside_an_edge_stays_within_its_surroundings() {
        for r in [5.0f32, 40.0] {
            let mid = (r * 5.0) as usize;
            let roof = |x: f32, _: f32| {
                if x > mid as f32 + 1.3 * r { 0.002 } else { 0.5 }
            };
            let (_, rms) = heal_error(r, (mid, mid), 0.0, roof);
            assert!(rms < 0.012, "radius {r}: off by {rms}");
            let n = mid * 2;
            for at in [0.0, 0.5, 1.0, 1.3] {
                let image = painted(
                    n,
                    0.0,
                    |x, _| if x > mid as f32 + at * r { 0.002 } else { 0.5 },
                );
                let region = spot(n, r, (mid, mid));
                let mut dst = Vec::new();
                for y in 0..region.height {
                    for x in 0..region.width {
                        dst.extend(pixel(&image, region.x + x, region.y + y));
                    }
                }
                let outside: Vec<f32> = region.cover.iter().map(|c| 1.0 - c).collect();
                let low = low(
                    &dst,
                    region.width,
                    region.height,
                    (r / 2.0).max(1.5),
                    Some(&outside),
                );
                for v in low.as_chunks::<3>().0 {
                    assert!((0.0019..0.5001).contains(&v[0]), "edge at {at}: {}", v[0]);
                }
            }
        }
    }

    /// Over an even field the low frequencies are the blur's to the bit,
    /// so a Heal there is what it was.
    #[test]
    fn an_even_field_is_blurred_as_it_was() {
        let image = painted(100, 0.0, |_, _| 0.37);
        for r in [5.0f32, 25.0] {
            let region = spot(100, r, (50, 50));
            let (w, h) = (region.width, region.height);
            let outside: Vec<f32> = region.cover.iter().map(|c| 1.0 - c).collect();
            let data = &image.data[..w * h * 3];
            for weight in [None, Some(&outside[..])] {
                let bits = |v: Vec<f32>| v.into_iter().map(f32::to_bits).collect::<Vec<_>>();
                assert_eq!(
                    bits(low(data, w, h, r / 2.0, weight)),
                    bits(blur(data, w, h, r / 2.0, weight))
                );
            }
        }
    }

    /// The tilt worked out on its grid is the one worked out at every
    /// pixel, within what no picture shows.
    #[test]
    fn the_tilt_on_a_grid_is_the_one_at_every_pixel() {
        let n = 301;
        let image = painted(n, 0.01, |x, y| 0.2 + 0.001 * x + 0.1 * (y * 0.02).sin());
        let region = spot(n, 80.0, (150, 150));
        let (w, h) = (region.width, region.height);
        let mut dst = Vec::new();
        for y in 0..h {
            for x in 0..w {
                dst.extend(pixel(&image, region.x + x, region.y + y));
            }
        }
        let outside: Vec<f32> = region.cover.iter().map(|c| 1.0 - c).collect();
        let of = |cell| {
            let mut v = blur(&dst, w, h, 40.0, Some(&outside));
            Tilt::of(&dst, w, h, 40.0, Some(&outside), cell).add_to(&mut v, w);
            v
        };
        let every = of(1);
        for cell in [2, 4] {
            let of_cell = of(cell);
            // Under the cover, where the picture takes it.
            let diff = |i: usize| (of_cell[i * 3] - every[i * 3]).abs();
            let under = (0..w * h)
                .filter(|i| region.cover[*i] > 0.0)
                .map(diff)
                .fold(0.0f32, f32::max);
            assert!(under < 6e-4, "cells of {cell}: off by {under}");
        }
    }

    /// A window's low frequencies along its slope, before the rim has its
    /// say.
    fn low(data: &[f32], w: usize, h: usize, sigma: f32, weight: Option<&[f32]>) -> Vec<f32> {
        let mut low = blur(data, w, h, sigma, weight);
        Tilt::of(data, w, h, sigma, weight, grid_cell(sigma, w, h)).add_to(&mut low, w);
        low
    }

    #[test]
    fn a_weighted_blur_ignores_what_is_weighted_out() {
        let (w, h) = (16usize, 16usize);
        let mut data = vec![0.5f32; w * h * 3];
        let mut weight = vec![1.0f32; w * h];
        // A hole of nonsense, weighted out.
        for y in 6..10 {
            for x in 6..10 {
                for c in 0..3 {
                    data[(y * w + x) * 3 + c] = 100.0;
                }
                weight[y * w + x] = 0.0;
            }
        }
        let out = blur(&data, w, h, 2.0, Some(&weight));
        assert!(out.iter().all(|v| (v - 0.5).abs() < 1e-4));
    }
}
