//! Brush strokes and the raster they paint. A stroke is a run of
//! points in the masks' units with a size, a feather and a flow,
//! adding to the mask under it, taking from it, or erasing what the
//! brush did there. The strokes are what the sidecar keeps; the raster
//! is made from them, the same way on both paths, at a fixed width, so
//! a painted mask is one thing at any export size. While a stroke is
//! under way only its new points are stamped.
//!
//! A legacy brush is a map on the mask before it, texel by texel:
//! each stroke sends the mask `m` under it to `m + k(1 - m)` (Add) or
//! `m(1 - k)` (Subtract), and an erase moves the map back toward
//! leaving `m` alone. Any run of those is
//! `m(1 - p - c) + p` for two planes, the paint `p` and the cut `c`,
//! which is what the raster keeps. The paint is what one plane held
//! before there was a cut, to the bit, so a brush joined by its mode
//! as any shape is reads its paint alone. Flow strokes add their
//! accumulated coverage with a ceiling of one, so their map is the
//! minimum of affine lines rather than one affine line.

use serde::{Deserialize, Deserializer, Serialize};

use crate::mask::{Pos, smoothstep};

/// The raster's width, texels; its height follows the picture.
pub const RASTER_WIDTH: usize = 2048;

/// A Sky's raster on a frame whose width would spread a texel of
/// [`RASTER_WIDTH`] over more than [`MOST_ACROSS`] of its pixels: the
/// matte is made at the frame's own resolution and averaged to the
/// raster, so on a 45 MP frame each texel of a 2048 one is the mean of
/// four pixels across and four down, and the light rim along a leaf or
/// a twig that the averaging leaves is plain at 1:1. Twice as wide
/// halves it.
pub const WIDE_RASTER_WIDTH: usize = 4096;
/// The most of the frame's pixels across that a texel of a Sky's
/// raster may stand for before the raster is the wide one: the width,
/// not the megapixels, decides. A 24 MP frame 6000 wide (2.9 a texel)
/// keeps the raster it had, to the bit, as does any frame up to 6144
/// wide; but some 24 and 26 MP bodies are wider, 6240 for one (3.05 a
/// texel), and take the wide one, as do a 45 MP frame (8192, 4.0) and
/// a 100 MP one upright (8736, 4.3) or not (11648, 5.7).
pub const MOST_ACROSS: usize = 3;
/// The longest side a raster may have: 8192, the 2D texture size every
/// device wgpu runs on guarantees (its default
/// `max_texture_dimension_2d`), whatever more a given GPU takes. A
/// frame whose wide raster would be taller keeps the narrow one.
pub const MOST_SIDE: usize = 8192;

/// The width of the raster `shape` is made at on a frame of `frame`
/// (width, height), the full develop's size as the frame is turned:
/// [`WIDE_RASTER_WIDTH`] for a Sky on a frame wider than
/// [`MOST_ACROSS`] times [`RASTER_WIDTH`] and no taller than twice its
/// width, [`RASTER_WIDTH`] for everything else. The frame's size, not
/// the picture the models are run on: a reduced develop's half-size
/// picture of a 100 MP frame makes the same raster the full one does.
pub fn raster_width(shape: &crate::mask::Shape, frame: (usize, usize)) -> usize {
    let (w, h) = frame;
    let wide = matches!(shape, crate::mask::Shape::Sky { .. })
        && w > MOST_ACROSS * RASTER_WIDTH
        && raster_height(WIDE_RASTER_WIDTH, h as f32 / w as f32) <= MOST_SIDE;
    if wide {
        WIDE_RASTER_WIDTH
    } else {
        RASTER_WIDTH
    }
}

/// A raster's height at `width` for a picture `aspect` (height over
/// width) tall.
pub fn raster_height(width: usize, aspect: f32) -> usize {
    ((width as f32 * aspect).round() as usize).max(1)
}

// A row of a raster is a whole number of the GPU copy's row alignment.
const _: () = assert!(RASTER_WIDTH.is_multiple_of(256) && WIDE_RASTER_WIDTH.is_multiple_of(256));

/// How far from the picture's corner a stroke's point read from a file
/// may be, in the masks' units (the picture's width): further is held
/// here. Ten times past what a brush can give, which is far already: a
/// drag past the horizon of a corrected perspective lands ten thousand
/// times as far out as the pointer is (`geometry::HORIZON`), and the
/// smallest zoom puts the pointer hundreds of widths out. Near enough
/// that nothing worked out from it, in texels and squared, leaves an
/// `f32`.
pub const FAR: f32 = 1e8;

/// The largest radius read from a file, in units of the picture's
/// width: larger is held here. The panel's largest is half a width,
/// more on a panorama turned on its side by its shape; at a hundred
/// the brush covers any picture whole.
pub const MOST_RADIUS: f32 = 100.0;

/// The steps along one line between two points that are walked one by
/// one. Within it a step always moves the `f32` that counts them; past
/// it (twice as far for the thinnest brush) adding a step comes to
/// change nothing, and the walk never ended. A longer line has its
/// stamps on the picture worked out instead ([`Raster::stamp_far`]).
const MOST_STEPS: f32 = (1u32 << 23) as f32;

/// The most one stroke may cost, in texels looked at: past it the rest
/// of the stroke is not painted. It is four thousand stamps of a brush
/// as wide as the picture, over three hundred crossings of the frame
/// in one press, and with a small brush millions of crossings.
const STROKE_WORK: u64 = 1 << 34;

/// `v` as a stroke's setting read from a file: held to `lo` to `hi`,
/// `none` when it is not a number.
pub(crate) fn held(v: f32, lo: f32, hi: f32, none: f32) -> f32 {
    if v.is_nan() { none } else { v.clamp(lo, hi) }
}

/// A stroke's points as read from a file: each held to [`FAR`], one
/// that is not a number left out. JSON has no such number, and an
/// edit's reader refuses one past an `f32` ([`crate::migrate`]), but
/// for a newer build's edit, which no migration touches.
pub(crate) fn held_points<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Pos>, D::Error> {
    let mut points = Vec::<Pos>::deserialize(d)?;
    let is_held = |p: &Pos| p.iter().all(|v| v.abs() <= FAR);
    if !points.iter().all(is_held) {
        log::warn!("a stroke's points are read held to {FAR:e} widths of the picture");
        points.retain(|p| !p.iter().any(|v| v.is_nan()));
        for v in points.iter_mut().flatten() {
            *v = v.clamp(-FAR, FAR);
        }
    }
    Ok(points)
}

/// A radius as read from a file ([`MOST_RADIUS`]).
pub(crate) fn held_radius<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(held(f32::deserialize(d)?, 0.0, MOST_RADIUS, 0.0))
}

/// A share as read from a file: 0 to 1, none of it when it is not a
/// number.
pub(crate) fn held_share<'de, D: Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    Ok(held(f32::deserialize(d)?, 0.0, 1.0, 0.0))
}

/// What a stroke does to the mask under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Adds to the mask, feathered.
    #[default]
    Add,
    /// Takes from the mask, feathered, whatever the shapes
    /// before the brush gave there: on a brush that paints on the mask
    /// (`Component::paints_on_mask`, joined by Add and not inverted).
    /// On any other brush it takes paint away, and its cut is not read:
    /// under Intersect that narrows the mask, and on an inverted brush
    /// the inversion makes it more mask.
    Subtract,
    /// Clears the brush's own paint and cut over the whole radius,
    /// hard-edged, whatever the opacity or Flow.
    Erase,
    /// Clears the brush's own paint and cut by its opacity, feathered: an
    /// erase that is not hard. What a Subtract stroke did before the
    /// schema's version 8, when it lifted the brush's paint and took
    /// nothing from the shapes before it; a sidecar from then reads its
    /// Subtract strokes as this (`migrate`). Not offered: not in `ALL`.
    Lift,
}

impl Op {
    pub const ALL: [Op; 3] = [Op::Add, Op::Subtract, Op::Erase];

    pub fn name(self) -> &'static str {
        match self {
            Op::Add => "Add",
            Op::Subtract => "Subtract",
            Op::Erase => "Erase",
            Op::Lift => "Lift",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|o| o.name() == name)
    }
}

/// The identity and next-stroke settings of a named quick brush.
/// Strokes keep their own settings independently of these values.
///
/// The settings are the hand's and not the picture's: they are kept
/// with the mask and written with it, but two edits that differ in
/// them alone are equal (its `PartialEq` reads the id), so a change to
/// them is no step, and develops nothing. What must see them asks
/// [`QuickBrush::same_settings`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct QuickBrush {
    /// Which brush made the mask: a built-in one's plain name, or one
    /// this build does not know, kept and written back as it is.
    pub id: String,
    pub radius: f32,
    pub feather: f32,
    /// How much the next stroke lays down, 0 to 1: the panel's Opacity.
    pub opacity: f32,
    /// How much each dab of the next stroke lays down of that, 0.01 to
    /// 1: the panel's Flow.
    #[serde(skip_serializing_if = "is_full_flow")]
    pub dab_flow: f32,
    #[serde(deserialize_with = "crate::meta::newer_loose")]
    pub op: Op,
    /// An unpainted mask in this editing session; never written.
    #[serde(skip)]
    pub fresh: bool,
}

