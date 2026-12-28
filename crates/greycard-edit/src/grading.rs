//! Color grading: three wheels, for the shadows, the mid-tones and
//! the highlights, each a hue and a strength, blended by lightness
//! into a shift of Oklab's a and b, the same shift the color curves
//! make (`curve.rs`), so the two add into one table.

use serde::{Deserialize, Serialize};

use crate::harmony::{Harmony, Rule};

/// One wheel: an Oklab hue in degrees, and how far out toward it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub hue: f32,
    /// 0 to 1: nothing, to a shift of [`RANGE`] in a and b.
    pub saturation: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grading {
    pub enabled: bool,
    pub shadows: Wheel,
    pub midtones: Wheel,
    pub highlights: Wheel,
    /// Where the mid-tones sit, -1 to 1: positive hands more of the
    /// picture to the highlights wheel, negative to the shadows'.
    pub balance: f32,
    /// The rule that links the wheels' hues while they are edited; none,
    /// each is its own. The hues are the wheels' either way, and nothing
    /// that draws the picture reads this. Left out of a sidecar at none,
    /// so every sidecar written before it is unchanged. A rule a newer
    /// build added reads as none.
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::meta::newer_loose"
    )]
    pub harmony: Option<Harmony>,
}

impl Default for Grading {
    fn default() -> Self {
        Self {
            enabled: true,
            shadows: Wheel::default(),
            midtones: Wheel::default(),
            highlights: Wheel::default(),
            balance: 0.0,
            harmony: None,
        }
    }
}

/// The shift of a or b at a wheel's full strength: the same as a
/// color curve at its edge.
pub const RANGE: f32 = 0.2;

/// Which wheel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Range {
    Shadows,
    Midtones,
    Highlights,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::Shadows, Range::Midtones, Range::Highlights];

    pub fn name(self) -> &'static str {
        match self {
            Range::Shadows => "Shadows",
            Range::Midtones => "Midtones",
            Range::Highlights => "Highlights",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }

    pub fn from_index(i: usize) -> Option<Self> {
        Self::ALL.get(i).copied()
    }
}

impl Grading {
    pub fn is_identity(&self) -> bool {
        !self.enabled
            || Range::ALL
                .iter()
                .all(|r| self.wheel(*r).saturation.abs() < 1e-6)
    }

    pub fn wheel(&self, range: Range) -> &Wheel {
        match range {
            Range::Shadows => &self.shadows,
            Range::Midtones => &self.midtones,
            Range::Highlights => &self.highlights,
        }
    }

    pub fn wheel_mut(&mut self, range: Range) -> &mut Wheel {
        match range {
            Range::Shadows => &mut self.shadows,
            Range::Midtones => &mut self.midtones,
            Range::Highlights => &mut self.highlights,
        }
    }

    /// The three wheels' hues, in [`Range::ALL`]'s order.
    pub fn hues(&self) -> [f32; 3] {
        Range::ALL.map(|r| self.wheel(r).hue)
    }

    fn set_hues(&mut self, hues: [f32; 3]) {
        for r in Range::ALL {
            self.wheel_mut(r).hue = hues[r.index()];
        }
    }

    /// Give wheel `range` the hue `hue`: alone, or where the harmony
    /// links it, the linked wheels turned with it. The strengths stay,
    /// and a hue it already has moves nothing.
    pub fn turn(&mut self, range: Range, hue: f32) {
        if self.wheel(range).hue == hue {
            return;
        }
        match self.harmony {
            Some(h) => self.set_hues(h.turned(self.hues(), range, hue)),
            None => self.wheel_mut(range).hue = hue,
        }
    }

    /// Link the wheels by `rule` from `anchor`, which keeps its hue, the
    /// rest set from it; or with none, let them go as they stand.
    pub fn harmonize(&mut self, rule: Option<Rule>, anchor: Range) {
        self.harmony = rule.map(|r| Harmony::new(r, anchor));
        if let Some(h) = self.harmony {
            self.set_hues(h.laid(self.hues()));
        }
    }

    /// The harmony the other way round, the linked hues set again from
    /// the anchor's. Nothing without one, or where it has one way only.
    pub fn swap(&mut self) {
        if let Some(h) = self.harmony.filter(|h| h.rule.swaps()) {
            let h = h.swap();
            self.harmony = Some(h);
            self.set_hues(h.laid(self.hues()));
        }
    }

    /// Put wheel `range` back to nothing: a linked one keeps its hue,
    /// which the rule sets and the rest are set by.
    pub fn clear(&mut self, range: Range) {
        if self.harmony.is_some_and(|h| h.links(range)) {
            self.wheel_mut(range).saturation = 0.0;
        } else {
            *self.wheel_mut(range) = Wheel::default();
        }
    }

