//! Color harmony: how several hues stand round the Oklab hue circle,
//! as an anchor and fixed offsets from it, and the link a rule makes
//! between the grading's wheels ([`crate::grading`]).
//!
//! [`Rule::offsets`] is the one table of the rules' shapes: whatever
//! else reads a harmony (a harmonizer, a guide on the vectorscope)
//! reads it there. The idea of one table of an anchor and its offsets
//! is darktable's (`dt_color_harmony_get_sector_angles` in
//! `src/common/color_harmony.h`); no code of it is here.
//!
//! A harmony only constrains how the wheels are edited. The hues are
//! stored on the wheels as ever, and nothing that draws the picture
//! reads the rule.

use serde::{Deserialize, Serialize};

use crate::grading::Range;

/// How the hues stand to the anchor's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    Monochromatic,
    Analogous,
    Complementary,
    SplitComplementary,
    Triad,
}

impl Rule {
    /// Every rule, in the menu's order.
    pub const ALL: [Rule; 5] = [
        Rule::Monochromatic,
        Rule::Analogous,
        Rule::Complementary,
        Rule::SplitComplementary,
        Rule::Triad,
    ];

    /// The rule's shape: the degrees from the anchor's hue to each of
    /// its hues, the anchor's own first.
    pub const fn offsets(self) -> &'static [f32] {
        match self {
            Rule::Monochromatic => &[0.0, 0.0, 0.0],
            Rule::Analogous => &[0.0, -30.0, 30.0],
            Rule::Complementary => &[0.0, 180.0],
            Rule::SplitComplementary => &[0.0, 150.0, 210.0],
            Rule::Triad => &[0.0, 120.0, 240.0],
        }
    }

    /// The rule's words, in English.
    pub fn title(self) -> &'static str {
        match self {
            Rule::Monochromatic => "Monochromatic",
            Rule::Analogous => "Analogous",
            Rule::Complementary => "Complementary",
            Rule::SplitComplementary => "Split complementary",
            Rule::Triad => "Triad",
        }
    }

    /// The stored name, and the menu's key.
    pub fn name(self) -> &'static str {
        match self {
            Rule::Monochromatic => "monochromatic",
            Rule::Analogous => "analogous",
            Rule::Complementary => "complementary",
            Rule::SplitComplementary => "split_complementary",
            Rule::Triad => "triad",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.name() == name)
    }

    /// Whether the two wheels beside the anchor can stand two ways
    /// round: not where they have the same hue.
    pub fn swaps(self) -> bool {
        self != Rule::Monochromatic
    }
}

/// A rule over the three wheels: the wheel the rest are set from, and
/// which way round they go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Harmony {
    pub rule: Rule,
    pub anchor: Range,
    /// The two wheels beside the anchor take the rule's hues the other
    /// way round.
    #[serde(default)]
    pub swapped: bool,
}

/// `hue` in 0 to 360, 360 itself 0.
fn wrapped(hue: f32) -> f32 {
    let h = hue.rem_euclid(360.0);
    // A hair under zero rounds up to the whole circle.
    if h >= 360.0 { 0.0 } else { h }
}

impl Harmony {
    /// `rule` as the menu sets it, from `anchor`, the right way round.
    pub fn new(rule: Rule, anchor: Range) -> Self {
        Self {
            rule,
            anchor,
            swapped: false,
        }
    }

    /// The two wheels beside the anchor, in the panel's order.
    pub fn others(&self) -> [Range; 2] {
        match self.anchor {
            Range::Shadows => [Range::Midtones, Range::Highlights],
            Range::Midtones => [Range::Shadows, Range::Highlights],
            Range::Highlights => [Range::Shadows, Range::Midtones],
        }
    }

    /// The degrees from the anchor's hue to `range`'s; none for a wheel
    /// the rule leaves free.
    pub fn offset(&self, range: Range) -> Option<f32> {
        let node = if range == self.anchor {
            0
        } else {
            let second = range == self.others()[1];
            if second != self.swapped { 2 } else { 1 }
        };
        self.rule.offsets().get(node).copied()
    }