impl Default for QuickBrush {
    fn default() -> Self {
        Self {
            id: String::new(),
            radius: 0.05,
            feather: 0.5,
            opacity: 1.0,
            dab_flow: 1.0,
            op: Op::Add,
            fresh: false,
        }
    }
}

/// Two are equal when they are the same brush, whatever its next
/// stroke is set to.
impl PartialEq for QuickBrush {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl QuickBrush {
    /// The brush with no settings of its own: which one it is.
    pub(crate) fn bare(&self) -> Self {
        Self {
            id: self.id.clone(),
            ..Self::default()
        }
    }

    /// Whether the next stroke is set the same in both.
    pub fn same_settings(&self, other: &Self) -> bool {
        // Every field named, so one added is a compile error here until
        // it is compared or passed over.
        let Self {
            id: _,
            radius,
            feather,
            opacity,
            dab_flow,
            op,
            fresh: _,
        } = self;
        *radius == other.radius
            && *feather == other.feather
            && *opacity == other.opacity
            && *dab_flow == other.dab_flow
            && *op == other.op
    }

    /// The settings `from` has, taken; true when any moved.
    fn take_settings(&mut self, from: &Self) -> bool {
        if self.same_settings(from) {
            return false;
        }
        *self = Self {
            fresh: self.fresh,
            ..from.clone()
        };
        true
    }
}

impl crate::Edit {
    fn has_quick_brush(&self) -> bool {
        self.adjustments.iter().any(|a| a.quick_brush.is_some())
    }

    /// Each mask here a Quick Brush made that `live` has too, with the
    /// brush's settings as `live` has them; true when any moved.
    pub fn take_brush_settings(&mut self, live: &Self) -> bool {
        let mut moved = false;
        for a in &mut self.adjustments {
            let Some(brush) = &mut a.quick_brush else {
                continue;
            };
            let from = live
                .adjustments
                .iter()
                .filter(|l| l.id == a.id)
                .find_map(|l| l.quick_brush.as_ref().filter(|b| *b == brush));
            if let Some(from) = from {
                moved |= brush.take_settings(from);
            }
        }
        moved
    }

    /// Whether an edit equal to `other` has its Quick Brushes' settings
    /// as well.
    pub(crate) fn same_brush_settings(&self, other: &Self) -> bool {
        self.adjustments
            .iter()
            .zip(&other.adjustments)
            .all(|(a, b)| match (&a.quick_brush, &b.quick_brush) {
                (Some(a), Some(b)) => a.same_settings(b),
                _ => true,
            })
    }

    /// The edit with which Quick Brush made each mask, and none of the
    /// brushes' settings: what a state's id is made of.
    pub(crate) fn with_bare_brushes(&self) -> std::borrow::Cow<'_, Self> {
        self.brushes_by(|b| Some(b.bare()))
    }

    /// The edit with no word of its Quick Brushes: what makes the
    /// picture, as the develop key and an exported file have it.
    pub fn without_quick_brushes(&self) -> std::borrow::Cow<'_, Self> {
        self.brushes_by(|_| None)
    }

    fn brushes_by(
        &self,
        to: impl Fn(&QuickBrush) -> Option<QuickBrush>,
    ) -> std::borrow::Cow<'_, Self> {
        if !self.has_quick_brush() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut edit = self.clone();
        for a in &mut edit.adjustments {
            a.quick_brush = a.quick_brush.as_ref().and_then(&to);
        }
        std::borrow::Cow::Owned(edit)
    }
}

fn is_full_flow(flow: &f32) -> bool {
    *flow == 1.0
}

fn is_no_dab_flow(flow: &Option<f32>) -> bool {
    part_flow(*flow).is_none()
}

/// A Flow that builds up: one under 100%, or none.
fn part_flow(flow: Option<f32>) -> Option<f32> {
    flow.filter(|&f| f < 1.0)
}

/// A stroke's Flow as read from a file: 0.01 to 1, and none at 1.
fn held_dab_flow<'de, D: Deserializer<'de>>(d: D) -> Result<Option<f32>, D::Error> {
    let flow = Option::<f32>::deserialize(d)?;
    Ok(part_flow(flow.map(|f| held(f, 0.01, 1.0, 1.0))))
}

/// One stroke of the brush.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stroke {
    #[serde(deserialize_with = "held_points")]
    pub points: Vec<Pos>,
    /// The brush's radius, in units of the picture's width.
    #[serde(deserialize_with = "held_radius")]
    pub radius: f32,
    /// How much of the radius fades, 0 to 1.
    #[serde(deserialize_with = "held_share")]
    pub feather: f32,
    /// How much the stroke lays down or takes away, 0 to 1.
    #[serde(deserialize_with = "held_share")]
    pub flow: f32,
    /// Flow per dab, 0.01 to under 1; none for a stroke that lays its
    /// whole opacity down at once, which is what a Flow of 100% is
    /// ([`Stroke::building_flow`]).
    #[serde(
        deserialize_with = "held_dab_flow",
        skip_serializing_if = "is_no_dab_flow"
    )]
    pub dab_flow: Option<f32>,
    #[serde(deserialize_with = "crate::meta::newer_loose")]
    pub op: Op,
}

impl Stroke {
    /// The stroke carried round with a turned picture: its points
    /// and its radius, which is in the same units they are.
    pub fn turn(&mut self, t: crate::mask::Turned) {
        if t.is_identity() {
            return;
        }
        for p in &mut self.points {
            *p = t.pos(*p);
        }
        self.radius *= t.scale();
    }
}

impl Default for Stroke {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            radius: 0.05,
            feather: 0.5,
            flow: 1.0,
            dab_flow: None,
            op: Op::Add,
        }
    }
}

impl Stroke {
    pub fn new(op: Op, radius: f32, feather: f32, flow: f32) -> Self {
        Self {
            op,
            radius,
            feather,
            flow,
            ..Default::default()
        }
    }

    /// The Flow the stroke builds up by; none for one that lays its
    /// whole opacity down at once, a Flow of 100% among them.
    pub fn building_flow(&self) -> Option<f32> {
        part_flow(self.dab_flow)
    }

    /// Whether `other` is this stroke with points added.
    fn continues(&self, other: &Stroke) -> bool {
        self.radius == other.radius
            && self.feather == other.feather
            && self.flow == other.flow
            && self.dab_flow == other.dab_flow
            && self.op == other.op
            && other.points.starts_with(&self.points)
    }
}

/// Adds one stamp of `texels` to what a stroke has cost, and says so
/// in the log when that takes it past the most it may.
fn spend(spent: &mut u64, most: u64, texels: u64) {
    let was = *spent;
    *spent += 1 + texels;
    if was <= most && *spent > most {
        log::warn!("a brush stroke is painted no further: it has cost {was} texels");
    }
}

/// The stamps of the line from `a` to `b` (texels) where it nears a
/// raster of `size`, for one too long to walk ([`MOST_STEPS`]): the
/// same stamps, each placed by its number along the line rather than by
/// adding to the last, and those that reach no texel passed over. Its
/// ends are held to [`FAR`] here too, for a stroke no file held, and a
/// line whose ends are not numbers has no stamps. The carry past its
/// end; none when it has no stamps or `stamp` ends it by false.
fn far_stamps(
    a: (f32, f32),
    b: (f32, f32),
    size: (usize, usize),
    radius: f32,
    carry: f32,
    spacing: f32,
    mut stamp: impl FnMut((f32, f32)) -> bool,
) -> Option<f32> {
    let far = f64::from(FAR) * size.0 as f64;
    let wide = |p: (f32, f32)| [p.0, p.1].map(|v| f64::from(v).clamp(-far, far));
    let (a, b) = (wide(a), wide(b));
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0].hypot(d[1]);
    if len.is_nan() {
        return None;
    }
    // The stretch of it within a radius and a texel of the raster.
    let reach = f64::from(radius) + 1.0;
    let (mut from, mut to) = (0.0, len);
    for (k, side) in [size.0, size.1].into_iter().enumerate() {
        let step = d[k] / len;
        let (lo, hi) = (-reach - a[k], side as f64 + reach - a[k]);
        if step != 0.0 {
            from = f64::max(from, (lo / step).min(hi / step));
            to = f64::min(to, (lo / step).max(hi / step));
        } else if lo > 0.0 || hi < 0.0 {
            to = -1.0;
        }
    }
    let (carry, spacing) = (f64::from(carry), f64::from(spacing));
    // The stamps are numbered from the carry; the first past the end is
    // the next line's.
    let mut n = ((from - carry) / spacing).ceil().max(0.0) as u64;
    while carry + n as f64 * spacing <= to {
        let t = (carry + n as f64 * spacing) / len;
        if !stamp(((a[0] + d[0] * t) as f32, (a[1] + d[1] * t) as f32)) {
            return None;
        }
        n += 1;
    }
    let past = ((len - carry) / spacing).floor().max(-1.0) + 1.0;
    Some((carry + past * spacing - len) as f32)
}