    /// Lay wheel `range` of `from` over this grading's, the rest left.
    /// The harmony is the target's own and goes only with the whole
    /// section: a hue it did not set ends it, so the wheel lands as it
    /// was copied and no rule stands over hues that break it.
    pub fn lay_wheel(&mut self, range: Range, from: &Grading) {
        let wheel = *from.wheel(range);
        if wheel.hue != self.wheel(range).hue && self.harmony.is_some_and(|h| h.links(range)) {
            self.harmony = None;
        }
        *self.wheel_mut(range) = wheel;
    }

    /// How much of a pixel at lightness `l` each wheel gets: the
    /// three sum to one, the shadows have all of black, the highlights
    /// all of white, the mid-tones half of the middle. Balance moves
    /// the middle by a power of the lightness.
    pub fn weights(&self, l: f32) -> [f32; 3] {
        let t = l.clamp(0.0, 1.0).powf(2f32.powf(-self.balance));
        [(1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t]
    }

    /// The shift of a and b at lightness `l`.
    pub fn shift_at(&self, l: f32) -> [f32; 2] {
        if !self.enabled {
            return [0.0, 0.0];
        }
        let w = self.weights(l);
        let mut shift = [0.0, 0.0];
        for (k, range) in Range::ALL.iter().enumerate() {
            let wheel = self.wheel(*range);
            let (s, c) = wheel.hue.to_radians().sin_cos();
            let r = w[k] * wheel.saturation.clamp(0.0, 1.0) * RANGE;
            shift[0] += r * c;
            shift[1] += r * s;
        }
        shift
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_weights_partition_the_lightnesses_and_balance_moves_them() {
        let g = Grading::default();
        assert!(g.is_identity());
        for i in 0..=20 {
            let w = g.weights(i as f32 / 20.0);
            assert!((w[0] + w[1] + w[2] - 1.0).abs() < 1e-6);
        }
        assert_eq!(g.weights(0.0), [1.0, 0.0, 0.0]);
        assert_eq!(g.weights(1.0), [0.0, 0.0, 1.0]);
        assert!((g.weights(0.5)[1] - 0.5).abs() < 1e-6);
        // Balance toward the highlights: a mid lightness counts more
        // as highlight than before.
        let up = Grading { balance: 1.0, ..g };
        assert!(up.weights(0.5)[2] > g.weights(0.5)[2]);
        let down = Grading { balance: -1.0, ..g };
        assert!(down.weights(0.5)[0] > g.weights(0.5)[0]);
    }

    #[test]
    fn a_wheel_shifts_its_range_toward_its_hue() {
        // Shadows toward red (hue 0): a shift in a alone, full at
        // black, none at white.
        let g = Grading {
            shadows: Wheel {
                hue: 0.0,
                saturation: 1.0,
            },
            ..Default::default()
        };
        assert!(!g.is_identity());
        assert_eq!(g.shift_at(0.0), [RANGE, 0.0]);
        assert_eq!(g.shift_at(1.0), [0.0, 0.0]);
        let mid = g.shift_at(0.5);
        assert!((mid[0] - RANGE / 4.0).abs() < 1e-6 && mid[1].abs() < 1e-6);
        // Highlights toward yellow (hue 90): b alone, at white.
        let h = Grading {
            highlights: Wheel {
                hue: 90.0,
                saturation: 0.5,
            },
            ..Default::default()
        };
        let top = h.shift_at(1.0);
        assert!(top[0].abs() < 1e-6 && (top[1] - RANGE / 2.0).abs() < 1e-6);
        // Off is nothing.
        let off = Grading {
            enabled: false,
            ..g
        };
        assert!(off.is_identity() && off.shift_at(0.0) == [0.0, 0.0]);
    }

    fn graded(hues: [f32; 3], strengths: [f32; 3]) -> Grading {
        let mut g = Grading::default();
        for r in Range::ALL {
            *g.wheel_mut(r) = Wheel {
                hue: hues[r.index()],
                saturation: strengths[r.index()],
            };
        }
        g
    }

    fn strengths(g: &Grading) -> [f32; 3] {
        Range::ALL.map(|r| g.wheel(r).saturation)
    }

    #[test]
    fn a_harmony_round_trips_and_a_grading_without_one_reads_and_writes_none() {
        let old = r#"{"enabled":true,"shadows":{"hue":210.0,"saturation":0.3},"balance":0.1}"#;
        let g: Grading = serde_json::from_str(old).unwrap();
        assert_eq!(g.harmony, None);
        assert!(!serde_json::to_string(&g).unwrap().contains("harmony"));
        for rule in Rule::ALL {
            for anchor in Range::ALL {
                let mut g = g;
                g.harmonize(Some(rule), anchor);
                g.swap();
                let json = serde_json::to_string(&g).unwrap();
                assert_eq!(serde_json::from_str::<Grading>(&json).unwrap(), g, "{json}");
            }
        }
        let mut g = g;
        g.harmonize(Some(Rule::SplitComplementary), Range::Highlights);
        let json = serde_json::to_value(g).unwrap();
        assert_eq!(
            json["harmony"],
            serde_json::json!({
                "rule": "split_complementary", "anchor": "highlights", "swapped": false
            })
        );
    }

    /// A rule this build does not know, in a file a newer one made, is
    /// none; in any other file it is an error, as any unknown name is.
    #[test]
    fn a_newer_builds_rule_reads_as_none() {
        let json = r#"{"harmony":{"rule":"tetrad","anchor":"shadows"},"balance":0.5}"#;
        let read = || serde_json::from_str::<Grading>(json);
        assert!(read().is_err());
        let g = crate::meta::reading_newer(true, read).unwrap();
        assert_eq!((g.harmony, g.balance), (None, 0.5));
    }

    #[test]
    fn a_harmony_moves_hues_and_no_strength_and_off_leaves_them() {
        let mut g = graded([10.0, 20.0, 60.0], [0.0, 0.4, 0.5]);
        g.harmonize(Some(Rule::SplitComplementary), Range::Highlights);
        assert_eq!(g.hues(), [210.0, 270.0, 60.0], "a wheel at nothing too");
        g.swap();
        assert_eq!(g.hues(), [270.0, 210.0, 60.0]);
        g.turn(Range::Shadows, 280.0);
        assert_eq!(g.hues(), [280.0, 220.0, 70.0]);
        assert_eq!(strengths(&g), [0.0, 0.4, 0.5]);
        let linked = g;
        g.harmonize(None, Range::Shadows);
        assert_eq!(g.harmony, None);
        assert_eq!((g.hues(), strengths(&g)), (linked.hues(), [0.0, 0.4, 0.5]));
        for l in [0.0, 0.3, 1.0] {
            assert_eq!(g.shift_at(l), linked.shift_at(l), "the picture is the same");
        }
        g.turn(Range::Shadows, 5.0);
        assert_eq!(g.hues(), [5.0, 220.0, 70.0], "each its own again");
        g.swap();
        assert_eq!(g.hues(), [5.0, 220.0, 70.0], "nothing to swap");
        // Chosen again, the right way round from the new anchor.
        let mut again = linked;
        again.harmonize(Some(Rule::SplitComplementary), Range::Shadows);
        assert_eq!(
            again.harmony,
            Some(Harmony::new(Rule::SplitComplementary, Range::Shadows))
        );
        assert_eq!(again.hues(), [280.0, 70.0, 130.0]);
    }

    #[test]
    fn a_swap_under_complementary_frees_one_wheel_and_pairs_the_other() {
        let mut g = graded([10.0, 20.0, 60.0], [0.3; 3]);
        g.harmonize(Some(Rule::Complementary), Range::Highlights);
        assert_eq!(g.hues(), [240.0, 20.0, 60.0]);
        g.swap();
        assert_eq!(
            g.hues(),
            [240.0, 240.0, 60.0],
            "the freed one keeps its hue"
        );
        g.turn(Range::Shadows, 100.0);
        assert_eq!(g.hues(), [100.0, 240.0, 60.0]);
        g.turn(Range::Midtones, 250.0);
        assert_eq!(g.hues(), [100.0, 250.0, 70.0]);
    }

    #[test]
    fn a_linked_wheel_cleared_keeps_its_hue_and_any_other_forgets_it() {
        let mut g = graded([10.0, 20.0, 60.0], [0.3; 3]);
        g.harmonize(Some(Rule::Complementary), Range::Highlights);
        g.clear(Range::Shadows);
        assert_eq!(g.hues(), [240.0, 20.0, 60.0]);
        assert_eq!(strengths(&g), [0.0, 0.3, 0.3]);
        g.clear(Range::Midtones);
        assert_eq!(g.midtones, Wheel::default(), "a free wheel");
        g.harmonize(None, Range::Highlights);
        g.clear(Range::Shadows);
        assert_eq!(g.shadows, Wheel::default());
    }

    /// One wheel laid on a linked grading: a linked wheel's hue that
    /// moves ends the rule; a strength, a free wheel, or the hue the
    /// rule has already does not.
    #[test]
    fn a_wheel_laid_against_the_rule_ends_it() {
        let mut onto = graded([0.0, 20.0, 60.0], [0.3; 3]);
        onto.harmonize(Some(Rule::Complementary), Range::Highlights);
        let from = graded([100.0, 200.0, 60.0], [0.9; 3]);
        let laid = |r: Range| {
            let mut g = onto;
            g.lay_wheel(r, &from);
            assert_eq!(g.wheel(r), from.wheel(r), "as it was copied");
            g
        };
        assert_eq!(laid(Range::Shadows).harmony, None);
        assert_eq!(laid(Range::Shadows).highlights, onto.highlights);
        assert_eq!(laid(Range::Midtones).harmony, onto.harmony, "free");
        assert_eq!(
            laid(Range::Highlights).harmony,
            onto.harmony,
            "the same hue"
        );
        let mut linked = from;
        linked.harmonize(Some(Rule::Triad), Range::Shadows);
        let mut plain = Grading::default();
        plain.lay_wheel(Range::Shadows, &linked);
        assert_eq!(plain.harmony, None, "a wheel carries no rule");
    }
}