    /// Whether the rule sets `range`'s hue.
    pub fn links(&self, range: Range) -> bool {
        self.offset(range).is_some()
    }

    /// The wheel the rule leaves alone, if any.
    pub fn free(&self) -> Option<Range> {
        Range::ALL.into_iter().find(|&r| !self.links(r))
    }

    /// Each wheel's hue with the anchor at `anchor`; none for a free
    /// wheel.
    pub fn placed(&self, anchor: f32) -> [Option<f32>; 3] {
        Range::ALL.map(|r| self.offset(r).map(|o| wrapped(anchor + o)))
    }

    /// `hues` with every linked wheel set from the anchor's, a free
    /// one as it was.
    pub fn laid(&self, hues: [f32; 3]) -> [f32; 3] {
        let placed = self.placed(hues[self.anchor.index()]);
        Range::ALL.map(|r| match placed[r.index()] {
            // The anchor's own number, not one that went round.
            Some(_) if r == self.anchor => hues[r.index()],
            Some(h) => h,
            None => hues[r.index()],
        })
    }

    /// `hues` after wheel `range` is given `hue`: a linked wheel takes
    /// the others with it, each at its offset from the anchor the new
    /// hue means, so no turn builds on the rounding of the last; a free
    /// one moves alone.
    pub fn turned(&self, hues: [f32; 3], range: Range, hue: f32) -> [f32; 3] {
        let mut out = hues;
        if let Some(o) = self.offset(range) {
            out[self.anchor.index()] = wrapped(hue - o);
            out = self.laid(out);
        }
        out[range.index()] = wrapped(hue);
        out
    }