/// The unquantized contribution of one continuous Flow stroke.
#[derive(Clone)]
struct StrokeCoverage {
    width: usize,
    height: usize,
    aspect: f32,
    radius: f32,
    feather: f32,
    opacity: f32,
    flow: f32,
    values: Vec<f32>,
    last: Option<(f32, f32)>,
    carry: f32,
    /// What the stroke has cost, and the most it may ([`STROKE_WORK`]).
    spent: u64,
    most: u64,
}

impl StrokeCoverage {
    fn new(
        width: usize,
        height: usize,
        aspect: f32,
        radius: f32,
        feather: f32,
        opacity: f32,
        flow: f32,
    ) -> Self {
        assert!(width > 0 && height > 0 && aspect.is_finite() && aspect > 0.0);
        Self {
            width,
            height,
            aspect,
            radius: (radius.max(1e-4) * width as f32).max(0.5),
            feather: feather.clamp(0.0, 1.0),
            opacity: opacity.clamp(0.0, 1.0),
            flow: flow.clamp(0.01, 1.0),
            values: vec![0.0; width * height],
            last: None,
            carry: 0.0,
            spent: 0,
            most: STROKE_WORK,
        }
    }

    #[cfg(test)]
    fn push(&mut self, point: Pos) {
        self.push_with(point, |_, _, _| {})
    }

    fn push_with(&mut self, point: Pos, mut changed: impl FnMut(usize, f32, f32)) {
        let b = (
            point[0] * self.width as f32,
            point[1] / self.aspect * self.height as f32,
        );
        let spacing = (self.radius * 0.2).max(0.5);
        if let Some(a) = self.last {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let length = dx.hypot(dy);
            self.last = Some(b);
            let steps = length / spacing;
            if steps.is_nan() || steps > MOST_STEPS {
                let (size, radius, carry) = ((self.width, self.height), self.radius, self.carry);
                let past = far_stamps(a, b, size, radius, carry, spacing, |center| {
                    let on = self.spent <= self.most;
                    if on {
                        self.dab_with(center, &mut changed);
                    }
                    on
                });
                self.carry = past.unwrap_or(carry);
                return;
            }
            let mut distance = self.carry;
            // A point on a dab boundary can round just short of it.
            while distance <= length + 1e-4 && length > 0.0 {
                if self.spent > self.most {
                    return;
                }
                let at = distance.min(length);
                let center = (a.0 + dx * at / length, a.1 + dy * at / length);
                self.dab_with(center, &mut changed);
                distance += spacing;
            }
            self.carry = distance - length;
        } else {
            self.dab_with(b, &mut changed);
            self.carry = spacing;
            self.last = Some(b);
        }
    }

    #[cfg(test)]
    fn values(&self) -> &[f32] {
        &self.values
    }

    #[cfg(test)]
    fn dab(&mut self, center: (f32, f32)) {
        self.dab_with(center, &mut |_, _, _| {})
    }

    fn dab_with(&mut self, center: (f32, f32), changed: &mut impl FnMut(usize, f32, f32)) {
        let x0 = (center.0 - self.radius).floor().max(0.0) as usize;
        let y0 = (center.1 - self.radius).floor().max(0.0) as usize;
        let x1 = ((center.0 + self.radius).ceil().max(0.0) as usize).min(self.width);
        let y1 = ((center.1 + self.radius).ceil().max(0.0) as usize).min(self.height);
        let texels = x1.saturating_sub(x0) as u64 * y1.saturating_sub(y0) as u64;
        spend(&mut self.spent, self.most, texels);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - center.1;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - center.0;
                let d = dx.hypot(dy) / self.radius;
                let weight = 1.0 - smoothstep(1.0 - self.feather, 1.0, d);
                let value = &mut self.values[y * self.width + x];
                let old = *value;
                let new = (old + self.opacity * self.flow * weight).min(self.opacity);
                if new > old {
                    *value = new;
                    changed(y * self.width + x, old, new);
                }
            }
        }
    }
}

/// A brush containing Flow strokes maps the coverage beneath it to the
/// minimum of these affine lines. A new line is needed only if a legacy
/// Lift follows Flow; the usual case has the legacy map and one ceiling.
#[derive(Clone)]
struct FlowRaster {
    lines: Vec<Vec<[f32; 2]>>,
}

impl FlowRaster {
    fn from_legacy(paint: &[u8], cut: &[u8]) -> Self {
        let line = paint
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let p = f32::from(*p) / 255.0;
                let c = cut.get(i).map_or(0.0, |v| f32::from(*v) / 255.0);
                [(1.0 - p - c).max(0.0), p]
            })
            .collect();
        Self {
            lines: vec![line, vec![[0.0, 1.0]; paint.len()]],
        }
    }

    fn begin_lift(&mut self) {
        self.lines.push(vec![[0.0, 1.0]; self.lines[0].len()]);
    }

    fn change(&mut self, i: usize, op: Op, additive: bool, old: f32, new: f32) -> f32 {
        if op == Op::Erase {
            let last = self.lines.len() - 1;
            for (n, line) in self.lines.iter_mut().enumerate() {
                line[i] = if n == last { [0.0, 1.0] } else { [1.0, 0.0] };
            }
        } else if additive && op == Op::Add {
            let delta = new - old;
            for line in &mut self.lines {
                line[i][1] = (line[i][1] + delta).min(1.0);
            }
        } else {
            let left = (1.0 - new) / (1.0 - old);
            let last = self.lines.len() - 1;
            for (n, line) in self.lines.iter_mut().enumerate() {
                if op == Op::Lift && n == last {
                    continue;
                }
                let [a, b] = &mut line[i];
                *a *= left;
                *b *= left;
                match op {
                    Op::Add => *b += 1.0 - left,
                    Op::Lift => *a += 1.0 - left,
                    Op::Subtract => {}
                    Op::Erase => unreachable!(),
                }
            }
        }
        self.lines
            .iter()
            .map(|line| line[i][1])
            .fold(1.0, f32::min)
            .clamp(0.0, 1.0)
    }
}

/// The strokes painted: a texel is the finished strokes composited,
/// with the stroke under way over them. Covers u in 0 to 1 and v in
/// 0 to `aspect`. An opacity-only brush has paint and cut planes;
/// a brush with Flow also has the lines of its map (the module's doc).
#[derive(Clone)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub aspect: f32,
    /// What is shown, 0 to 255.
    data: Vec<u8>,
    /// The finished strokes alone.
    base: Vec<u8>,
    /// The coverage of the stroke under way, 0 where there is none.
    cover: Vec<u8>,
    /// What is cut, 0 to 255; empty while nothing is.
    cut: Vec<u8>,
    /// The finished strokes' cut alone; empty with `cut`.
    cut_base: Vec<u8>,
    flow_map: Option<FlowRaster>,
    flow_cover: Option<StrokeCoverage>,
    /// The strokes as painted so far.
    done: Vec<Stroke>,
    /// The distance to the next stamp along the stroke under way.
    carry: f32,
    /// What the stroke under way has cost, and the most one may
    /// ([`STROKE_WORK`]).
    spent: u64,
    most: u64,
    /// Counts every change, for a copy elsewhere to notice.
    pub version: u64,
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Raster({}x{}, {} strokes, v{})",
            self.width,
            self.height,
            self.done.len(),
            self.version
        )
    }
}

impl Raster {
    /// An empty raster for a picture `aspect` (height over width) tall.
    pub fn new(aspect: f32) -> Self {
        let width = RASTER_WIDTH;
        let height = raster_height(width, aspect);
        Self {
            width,
            height,
            aspect,
            data: vec![0; width * height],
            base: vec![0; width * height],
            cover: vec![0; width * height],
            cut: Vec::new(),
            cut_base: Vec::new(),
            flow_map: None,
            flow_cover: None,
            done: Vec::new(),
            carry: 0.0,
            spent: 0,
            most: STROKE_WORK,
            version: 0,
        }
    }

    /// A raster made elsewhere (a model's mask): `data` is `width`
    /// texels wide and covers a picture `aspect` tall.
    pub fn from_data(aspect: f32, width: usize, data: Vec<u8>) -> Self {
        assert!(width > 0 && data.len().is_multiple_of(width), "whole rows");
        let height = data.len() / width;
        Self {
            width,
            height,
            aspect,
            base: data.clone(),
            cover: vec![0; width * height],
            cut: Vec::new(),
            cut_base: Vec::new(),
            flow_map: None,
            flow_cover: None,
            data,
            done: Vec::new(),
            carry: 0.0,
            spent: 0,
            most: STROKE_WORK,
            version: 1,
        }
    }

    /// The strokes painted from nothing.
    pub fn of(strokes: &[Stroke], aspect: f32) -> Self {
        let mut r = Self::new(aspect);
        r.update(strokes);
        r
    }

    /// The texels, row by row: the paint.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// The cut's texels, row by row, when a stroke has cut anything.
    pub fn cut(&self) -> Option<&[u8]> {
        (!self.cut.is_empty()).then_some(&self.cut[..])
    }

    /// The affine lines whose minimum is the brush's map on the mask
    /// beneath it, when it has Flow strokes.
    pub fn flow_lines(&self) -> Option<&[Vec<[f32; 2]>]> {
        self.flow_map.as_ref().map(|map| map.lines.as_slice())
    }

    /// Apply a Flow brush's map to the mask below it at (u, v).
    pub fn flow_at(&self, u: f32, v: f32, below: f32) -> Option<f32> {
        let map = self.flow_map.as_ref()?;
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v / self.aspect * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let sample = |line: &Vec<[f32; 2]>, x: usize, y: usize| {
            let [a, b] = line[y * self.width + x];
            a * below + b
        };
        Some(
            map.lines
                .iter()
                .map(|line| {
                    let top = sample(line, x0, y0) * (1.0 - fx) + sample(line, x1, y0) * fx;
                    let bottom = sample(line, x0, y1) * (1.0 - fx) + sample(line, x1, y1) * fx;
                    top * (1.0 - fy) + bottom * fy
                })
                .fold(1.0, f32::min)
                .clamp(0.0, 1.0),
        )
    }

    /// Apply this brush to the coverage beneath it.
    pub fn composite(&self, u: f32, v: f32, below: f32) -> f32 {
        self.flow_at(u, v, below).unwrap_or_else(|| {
            let paint = self.at(u, v);
            below + paint - below * paint - self.cut_at(u, v) * below
        })
    }

    /// Whether the raster shows `strokes` already, so `update` would
    /// change nothing: the strokes painted, and after them only strokes
    /// with no points yet. A caller sharing the raster asks this first,
    /// so it neither copies it nor gives it a new identity for nothing.
    pub fn is_at(&self, strokes: &[Stroke]) -> bool {
        if strokes.starts_with(&self.done)
            && strokes[self.done.len()..]
                .iter()
                .all(|s| s.points.is_empty())
        {
            return true;
        }
        let Some(coverage) = &self.flow_cover else {
            return false;
        };
        let n = self.done.len();
        if n == 0
            || n > strokes.len()
            || self.done[..n - 1] != strokes[..n - 1]
            || !self.done[n - 1].continues(&strokes[n - 1])
            || strokes[n..].iter().any(|s| !s.points.is_empty())
        {
            return false;
        }
        let points = &strokes[n - 1].points;
        let from = self.done[n - 1].points.len();
        if from == 0 {
            return false;
        }
        let mut left = coverage.carry;
        for pair in points[from - 1..].windows(2) {
            let px = |p: Pos| {
                (
                    p[0] * self.width as f32,
                    p[1] / self.aspect * self.height as f32,
                )
            };
            let (a, b) = (px(pair[0]), px(pair[1]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            left -= dx.hypot(dy);
            if left.is_nan() || left <= 1e-4 {
                return false;
            }
        }
        true
    }

    /// Bring the raster to `strokes`: the points added since the last
    /// time are stamped; anything else is painted again from nothing.
    /// Whether anything changed.
    pub fn update(&mut self, strokes: &[Stroke]) -> bool {
        // Nothing to do touches nothing: a stroke with no points yet
        // would otherwise take the one under way into `base`, and a
        // repaint of that one would then paint over its old self.
        if self.is_at(strokes) {
            return false;
        }
        if strokes.iter().any(|s| s.building_flow().is_some()) {
            return self.update_flow(strokes);
        }
        let cleared = self.flow_map.is_some();
        if cleared {
            self.clear_strokes();
        }
        let n = self.done.len();
        // Only the stroke under way changed, other than by growing (a
        // stroke held straight, its end moved): the finished strokes
        // are kept in `base`, so it alone is painted again over them.
        let redone = n > 0
            && n == strokes.len()
            && self.done[..n - 1] == strokes[..n - 1]
            && !self.done[n - 1].continues(&strokes[n - 1]);
        if redone {
            self.data.copy_from_slice(&self.base);
            if self.cut.len() == self.cut_base.len() {
                self.cut.copy_from_slice(&self.cut_base);
            }
            // The cut made by the stroke's old self alone, and the new
            // one makes none: no cut, as painting from nothing gives.
            if strokes[n - 1].op != Op::Subtract && self.cut_base.iter().all(|&t| t == 0) {
                self.cut.clear();
                self.cut_base.clear();
            }
            self.cover.fill(0);
            self.carry = 0.0;
            self.spent = 0;
            if !strokes[n - 1].points.is_empty() {
                self.stamp_from(&strokes[n - 1], 0);
            }
            self.done = strokes.to_vec();
            self.version += 1;
            return true;
        }
        let continues = n <= strokes.len()
            && self.done[..n.saturating_sub(1)] == strokes[..n.saturating_sub(1)]
            && (n == 0 || self.done[n - 1].continues(&strokes[n - 1]));
        if !continues {
            self.data.fill(0);
            self.base.fill(0);
            self.cover.fill(0);
            self.cut.clear();
            self.cut_base.clear();
            self.done.clear();
            self.carry = 0.0;
            self.spent = 0;
            self.version += 1;
        }
        let n = self.done.len();
        let mut changed = !continues || cleared;
        if n > 0 {
            let from = self.done[n - 1].points.len();
            if from < strokes[n - 1].points.len() {
                self.stamp_from(&strokes[n - 1], from);
                changed = true;
            }
        }
        for stroke in &strokes[n..] {
            // The stroke before it is finished.
            self.base.copy_from_slice(&self.data);
            self.cut_base.copy_from_slice(&self.cut);
            self.cover.fill(0);
            self.carry = 0.0;
            self.spent = 0;
            if !stroke.points.is_empty() {
                self.stamp_from(stroke, 0);
                changed = true;
            }
        }
        if changed {
            self.done = strokes.to_vec();
            self.version += 1;
        }
        changed
    }

    fn clear_strokes(&mut self) {
        self.data.fill(0);
        self.base.fill(0);
        self.cover.fill(0);
        self.cut.clear();
        self.cut_base.clear();
        self.flow_map = None;
        self.flow_cover = None;
        self.done.clear();
        self.carry = 0.0;
        self.spent = 0;
    }

    fn update_flow(&mut self, strokes: &[Stroke]) -> bool {
        let n = self.done.len();
        let continues = self.flow_map.is_some()
            && n <= strokes.len()
            && self.done[..n.saturating_sub(1)] == strokes[..n.saturating_sub(1)]
            && (n == 0 || self.done[n - 1].continues(&strokes[n - 1]));
        if !continues {
            self.clear_strokes();
            let first = strokes
                .iter()
                .position(|s| s.building_flow().is_some())
                .expect("Flow stroke");
            self.update(&strokes[..first]);
            self.done = strokes[..first].to_vec();
            self.flow_map = Some(FlowRaster::from_legacy(&self.data, &self.cut));
        }

        let n = self.done.len();
        if n > 0
            && n > strokes
                .iter()
                .position(|s| s.building_flow().is_some())
                .unwrap_or(n)
        {
            let from = self.done[n - 1].points.len();
            if from < strokes[n - 1].points.len() {
                self.flow_stroke_from(&strokes[n - 1], from);
            }
        }
        for stroke in &strokes[n..] {
            self.cover.fill(0);
            self.carry = 0.0;
            self.spent = 0;
            self.flow_cover = match (stroke.building_flow(), stroke.op) {
                (Some(flow), Op::Add | Op::Subtract) => Some(StrokeCoverage {
                    most: self.most,
                    ..StrokeCoverage::new(
                        self.width,
                        self.height,
                        self.aspect,
                        stroke.radius,
                        stroke.feather,
                        stroke.flow,
                        flow,
                    )
                }),
                _ => None,
            };
            if stroke.op == Op::Lift {
                self.flow_map.as_mut().expect("Flow map").begin_lift();
            }
            if !stroke.points.is_empty() {
                self.flow_stroke_from(stroke, 0);
            }
        }
        self.done = strokes.to_vec();
        self.version += 1;
        true
    }

    fn flow_stroke_from(&mut self, stroke: &Stroke, from: usize) {
        if let Some(coverage) = &mut self.flow_cover {
            let map = self.flow_map.as_mut().expect("Flow map");
            let data = &mut self.data;
            for &point in &stroke.points[from..] {
                coverage.push_with(point, |i, old, new| {
                    let value = map.change(i, stroke.op, true, old, new);
                    data[i] = (value * 255.0).round() as u8;
                });
            }
        } else {
            self.stamp_from(stroke, from);
        }
    }

    /// Stamp the stroke's points from index `from`, along its line at
    /// a sixth of the radius, carrying the spacing across the points,
    /// until the stroke has cost all it may ([`STROKE_WORK`]): counted
    /// from its first point, so a stroke painted as it was drawn and
    /// one painted at once stop at the same stamp.
    fn stamp_from(&mut self, stroke: &Stroke, from: usize) {
        // The first cut makes the plane; only a Subtract adds to it.
        if stroke.op == Op::Subtract && self.cut.is_empty() && self.flow_map.is_none() {
            self.cut = vec![0; self.data.len()];
            self.cut_base = vec![0; self.data.len()];
        }
        let radius = (stroke.radius.max(1e-4) * self.width as f32).max(0.5);
        let spacing = (radius / 6.0).max(0.5);
        let (w, h, aspect) = (self.width as f32, self.height as f32, self.aspect);
        let px = move |p: Pos| (p[0] * w, p[1] / aspect * h);
        let p = &stroke.points;
        if from == 0 {
            self.stamp(px(p[0]), radius, stroke);
            self.carry = spacing;
        }
        for j in from.max(1)..p.len() {
            let (a, b) = (px(p[j - 1]), px(p[j]));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len = (dx * dx + dy * dy).sqrt();
            let steps = len / spacing;
            if steps.is_nan() || steps > MOST_STEPS {
                self.stamp_far(a, b, radius, spacing, stroke);
                continue;
            }
            let mut t = self.carry;
            while t <= len {
                if self.spent > self.most {
                    return;
                }
                self.stamp((a.0 + dx * t / len, a.1 + dy * t / len), radius, stroke);
                t += spacing;
            }
            self.carry = t - len;
        }
    }

    /// The line from `a` to `b` stamped by [`far_stamps`], for one too
    /// long to walk ([`MOST_STEPS`]).
    fn stamp_far(&mut self, a: (f32, f32), b: (f32, f32), radius: f32, spacing: f32, s: &Stroke) {
        let (size, carry) = ((self.width, self.height), self.carry);
        let past = far_stamps(a, b, size, radius, carry, spacing, |c| {
            let on = self.spent <= self.most;
            if on {
                self.stamp(c, radius, s);
            }
            on
        });
        self.carry = past.unwrap_or(carry);
    }

    /// One disc of the brush at `c` (texels): the stroke's coverage is
    /// the most any of its discs gave, and what is shown is the
    /// finished strokes with that put on by the flow. An Add lays
    /// paint and lifts the cut, a Subtract lays cut and lifts the
    /// paint, an erase or a lift lifts both; an erase clears the disc
    /// outright.
    fn stamp(&mut self, c: (f32, f32), radius: f32, stroke: &Stroke) {
        let op = stroke.op;
        let (feather, flow) = match op {
            Op::Erase => (0.0, 1.0),
            _ => (stroke.feather.clamp(0.0, 1.0), stroke.flow.clamp(0.0, 1.0)),
        };
        let x0 = ((c.0 - radius).floor().max(0.0)) as usize;
        let y0 = ((c.1 - radius).floor().max(0.0)) as usize;
        let x1 = ((c.0 + radius).ceil().max(0.0) as usize).min(self.width);
        let y1 = ((c.1 + radius).ceil().max(0.0) as usize).min(self.height);
        let texels = x1.saturating_sub(x0) as u64 * y1.saturating_sub(y0) as u64;
        spend(&mut self.spent, self.most, texels);
        for y in y0..y1 {
            let dy = y as f32 + 0.5 - c.1;
            for x in x0..x1 {
                let dx = x as f32 + 0.5 - c.0;
                let d = (dx * dx + dy * dy).sqrt() / radius;
                let s = 1.0 - smoothstep(1.0 - feather, 1.0, d);
                if s <= 0.0 {
                    continue;
                }
                let i = y * self.width + x;
                let s = (s * 255.0).round() as u8;
                if s <= self.cover[i] {
                    continue;
                }
                if let Some(map) = &mut self.flow_map {
                    let old = f32::from(self.cover[i]) / 255.0 * flow;
                    let new = f32::from(s) / 255.0 * flow;
                    self.cover[i] = s;
                    let value = map.change(i, op, false, old, new);
                    self.data[i] = (value * 255.0).round() as u8;
                    continue;
                }
                self.cover[i] = s;
                let (b, k) = (self.base[i] as f32 / 255.0, s as f32 / 255.0 * flow);
                let shown = match op {
                    Op::Add => b + k * (1.0 - b),
                    Op::Subtract | Op::Erase | Op::Lift => b * (1.0 - k),
                };
                self.data[i] = (shown * 255.0).round() as u8;
                if !self.cut.is_empty() {
                    let was = self.cut_base[i] as f32 / 255.0;
                    let cut = match op {
                        Op::Subtract => was + k * (1.0 - was),
                        Op::Add | Op::Erase | Op::Lift => was * (1.0 - k),
                    };
                    self.cut[i] = (cut * 255.0).round() as u8;
                }
            }
        }
    }

    /// The value at (u, v) in the masks' units, between texels as a
    /// linear sampler clamped to the edge has it.
    pub fn at(&self, u: f32, v: f32) -> f32 {
        self.sample(&self.data, u, v)
    }

    /// The cut at (u, v), read as [`Raster::at`] reads the paint;
    /// nothing where no stroke has cut.
    pub fn cut_at(&self, u: f32, v: f32) -> f32 {
        if self.cut.is_empty() {
            return 0.0;
        }
        self.sample(&self.cut, u, v)
    }

    fn sample(&self, plane: &[u8], u: f32, v: f32) -> f32 {
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v / self.aspect * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let t = |x: usize, y: usize| plane[y * self.width + x] as f32 / 255.0;
        let top = t(x0, y0) * (1.0 - fx) + t(x1, y0) * fx;
        let bottom = t(x0, y1) * (1.0 - fx) + t(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// A raster of 16-bit texels, 0 to 65535, made elsewhere: the frame's
/// depth map, which a Depth shape's window is read over. Sixteen bits
/// because a window's fade of 0.02 over eight would be five levels and
/// band. Covers u in 0 to 1 and v in 0 to `aspect`, read as a
/// [`Raster`] is, so the two agree texel for texel. Kept apart from
/// the brush's raster, which stays eight bits.
#[derive(Clone)]
pub struct Raster16 {
    pub width: usize,
    pub height: usize,
    pub aspect: f32,
    data: Vec<u16>,
    /// Counts every change, for a copy elsewhere to notice.
    pub version: u64,
}

impl std::fmt::Debug for Raster16 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Raster16({}x{}, v{})",
            self.width, self.height, self.version
        )
    }
}

impl Raster16 {
    /// `data` `width` texels wide over a picture `aspect` tall.
    pub fn from_data(aspect: f32, width: usize, data: Vec<u16>) -> Self {
        assert!(width > 0 && data.len().is_multiple_of(width), "whole rows");
        Self {
            width,
            height: data.len() / width,
            aspect,
            data,
            version: 1,
        }
    }

    /// The texels, row by row.
    pub fn data(&self) -> &[u16] {
        &self.data
    }

    /// The texels' high bytes, row by row: with [`Raster16::low`], the
    /// two eight-bit planes the GPU reads it as and puts together again.
    pub fn high(&self) -> Vec<u8> {
        self.data.iter().map(|v| (v >> 8) as u8).collect()
    }

    /// The texels' low bytes, row by row.
    pub fn low(&self) -> Vec<u8> {
        self.data.iter().map(|v| (v & 0xff) as u8).collect()
    }

    /// The value at (u, v) in the masks' units, 0 to 1, between texels
    /// as [`Raster::at`] reads, in f32.
    pub fn at(&self, u: f32, v: f32) -> f32 {
        let x = (u * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (v / self.aspect * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let t = |x: usize, y: usize| self.data[y * self.width + x] as f32 / 65535.0;
        let top = t(x0, y0) * (1.0 - fx) + t(x1, y0) * fx;
        let bottom = t(x0, y1) * (1.0 - fx) + t(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

#[cfg(test)]
mod far_tests;

#[cfg(test)]
mod quick_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_dabs_accumulate_to_the_strokes_opacity_without_rounding() {
        let mut full = StrokeCoverage::new(100, 100, 1.0, 0.1, 0.0, 1.0, 1.0);
        full.push([0.505, 0.505]);
        assert_eq!(full.values()[5050], 1.0);

        let mut one_percent = StrokeCoverage::new(100, 100, 1.0, 0.1, 0.0, 1.0, 0.01);
        one_percent.push([0.505, 0.505]);
        assert!((one_percent.values()[5050] - 0.01).abs() < 1e-6);

        let mut ten_percent = StrokeCoverage::new(100, 100, 1.0, 0.1, 0.0, 1.0, 0.1);
        for _ in 0..5 {
            ten_percent.dab((50.5, 50.5));
        }
        assert!((ten_percent.values()[5050] - 0.5).abs() < 1e-6);
        for _ in 0..5 {
            ten_percent.dab((50.5, 50.5));
        }
        assert!((ten_percent.values()[5050] - 1.0).abs() < 1e-6);

        let mut coverage = StrokeCoverage::new(100, 100, 1.0, 0.1, 0.0, 0.3, 0.15);
        for n in 1..=8 {
            coverage.dab((50.5, 50.5));
            let expected = (n as f32 * 0.045).min(0.3);
            assert!((coverage.values()[5050] - expected).abs() < 1e-6);
        }
        let mut low = StrokeCoverage::new(100, 100, 1.0, 0.1, 0.0, 0.01, 0.01);
        for _ in 0..100 {
            low.dab((50.5, 50.5));
        }
        assert!((low.values()[5050] - 0.01).abs() < 1e-6);

        let mut soft = StrokeCoverage::new(100, 100, 1.0, 0.1, 1.0, 1.0, 0.2);
        soft.push([0.505, 0.505]);
        assert!((soft.values()[5055] - 0.1).abs() < 1e-6);
    }

    #[test]
    fn flow_sampling_tracks_distance_not_pointer_events_or_time() {
        let make = || StrokeCoverage::new(100, 100, 1.0, 0.1, 0.5, 1.0, 0.01);
        let mut coarse = make();
        coarse.push([0.3, 0.505]);
        coarse.push([0.7, 0.505]);
        let mut fine = make();
        for x in 30..=70 {
            fine.push([x as f32 / 100.0, 0.505]);
        }

        for (a, b) in coarse.values().iter().zip(fine.values()) {
            assert!((a - b).abs() < 1e-5, "{a} {b}");
        }
        let before = fine.values()[5050];
        fine.push([0.7, 0.505]);
        assert_eq!(fine.values()[5050], before);
        assert!(before > 0.01, "overlapping dabs accumulate");
        fine.push([0.3, 0.505]);
        assert!(
            fine.values()[5050] > before,
            "a return pass builds coverage"
        );
    }

    #[test]
    fn flow_brush_maps_additive_coverage_over_existing_masks() {
        let aspect = 0.05;
        let at = [0.5, 0.025];
        let mut stroke = dab(at, 0.02, 0.0, 0.6, Op::Add);
        stroke.dab_flow = Some(0.5);
        let mut r = Raster::of(std::slice::from_ref(&stroke), aspect);
        assert!((r.flow_at(at[0], at[1], 0.2).unwrap() - 0.5).abs() < 1e-5);
        assert_eq!(r.flow_at(at[0], at[1], 0.9), Some(1.0));
        r.update(&[stroke.clone(), stroke.clone()]);
        assert!((r.flow_at(at[0], at[1], 0.2).unwrap() - 0.8).abs() < 1e-5);
        r.update(std::slice::from_ref(&stroke));
        assert!((r.flow_at(at[0], at[1], 0.2).unwrap() - 0.5).abs() < 1e-5);

        let erase = dab(at, 0.02, 0.5, 0.2, Op::Erase);
        r.update(&[stroke.clone(), erase, stroke]);
        assert!((r.flow_at(at[0], at[1], 0.2).unwrap() - 0.5).abs() < 1e-5);
    }

    #[test]
    fn flow_incremental_stroke_matches_replay() {
        let aspect = 0.05;
        let stroke = Stroke {
            points: vec![[0.4, 0.025], [0.5, 0.025], [0.4, 0.025]],
            dab_flow: Some(0.01),
            ..Stroke::new(Op::Add, 0.02, 0.5, 0.3)
        };
        let mut live = Raster::new(aspect);
        for n in 1..=stroke.points.len() {
            live.update(&[Stroke {
                points: stroke.points[..n].to_vec(),
                ..stroke.clone()
            }]);
        }
        let replay = Raster::of(&[stroke], aspect);
        assert_eq!(live.data(), replay.data());
        assert_eq!(live.flow_lines(), replay.flow_lines());
        assert!(live.at(0.45, 0.025) > 0.0);
    }

    #[test]
    fn flow_skips_uploads_until_the_next_dab_without_losing_the_path() {
        let aspect = 0.05;
        let mut stroke = Stroke {
            points: vec![[0.4, 0.025]],
            dab_flow: Some(0.1),
            ..Stroke::new(Op::Add, 0.05, 0.5, 0.5)
        };
        let mut live = Raster::of(&[stroke.clone()], aspect);
        let version = live.version;
        stroke.points.push([0.403, 0.025]);
        stroke.points.push([0.403, 0.028]);
        stroke.points.push([0.406, 0.028]);
        assert!(live.is_at(&[stroke.clone()]));
        assert!(!live.update(&[stroke.clone()]));
        assert_eq!(live.version, version);
        stroke.points.push([0.406, 0.031]);
        assert!(!live.is_at(&[stroke.clone()]));
        assert!(live.update(&[stroke.clone()]));
        let replay = Raster::of(&[stroke], aspect);
        assert_eq!(live.flow_lines(), replay.flow_lines());
    }

    #[test]
    fn flow_strokes_follow_legacy_strokes_and_preserve_local_erase() {
        let aspect = 0.05;
        let at = [0.5, 0.025];
        let legacy = dab(at, 0.02, 0.0, 0.5, Op::Add);
        let mut flow = dab(at, 0.02, 0.0, 0.6, Op::Add);
        flow.dab_flow = Some(0.5);
        let lift = dab(at, 0.02, 0.0, 0.5, Op::Lift);
        let erase = dab(at, 0.02, 0.0, 1.0, Op::Erase);
        let strokes = vec![legacy, flow.clone(), lift, flow.clone()];
        let raster = Raster::of(&strokes, aspect);
        // Legacy Add on 0.2 gives 0.6, Flow adds 0.3, Lift moves
        // halfway back to 0.2, and the next Flow adds 0.3.
        let value = raster.flow_at(at[0], at[1], 0.2).unwrap();
        assert!((value - 0.85).abs() < 0.003, "{value}");
        let mut all = strokes;
        all.push(erase);
        let mut raster = raster;
        raster.update(&all);
        assert!((raster.flow_at(at[0], at[1], 0.2).unwrap() - 0.2).abs() < 1e-5);
    }

    #[test]
    fn the_last_flow_stroke_taken_back_is_a_change() {
        let mut stroke = dab([0.5, 0.3], 0.05, 0.5, 1.0, Op::Add);
        stroke.dab_flow = Some(0.5);
        let mut r = Raster::of(&[stroke], 0.75);
        let version = r.version;
        assert!(r.update(&[]));
        assert_ne!(r.version, version);
        assert_eq!(r.at(0.5, 0.3), 0.0);
        assert!(!r.update(&[]), "nothing more to do");
    }

    #[test]
    fn missing_dab_flow_is_a_legacy_stroke() {
        let legacy: Stroke = serde_json::from_str(r#"{"flow":0.3}"#).unwrap();
        assert_eq!(legacy.dab_flow, None);
        let mut flow = legacy.clone();
        flow.dab_flow = Some(0.5);
        let round_trip: Stroke =
            serde_json::from_str(&serde_json::to_string(&flow).unwrap()).unwrap();
        assert_eq!(round_trip, flow);
        assert_ne!(round_trip, legacy);
    }

    /// A Flow of 100% is no Flow: not written, read as none, and
    /// painted to the bit as a stroke without one.
    #[test]
    fn a_full_flow_is_a_stroke_without_one() {
        let points = vec![[0.1, 0.2], [0.6, 0.35], [0.3, 0.4]];
        for op in [Op::Add, Op::Subtract] {
            let plain = Stroke {
                points: points.clone(),
                ..Stroke::new(op, 0.05, 0.5, 0.7)
            };
            let full = Stroke {
                dab_flow: Some(1.0),
                ..plain.clone()
            };
            let under = Stroke::new(Op::Add, 0.2, 0.3, 0.8);
            let under = Stroke {
                points: vec![[0.4, 0.3]],
                ..under
            };
            let of = |s: &Stroke| Raster::of(&[under.clone(), s.clone()], 0.75);
            let (a, b) = (of(&plain), of(&full));
            assert_eq!((a.data(), a.cut()), (b.data(), b.cut()), "{op:?}");
            assert!(b.flow_lines().is_none());
            let json = serde_json::to_string(&full).unwrap();
            assert_eq!(json, serde_json::to_string(&plain).unwrap());
        }
        let read = |json: &str| serde_json::from_str::<Stroke>(json).unwrap().dab_flow;
        assert_eq!(read(r#"{"dab_flow":1.0}"#), None);
        assert_eq!(read(r#"{"dab_flow":null}"#), None);
        assert_eq!(read(r#"{"dab_flow":7.0}"#), None);
        assert_eq!(read(r#"{"dab_flow":0.0}"#), Some(0.01));
        assert_eq!(read(r#"{"dab_flow":0.3}"#), Some(0.3));
    }

    /// A 16-bit raster reads its ends exactly, between texels as the
    /// eight-bit one does, and splits into bytes that make it again.
    #[test]
    fn a_sixteen_bit_raster_reads_as_the_eight_bit_one_does() {
        let data: Vec<u16> = vec![0, 65535, 1000, 40000, 257, 65280];
        let r = Raster16::from_data(1.0, 3, data.clone());
        assert_eq!(r.height, 2);
        assert_eq!(r.at(0.0, 0.0), 0.0);
        let bytes: Vec<u8> = data.iter().map(|v| (v >> 8) as u8).collect();
        let r8 = Raster::from_data(1.0, 3, bytes);
        // Between texels, at the eight-bit raster's weights.
        for (u, v) in [(0.3, 0.2), (0.5, 0.5), (0.9, 0.7), (0.01, 0.99)] {
            let ours = r.at(u, v);
            let theirs = r8.at(u, v);
            assert!(
                (ours - theirs).abs() < 1.0 / 255.0,
                "{u} {v}: {ours} {theirs}"
            );
        }
        // Its second texel is the top of the scale, exactly.
        assert_eq!(r.at(0.5, 0.25), 1.0);
        let again: Vec<u16> = r
            .high()
            .iter()
            .zip(r.low())
            .map(|(h, l)| (u16::from(*h) << 8) | u16::from(l))
            .collect();
        assert_eq!(again, data);
    }

    fn dab(at: Pos, radius: f32, feather: f32, flow: f32, op: Op) -> Stroke {
        Stroke {
            points: vec![at],
            ..Stroke::new(op, radius, feather, flow)
        }
    }

    /// The Sky's raster is the wide one past three of the frame's
    /// pixels a texel across, and only the Sky's; a frame under that
    /// keeps the raster every shape had.
    #[test]
    fn a_sky_raster_is_wide_only_past_three_pixels_a_texel() {
        use crate::mask::{LandscapeGroup, Shape};
        let sky = Shape::Sky { picks: Vec::new() };
        // 24 MP both ways, 45 MP upright: today's raster.
        for frame in [(6000, 4000), (4000, 6000), (5464, 8192), (6144, 4096)] {
            assert_eq!(raster_width(&sky, frame), RASTER_WIDTH, "{frame:?}");
        }
        // A 24 MP body 6240 wide, 45 MP, 61 MP, 100 MP upright and
        // not: the wide one.
        for frame in [
            (6145, 4096),
            (6240, 4160),
            (8192, 5464),
            (9504, 6336),
            (8736, 11648),
            (11648, 8736),
        ] {
            assert_eq!(raster_width(&sky, frame), WIDE_RASTER_WIDTH, "{frame:?}");
        }
        // A wide raster taller than every device takes keeps the
        // narrow one.
        assert_eq!(raster_width(&sky, (7000, 14000)), WIDE_RASTER_WIDTH);
        assert_eq!(raster_height(WIDE_RASTER_WIDTH, 14001.0 / 7000.0), 8193);
        assert_eq!(raster_width(&sky, (7000, 14001)), RASTER_WIDTH);
        // No other shape, a Foliage the sky cuts among them.
        for shape in [
            Shape::Subject {},
            Shape::Landscape {
                group: LandscapeGroup::Foliage,
            },
            Shape::Brush {
                strokes: Vec::new(),
            },
        ] {
            assert_eq!(raster_width(&shape, (11648, 8736)), RASTER_WIDTH);
        }
        assert_eq!(raster_height(WIDE_RASTER_WIDTH, 8736.0 / 11648.0), 3072);
        assert_eq!(raster_height(RASTER_WIDTH, 2.0 / 3.0), 1365);
    }

    #[test]
    fn a_raster_from_data_samples_its_texels() {
        let r = Raster::from_data(0.5, 4, vec![0, 255, 0, 255, 0, 255, 0, 255]);
        assert_eq!((r.width, r.height), (4, 2));
        assert!((r.at(0.125, 0.125) - 0.0).abs() < 1e-6);
        assert!((r.at(0.375, 0.125) - 1.0).abs() < 1e-6);
        assert!((r.at(0.25, 0.25) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_dab_covers_its_disc_and_feathers_to_the_edge() {
        let r = Raster::of(&[dab([0.5, 0.3], 0.1, 0.5, 1.0, Op::Add)], 2.0 / 3.0);
        assert_eq!(r.height, 1365);
        assert!((r.at(0.5, 0.3) - 1.0).abs() < 1e-6);
        assert!((r.at(0.54, 0.3) - 1.0).abs() < 1e-6);
        let edge = r.at(0.58, 0.3);
        assert!(edge > 0.0 && edge < 1.0, "{edge}");
        assert_eq!(r.at(0.61, 0.3), 0.0);
        assert_eq!(r.at(0.5, 0.41), 0.0);
        assert_eq!(r.at(0.9, 0.6), 0.0);
        // The height is the picture's: the same fraction of v as of u.
        assert!((r.at(0.5, 0.34) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn strokes_add_subtract_erase_and_take_their_flow() {
        let aspect = 0.75;
        let paint = dab([0.5, 0.3], 0.1, 0.0, 1.0, Op::Add);
        let r = Raster::of(std::slice::from_ref(&paint), aspect);
        assert_eq!(r.at(0.5, 0.3), 1.0);
        // Half flow lays half; another half stroke over it fills half the rest.
        let half = dab([0.5, 0.3], 0.1, 0.0, 0.5, Op::Add);
        let r = Raster::of(std::slice::from_ref(&half), aspect);
        assert!((r.at(0.5, 0.3) - 0.5).abs() < 0.01);
        let r = Raster::of(&[half.clone(), half.clone()], aspect);
        assert!((r.at(0.5, 0.3) - 0.75).abs() < 0.01);
        // A subtract at half flow takes half of what is there.
        let lift = dab([0.5, 0.3], 0.05, 0.0, 0.5, Op::Subtract);
        let r = Raster::of(&[paint.clone(), lift], aspect);
        assert!((r.at(0.5, 0.3) - 0.5).abs() < 0.01);
        assert_eq!(r.at(0.58, 0.3), 1.0);
        // An erase clears its whole radius, hard, whatever its flow
        // and feather say.
        let erase = dab([0.5, 0.3], 0.05, 0.9, 0.1, Op::Erase);
        let r = Raster::of(&[paint.clone(), erase], aspect);
        assert_eq!(r.at(0.5, 0.3), 0.0);
        assert_eq!(r.at(0.545, 0.3), 0.0);
        assert_eq!(r.at(0.58, 0.3), 1.0);
        // A lift takes half of the paint as the subtract did, and cuts
        // nothing.
        let lift = dab([0.5, 0.3], 0.05, 0.0, 0.5, Op::Lift);
        let lifted = Raster::of(&[paint.clone(), lift], aspect);
        assert!((lifted.at(0.5, 0.3) - 0.5).abs() < 0.01);
        assert!(lifted.cut().is_none());
        // Within one stroke the discs do not pile up: a long stroke's
        // feathered edge is one disc's.
        let long = Stroke {
            points: vec![[0.2, 0.3], [0.5, 0.3], [0.8, 0.3]],
            ..Stroke::new(Op::Add, 0.1, 0.5, 1.0)
        };
        let one = Raster::of(&[dab([0.5, 0.3], 0.1, 0.5, 1.0, Op::Add)], aspect);
        let r = Raster::of(&[long], aspect);
        assert!((r.at(0.5, 0.38) - one.at(0.5, 0.38)).abs() < 0.01);
    }

    /// The paint is the one plane a raster held before the cut, to the
    /// bit, whatever the ops; the cut is laid by a Subtract only, lifted
    /// by an Add, cleared by an erase, and the two never pass one.
    #[test]
    fn a_subtract_lays_cut_an_add_lifts_it_and_an_erase_clears_both() {
        let aspect = 0.75;
        let at = [0.5, 0.3];
        let add = dab(at, 0.1, 0.0, 1.0, Op::Add);
        let cut = dab(at, 0.1, 0.0, 0.5, Op::Subtract);
        let r = Raster::of(std::slice::from_ref(&add), aspect);
        assert!(r.cut().is_none(), "no cut until a Subtract");
        assert_eq!(r.cut_at(0.5, 0.3), 0.0);
        // Over full paint: half the paint goes and half is cut.
        let r = Raster::of(&[add.clone(), cut.clone()], aspect);
        assert!((r.at(0.5, 0.3) - 0.5).abs() < 0.01);
        assert!((r.cut_at(0.5, 0.3) - 0.5).abs() < 0.01);
        // On nothing: all cut.
        let full_cut = dab(at, 0.1, 0.0, 1.0, Op::Subtract);
        let r = Raster::of(std::slice::from_ref(&full_cut), aspect);
        assert_eq!((r.at(0.5, 0.3), r.cut_at(0.5, 0.3)), (0.0, 1.0));
        // An Add over a cut lifts it by its flow.
        let half_add = dab(at, 0.1, 0.0, 0.5, Op::Add);
        let r = Raster::of(&[full_cut.clone(), half_add], aspect);
        assert!((r.at(0.5, 0.3) - 0.5).abs() < 0.01);
        assert!((r.cut_at(0.5, 0.3) - 0.5).abs() < 0.01);
        // An erase clears both, hard, at any flow.
        let erase = dab(at, 0.05, 0.9, 0.1, Op::Erase);
        let r = Raster::of(&[add.clone(), full_cut.clone(), erase], aspect);
        assert_eq!((r.at(0.5, 0.3), r.cut_at(0.5, 0.3)), (0.0, 0.0));
        assert_eq!(r.cut_at(0.58, 0.3), 1.0, "outside the erase");
        // The paint is the old raster's: subtract and lift alike take
        // the same from it.
        let ops = [Op::Add, Op::Subtract, Op::Add, Op::Erase, Op::Subtract];
        let strokes: Vec<Stroke> = ops
            .iter()
            .enumerate()
            .map(|(i, &op)| Stroke {
                points: vec![[0.3 + 0.08 * i as f32, 0.3], [0.5, 0.35]],
                ..Stroke::new(op, 0.07, 0.6, 0.6)
            })
            .collect();
        let lifted: Vec<Stroke> = strokes
            .iter()
            .map(|s| Stroke {
                op: if s.op == Op::Subtract { Op::Lift } else { s.op },
                ..s.clone()
            })
            .collect();
        let (cut, old) = (Raster::of(&strokes, aspect), Raster::of(&lifted, aspect));
        assert_eq!(cut.data(), old.data());
        assert!(old.cut().is_none());
        let planes = cut.data().iter().zip(cut.cut().unwrap());
        assert!(planes.clone().any(|(_, &c)| c > 0));
        assert!(planes.map(|(&p, &c)| p as u32 + c as u32).max() <= Some(256));
    }

    #[test]
    fn stamping_as_the_points_arrive_matches_painting_at_once() {
        let aspect = 0.75;
        let a = Stroke {
            points: vec![[0.1, 0.1], [0.3, 0.2], [0.35, 0.4], [0.6, 0.45]],
            ..Stroke::new(Op::Add, 0.03, 0.3, 0.7)
        };
        let b = Stroke {
            points: vec![[0.3, 0.2], [0.4, 0.3]],
            ..Stroke::new(Op::Subtract, 0.05, 0.0, 0.5)
        };
        let mut step = Raster::new(aspect);
        for n in 1..=a.points.len() {
            let partial = Stroke {
                points: a.points[..n].to_vec(),
                ..a.clone()
            };
            step.update(&[partial]);
        }
        for n in 1..=b.points.len() {
            let partial = Stroke {
                points: b.points[..n].to_vec(),
                ..b.clone()
            };
            step.update(&[a.clone(), partial]);
        }
        let whole = Raster::of(&[a.clone(), b.clone()], aspect);
        assert_eq!(step.data(), whole.data());
        assert!(whole.cut().is_some());
        assert_eq!(step.cut(), whole.cut());
        // Nothing to do leaves it alone; fewer strokes paints again.
        let v = step.version;
        assert!(!step.update(&[a.clone(), b.clone()]));
        assert_eq!(step.version, v);
        assert!(step.update(std::slice::from_ref(&a)));
        assert_eq!(step.data(), Raster::of(&[a], aspect).data());
    }

    /// A straight stroke of two points (Shift's click on from the last
    /// end, issue 177) paints what a perfectly straight drag between
    /// them paints, its points a texel and more apart as a drag
    /// records them: the stamps fall along the line at the same
    /// spacing either way, an erase's too.
    #[test]
    fn two_points_paint_what_a_straight_drag_between_them_paints() {
        let aspect = 0.75;
        let (from, to) = ([0.2f32, 0.3f32], [0.7f32, 0.45f32]);
        let before = Stroke {
            points: vec![[0.05, 0.1], [0.1, 0.2], from],
            ..Stroke::new(Op::Add, 0.04, 0.5, 0.8)
        };
        for op in [Op::Add, Op::Erase] {
            let brush = Stroke::new(op, 0.03, 0.4, 0.6);
            let segment = Stroke {
                points: vec![from, to],
                ..brush.clone()
            };
            let n = 97;
            let dragged = Stroke {
                points: (0..=n)
                    .map(|k| {
                        let t = k as f32 / n as f32;
                        [
                            from[0] + (to[0] - from[0]) * t,
                            from[1] + (to[1] - from[1]) * t,
                        ]
                    })
                    .collect(),
                ..brush
            };
            let a = Raster::of(&[before.clone(), segment], aspect);
            let b = Raster::of(&[before.clone(), dragged], aspect);
            let most = a
                .data()
                .iter()
                .zip(b.data())
                .map(|(&x, &y)| x.abs_diff(y))
                .max();
            assert!(most <= Some(1), "{op:?}: {most:?}");
            assert!(a.data().iter().any(|&v| v > 0));
        }
    }

    /// The stroke under way replaced rather than grown, as one held
    /// straight is on every move: what is painted is what painting
    /// the strokes from nothing gives, the cut too.
    #[test]
    fn the_last_stroke_replaced_matches_painting_at_once() {
        let aspect = 0.75;
        let a = Stroke {
            points: vec![[0.1, 0.1], [0.3, 0.2], [0.35, 0.4]],
            ..Stroke::new(Op::Add, 0.03, 0.3, 0.7)
        };
        for op in [Op::Add, Op::Subtract] {
            let line = |end: Pos| Stroke {
                points: vec![[0.2, 0.3], end],
                ..Stroke::new(op, 0.05, 0.2, 0.6)
            };
            let mut step = Raster::of(&[a.clone(), line([0.2, 0.3])], aspect);
            let v = step.version;
            for end in [[0.6, 0.5], [0.4, 0.2], [0.7, 0.3]] {
                assert!(step.update(&[a.clone(), line(end)]));
            }
            assert!(step.version > v);
            let whole = Raster::of(&[a.clone(), line([0.7, 0.3])], aspect);
            assert_eq!(step.data(), whole.data(), "{op:?}");
            assert_eq!(step.cut(), whole.cut(), "{op:?}");
        }
        // A Subtract replaced by an Add over Adds alone: no cut left.
        let line = |op: Op| Stroke {
            points: vec![[0.2, 0.3], [0.6, 0.5]],
            ..Stroke::new(op, 0.05, 0.2, 0.6)
        };
        let mut step = Raster::of(&[a.clone(), line(Op::Subtract)], aspect);
        assert!(step.cut().is_some());
        assert!(step.update(&[a.clone(), line(Op::Add)]));
        let whole = Raster::of(&[a.clone(), line(Op::Add)], aspect);
        assert_eq!(step.cut(), None);
        assert_eq!(step.data(), whole.data());
    }

    /// `is_at` says what `update` would: nothing to do for the strokes
    /// as painted, with empty ones after them; something for a stroke
    /// grown, replaced, erased over, undone, or retuned.
    #[test]
    fn is_at_is_what_update_concludes() {
        let aspect = 0.75;
        let a = Stroke {
            points: vec![[0.1, 0.1], [0.3, 0.2]],
            ..Stroke::new(Op::Add, 0.03, 0.3, 0.7)
        };
        let b = Stroke {
            points: vec![[0.5, 0.2], [0.6, 0.3]],
            ..Stroke::new(Op::Subtract, 0.05, 0.0, 0.5)
        };
        let painted = Raster::of(&[a.clone(), b.clone()], aspect);
        let grown = Stroke {
            points: vec![[0.5, 0.2], [0.6, 0.3], [0.7, 0.3]],
            ..b.clone()
        };
        let moved = Stroke {
            points: vec![[0.5, 0.2], [0.4, 0.4]],
            ..b.clone()
        };
        let erase = Stroke {
            points: vec![[0.2, 0.15]],
            ..Stroke::new(Op::Erase, 0.04, 0.0, 1.0)
        };
        let wider = Stroke {
            radius: 0.04,
            ..a.clone()
        };
        let empty = Stroke::new(Op::Add, 0.05, 0.5, 1.0);
        let unchanged: [Vec<Stroke>; 3] = [
            vec![a.clone(), b.clone()],
            vec![a.clone(), b.clone(), empty.clone()],
            vec![a.clone(), b.clone(), empty.clone(), empty.clone()],
        ];
        let changed: [Vec<Stroke>; 7] = [
            vec![a.clone(), grown],
            vec![a.clone(), moved],
            vec![a.clone(), b.clone(), erase],
            vec![a.clone()],
            vec![],
            vec![wider, b.clone()],
            vec![b.clone(), a.clone()],
        ];
        for strokes in &unchanged {
            assert!(painted.is_at(strokes), "{}", strokes.len());
            let mut r = painted.clone();
            assert!(!r.update(strokes));
            assert_eq!(r.version, painted.version);
        }
        for strokes in &changed {
            assert!(!painted.is_at(strokes), "{}", strokes.len());
            let mut r = painted.clone();
            assert!(r.update(strokes));
            assert!(r.version > painted.version);
        }
        // An empty raster is at no strokes, or at empty ones alone.
        let fresh = Raster::new(aspect);
        assert!(fresh.is_at(&[]));
        assert!(fresh.is_at(std::slice::from_ref(&empty)));
        assert!(!fresh.is_at(std::slice::from_ref(&a)));
    }

    /// A stroke begun with no points yet, then dropped, and the one
    /// under way replaced: the finished strokes kept for that are
    /// still those before it, so it is painted once, not over itself.
    #[test]
    fn an_empty_stroke_leaves_the_one_under_way_unfinished() {
        let aspect = 0.75;
        let a = Stroke {
            points: vec![[0.1, 0.1], [0.3, 0.2]],
            ..Stroke::new(Op::Add, 0.03, 0.3, 0.7)
        };
        let line = |end: Pos| Stroke {
            points: vec![[0.2, 0.3], end],
            ..Stroke::new(Op::Add, 0.05, 0.2, 0.6)
        };
        let mut step = Raster::of(&[a.clone(), line([0.6, 0.5])], aspect);
        let empty = Stroke::new(Op::Add, 0.05, 0.5, 1.0);
        assert!(!step.update(&[a.clone(), line([0.6, 0.5]), empty]));
        assert!(step.update(&[a.clone(), line([0.4, 0.2])]));
        let whole = Raster::of(&[a.clone(), line([0.4, 0.2])], aspect);
        assert_eq!(step.data(), whole.data());
    }
}