    /// The same rule the other way round; itself where there is only
    /// one.
    pub fn swap(self) -> Self {
        Self {
            swapped: self.swapped != self.rule.swaps(),
            ..self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Range::{Highlights, Midtones, Shadows};

    fn offsets(h: Harmony) -> [Option<f32>; 3] {
        Range::ALL.map(|r| h.offset(r))
    }

    #[test]
    fn each_rule_sets_the_others_from_the_anchor() {
        for (rule, plain, swapped) in [
            (
                Rule::Monochromatic,
                [Some(0.0), Some(0.0)],
                [Some(0.0), Some(0.0)],
            ),
            (
                Rule::Analogous,
                [Some(-30.0), Some(30.0)],
                [Some(30.0), Some(-30.0)],
            ),
            (
                Rule::Complementary,
                [Some(180.0), None],
                [None, Some(180.0)],
            ),
            (
                Rule::SplitComplementary,
                [Some(150.0), Some(210.0)],
                [Some(210.0), Some(150.0)],
            ),
            (
                Rule::Triad,
                [Some(120.0), Some(240.0)],
                [Some(240.0), Some(120.0)],
            ),
        ] {
            for anchor in Range::ALL {
                let h = Harmony::new(rule, anchor);
                assert_eq!(h.offset(anchor), Some(0.0));
                assert_eq!(h.others().map(|r| h.offset(r)), plain, "{h:?}");
                let s = h.swap();
                assert_eq!(s.offset(anchor), Some(0.0), "the anchor stays");
                assert_eq!(s.others().map(|r| s.offset(r)), swapped, "{s:?}");
                assert_eq!(s.swap(), h, "twice is back");
            }
        }
        // The design's picture: the anchor on the highlights at 60.
        let h = Harmony::new(Rule::SplitComplementary, Highlights);
        assert_eq!(h.placed(60.0), [Some(210.0), Some(270.0), Some(60.0)]);
        assert_eq!(
            h.swap().placed(60.0),
            [Some(270.0), Some(210.0), Some(60.0)]
        );
    }

    #[test]
    fn the_others_are_in_the_panels_order_round_any_anchor() {
        assert_eq!(
            Harmony::new(Rule::Triad, Shadows).others(),
            [Midtones, Highlights]
        );
        assert_eq!(
            Harmony::new(Rule::Triad, Midtones).others(),
            [Shadows, Highlights]
        );
        assert_eq!(
            Harmony::new(Rule::Triad, Highlights).others(),
            [Shadows, Midtones]
        );
    }

    #[test]
    fn only_complementary_leaves_a_wheel_free_and_a_swap_changes_which() {
        for rule in Rule::ALL {
            let h = Harmony::new(rule, Midtones);
            let free = (rule == Rule::Complementary).then_some(Highlights);
            assert_eq!(h.free(), free, "{rule:?}");
        }
        let h = Harmony::new(Rule::Complementary, Midtones);
        assert_eq!(h.swap().free(), Some(Shadows));
        assert_eq!(
            h.laid([10.0, 20.0, 30.0]),
            [200.0, 20.0, 30.0],
            "the free wheel keeps its hue"
        );
        assert_eq!(h.swap().laid([10.0, 20.0, 30.0]), [10.0, 20.0, 200.0]);
    }

    #[test]
    fn a_linked_wheel_turns_the_rest_and_a_free_one_only_itself() {
        let h = Harmony::new(Rule::Triad, Highlights);
        let hues = h.laid([0.0, 0.0, 60.0]);
        assert_eq!(hues, [180.0, 300.0, 60.0]);
        // From the anchor, and from a wheel beside it: 10 on each way.
        assert_eq!(h.turned(hues, Highlights, 70.0), [190.0, 310.0, 70.0]);
        assert_eq!(h.turned(hues, Shadows, 190.0), [190.0, 310.0, 70.0]);
        // Round the end of the circle, either way.
        assert_eq!(h.turned(hues, Midtones, 5.0), [245.0, 5.0, 125.0]);
        assert_eq!(h.turned(hues, Shadows, 90.0), [90.0, 210.0, 330.0]);
        assert_eq!(h.turned(hues, Highlights, 360.0), [120.0, 240.0, 0.0]);
        let c = Harmony::new(Rule::Complementary, Highlights);
        assert_eq!(
            c.turned([240.0, 15.0, 60.0], Midtones, 100.0),
            [240.0, 100.0, 60.0],
            "a free wheel moves alone"
        );
        assert_eq!(
            c.turned([240.0, 15.0, 60.0], Shadows, 250.0),
            [250.0, 15.0, 70.0]
        );
    }

    /// Thousands of small turns, each from another wheel, leave the
    /// spacing where the rule has it.
    #[test]
    fn turning_does_not_drift_the_spacing() {
        for rule in Rule::ALL {
            let h = Harmony::new(rule, Midtones);
            let mut hues = h.laid([12.3, 45.6, 78.9]);
            for i in 0..10_000usize {
                let r = Range::ALL[i % 3];
                hues = h.turned(hues, r, hues[r.index()] + 0.37);
                assert!(hues.iter().all(|h| (0.0..360.0).contains(h)), "{hues:?}");
            }
            for r in Range::ALL {
                if let Some(o) = h.offset(r) {
                    let off = (hues[r.index()] - hues[1] - o).rem_euclid(360.0);
                    assert!(off.min(360.0 - off) < 1e-3, "{rule:?} {r:?}: {hues:?}");
                }
            }
        }
    }

    /// A harmony's own hues may not fit it (a file written by hand):
    /// the next turn puts them right from the wheel turned.
    #[test]
    fn a_turn_puts_right_hues_that_did_not_fit() {
        let h = Harmony::new(Rule::Analogous, Shadows);
        assert_eq!(
            h.turned([1.0, 2.0, 3.0], Highlights, 100.0),
            [70.0, 40.0, 100.0]
        );
        assert_eq!(offsets(h), [Some(0.0), Some(-30.0), Some(30.0)]);
    }

    #[test]
    fn a_rule_goes_by_its_name_and_monochromatic_has_no_other_way() {
        for rule in Rule::ALL {
            assert_eq!(Rule::from_name(rule.name()), Some(rule));
            assert_eq!(serde_json::to_value(rule).unwrap(), rule.name());
            assert_eq!(rule.offsets()[0], 0.0, "the anchor's own first");
            assert_eq!(rule.swaps(), rule != Rule::Monochromatic);
        }
        assert_eq!(Rule::from_name("off"), None);
        let mono = Harmony::new(Rule::Monochromatic, Shadows);
        assert_eq!(mono.swap(), mono);
    }
}
